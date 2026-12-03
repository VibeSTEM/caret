//! 优先提供已完成的文档前缀，并接收同一文档和字体代际的后台排版。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::DocumentViewRuntime;
use caret_engine::{DocumentLayoutSnapshot, DocumentLayoutView};
use std::sync::{Arc, mpsc};

/// 文档打开使用的二进制布局数据。页面与段落批次可独立解码。
pub struct PreparedLayoutFrames {
    pub metadata: Vec<u8>,
    pub has_more_pages: bool,
    pub pages: Vec<Vec<u8>>,
    pub paragraph_batches: Vec<Vec<u8>>,
}

impl PreparedLayoutFrames {
    pub(crate) fn from_layout(mut layout: serde_json::Value) -> Result<Self, String> {
        const PARAGRAPHS_PER_BATCH: usize = 128;
        let fields = layout
            .as_object_mut()
            .ok_or_else(|| "layout.invalid_view_object".to_owned())?;
        let take_array = |value| match value {
            Some(serde_json::Value::Array(array)) => Ok(array),
            _ => Err("layout.invalid_view_object".to_owned()),
        };
        let pages = take_array(fields.remove("pages"))?;
        let paragraphs = take_array(fields.remove("paragraphs"))?;
        let encode = |value: &serde_json::Value| encode_layout_frame(value);
        Ok(Self {
            metadata: encode_layout_frame(&layout)?,
            has_more_pages: false,
            pages: pages.iter().map(encode).collect::<Result<_, _>>()?,
            paragraph_batches: paragraphs
                .chunks(PARAGRAPHS_PER_BATCH)
                .map(encode_layout_frame)
                .collect::<Result<_, _>>()?,
        })
    }
}

fn encode_layout_frame(value: &(impl serde::Serialize + ?Sized)) -> Result<Vec<u8>, String> {
    let mut frame = Vec::new();
    ciborium::ser::into_writer(value, &mut frame)
        .map_err(|error| format!("layout.serialize: {error}"))?;
    Ok(frame)
}

/// 后台排版的可发布结果。
pub enum OpenLayoutPoll {
    Pending,
    Complete(PreparedLayoutFrames),
    Idle,
}

pub(super) struct PendingOpenLayout {
    generation: u64,
    result: mpsc::Receiver<Result<CompletedLayout, String>>,
}

struct CompletedLayout {
    snapshot: DocumentLayoutSnapshot,
    frames: PreparedLayoutFrames,
}

impl DocumentViewRuntime {
    pub(crate) fn prepare_open_prefix(&mut self) -> Result<bool, String> {
        let Some(prefix) = self
            .layout
            .layout_open_prefix(&self.session)
            .map_err(|error| error.to_string())?
        else {
            return Ok(false);
        };
        let session = self.session.checkpoint().into_session();
        let mut layout = self.layout.clone_for_worker();
        let generation = session.document_generation();
        let (sender, result) = mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("caret-document-layout".to_owned())
            .spawn(move || {
                let completed = (|| {
                    let snapshot = layout
                        .layout_session(&session)
                        .map_err(|error| error.to_string())?;
                    let value = serde_json::to_value(DocumentLayoutView::from(&snapshot))
                        .map_err(|error| format!("layout.serialize: {error}"))?;
                    let frames = PreparedLayoutFrames::from_layout(value)?;
                    Ok(CompletedLayout { snapshot, frames })
                })();
                let _ = sender.send(completed);
            })
            .is_err()
        {
            return Ok(false);
        }

        self.last_snapshot = Some(Arc::new(prefix));
        self.pending_open_layout = Some(PendingOpenLayout { generation, result });
        Ok(true)
    }

    /// GUI 线程接受后台布局。文档变更或临时输入不会被旧结果覆盖。
    pub fn poll_open_layout(&mut self) -> Result<OpenLayoutPoll, String> {
        let Some(pending) = self.pending_open_layout.as_ref() else {
            return Ok(OpenLayoutPoll::Idle);
        };
        if pending.generation != self.session.document_generation() {
            self.pending_open_layout = None;
            return Ok(OpenLayoutPoll::Idle);
        }
        if self.composition_snapshot.is_some() || self.session.composition().is_some() {
            return Ok(OpenLayoutPoll::Pending);
        }
        let result = match pending.result.try_recv() {
            Ok(completed) => completed,
            Err(mpsc::TryRecvError::Empty) => return Ok(OpenLayoutPoll::Pending),
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("layout.background_unavailable".to_owned())
            }
        };
        self.pending_open_layout = None;
        if let Ok(CompletedLayout {
            snapshot,
            mut frames,
        }) = result
            && snapshot.is_current_for(&self.session, self.layout.font_generation())
        {
            self.last_snapshot = Some(Arc::new(snapshot));
            let metadata = self
                .layout_metadata_value()
                .and_then(|value| encode_layout_frame(&value));
            if let Ok(metadata) = metadata {
                frames.metadata = metadata;
                return Ok(OpenLayoutPoll::Complete(frames));
            }
        }

        // 背景任务失败或字体已刷新时，用当前服务重做完整布局。
        // 清除前缀，避免失败后仍将它当作当前文档的完整缓存。
        self.last_snapshot = None;
        let layout = self.layout_snapshot_value(None)?;
        PreparedLayoutFrames::from_layout(layout).map(OpenLayoutPoll::Complete)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use caret_doc::{Block, Document, NodeId, Paragraph};

    #[test]
    fn disconnected_layout_worker_rebuilds_the_complete_snapshot()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut document = Document::blank();
        document.body.extend(
            (0..160).map(|_| Arc::new(Block::Paragraph(Paragraph::empty(NodeId::generate())))),
        );
        let mut runtime = DocumentViewRuntime::from_document(document)?;
        let prefix = runtime
            .layout
            .layout_open_prefix(&runtime.session)?
            .ok_or("expected an eligible layout prefix")?;
        let initial_page_count = prefix.pages.len();
        runtime.last_snapshot = Some(Arc::new(prefix));
        let (sender, result) = mpsc::sync_channel(1);
        drop(sender);
        runtime.pending_open_layout = Some(PendingOpenLayout {
            generation: runtime.session.document_generation(),
            result,
        });

        let OpenLayoutPoll::Complete(complete) = runtime.poll_open_layout()? else {
            panic!("layout must complete synchronously after a worker failure");
        };
        assert!(complete.pages.len() > initial_page_count);
        assert_eq!(runtime.base_snapshot()?.pages.len(), complete.pages.len());
        assert!(matches!(runtime.poll_open_layout()?, OpenLayoutPoll::Idle));
        Ok(())
    }
}
