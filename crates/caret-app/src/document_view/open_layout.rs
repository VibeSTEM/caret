//! 优先提供已完成的文档前缀，并接收同一文档和字体代际的后台排版。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::DocumentViewRuntime;
use caret_engine::{DocumentLayoutSnapshot, PageLayoutView, ParagraphLayoutView};

mod cbor;
use cbor::encode as encode_layout_frame;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;

/// 文档打开使用的二进制布局数据。页面与段落批次可独立解码。
pub struct PreparedLayoutFrames {
    pub metadata: Vec<u8>,
    pub has_more_pages: bool,
    pub pages: Vec<Vec<u8>>,
    pub paragraph_batches: Vec<Vec<u8>>,
}

impl PreparedLayoutFrames {
    fn from_snapshot(
        snapshot: &DocumentLayoutSnapshot,
        cancelled: Option<&AtomicBool>,
    ) -> Result<Self, String> {
        const PARAGRAPHS_PER_BATCH: usize = 128;
        let pages = snapshot
            .pages
            .iter()
            .map(|page| {
                check_cancelled(cancelled)?;
                encode_layout_frame(&PageLayoutView::from(page))
            })
            .collect::<Result<_, _>>()?;
        let mut batch = Vec::with_capacity(PARAGRAPHS_PER_BATCH);
        let paragraph_batches = snapshot
            .paragraphs
            .chunks(PARAGRAPHS_PER_BATCH)
            .map(|paragraphs| {
                check_cancelled(cancelled)?;
                batch.clear();
                batch.extend(paragraphs.iter().map(ParagraphLayoutView::from));
                encode_layout_frame(&batch)
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            metadata: Vec::new(),
            has_more_pages: false,
            pages,
            paragraph_batches,
        })
    }
}

fn check_cancelled(cancelled: Option<&AtomicBool>) -> Result<(), String> {
    if cancelled.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        Err("layout.cancelled".to_owned())
    } else {
        Ok(())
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
    prefix: Arc<DocumentLayoutSnapshot>,
    cancellation: CancelLayoutOnDrop,
    worker: JoinHandle<Result<CompletedLayout, String>>,
}

struct CancelLayoutOnDrop(Arc<AtomicBool>);

impl Drop for CancelLayoutOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl PendingOpenLayout {
    fn cancel(&self) {
        self.cancellation.0.store(true, Ordering::Relaxed);
    }

    fn is_current_for(&self, view: &DocumentViewRuntime) -> bool {
        self.generation == view.session.document_generation()
            && self.prefix.font_generation == view.layout.font_generation()
    }
}

struct CompletedLayout {
    snapshot: DocumentLayoutSnapshot,
    frames: PreparedLayoutFrames,
}

impl DocumentViewRuntime {
    pub(crate) fn open_layout_frames(&mut self) -> Result<PreparedLayoutFrames, String> {
        let metadata = encode_layout_frame(&self.layout_metadata_value()?)?;
        let mut frames = PreparedLayoutFrames::from_snapshot(self.current_snapshot_ref()?, None)?;
        frames.metadata = metadata;
        Ok(frames)
    }

    pub(crate) fn prepare_open_prefix(&mut self) -> Result<bool, String> {
        let Some(prefix) = self
            .layout
            .layout_open_prefix(&self.session)
            .map_err(|error| error.to_string())?
        else {
            return Ok(false);
        };
        let prefix = Arc::new(prefix);
        let Some(pending) = self.spawn_open_layout(Arc::clone(&prefix)) else {
            return Ok(false);
        };
        self.last_snapshot = Some(prefix);
        self.pending_open_layout = Some(pending);
        Ok(true)
    }

    fn spawn_open_layout(&self, prefix: Arc<DocumentLayoutSnapshot>) -> Option<PendingOpenLayout> {
        let session = self.session.checkpoint().into_session();
        let mut layout = self.layout.clone_for_worker();
        let generation = session.document_generation();
        let flag = Arc::new(AtomicBool::new(false));
        let worker_flag = Arc::clone(&flag);
        let worker_prefix = Arc::clone(&prefix);
        let worker = std::thread::Builder::new()
            .name("caret-document-layout".to_owned())
            .spawn(move || {
                let snapshot = layout
                    .complete_open_layout(&session, &worker_prefix, &worker_flag)
                    .map_err(|error| error.to_string())?;
                let frames = PreparedLayoutFrames::from_snapshot(&snapshot, Some(&worker_flag))?;
                Ok(CompletedLayout { snapshot, frames })
            })
            .ok()?;
        Some(PendingOpenLayout {
            generation,
            prefix,
            cancellation: CancelLayoutOnDrop(flag),
            worker,
        })
    }

    pub(super) fn pending_layout_prefix(&self) -> Option<Arc<DocumentLayoutSnapshot>> {
        let pending = self.pending_open_layout.as_ref()?;
        if !pending.is_current_for(self) {
            pending.cancel();
        }
        Some(Arc::clone(&pending.prefix))
    }

    /// GUI 线程接受后台布局。文档变更或临时输入不会被旧结果覆盖。
    pub fn poll_open_layout(&mut self) -> Result<OpenLayoutPoll, String> {
        let Some(pending) = self.pending_open_layout.as_ref() else {
            return Ok(OpenLayoutPoll::Idle);
        };
        if !pending.is_current_for(self) {
            pending.cancel();
            if !pending.worker.is_finished() {
                return Ok(OpenLayoutPoll::Pending);
            }
            self.base_snapshot()?;
            if let Some(stale) = self.pending_open_layout.take() {
                let _ = stale.worker.join();
            }
            let prefix = self
                .last_snapshot
                .as_ref()
                .filter(|snapshot| snapshot.is_open_prefix());
            if let Some(prefix) = prefix {
                self.pending_open_layout = self.spawn_open_layout(Arc::clone(prefix));
                if self.pending_open_layout.is_some() {
                    return Ok(OpenLayoutPoll::Pending);
                }
                self.last_snapshot = None;
                return self.open_layout_frames().map(OpenLayoutPoll::Complete);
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
        self.open_layout_frames().map(OpenLayoutPoll::Complete)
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
        #[derive(serde::Serialize)]
        struct LayoutNumber {
            top: Option<f64>,
        }
        assert_eq!(
            encode_layout_frame(&LayoutNumber { top: Some(1.5) })?,
            [
                0xa1, 0x63, b't', b'o', b'p', 0xfb, 0x3f, 0xf8, 0, 0, 0, 0, 0, 0
            ]
        );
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
        let prefix = Arc::new(prefix);
        runtime.last_snapshot = Some(Arc::clone(&prefix));
        runtime.pending_open_layout = Some(PendingOpenLayout {
            generation: runtime.session.document_generation(),
            prefix,
            cancellation: CancelLayoutOnDrop(Arc::new(AtomicBool::new(false))),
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
    fn opening_falls_back_if_the_initial_caret_is_after_the_prefix()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut document = Document::blank();
        document.body.splice(
            0..0,
            (0..96).map(|_| Arc::new(Block::ExplicitBreak(caret_doc::ExplicitBreak::default()))),
        );
        let bytes = caret_doc::CdocFile::new(document)?.to_bytes()?;
        let (_, frames) = crate::document_session::DocumentSessionService::prepare_open_frames(
            &bytes,
            std::path::Path::new("late-caret.cdoc"),
            2,
        )?;
        assert!(!frames.has_more_pages);
        assert_eq!(frames.pages.len(), 97);
        Ok(())
    }

    #[test]
    fn shrinking_the_open_prefix_publishes_every_newly_visible_paragraph()
    -> Result<(), Box<dyn std::error::Error>> {
        use caret_doc::{ParagraphContent, ParagraphLineSpacing, Run, TextFlow};
        use serde_json::{Value, json};

        let long_text = "paragraph words ".repeat(1300);
        let mut first = Paragraph::empty(NodeId::generate());
        let first_id = first.id.to_string();
        first.inlines = vec![ParagraphContent::Text(TextFlow {
            runs: vec![Run {
                text: long_text.clone(),
                language: None,
                props: Default::default(),
            }],
        })];
        let mut document = Document::blank();
        let paragraph_style = &mut document.global_settings.paragraph_layout;
        paragraph_style.line_spacing = ParagraphLineSpacing::Exactly { centipoints: 500 };
        paragraph_style.space_before_centipoints = 0;
        paragraph_style.space_after_centipoints = 0;
        document.body = vec![Block::Paragraph(first).into()];
        document.body.extend(
            (1..160).map(|_| Arc::new(Block::Paragraph(Paragraph::empty(NodeId::generate())))),
        );
        let bytes = caret_doc::CdocFile::new(document)?.to_bytes()?;
        let (mut session, first) =
            crate::document_session::DocumentSessionService::prepare_open_frames(
                &bytes,
                std::path::Path::new("shrink-prefix.cdoc"),
                2,
            )?;
        assert!(first.has_more_pages);
        let position = |offset: usize| {
            json!({
                "paragraphId": first_id,
                "offsetUtf8": offset.to_string(),
                "affinity": "downstream",
                "visualAffinity": if offset == 0 { "downstream" } else { "upstream" },
            })
        };
        let view = session.view_mut();
        view.set_selection_json(
            &json!({"anchor": position(long_text.len()), "focus": position(0)}).to_string(),
        )?;
        let response: Value = serde_json::from_str(&view.insert_text_delta_json("x".to_owned())?)?;
        assert_ne!(response.get("partial").and_then(Value::as_bool), Some(true));
        assert_eq!(response["paragraphs"].as_array().map(Vec::len), Some(160));
        assert_eq!(response["paragraphs"][0]["text"], "x");
        wait_for_worker(view)?;
        assert!(matches!(view.poll_open_layout()?, OpenLayoutPoll::Idle));
        Ok(())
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
        let view = session.view_mut();
        let old_generation = view.document_generation();
        let pending = view
            .pending_open_layout
            .as_ref()
            .ok_or("expected background layout")?;
        let cancellation = Arc::clone(&pending.cancellation.0);
        view.insert_text_json("a".to_owned())?;
        view.insert_text_json("b".to_owned())?;
        let current_generation = view.document_generation();
        assert!(current_generation > old_generation);
        assert!(view.base_snapshot()?.is_open_prefix());
        assert!(cancellation.load(Ordering::Relaxed));
        let snapshot = view.layout_snapshot_value(None)?;
        assert_eq!(snapshot["paragraphs"][0]["text"], "ab");
        assert_eq!(
            snapshot["pages"].as_array().map(Vec::len),
            Some(first.pages.len())
        );

        wait_for_worker(view)?;
        assert!(matches!(view.poll_open_layout()?, OpenLayoutPoll::Pending));
        wait_for_worker(view)?;
        let OpenLayoutPoll::Complete(frames) = view.poll_open_layout()? else {
            panic!("edited generation must complete");
        };
        assert!(frames.pages.len() > first.pages.len());
        let snapshot = view.layout_snapshot_value(None)?;
        assert_eq!(snapshot["paragraphs"][0]["text"], "ab");
        assert_eq!(
            snapshot["documentGeneration"],
            current_generation.to_string()
        );
        assert!(matches!(view.poll_open_layout()?, OpenLayoutPoll::Idle));
        Ok(())
    }
}
