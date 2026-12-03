//! 优先提供已完成的文档前缀，并接收同一文档和字体代际的后台排版。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::DocumentViewRuntime;
use caret_engine::{DocumentLayoutSnapshot, DocumentLayoutView};
use std::{sync::Arc, thread::JoinHandle};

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
        Ok(Self {
            metadata: encode_layout_frame(&layout)?,
            has_more_pages: false,
            pages: pages
                .iter()
                .map(encode_layout_frame)
                .collect::<Result<_, _>>()?,
            paragraph_batches: paragraphs
                .chunks(PARAGRAPHS_PER_BATCH)
                .map(|batch| {
                    let mut frame = Vec::new();
                    write_layout_array(batch, &mut frame)?;
                    Ok(frame)
                })
                .collect::<Result<_, String>>()?,
        })
    }
}

fn encode_layout_frame(value: &serde_json::Value) -> Result<Vec<u8>, String> {
    let mut frame = Vec::new();
    write_layout_value(value, &mut frame)?;
    Ok(frame)
}

// 布局帧只编码 JSON 数据模型。CBOR 浮点使用 binary64，保持精度并避免依赖
// 宿主的半精度转换指令。类型编码见 RFC 8949 §3.1 和 §3.3。
fn write_layout_value(value: &serde_json::Value, frame: &mut Vec<u8>) -> Result<(), String> {
    use serde_json::Value;
    match value {
        Value::Null => frame.push(0xf6),
        Value::Bool(flag) => frame.push(if *flag { 0xf5 } else { 0xf4 }),
        Value::String(text) => write_layout_text(text, frame),
        Value::Array(values) => write_layout_array(values, frame)?,
        Value::Object(fields) => {
            write_cbor_head(5, fields.len() as u64, frame);
            for (key, value) in fields {
                write_layout_text(key, frame);
                write_layout_value(value, frame)?;
            }
        }
        Value::Number(number) => {
            if let Some(integer) = number.as_u64() {
                write_cbor_head(0, integer, frame);
            } else if let Some(negative) = number.as_i64() {
                write_cbor_head(1, (-1 - negative) as u64, frame);
            } else if let Some(float) = number.as_f64() {
                frame.push(0xfb);
                frame.extend_from_slice(&float.to_be_bytes());
            } else {
                return Err("layout.invalid_view_number".to_owned());
            }
        }
    }
    Ok(())
}

fn write_layout_text(text: &str, frame: &mut Vec<u8>) {
    write_cbor_head(3, text.len() as u64, frame);
    frame.extend_from_slice(text.as_bytes());
}

fn write_layout_array(values: &[serde_json::Value], frame: &mut Vec<u8>) -> Result<(), String> {
    write_cbor_head(4, values.len() as u64, frame);
    for value in values {
        write_layout_value(value, frame)?;
    }
    Ok(())
}

fn write_cbor_head(major: u8, length: u64, frame: &mut Vec<u8>) {
    let tag = major << 5;
    match length {
        0..=23 => frame.push(tag | length as u8),
        24..=0xff => frame.extend_from_slice(&[tag | 24, length as u8]),
        0x100..=0xffff => {
            frame.push(tag | 25);
            frame.extend_from_slice(&(length as u16).to_be_bytes());
        }
        0x1_0000..=0xffff_ffff => {
            frame.push(tag | 26);
            frame.extend_from_slice(&(length as u32).to_be_bytes());
        }
        _ => {
            frame.push(tag | 27);
            frame.extend_from_slice(&length.to_be_bytes());
        }
    }
}

/// 后台排版的可发布结果。
pub enum OpenLayoutPoll {
    Pending,
    Complete(PreparedLayoutFrames),
    Idle,
}

pub(super) struct PendingOpenLayout {
    generation: u64,
    worker: JoinHandle<Result<CompletedLayout, String>>,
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
        let Ok(worker) = std::thread::Builder::new()
            .name("caret-document-layout".to_owned())
            .spawn(move || {
                let snapshot = layout
                    .layout_session(&session)
                    .map_err(|error| error.to_string())?;
                let value = serde_json::to_value(DocumentLayoutView::from(&snapshot))
                    .map_err(|error| format!("layout.serialize: {error}"))?;
                let frames = PreparedLayoutFrames::from_layout(value)?;
                Ok(CompletedLayout { snapshot, frames })
            })
        else {
            return Ok(false);
        };

        self.last_snapshot = Some(Arc::new(prefix));
        self.pending_open_layout = Some(PendingOpenLayout { generation, worker });
        Ok(true)
    }

    /// GUI 线程接受后台布局。文档变更或临时输入不会被旧结果覆盖。
    pub fn poll_open_layout(&mut self) -> Result<OpenLayoutPoll, String> {
        let Some(pending) = self.pending_open_layout.as_ref() else {
            return Ok(OpenLayoutPoll::Idle);
        };
        if pending.generation != self.session.document_generation() {
            if let Some(stale) = self.pending_open_layout.take()
                && stale.worker.is_finished()
            {
                let _ = stale.worker.join();
            }
            return Ok(OpenLayoutPoll::Idle);
        }
        if self.composition_snapshot.is_some()
            || self.session.composition().is_some()
            || !pending.worker.is_finished()
        {
            return Ok(OpenLayoutPoll::Pending);
        }
        let result = self
            .pending_open_layout
            .take()
            .and_then(|pending| pending.worker.join().ok())
            .and_then(Result::ok);
        if let Some(CompletedLayout {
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
    fn binary_layout_frame_uses_the_expected_cbor_data_types()
    -> Result<(), Box<dyn std::error::Error>> {
        use serde_json::json;
        for (value, bytes) in [
            (json!(0), vec![0x00]),
            (json!(23), vec![0x17]),
            (json!(24), vec![0x18, 24]),
            (json!(256), vec![0x19, 1, 0]),
            (json!(65_536), vec![0x1a, 0, 1, 0, 0]),
            (
                json!(u64::MAX),
                vec![0x1b, 255, 255, 255, 255, 255, 255, 255, 255],
            ),
            (
                json!(i64::MIN),
                vec![0x3b, 127, 255, 255, 255, 255, 255, 255, 255],
            ),
            (json!(-2), vec![0x21]),
            (json!(1.5), vec![0xfb, 0x3f, 0xf8, 0, 0, 0, 0, 0, 0]),
            (
                json!({"a": [null, true, false]}),
                vec![0xa1, 0x61, b'a', 0x83, 0xf6, 0xf5, 0xf4],
            ),
            (json!("页"), vec![0x63, 0xe9, 0xa1, 0xb5]),
        ] {
            assert_eq!(encode_layout_frame(&value)?, bytes);
        }
        Ok(())
    }

    #[test]
    fn failed_layout_worker_rebuilds_the_complete_snapshot()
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
        runtime.pending_open_layout = Some(PendingOpenLayout {
            generation: runtime.session.document_generation(),
            worker: std::thread::spawn(|| Err("injected worker failure".to_owned())),
        });
        wait_for_worker(&runtime)?;

        let OpenLayoutPoll::Complete(complete) = runtime.poll_open_layout()? else {
            panic!("layout must complete synchronously after a worker failure");
        };
        assert!(complete.pages.len() > initial_page_count);
        assert_eq!(runtime.base_snapshot()?.pages.len(), complete.pages.len());
        assert!(matches!(runtime.poll_open_layout()?, OpenLayoutPoll::Idle));
        Ok(())
    }

    fn wait_for_worker(view: &DocumentViewRuntime) -> Result<(), Box<dyn std::error::Error>> {
        use std::time::{Duration, Instant};

        let pending = view
            .pending_open_layout
            .as_ref()
            .ok_or("expected a pending layout worker")?;
        let timeout = Duration::from_secs(if cfg!(miri) { 1200 } else { 20 });
        let deadline = Instant::now() + timeout;
        while !pending.worker.is_finished() {
            if Instant::now() >= deadline {
                return Err("background layout worker did not finish".into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    fn multipage_open_fixture() -> Result<Vec<u8>, caret_doc::DocumentError> {
        let mut document = caret_doc::Document::blank();
        for _ in 0..160 {
            document.body.push(
                caret_doc::Block::Paragraph(caret_doc::Paragraph::empty(
                    caret_doc::NodeId::generate(),
                ))
                .into(),
            );
        }
        caret_doc::CdocFile::new(document)?.to_bytes()
    }

    #[test]
    fn prepared_open_publishes_a_stable_prefix_and_completes_with_current_metadata()
    -> Result<(), Box<dyn std::error::Error>> {
        let bytes = multipage_open_fixture()?;
        let path = std::path::Path::new("multipage.cdoc");
        let (mut session, first) =
            crate::document_session::DocumentSessionService::prepare_open_frames(&bytes, path, 2)?;
        assert!(first.has_more_pages);
        assert!(!first.metadata.is_empty());
        let first_pages = first.pages.len();
        assert!(first_pages >= 1);
        let first_snapshot = session.view_mut().layout_snapshot_value(None)?;
        assert_eq!(
            first_snapshot["pages"].as_array().map(Vec::len),
            Some(first_pages)
        );

        wait_for_worker(session.view_mut())?;
        let super::OpenLayoutPoll::Complete(full) = session.view_mut().poll_open_layout()? else {
            return Err("background layout did not complete".into());
        };
        assert!(!full.has_more_pages);
        assert!(full.pages.len() > first_pages);
        assert_eq!(first.pages, full.pages[..first_pages]);
        assert!(!full.metadata.is_empty());
        let full_snapshot = session.view_mut().layout_snapshot_value(None)?;
        for field in ["sessionId", "documentGeneration", "fontGeneration"] {
            assert_eq!(first_snapshot[field], full_snapshot[field]);
        }
        assert!(matches!(
            session.view_mut().poll_open_layout()?,
            super::OpenLayoutPoll::Idle
        ));
        Ok(())
    }

    #[test]
    fn editing_during_prefix_layout_discards_the_background_revision()
    -> Result<(), Box<dyn std::error::Error>> {
        let bytes = multipage_open_fixture()?;
        let path = std::path::Path::new("multipage.cdoc");
        let (mut session, first) =
            crate::document_session::DocumentSessionService::prepare_open_frames(&bytes, path, 2)?;
        assert!(first.has_more_pages);
        let generation = session.view_mut().document_generation();
        session.view_mut().insert_text_json("a".to_owned())?;
        assert!(session.view_mut().document_generation() > generation);
        wait_for_worker(session.view_mut())?;
        assert!(matches!(
            session.view_mut().poll_open_layout()?,
            super::OpenLayoutPoll::Idle
        ));
        let snapshot = session.view_mut().layout_snapshot_value(None)?;
        assert_eq!(snapshot["paragraphs"][0]["text"], "a");
        assert!(
            snapshot["pages"]
                .as_array()
                .is_some_and(|pages| pages.len() > first.pages.len())
        );
        Ok(())
    }
}
