//! 复制 Caret 结构片段、粘贴片段与外部纯文本数学识别。
//!
//! 本模块是本任务 Rust 侧剪贴板权威入口：复制是只读投影，粘贴在克隆文档上完整
//! 规划、校验后以单个历史补丁提交。片段裁切、节点身份重映射、合并首尾段落与
//! 失败原子性都在这里完成，Qt 只负责系统剪贴板 MIME 读写。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::super::paragraph_ops::{
    ParagraphLocation, build_paragraph_index, paragraph_at_location_mut, paragraph_parent_path,
};
use super::super::text_map::{TextMap, inline_length, split_inline_nodes};
use super::super::{Affinity, EditError, Effect, Pos, PositionMap, Selection, StoryId};
use super::Session;
use super::history::{DocumentEditSnapshot, DocumentPatch, ParagraphState, SessionHistoryState};
use crate::editing::paragraph_ops::BlockContainerPath;
use caret_doc::{
    Block, ClipboardFragment, ClipboardFragmentShape, Equation, InlineMath, MathTree, NodeId,
    ParagraphContent, TextFlow,
};
use caret_math::{MathFragment, ParsedMath};
use copy::validate_copy_paragraph;

mod copy;
mod paste_blocks;

/// 一次成功复制得到的双格式结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ClipboardCopy {
    /// Caret 专用结构片段；所有节点保留源文档身份，粘贴时重映射。
    pub fragment: ClipboardFragment,
    /// 供其他应用读取的纯文本回退；数学使用规范 TeX 定界符，不输出 U+FFFC。
    pub plain_text: String,
}

/// 外部纯文本粘贴的执行计划；不需要数学转换时回退到普通文本粘贴。
pub(super) enum ExternalClipboardPlan {
    /// 整段按普通文本粘贴（`Command::PasteText` 语义）。
    PlainText,
    /// 用行内内容替换当前段落选区（混合文本或整段行内公式）。
    ReplaceInline(Vec<ParagraphContent>),
    /// 在当前段落位置插入整块显示公式。
    InsertDisplay(ParsedMath),
}

impl Session {
    /// 复制当前选区为 Caret 结构片段与纯文本回退。
    ///
    /// 空选区返回 `Ok(None)`（复制无效但不改变剪贴板）；选中范围包含公式内部切口
    /// 时 v1 没有对应片段形状，返回 [`EditError::ClipboardHostMismatch`] 而不是输出
    /// 降级文本。任何 checked 数学序列化损失返回 [`EditError::ClipboardMathLoss`]。
    pub fn copy_clipboard_fragment(&self) -> Result<Option<ClipboardCopy>, EditError> {
        if self.composition.is_some() {
            return Err(EditError::CompositionPending);
        }
        if self.math_has_non_empty_selection() {
            // v1 没有 MathTree/MathText 内部片段形状：公式内选区复制必须整体失败，
            // 不输出降级文本，也不覆盖系统剪贴板。
            return Err(EditError::ClipboardHostMismatch);
        }
        if let Some(parts) = self.inline_math_range_parts() {
            if parts.formula_ranges().any(|(_, range)| !range.is_empty()) {
                return Err(EditError::ClipboardHostMismatch);
            }
            let anchor = parts.body.anchor.clone();
            let focus = parts.body.focus.clone();
            return self.copy_text_range(&anchor, &focus);
        }
        if self.has_structure_selection() {
            return self.copy_structure_selection();
        }
        let anchor = self.selection.anchor.clone();
        let focus = self.selection.focus.clone();
        self.copy_text_range(&anchor, &focus)
    }

    /// 当前公式编辑目标是否存在非空局部选区。
    fn math_has_non_empty_selection(&self) -> bool {
        if self.math_edit.is_none() {
            return false;
        }
        if let Some(context) = self.math_text_input_context()
            && context.anchor_utf16 != context.focus_utf16
        {
            return true;
        }
        if let Some((_, anchor, focus)) = self.math_tree_selection_context()
            && anchor != focus
        {
            return true;
        }
        false
    }

    /// 把一个已解码的 Caret 片段粘贴到当前选区，产生恰好一次文档事务。
    pub fn paste_clipboard_fragment(
        &mut self,
        fragment: ClipboardFragment,
    ) -> Result<Effect, EditError> {
        self.run_with_inline_math_focus(
            super::super::Command::PasteClipboardFragment(Box::new(fragment)),
            false,
        )
    }

    /// 按剪贴板架构识别外部纯文本中的闭合数学片段并粘贴，产生恰好一次事务。
    pub fn paste_external_clipboard_text(&mut self, text: &str) -> Result<Effect, EditError> {
        self.run_with_inline_math_focus(
            super::super::Command::PasteExternalClipboardText(text.to_owned()),
            false,
        )
    }

    /// 命令入口：把片段粘贴转换为完整规划；失败发生在任何写入之前。
    pub(super) fn execute_paste_clipboard_fragment(
        &mut self,
        fragment: ClipboardFragment,
    ) -> Result<Effect, EditError> {
        if self.composition.is_some() {
            return Err(EditError::CompositionPending);
        }
        if self.math_edit.is_some() || self.inline_math_range_parts().is_some() {
            return Err(EditError::ClipboardHostMismatch);
        }
        match fragment.shape {
            ClipboardFragmentShape::Inline => self.paste_inline_fragment(fragment),
            ClipboardFragmentShape::Blocks => self.paste_block_fragment(fragment),
        }
    }

    /// 命令入口：解析外部纯文本数学并返回执行计划；不可转换时整段按普通文本。
    pub(super) fn plan_external_clipboard_text(
        &self,
        text: &str,
    ) -> Result<ExternalClipboardPlan, EditError> {
        if text.is_empty() {
            return Ok(ExternalClipboardPlan::PlainText);
        }
        match caret_math::scan_plain_text_math(text) {
            caret_math::PlainTextMathScan::Plain => Ok(ExternalClipboardPlan::PlainText),
            caret_math::PlainTextMathScan::WholeInline(fragment) => {
                let Some(tree) = fragment_tree(&fragment)? else {
                    return Ok(ExternalClipboardPlan::PlainText);
                };
                if !self.inline_math_target_available() {
                    return Ok(ExternalClipboardPlan::PlainText);
                }
                Ok(ExternalClipboardPlan::ReplaceInline(vec![
                    ParagraphContent::Math(InlineMath {
                        id: NodeId::generate(),
                        math_tree: tree,
                        extra: Default::default(),
                    }),
                ]))
            }
            caret_math::PlainTextMathScan::WholeDisplay(fragment) => {
                if !self.display_math_target_available() {
                    return Ok(ExternalClipboardPlan::PlainText);
                }
                Ok(ExternalClipboardPlan::InsertDisplay(fragment.into_math()))
            }
            caret_math::PlainTextMathScan::MixedInline(segments) => {
                if !self.inline_math_target_available() {
                    return Ok(ExternalClipboardPlan::PlainText);
                }
                // 行内插入路径不承载硬换行；混合文本含换行时整段交给普通粘贴拆段。
                if segments.iter().any(|segment| {
                    matches!(
                        segment,
                        caret_math::PlainTextMathSegment::Text(text)
                            if text.contains('\n') || text.contains('\r')
                    )
                }) {
                    return Ok(ExternalClipboardPlan::PlainText);
                }
                let mut nodes = Vec::new();
                for segment in segments {
                    match segment {
                        caret_math::PlainTextMathSegment::Text(text) => {
                            if !text.is_empty() {
                                nodes.push(ParagraphContent::Text(TextFlow {
                                    runs: vec![caret_doc::Run {
                                        text,
                                        language: None,
                                        props: Default::default(),
                                        extra: Default::default(),
                                    }],
                                    extra: Default::default(),
                                }));
                            }
                        }
                        caret_math::PlainTextMathSegment::Math(span) => {
                            let Some(tree) = fragment_tree(&span.fragment)? else {
                                return Ok(ExternalClipboardPlan::PlainText);
                            };
                            nodes.push(ParagraphContent::Math(InlineMath {
                                id: NodeId::generate(),
                                math_tree: tree,
                                extra: Default::default(),
                            }));
                        }
                    }
                }
                if nodes.is_empty() {
                    return Ok(ExternalClipboardPlan::PlainText);
                }
                Ok(ExternalClipboardPlan::ReplaceInline(nodes))
            }
        }
    }

    /// 命令入口：把整段行内/混合内容作为行内内容替换当前正文选区。
    pub(super) fn replace_selection_with_inline_content(
        &mut self,
        nodes: Vec<ParagraphContent>,
    ) -> Result<Effect, EditError> {
        self.replace_selection_with_inline_nodes(nodes)
    }

    /// 命令入口：在当前段落后插入整块显示公式。
    pub(super) fn insert_external_display_math(
        &mut self,
        math: ParsedMath,
    ) -> Result<Effect, EditError> {
        self.insert_display_math_value(math)
    }

    fn inline_math_target_available(&self) -> bool {
        self.inline_paste_target().is_some()
    }

    fn display_math_target_available(&self) -> bool {
        if self.composition.is_some()
            || self.math_edit.is_some()
            || self.command_line.is_some()
            || self.has_structure_selection()
            || self.host_caret_position.is_some()
            || self.selection.anchor != self.selection.focus
        {
            return false;
        }
        let focus = &self.selection.focus;
        if focus.story != StoryId::Body {
            return false;
        }
        let Some(location) = self.paragraph_index.get(&focus.paragraph_id) else {
            return false;
        };
        if location.is_title || location.story != StoryId::Body {
            return false;
        }
        let Ok(paragraph) = self.paragraph_for(focus) else {
            return false;
        };
        let Ok(map) = TextMap::new(paragraph) else {
            return false;
        };
        map.validate_pos(focus).is_ok()
    }

    fn inline_paste_target(&self) -> Option<(Pos, Pos, ParagraphLocation)> {
        if self.composition.is_some()
            || self.math_edit.is_some()
            || self.command_line.is_some()
            || self.has_structure_selection()
            || self.host_caret_position.is_some()
        {
            return None;
        }
        let anchor = self.selection.anchor.clone();
        let focus = self.selection.focus.clone();
        if anchor.story != focus.story
            || !matches!(anchor.story, StoryId::Body | StoryId::TableCell { .. })
        {
            return None;
        }
        if anchor.paragraph_id != focus.paragraph_id {
            return None;
        }
        let location = self.paragraph_index.get(&anchor.paragraph_id)?.clone();
        if location.is_title || location.story != anchor.story {
            return None;
        }
        let paragraph = self.paragraph_for(&anchor).ok()?;
        let map = TextMap::new(paragraph).ok()?;
        map.validate_pos(&anchor).ok()?;
        map.validate_pos(&focus).ok()?;
        Some((anchor, focus, location))
    }

    fn paste_inline_fragment(
        &mut self,
        mut fragment: ClipboardFragment,
    ) -> Result<Effect, EditError> {
        let [Block::Paragraph(paragraph)] = fragment.blocks.as_slice() else {
            return Err(EditError::ClipboardHostMismatch);
        };
        if paragraph.inlines.is_empty() {
            return Err(EditError::ClipboardHostMismatch);
        }
        validate_copy_paragraph(paragraph)?;
        // 入站片段身份在源文档中可能仍然存在；插入前统一重建全部节点身份，
        // 避免同文档复制/粘贴在整文档校验时产生重复 ID。
        caret_doc::regenerate_clipboard_ids(&mut fragment.blocks);
        let [Block::Paragraph(paragraph)] = fragment.blocks.as_slice() else {
            return Err(EditError::ClipboardHostMismatch);
        };
        let nodes = paragraph.inlines.clone();
        self.replace_selection_with_inline_nodes(nodes)
    }

    fn replace_selection_with_inline_nodes(
        &mut self,
        nodes: Vec<ParagraphContent>,
    ) -> Result<Effect, EditError> {
        if nodes.is_empty() {
            return Ok(Effect::default());
        }
        let Some((anchor, focus, location)) = self.inline_paste_target() else {
            return Err(EditError::ClipboardHostMismatch);
        };
        let paragraph = self.paragraph_for(&anchor)?.clone();
        validate_copy_paragraph(&paragraph)?;
        let start = anchor.offset.min(focus.offset);
        let end = anchor.offset.max(focus.offset);
        let inserted_len = inline_nodes_length(&nodes)?;
        let (through_end, right) = split_inline_nodes(paragraph.inlines.clone(), end)?;
        let (left, _) = split_inline_nodes(through_end, start)?;
        let mut inlines = Vec::with_capacity(left.len() + nodes.len() + right.len());
        inlines.extend(left);
        inlines.extend(nodes);
        inlines.extend(right);
        merge_text_flows(&mut inlines);
        let mut updated = paragraph.clone();
        updated.inlines = inlines;
        let mut candidate_document = self.document.as_ref().clone();
        let slot = paragraph_at_location_mut(&mut candidate_document.body, &location)
            .ok_or(EditError::InvalidPosition)?;
        *slot = updated.clone();
        candidate_document
            .validate()
            .map_err(|error| EditError::InvalidDocument(error.to_string()))?;

        let before_state = self.capture_paste_before_state();
        let before_paragraph_state =
            ParagraphState::capture(&self.document, &self.paragraph_index, &paragraph.id)
                .ok_or(EditError::InvalidPosition)?;
        let candidate_index = build_paragraph_index(&candidate_document.body);
        let after = ParagraphState::capture(&candidate_document, &candidate_index, &updated.id)
            .ok_or(EditError::InvalidPosition)?;
        let result_map = TextMap::new(&updated)?;
        let caret_offset =
            result_map.snap_to_grapheme_boundary(start + inserted_len, Affinity::Downstream);
        let caret = Pos {
            story: anchor.story.clone(),
            paragraph_id: updated.id.clone(),
            offset: caret_offset,
            affinity: Affinity::Downstream,
        };
        result_map.validate_pos(&caret)?;

        self.document = candidate_document.into();
        self.text_map_cache.clear();
        self.paragraph_index = build_paragraph_index(&self.document.body).into();
        self.structure_index =
            std::sync::Arc::new(caret_structure::StructureIndex::build(&self.document));
        self.selection = Selection {
            anchor: caret.clone(),
            focus: caret,
        };
        self.selection_visual_affinity = crate::VisualAffinity::Downstream;
        self.selection_anchor_visual_affinity = crate::VisualAffinity::Downstream;
        self.clear_structure_selection_state();
        self.clear_host_caret_position();
        self.clear_math_edit();
        self.pending_inline_style.clear();
        self.advance_history_merge_epoch();

        let patch = DocumentPatch::Paragraphs {
            before: vec![before_paragraph_state],
            after: vec![after],
            merge_group: None,
            merge_epoch: self.history.merge_epoch(),
        };
        self.commit_document_edit(patch, before_state, DocumentEditSnapshot::Body);
        Ok(Effect {
            document_changed: true,
            selection_changed: true,
            changed_paragraph_id: Some(updated.id),
            position_map: Some(PositionMap::TextEdit {
                paragraph_id: anchor.paragraph_id,
                start,
                end,
                inserted_len,
                snap_graphemes: true,
                result_boundaries: result_map.grapheme_boundaries.clone(),
            }),
            ..Effect::default()
        })
    }

    fn capture_paste_before_state(&self) -> SessionHistoryState {
        SessionHistoryState::new(
            self.selection.clone(),
            self.selection_visual_affinity,
            self.pending_inline_style.clone(),
            self.history.state_id(),
        )
        .with_anchor_visual_affinity(self.selection_anchor_visual_affinity)
        .with_math_edit(None)
        .with_host_caret_position(self.host_caret_position.clone())
    }

    fn insert_display_math_value(&mut self, math: ParsedMath) -> Result<Effect, EditError> {
        if !self.display_math_target_available() {
            return Err(EditError::ClipboardHostMismatch);
        }
        let focus = self.selection.focus.clone();
        let location = self
            .paragraph_index
            .get(&focus.paragraph_id)
            .cloned()
            .ok_or(EditError::InvalidPosition)?;
        let paragraph = self.paragraph_for(&focus)?.clone();
        if !paragraph.extra.is_empty() {
            return Err(EditError::UnsupportedOpaqueContent);
        }
        let map = TextMap::new(&paragraph)?;
        map.validate_pos(&focus)?;
        let (parent_environment_ids, sibling_index) =
            paragraph_parent_path(&self.document.body, &location)
                .ok_or(EditError::InvalidPosition)?;
        let block = match math {
            ParsedMath::Tree(tree) => Block::Equation(Equation {
                id: NodeId::generate(),
                math_tree: tree,
                extra: Default::default(),
            }),
            ParsedMath::Align(align) => Block::Align(align),
        };
        let paragraph_empty = map.text.is_empty();
        let (after, next_position) = if paragraph_empty {
            (
                vec![block, Block::Paragraph(paragraph.clone())],
                focus.clone(),
            )
        } else {
            let (left_inlines, right_inlines) =
                split_inline_nodes(paragraph.inlines.clone(), focus.offset)?;
            let mut left = paragraph.clone();
            left.inlines = left_inlines;
            let mut right = paragraph;
            right.id = NodeId::generate();
            right.inlines = right_inlines;
            right.extra.clear();
            let position = Pos {
                story: StoryId::Body,
                paragraph_id: right.id.clone(),
                offset: 0,
                affinity: Affinity::Downstream,
            };
            (
                vec![Block::Paragraph(left), block, Block::Paragraph(right)],
                position,
            )
        };
        let before_block = Block::Paragraph(self.paragraph_for(&focus)?.clone());
        let mut candidate_document = self.document.as_ref().clone();
        let blocks = caret_structure::block_list_by_environment_ids_mut(
            &mut candidate_document.body,
            &parent_environment_ids,
        )
        .ok_or(EditError::InvalidPosition)?;
        if sibling_index >= blocks.len() {
            return Err(EditError::InvalidPosition);
        }
        blocks.splice(sibling_index..=sibling_index, after.clone());
        candidate_document
            .validate()
            .map_err(|error| EditError::InvalidDocument(error.to_string()))?;

        let before_selection = self.selection.clone();
        let before_anchor_visual_affinity = self.selection_anchor_visual_affinity;
        let before_visual_affinity = self.selection_visual_affinity;
        let before_state_id = self.history.state_id();
        self.document = candidate_document.into();
        self.selection = Selection {
            anchor: next_position.clone(),
            focus: next_position,
        };
        self.selection_visual_affinity = crate::VisualAffinity::Downstream;
        self.selection_anchor_visual_affinity = crate::VisualAffinity::Downstream;
        self.clear_structure_selection_state();
        self.clear_host_caret_position();
        self.clear_math_edit();
        self.pending_inline_style.clear();
        let index = build_paragraph_index(&self.document.body);
        self.finalize_structure_edit(
            index,
            DocumentPatch::BlockRange {
                container: BlockContainerPath::from_environment_ids(&parent_environment_ids),
                sibling_index,
                before: vec![before_block],
                after,
            },
            before_selection,
            before_anchor_visual_affinity,
            before_visual_affinity,
            before_state_id,
        );
        Ok(Effect {
            document_changed: true,
            selection_changed: true,
            ..Effect::default()
        })
    }
}

fn inline_nodes_length(nodes: &[ParagraphContent]) -> Result<usize, EditError> {
    nodes.iter().try_fold(0usize, |length, node| {
        length
            .checked_add(inline_length(node)?)
            .ok_or(EditError::InvalidPosition)
    })
}

/// 规范化行内内容：丢弃空 TextFlow，并合并接缝处的相邻 TextFlow。
fn merge_text_flows(inlines: &mut Vec<ParagraphContent>) {
    inlines.retain(|content| match content {
        ParagraphContent::Text(flow) => !flow.runs.iter().all(|run| run.text.is_empty()),
        _ => true,
    });
    let mut index = 1;
    while index < inlines.len() {
        let mergeable = matches!(&inlines[index - 1], ParagraphContent::Text(_))
            && matches!(&inlines[index], ParagraphContent::Text(_));
        if !mergeable {
            index += 1;
            continue;
        }
        let right = inlines.remove(index);
        if let (Some(ParagraphContent::Text(left)), ParagraphContent::Text(right)) =
            (inlines.get_mut(index - 1), right)
        {
            left.runs.extend(right.runs);
        }
    }
}

fn body_has_paragraph(blocks: &[Block]) -> bool {
    blocks.iter().any(|block| match block {
        Block::Paragraph(_) => true,
        Block::Environment(environment) => {
            body_has_paragraph(&environment.children)
                || environment.title.as_ref().is_some_and(|_| true)
        }
        Block::Table(_) => false,
        Block::Equation(_) | Block::Align(_) | Block::ExplicitBreak(_) | Block::Opaque(_) => false,
    })
}

fn text_length_of_inlines(inlines: &[ParagraphContent]) -> Result<usize, EditError> {
    inline_nodes_length(inlines)
}

/// 取整段行内公式的规范树；宿主类型不符时按普通文本回退。
fn fragment_tree(fragment: &MathFragment) -> Result<Option<MathTree>, EditError> {
    match fragment.math() {
        ParsedMath::Tree(tree) => Ok(Some(tree.clone())),
        ParsedMath::Align(_) => Ok(None),
    }
}

#[cfg(test)]
mod tests;
