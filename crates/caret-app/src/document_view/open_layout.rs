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
use std::time::{Duration, Instant};

// 从轮询首次看到新代际时开始计时，合并一轮连续编辑触发的补页请求。
const OPEN_LAYOUT_QUIET_WINDOW: Duration = Duration::from_millis(75);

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
    stale_revision: Option<StaleLayoutRevision>,
    cancellation: CancelLayoutOnDrop,
    worker: JoinHandle<Result<CompletedLayout, String>>,
}

struct StaleLayoutRevision {
    document_generation: u64,
    font_generation: u64,
    observed_at: Instant,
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

    fn is_current_for(&self, document_generation: u64, font_generation: u64) -> bool {
        self.generation == document_generation && self.prefix.font_generation == font_generation
    }

    fn note_stale_revision(&mut self, document_generation: u64, font_generation: u64) {
        self.cancel();
        observe_stale_revision(
            &mut self.stale_revision,
            document_generation,
            font_generation,
            Instant::now(),
        );
    }

    fn retry_quiet_period_elapsed(&self, now: Instant) -> bool {
        self.stale_revision
            .as_ref()
            .is_some_and(|revision| quiet_window_elapsed(revision.observed_at, now))
    }
}

fn quiet_window_elapsed(observed_at: Instant, now: Instant) -> bool {
    now.duration_since(observed_at) >= OPEN_LAYOUT_QUIET_WINDOW
}

fn observe_stale_revision(
    stale_revision: &mut Option<StaleLayoutRevision>,
    document_generation: u64,
    font_generation: u64,
    now: Instant,
) {
    let changed = stale_revision.as_ref().is_none_or(|revision| {
        revision.document_generation != document_generation
            || revision.font_generation != font_generation
    });
    if changed {
        *stale_revision = Some(StaleLayoutRevision {
            document_generation,
            font_generation,
            observed_at: now,
        });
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
            stale_revision: None,
            cancellation: CancelLayoutOnDrop(flag),
            worker,
        })
    }

    pub(super) fn pending_layout_prefix(&self) -> Option<Arc<DocumentLayoutSnapshot>> {
        let pending = self.pending_open_layout.as_ref()?;
        if !pending.is_current_for(
            self.session.document_generation(),
            self.layout.font_generation(),
        ) {
            pending.cancel();
        }
        Some(Arc::clone(&pending.prefix))
    }

    /// GUI 线程接受后台布局。文档变更或临时输入不会被旧结果覆盖。
    pub fn poll_open_layout(&mut self) -> Result<OpenLayoutPoll, String> {
        let Some(pending) = self.pending_open_layout.as_mut() else {
            return Ok(OpenLayoutPoll::Idle);
        };
        let current_generation = self.session.document_generation();
        let current_font_generation = self.layout.font_generation();
        if !pending.is_current_for(current_generation, current_font_generation) {
            pending.note_stale_revision(current_generation, current_font_generation);
            if !pending.worker.is_finished() {
                return Ok(OpenLayoutPoll::Pending);
            }
            if self.last_snapshot.as_ref().is_some_and(|snapshot| {
                snapshot.is_current_for(&self.session, current_font_generation)
                    && !snapshot.is_open_prefix()
            }) {
                if let Some(stale) = self.pending_open_layout.take() {
                    let _ = stale.worker.join();
                }
                return Ok(OpenLayoutPoll::Idle);
            }
            if !pending.retry_quiet_period_elapsed(Instant::now())
                || self.composition_snapshot.is_some()
                || self.session.composition().is_some()
            {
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
                // 新任务未能启动，清除仍有效的前缀以触发同步完整排版。
                self.last_snapshot = None;
            }
            return self.open_layout_frames().map(OpenLayoutPoll::Complete);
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
            stale_revision: None,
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
            None,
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

        let long_text = "paragraph words ".repeat(20);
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
        // 页边距用 pt，行距用厘点。保留触发打开前缀所需的 97 块，确保缩短首段后剩余空段可装入首屏。
        let mut page_geometry = document.page_sections[0].geometry()?;
        page_geometry.margins.top = 160.0;
        page_geometry.margins.bottom = 160.0;
        page_geometry.margins.left = 280.0;
        page_geometry.margins.right = 280.0;
        document.page_sections[0].set_geometry(page_geometry)?;
        document.body = vec![Block::Paragraph(first).into()];
        document.body.extend(
            (1..97).map(|_| Arc::new(Block::Paragraph(Paragraph::empty(NodeId::generate())))),
        );
        let bytes = caret_doc::CdocFile::new(document)?.to_bytes()?;
        let (mut session, first) =
            crate::document_session::DocumentSessionService::prepare_open_frames(
                &bytes,
                std::path::Path::new("shrink-prefix.cdoc"),
                2,
                None,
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
        assert_eq!(response["paragraphs"].as_array().map(Vec::len), Some(97));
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
            crate::document_session::DocumentSessionService::prepare_open_frames(
                &bytes, path, 2, None,
            )?;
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
            crate::document_session::DocumentSessionService::prepare_open_frames(
                &bytes, path, 2, None,
            )?;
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
        std::thread::sleep(OPEN_LAYOUT_QUIET_WINDOW + std::time::Duration::from_millis(5));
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

    #[test]
    fn stale_revision_debounce_tracks_document_and_font_generations() -> Result<(), String> {
        use std::time::{Duration, Instant};

        let mut stale = None;
        let first_observation = Instant::now();
        for generation in 1..=8 {
            let observed_at = first_observation + Duration::from_millis(generation * 10);
            observe_stale_revision(&mut stale, generation, 0, observed_at);
            let revision = stale.as_ref().ok_or("expected pending edit revision")?;
            assert_eq!(revision.observed_at, observed_at);
            assert!(!quiet_window_elapsed(revision.observed_at, observed_at));
        }

        let font_change = first_observation + Duration::from_millis(90);
        observe_stale_revision(&mut stale, 8, 1, font_change);
        let revision = stale.as_ref().ok_or("expected pending font revision")?;
        assert_eq!(revision.observed_at, font_change);
        assert!(!quiet_window_elapsed(
            revision.observed_at,
            font_change + OPEN_LAYOUT_QUIET_WINDOW - Duration::from_millis(1)
        ));
        assert!(quiet_window_elapsed(
            revision.observed_at,
            font_change + OPEN_LAYOUT_QUIET_WINDOW
        ));
        Ok(())
    }

    #[test]
    fn repeated_edits_within_quiet_window_do_not_restart_worker_per_edit()
    -> Result<(), Box<dyn std::error::Error>> {
        let bytes = multipage_open_fixture()?;
        let path = std::path::Path::new("multipage-burst.cdoc");
        let (mut session, first) =
            crate::document_session::DocumentSessionService::prepare_open_frames(
                &bytes, path, 2, None,
            )?;
        assert!(first.has_more_pages);
        let view = session.view_mut();
        let initial_generation = view
            .pending_open_layout
            .as_ref()
            .ok_or("expected initial open layout worker")?
            .generation;
        let initial_cancellation = Arc::clone(
            &view
                .pending_open_layout
                .as_ref()
                .ok_or("expected initial open layout worker")?
                .cancellation
                .0,
        );

        // 先用首轮编辑取消初始后台任务并等待其退出，使后续连贯编辑确定性命中静默窗口分支，
        // 避免高负载 CI 下 wait_for_worker 本身跨越静默窗口造成竞态。
        view.insert_text_json("x".to_owned())?;
        assert!(initial_cancellation.load(Ordering::Relaxed));
        wait_for_worker(view)?;

        let mut restarts = 0usize;
        let mut last_generation = initial_generation;
        for _ in 0..7 {
            view.insert_text_json("x".to_owned())?;
            assert!(matches!(view.poll_open_layout()?, OpenLayoutPoll::Pending));
            if let Some(pending) = view.pending_open_layout.as_ref()
                && pending.generation != last_generation
            {
                restarts += 1;
                last_generation = pending.generation;
            }
        }
        assert_eq!(
            restarts, 0,
            "continuous edits within the quiet window must not restart background layout per edit"
        );
        assert_eq!(
            view.pending_open_layout
                .as_ref()
                .map(|pending| pending.generation),
            Some(initial_generation)
        );

        std::thread::sleep(OPEN_LAYOUT_QUIET_WINDOW + std::time::Duration::from_millis(5));
        assert!(matches!(view.poll_open_layout()?, OpenLayoutPoll::Pending));
        let restarted_generation = view
            .pending_open_layout
            .as_ref()
            .ok_or("expected single restarted worker after quiet window")?
            .generation;
        assert_eq!(restarted_generation, view.document_generation());
        assert_ne!(restarted_generation, initial_generation);

        wait_for_worker(view)?;
        let OpenLayoutPoll::Complete(frames) = view.poll_open_layout()? else {
            panic!("final generation must complete after single restart");
        };
        assert!(frames.pages.len() > first.pages.len());
        let snapshot = view.layout_snapshot_value(None)?;
        assert_eq!(snapshot["paragraphs"][0]["text"], "xxxxxxxx");
        assert!(matches!(view.poll_open_layout()?, OpenLayoutPoll::Idle));
        Ok(())
    }

    // 实机样例使用约 51 万字符测量交互墙钟。Miri 运行上面的确定性代际回归。
    #[cfg(not(miri))]
    #[test]
    #[ignore = "连贯输入的实机性能采样"]
    fn repeated_edits_converge_after_a_quiet_window() -> Result<(), Box<dyn std::error::Error>> {
        use caret_doc::{ParagraphContent, Run, TextFlow};
        use std::time::{Duration, Instant};

        let mut document = Document::blank();
        document.body = (0..400)
            .map(|_| {
                let mut paragraph = Paragraph::empty(NodeId::generate());
                paragraph.inlines = vec![ParagraphContent::Text(TextFlow {
                    runs: vec![Run {
                        text: "paragraph words ".repeat(80),
                        language: None,
                        props: Default::default(),
                    }],
                })];
                Block::Paragraph(paragraph).into()
            })
            .collect();
        let bytes = caret_doc::CdocFile::new(document)?.to_bytes()?;
        let path = std::path::Path::new("multipage-edit-stream.cdoc");
        let open_started = Instant::now();
        let (mut session, first) =
            crate::document_session::DocumentSessionService::prepare_open_frames(
                &bytes, path, 2, None,
            )?;
        assert!(first.has_more_pages);
        let view = session.view_mut();
        let generation_before = view.document_generation();
        let mut restarts = 0usize;
        let initial_worker = view
            .pending_open_layout
            .as_ref()
            .ok_or("expected open layout worker")?;
        let mut last_worker_generation = initial_worker.generation;
        let mut last_worker_cancelled = Arc::clone(&initial_worker.cancellation.0);
        let mut cancellation_counted = false;
        let mut cancellations = 0usize;
        let mut poll = |view: &mut DocumentViewRuntime| -> Result<OpenLayoutPoll, String> {
            let result = view.poll_open_layout()?;
            // 成功发布也会释放任务句柄。仅在仍待补页时统计取消。
            if matches!(result, OpenLayoutPoll::Pending) {
                if last_worker_cancelled.load(Ordering::Relaxed) && !cancellation_counted {
                    cancellations += 1;
                    cancellation_counted = true;
                }
                if let Some(pending) = view.pending_open_layout.as_ref()
                    && pending.generation != last_worker_generation
                {
                    restarts += 1;
                    last_worker_generation = pending.generation;
                    last_worker_cancelled = Arc::clone(&pending.cancellation.0);
                    cancellation_counted = false;
                }
            }
            Ok(result)
        };

        for _ in 0..7 {
            view.insert_text_json("x".to_owned())?;
            assert!(matches!(poll(view)?, OpenLayoutPoll::Pending));
            std::thread::sleep(Duration::from_millis(10));
        }
        view.insert_text_json("x".to_owned())?;
        let last_edit_at = Instant::now();
        let last_edit_elapsed = last_edit_at.duration_since(open_started);
        let deadline = last_edit_at + Duration::from_secs(20);
        let completed_at = loop {
            match poll(view)? {
                OpenLayoutPoll::Complete(frames) => {
                    assert!(frames.pages.len() > first.pages.len());
                    break Instant::now();
                }
                OpenLayoutPoll::Pending if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                _ => return Err("edited document layout did not converge".into()),
            }
        };
        let last_edit_to_complete = completed_at.duration_since(last_edit_at);
        eprintln!(
            "open_layout_edit_stream: open_to_last_edit_ms={:.3} last_edit_to_complete_ms={:.3} cancellations={} restarts={} document_generation_delta={}",
            last_edit_elapsed.as_secs_f64() * 1000.0,
            last_edit_to_complete.as_secs_f64() * 1000.0,
            cancellations,
            restarts,
            view.document_generation() - generation_before,
        );
        assert_eq!(
            view.last_snapshot
                .as_ref()
                .map(|snapshot| snapshot.document_generation),
            Some(view.document_generation())
        );
        assert!(matches!(view.poll_open_layout()?, OpenLayoutPoll::Idle));
        assert_eq!(view.document_generation() - generation_before, 8);
        Ok(())
    }
}
