//! 为界面提供由 Rust 文档会话生成的只读布局快照。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use caret_doc::Document;
use caret_engine::{
    CompositionRange, DocumentLayoutRuntime, DocumentLayoutSnapshot, EditError, MathEditTarget,
    MathTextPosition, MathTreePosition, PageGlyphRasterizer, Session,
};
use std::sync::Arc;

mod open_layout;
pub use open_layout::{OpenLayoutPoll, PreparedLayoutFrames};
mod composition;
mod editing;
mod hit_test;
mod layout;
mod navigation;
mod selection;
mod snapshot;
#[cfg(test)]
mod tests;

/// 返回命令行快照协议的默认模式和前缀。
pub fn command_line_wire_default() -> (&'static str, &'static str) {
    caret_engine::CommandLineMode::wire_default()
}

/// 校验 Rust 命令行模式名及其快照前缀。
pub fn command_line_wire_valid(mode: &str, prefix: &str) -> bool {
    caret_engine::CommandLineMode::from_wire_name(mode)
        .is_some_and(|candidate| candidate.accepts_wire_prefix(prefix))
}

/// 返回给定命令行模式的缺省前缀；未知模式使用空字符串。
pub fn command_line_wire_default_prefix(mode: &str) -> &'static str {
    caret_engine::CommandLineMode::from_wire_name(mode)
        .map_or("", caret_engine::CommandLineMode::wire_default_prefix)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MathInteractionContext {
    surrounding_text: String,
    target: MathEditTarget,
    anchor: MathTextPosition,
    focus: MathTextPosition,
    anchor_visual_affinity: caret_engine::VisualAffinity,
    visual_affinity: caret_engine::VisualAffinity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MathTreeInteractionContext {
    target: MathEditTarget,
    position: MathTreePosition,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct InteractionContext {
    document_generation: u64,
    focused_paragraph_id: caret_doc::NodeId,
    command_input_active: bool,
    math_context: Option<MathInteractionContext>,
    math_tree_context: Option<MathTreeInteractionContext>,
}

/// 当前文档会话与可复用的字体/布局运行时。
pub struct DocumentViewRuntime {
    session: Session,
    layout: DocumentLayoutRuntime,
    glyph_rasterizer: PageGlyphRasterizer,
    last_snapshot: Option<Arc<DocumentLayoutSnapshot>>,
    pending_open_layout: Option<open_layout::PendingOpenLayout>,
    preferred_visual_x_pt: Option<f32>,
    composition_id: Option<u64>,
    next_composition_id: u64,
    composition_revision: Option<u64>,
    next_composition_revision: u64,
    preedit_cursor_position_utf16: usize,
    composition_preview_session: Option<Session>,
    composition_snapshot: Option<Arc<DocumentLayoutSnapshot>>,
    composition_range: Option<CompositionRange>,
    last_interaction_context: Option<InteractionContext>,
}

impl DocumentViewRuntime {
    /// 创建空白文档会话并初始化一次系统字体目录。
    pub fn new_blank() -> Result<Self, String> {
        Self::new(Document::blank())
    }

    pub(crate) fn new(document: Document) -> Result<Self, String> {
        #[cfg(all(test, not(miri)))]
        let layout = {
            static TEST_LAYOUT_TEMPLATE: std::sync::OnceLock<DocumentLayoutRuntime> =
                std::sync::OnceLock::new();
            TEST_LAYOUT_TEMPLATE
                .get_or_init(|| {
                    DocumentLayoutRuntime::new_system()
                        .unwrap_or_else(|error| panic!("system font catalog failed: {error}"))
                })
                .clone_for_worker()
        };
        #[cfg(not(all(test, not(miri))))]
        let layout = DocumentLayoutRuntime::new_system().map_err(|error| error.to_string())?;
        Self::with_layout(document, layout)
    }

    pub(crate) fn with_layout(
        document: Document,
        layout: DocumentLayoutRuntime,
    ) -> Result<Self, String> {
        let session = Session::new(document).map_err(|error| error.to_string())?;
        Ok(Self {
            session,
            layout,
            glyph_rasterizer: PageGlyphRasterizer::default(),
            last_snapshot: None,
            pending_open_layout: None,
            preferred_visual_x_pt: None,
            composition_id: None,
            next_composition_id: 1,
            composition_revision: None,
            next_composition_revision: 1,
            preedit_cursor_position_utf16: 0,
            composition_preview_session: None,
            composition_snapshot: None,
            composition_range: None,
            last_interaction_context: None,
        })
    }

    pub(crate) fn from_document(document: Document) -> Result<Self, String> {
        Self::new(document)
    }

    pub(crate) fn from_document_with_layout(
        document: Document,
        layout: DocumentLayoutRuntime,
    ) -> Result<Self, String> {
        Self::with_layout(document, layout)
    }

    /// 设置后续布局使用的工作线程覆盖值；已启动任务保留其原快照。
    pub fn set_layout_threads(&mut self, threads: Option<usize>) {
        self.layout.set_layout_workers(threads);
    }

    pub fn layout_threads(&self) -> Option<usize> {
        self.layout.layout_workers()
    }

    #[cfg(test)]
    pub(crate) fn effective_layout_threads(&self) -> usize {
        self.layout.effective_layout_workers()
    }

    /// 当前文档内容修订代际；导航与绘制状态变化不推进此值。
    pub fn document_generation(&self) -> u64 {
        self.session.document_generation()
    }

    pub fn history_state_id(&self) -> u64 {
        self.session.history_state_id()
    }

    #[cfg(test)]
    pub(crate) fn session_mut_for_test(&mut self) -> &mut Session {
        &mut self.session
    }

    pub fn can_undo(&self) -> bool {
        self.session.composition().is_none() && self.session.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.session.composition().is_none() && self.session.can_redo()
    }

    /// 保存快照前切断连续输入合并，不推进文档 revision 或保存状态。
    pub fn begin_save_checkpoint(&mut self) -> Result<(), EditError> {
        self.session.begin_save_checkpoint()
    }

    pub fn has_uncommitted_math_source_draft(&self) -> bool {
        self.session.has_uncommitted_math_source_draft()
    }

    /// 当前文档树的只读视图，供应用服务捕获保存快照。
    pub fn document(&self) -> &Document {
        self.session.document()
    }
}
