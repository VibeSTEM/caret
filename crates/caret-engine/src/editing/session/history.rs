//! 管理会话的分支编辑历史及其局部文档补丁。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::super::paragraph_ops::{
    BlockContainerPath, ParagraphIndex, block_list_for_location, block_list_in_container_mut,
    environment_from_paragraph, title_environment_in_container_mut,
};
use super::super::{HostCaretPosition, Pos, PositionMap, Selection, StoryId};
use super::Session;
use super::alignment::AlignmentTarget;
use super::formatting::PendingInlineStyle;
use super::math_edit::{MathEdit, MathEditBranch, MathEditTarget};
use caret_doc::{
    Align, Block, BlockAlignment, BlockEnvironment, BlockEnvironmentKind, Document,
    DocumentSettings, Equation, MathNode, MathTree, NodeId, PageGeometry, Paragraph,
    TableAlignmentRange,
};
use caret_layout::VisualAffinity;
use std::sync::Arc;
use undo::History;

mod apply;
mod estimate;
#[cfg(test)]
pub(in crate::editing::session) use estimate::estimated_history_bytes_uncached;
mod patch;

pub(super) use estimate::{
    environment_estimated_bytes, estimated_history_bytes, history_memory_limit,
    paragraph_estimated_bytes,
};
pub(super) use patch::{DocumentPatch, EditGroup};

const HISTORY_ACTION_LIMIT: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LatinFontFamilyState {
    default_family: Option<String>,
    legacy_script_entries: Vec<(String, String)>,
}

impl LatinFontFamilyState {
    pub(super) fn capture(settings: &DocumentSettings) -> Self {
        Self {
            default_family: settings.default_font_family.clone(),
            legacy_script_entries: settings
                .script_font_families
                .iter()
                .filter(|(script, _)| script.eq_ignore_ascii_case("Latn"))
                .map(|(script, family)| (script.clone(), family.clone()))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct ParagraphState {
    pub id: NodeId,
    pub paragraph: Paragraph,
    estimated_paragraph_bytes: usize,
    pub parent_environment_ids: Vec<NodeId>,
    pub sibling_index: usize,
    pub is_title: bool,
    /// 段落所属块容器；单元格内段落与普通段落共用同一历史补丁。
    pub container: BlockContainerPath,
    /// 文档顺序键，用于同一补丁内多段落的稳定排序。
    pub document_path: Vec<usize>,
}

/// 公式源码投影在历史位置中的身份值；只用于同进程内的投影同一性比较。
pub(super) fn projection_identity(projection: &Arc<caret_math::MathSourceMap<'static>>) -> usize {
    Arc::as_ptr(projection) as usize
}

#[derive(Debug, Clone)]
pub(super) struct SessionHistoryEdit {
    patch: DocumentPatch,
    before: SessionHistoryState,
    after: SessionHistoryState,
    /// 不含共享 `source_projection` 的单条估算字节数；仅在构造或合并时更新。
    cached_base_bytes: usize,
}

#[derive(Debug, Clone)]
pub(super) struct SessionHistoryState {
    selection: Selection,
    anchor_visual_affinity: VisualAffinity,
    visual_affinity: VisualAffinity,
    pending_style: PendingInlineStyle,
    math_edit: Option<MathEditPosition>,
    host_caret_position: Option<HostCaretPosition<Pos>>,
    pub(super) inline_range: Option<Box<super::StructureSelection>>,
    state_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MathEditPosition {
    pub(super) target: MathEditTarget,
    pub(super) projection_identity: Option<usize>,
    pub(super) cursor: usize,
    pub(super) branch: MathEditBranch,
    pub(super) source_projection: Option<Arc<caret_math::MathSourceMap<'static>>>,
}

impl MathEditPosition {
    pub(super) fn from_edit(edit: &MathEdit) -> Self {
        Self::with_edit_state(edit, edit.cursor, edit.branch.clone())
    }

    pub(super) fn with_edit_state(edit: &MathEdit, cursor: usize, branch: MathEditBranch) -> Self {
        // 只有源码分支需要保存投影；结构/文本分支的投影身份必须为空。
        let source_branch = matches!(&branch, MathEditBranch::Source);
        Self {
            target: edit.target.clone(),
            projection_identity: source_branch
                .then(|| edit.source_projection.as_ref().map(projection_identity))
                .flatten(),
            cursor,
            branch,
            source_projection: source_branch
                .then(|| edit.source_projection.clone())
                .flatten(),
        }
    }
}

impl SessionHistoryState {
    pub(super) fn new(
        selection: Selection,
        visual_affinity: VisualAffinity,
        pending_style: PendingInlineStyle,
        state_id: u64,
    ) -> Self {
        Self {
            selection,
            anchor_visual_affinity: visual_affinity,
            visual_affinity,
            pending_style,
            math_edit: None,
            host_caret_position: None,
            inline_range: None,
            state_id,
        }
    }

    pub(super) fn with_host_caret_position(
        mut self,
        host_caret_position: Option<HostCaretPosition<Pos>>,
    ) -> Self {
        self.host_caret_position = host_caret_position;
        self
    }

    pub(super) fn with_math_edit(mut self, math_edit: Option<MathEditPosition>) -> Self {
        self.math_edit = math_edit;
        self
    }

    pub(super) fn with_anchor_visual_affinity(
        mut self,
        anchor_visual_affinity: VisualAffinity,
    ) -> Self {
        self.anchor_visual_affinity = anchor_visual_affinity;
        self
    }
}

#[derive(Debug, Clone)]
pub(super) struct HistoryTransition {
    pub selection: Selection,
    pub anchor_visual_affinity: VisualAffinity,
    pub visual_affinity: VisualAffinity,
    pub pending_style: PendingInlineStyle,
    pub math_edit: Option<MathEditPosition>,
    pub host_caret_position: Option<HostCaretPosition<Pos>>,
    pub inline_range: Option<Box<super::StructureSelection>>,
    pub state_id: u64,
    pub changed_paragraph_id: Option<NodeId>,
    pub document_changed: bool,
    pub reuse_shaped_paragraphs: bool,
    pub valid: bool,
}

/// 文档变更事务提交后历史快照的采集口径。
///
/// 正文命令、结构编辑与 IME/格式事务对“提交后状态”的记录既有差异，必须逐点保留：
/// 前者折叠选区时同步锚点视觉亲和并记录宿主插入点，后者沿用当前锚点视觉亲和。
#[derive(Debug, Clone)]
pub(super) enum DocumentEditSnapshot {
    /// 正文命令与结构编辑：折叠选区同步锚点视觉亲和，记录数学编辑与宿主插入点。
    Body,
    /// IME 替换与仅格式事务：沿用当前锚点视觉亲和，只记录数学编辑位置。
    Inline,
    /// 数学事务或待输入样式：调用方显式提供提交后的状态，其余提交记账仍由统一入口完成。
    Explicit(Box<SessionHistoryState>),
}

impl DocumentEditSnapshot {
    fn anchor_visual_affinity(&self, session: &Session) -> VisualAffinity {
        match self {
            Self::Body if session.selection.anchor == session.selection.focus => {
                session.selection_visual_affinity
            }
            Self::Body | Self::Inline => session.selection_anchor_visual_affinity,
            Self::Explicit(state) => state.anchor_visual_affinity,
        }
    }

    fn history_state(self, session: &Session, state_id: u64) -> SessionHistoryState {
        if let Self::Explicit(mut state) = self {
            state.state_id = state_id;
            return *state;
        }
        let state = SessionHistoryState::new(
            session.selection.clone(),
            session.selection_visual_affinity,
            session.pending_inline_style.clone(),
            state_id,
        )
        .with_anchor_visual_affinity(self.anchor_visual_affinity(session))
        .with_math_edit(session.math_edit.as_ref().map(MathEditPosition::from_edit));
        match self {
            Self::Body => state.with_host_caret_position(session.host_caret_position.clone()),
            Self::Inline => state,
            Self::Explicit(_) => unreachable!("explicit state returns before session capture"),
        }
    }
}

impl Session {
    /// 文档变更事务的唯一提交入口。
    ///
    /// 统一完成状态 ID 分配（仅格式补丁沿用修改前 ID）、历史记录登记、
    /// 当前历史状态 ID 赋值与文档代际推进；调用方只负责产出补丁与提交前快照。
    pub(super) fn commit_document_edit(
        &mut self,
        patch: DocumentPatch,
        before_state: SessionHistoryState,
        snapshot: DocumentEditSnapshot,
    ) {
        let document_changed = patch.affects_document();
        let after_state_id = if document_changed {
            self.allocate_history_state_id()
        } else {
            before_state.state_id
        };
        let after_state = snapshot.history_state(self, after_state_id);
        self.commit_document_edit_with_states(patch, before_state, after_state, document_changed);
    }

    /// 提交调用方已采集好提交后状态的编辑；共享历史登记与代际推进入口。
    fn commit_document_edit_with_states(
        &mut self,
        patch: DocumentPatch,
        before_state: SessionHistoryState,
        after_state: SessionHistoryState,
        advance_document_generation: bool,
    ) {
        let after_state_id = after_state.state_id;
        self.record_history_edit(SessionHistoryEdit::new(patch, before_state, after_state));
        self.history.set_state_id(after_state_id);
        if advance_document_generation {
            self.advance_document_generation();
        }
    }
}

pub(super) fn history() -> History<SessionHistoryEdit> {
    History::builder()
        .limit(HISTORY_ACTION_LIMIT)
        .saved(true)
        .build()
}

pub(super) fn state_ids_from_position_map(map: &PositionMap, output: &mut Vec<NodeId>) {
    match map {
        PositionMap::Composite(maps) => {
            for map in maps {
                state_ids_from_position_map(map, output);
            }
        }
        PositionMap::TextEdit { paragraph_id, .. } => output.push(paragraph_id.clone()),
        PositionMap::ParagraphSplit {
            source_id,
            right_id,
            ..
        } => {
            output.push(source_id.clone());
            output.push(right_id.clone());
        }
        PositionMap::ParagraphMerge {
            left_id, right_id, ..
        } => {
            output.push(left_id.clone());
            output.push(right_id.clone());
        }
        PositionMap::ParagraphRangeMerge {
            paragraph_id,
            end_paragraph_id,
            removed_ids,
            ..
        } => {
            output.push(paragraph_id.clone());
            output.push(end_paragraph_id.clone());
            output.extend(removed_ids.iter().cloned());
        }
        PositionMap::StoryChange { paragraph_id, .. } => output.push(paragraph_id.clone()),
    }
}

pub(super) fn paragraph_states_for_ids(
    document: &Document,
    paragraph_index: &ParagraphIndex,
    ids: impl IntoIterator<Item = NodeId>,
) -> Vec<ParagraphState> {
    let mut seen = std::collections::HashSet::new();
    let mut states = ids
        .into_iter()
        .filter(|id| seen.insert(id.clone()))
        .filter_map(|id| ParagraphState::capture(document, paragraph_index, &id))
        .collect::<Vec<_>>();
    states.sort_by(|left, right| {
        left.parent_environment_ids
            .cmp(&right.parent_environment_ids)
            .then_with(|| left.sibling_index.cmp(&right.sibling_index))
    });
    states
}

pub(super) fn edit_group(command: &super::super::Command) -> Option<EditGroup> {
    match command {
        super::super::Command::InsertText(text)
            if !text.is_empty() && !text.contains(['\n', '\r']) =>
        {
            Some(EditGroup::InsertText)
        }
        super::super::Command::InsertOneCharacterWidthSpace
        | super::super::Command::InsertTwoCharacterWidthSpace => Some(EditGroup::InsertText),
        super::super::Command::Delete(super::super::Direction::Backward) => {
            Some(EditGroup::DeleteBackward)
        }
        super::super::Command::Delete(super::super::Direction::Forward) => {
            Some(EditGroup::DeleteForward)
        }
        super::super::Command::CommitComposition { .. } => Some(EditGroup::Composition),
        _ => None,
    }
}

pub(super) fn before_selection_ids(
    paragraph_index: &ParagraphIndex,
    selection: &Selection,
) -> Vec<NodeId> {
    if selection.anchor.paragraph_id == selection.focus.paragraph_id {
        return vec![selection.focus.paragraph_id.clone()];
    }
    let Some(anchor) = paragraph_index.get(&selection.anchor.paragraph_id) else {
        return Vec::new();
    };
    let Some(focus) = paragraph_index.get(&selection.focus.paragraph_id) else {
        return Vec::new();
    };
    let (start, end) = if anchor.block_path <= focus.block_path {
        (&anchor.block_path, &focus.block_path)
    } else {
        (&focus.block_path, &anchor.block_path)
    };
    paragraph_index
        .iter()
        .filter(|(_, location)| location.block_path >= *start && location.block_path <= *end)
        .map(|(id, _)| id.clone())
        .collect()
}

pub(super) fn include_adjacent_paragraph_id(
    document: &Document,
    paragraph_index: &ParagraphIndex,
    current_id: &NodeId,
    direction: super::super::Direction,
) -> Option<NodeId> {
    let current = paragraph_index.get(current_id)?;
    if current.is_title {
        return None;
    }
    let (&index, parent_path) = current.block_path.split_last()?;
    let siblings = block_list_for_location(&document.body, current, parent_path)?;
    if direction == super::super::Direction::Backward
        && let Some(previous_index) = index.checked_sub(1)
        && let Some(Block::Environment(environment)) = siblings.get(previous_index).map(Arc::as_ref)
        && environment.kind == BlockEnvironmentKind::Section
        && environment.children.is_empty()
        && let Some(title) = &environment.title
    {
        return Some(title.id.clone());
    }
    if direction == super::super::Direction::Backward && index == 0 {
        return paragraph_index.iter().find_map(|(id, location)| {
            (location.is_title && location.container == current.container).then(|| id.clone())
        });
    }
    let target_index = match direction {
        super::super::Direction::Backward => index.checked_sub(1)?,
        super::super::Direction::Forward => index.checked_add(1)?,
    };
    let prefix_len = current.document_path.len().saturating_sub(1);
    let prefix = &current.document_path[..prefix_len];
    paragraph_index.iter().find_map(|(id, location)| {
        (location.story == current.story
            && location.document_path.len() == prefix.len() + 1
            && location.document_path[..prefix.len()] == *prefix
            && location.document_path.last() == Some(&target_index))
        .then(|| id.clone())
    })
}

pub(super) struct RestoredHistoryTransition {
    pub(super) selection: Selection,
    pub(super) anchor_visual_affinity: VisualAffinity,
    pub(super) visual_affinity: VisualAffinity,
    pub(super) pending_style: PendingInlineStyle,
    pub(super) state_id: u64,
    pub(super) changed_paragraph_id: Option<NodeId>,
    pub(super) document_changed: bool,
    pub(super) reuse_shaped_paragraphs: bool,
    pub(super) math_edit: Option<MathEditPosition>,
    pub(super) host_caret_position: Option<HostCaretPosition<Pos>>,
    pub(super) inline_range: Option<Box<super::StructureSelection>>,
    pub(super) valid: bool,
}

pub(super) fn restore_history_transition(
    transition: HistoryTransition,
) -> RestoredHistoryTransition {
    RestoredHistoryTransition {
        selection: transition.selection,
        anchor_visual_affinity: transition.anchor_visual_affinity,
        visual_affinity: transition.visual_affinity,
        pending_style: transition.pending_style,
        state_id: transition.state_id,
        changed_paragraph_id: transition.changed_paragraph_id,
        document_changed: transition.document_changed,
        reuse_shaped_paragraphs: transition.reuse_shaped_paragraphs,
        math_edit: transition.math_edit,
        host_caret_position: transition.host_caret_position,
        inline_range: transition.inline_range,
        valid: transition.valid,
    }
}

#[cfg(test)]
mod tests {
    use super::apply::apply_paragraph_states_in_place;
    use super::estimate::math_tree_estimated_bytes;
    use super::*;
    use crate::editing::paragraph_ops::{
        build_paragraph_index, paragraph_parent_path, validated_paragraph_location,
    };
    use caret_doc::{BlockEnvironment, MathContent, ParagraphContent, Run};
    use caret_math::MathInputKind;
    use serde_json::json;

    fn parsed_tree(source: &str) -> MathTree {
        match caret_math::parse_projection(source, MathInputKind::Inline) {
            Ok(projection) => match projection.into_parts().0 {
                caret_math::ProjectedMath::Tree(tree) => tree,
                caret_math::ProjectedMath::Align(_) => panic!("expected a formula tree"),
            },
            Err(error) => panic!("test formula should parse: {error}"),
        }
    }

    fn paragraph_state(paragraph: Paragraph, sibling_index: usize) -> ParagraphState {
        ParagraphState {
            id: paragraph.id.clone(),
            estimated_paragraph_bytes: paragraph_estimated_bytes(&paragraph),
            paragraph,
            parent_environment_ids: Vec::new(),
            sibling_index,
            is_title: false,
            container: BlockContainerPath::default(),
            document_path: vec![sibling_index],
        }
    }

    #[test]
    fn history_parent_locator_uses_physical_parent_ids_and_rejects_moved_paragraphs() {
        let environment_id = NodeId::generate();
        let title = Paragraph::empty(NodeId::generate());
        let title_id = title.id.clone();
        let child = Paragraph::empty(NodeId::generate());
        let child_id = child.id.clone();
        let nested_sibling = Paragraph::empty(NodeId::generate());
        let trailing = Paragraph::empty(NodeId::generate());
        let trailing_id = trailing.id.clone();
        let mut document = Document {
            body: vec![
                Block::Environment(BlockEnvironment {
                    id: environment_id.clone(),
                    kind: BlockEnvironmentKind::Section,
                    definition_id: None,
                    props: Default::default(),
                    title: Some(title),
                    children: vec![
                        Block::Paragraph(child).into(),
                        Block::Paragraph(nested_sibling).into(),
                    ],
                    alignment: None,
                })
                .into(),
                Block::Paragraph(trailing).into(),
            ],
            ..Document::blank()
        };
        let index = build_paragraph_index(&document.body);
        let title_location = index
            .get(&title_id)
            .unwrap_or_else(|| panic!("title location should exist"));
        let child_location = index
            .get(&child_id)
            .unwrap_or_else(|| panic!("child location should exist"));
        let trailing_location = index
            .get(&trailing_id)
            .unwrap_or_else(|| panic!("trailing location should exist"));

        let mut mismatched_index = ParagraphIndex::new();
        mismatched_index.insert(child_id.clone(), trailing_location.clone());
        assert!(ParagraphState::capture(&document, &mismatched_index, &child_id).is_none());

        assert_eq!(
            validated_paragraph_location(&document.body, title_location)
                .map(|(_, parents, slot)| (parents, slot)),
            Some((vec![environment_id.clone()], 0))
        );
        assert_eq!(
            validated_paragraph_location(&document.body, child_location)
                .map(|(_, parents, slot)| (parents, slot)),
            Some((vec![environment_id.clone()], 0))
        );
        assert_eq!(
            validated_paragraph_location(&document.body, trailing_location)
                .map(|(_, parents, slot)| (parents, slot)),
            Some((Vec::new(), 1))
        );

        {
            let Block::Environment(environment) = Arc::make_mut(&mut document.body[0]) else {
                panic!("first block should remain the Section");
            };
            environment.children.swap(0, 1);
        }
        assert!(ParagraphState::capture(&document, &index, &child_id).is_none());
        assert!(validated_paragraph_location(&document.body, child_location).is_none());
        assert!(paragraph_parent_path(&document.body, child_location).is_none());
        if let Block::Environment(environment) = Arc::make_mut(&mut document.body[0]) {
            environment.children.swap(0, 1);
        }

        let Block::Environment(environment) = Arc::make_mut(&mut document.body[0]) else {
            panic!("first block should remain the Section");
        };
        let moved_child = environment.children.remove(0);
        assert!(matches!(moved_child.as_ref(), Block::Paragraph(_)));
        document.body.push(moved_child);
        assert_eq!(
            validated_paragraph_location(&document.body, child_location),
            None
        );
    }

    #[test]
    fn nested_section_title_patch_restores_through_undo_and_redo() {
        fn title_with_text(id: NodeId, value: &str) -> Paragraph {
            let mut paragraph = Paragraph::empty(id);
            paragraph
                .inlines
                .push(ParagraphContent::Text(caret_doc::TextFlow {
                    runs: vec![Run {
                        text: value.to_owned(),
                        language: None,
                        props: Default::default(),
                    }],
                }));
            paragraph
        }

        let outer_id = NodeId::generate();
        let inner_id = NodeId::generate();
        let title_id = NodeId::generate();
        let expected_parent_ids = vec![outer_id.clone(), inner_id.clone()];
        let mut document = Document {
            body: vec![
                Block::Environment(BlockEnvironment {
                    id: outer_id.clone(),
                    kind: BlockEnvironmentKind::Section,
                    definition_id: None,
                    props: Default::default(),
                    title: Some(Paragraph::empty(NodeId::generate())),
                    children: vec![
                        Block::Environment(BlockEnvironment {
                            id: inner_id.clone(),
                            kind: BlockEnvironmentKind::Section,
                            definition_id: None,
                            props: Default::default(),
                            title: Some(title_with_text(title_id.clone(), "before")),
                            children: Vec::new(),
                            alignment: None,
                        })
                        .into(),
                    ],
                    alignment: None,
                })
                .into(),
            ],
            ..Document::blank()
        };
        let before_index = build_paragraph_index(&document.body);
        let before = ParagraphState::capture(&document, &before_index, &title_id)
            .unwrap_or_else(|| panic!("nested title state should be captured"));

        {
            let Block::Environment(outer) = Arc::make_mut(&mut document.body[0]) else {
                panic!("first block should be the outer Section");
            };
            let Block::Environment(inner) = Arc::make_mut(&mut outer.children[0]) else {
                panic!("outer Section child should be the inner Section");
            };
            inner.title = Some(title_with_text(title_id.clone(), "after"));
        }

        let after_index = build_paragraph_index(&document.body);
        let after = ParagraphState::capture(&document, &after_index, &title_id)
            .unwrap_or_else(|| panic!("updated nested title state should be captured"));
        assert_eq!(before.parent_environment_ids, expected_parent_ids);

        let patch = DocumentPatch::Paragraphs {
            before: vec![before.clone()],
            after: vec![after.clone()],
            merge_group: None,
            merge_epoch: 0,
        };
        assert!(patch.undo(&mut document));
        assert!(matches!(
            &*document.body[0],
            Block::Environment(outer)
                if matches!(&*outer.children[0], Block::Environment(inner)
                    if matches!(inner.title.as_ref().and_then(|title| title.inlines.first()),
                        Some(ParagraphContent::Text(flow)) if flow.runs[0].text == "before"))
        ));

        assert!(patch.redo(&mut document));
        assert!(matches!(
            &*document.body[0],
            Block::Environment(outer)
                if matches!(&*outer.children[0], Block::Environment(inner)
                    if matches!(inner.title.as_ref().and_then(|title| title.inlines.first()),
                        Some(ParagraphContent::Text(flow)) if flow.runs[0].text == "after"))
        ));
    }

    #[test]
    fn paragraph_history_restores_shared_id_and_rejects_invalid_slot_atomically() {
        let mut before_paragraph = Paragraph::empty(NodeId::generate());
        before_paragraph
            .inlines
            .push(ParagraphContent::Text(caret_doc::TextFlow {
                runs: vec![Run {
                    text: "before".to_owned(),
                    language: None,
                    props: Default::default(),
                }],
            }));
        let mut after_paragraph = before_paragraph.clone();
        if let Some(ParagraphContent::Text(flow)) = after_paragraph.inlines.first_mut() {
            flow.runs[0].text = "after".to_owned();
        }
        let current = paragraph_state(after_paragraph, 0);
        let target = paragraph_state(before_paragraph.clone(), 0);
        let mut document = Document {
            body: vec![Block::Paragraph(current.paragraph.clone()).into()],
            ..Document::blank()
        };

        assert!(apply_paragraph_states_in_place(
            &mut document,
            std::slice::from_ref(&current),
            std::slice::from_ref(&target)
        ));
        assert!(matches!(
            &*document.body[0],
            Block::Paragraph(paragraph)
                if paragraph.id == target.id
                    && matches!(paragraph.inlines.first(), Some(ParagraphContent::Text(flow)) if flow.runs[0].text == "before")
        ));

        let invalid_current = paragraph_state(before_paragraph, 1);
        let unchanged = document.clone();
        assert!(!apply_paragraph_states_in_place(
            &mut document,
            std::slice::from_ref(&invalid_current),
            &[]
        ));
        assert_eq!(document, unchanged);
    }

    #[test]
    fn compound_history_rejects_partial_application_atomically() {
        let mut before = Paragraph::empty(NodeId::generate());
        before
            .inlines
            .push(ParagraphContent::Text(caret_doc::TextFlow {
                runs: vec![Run {
                    text: "before".to_owned(),
                    language: None,
                    props: Default::default(),
                }],
            }));
        let mut after = before.clone();
        let Some(ParagraphContent::Text(flow)) = after.inlines.first_mut() else {
            panic!("paragraph should contain text");
        };
        flow.runs[0].text = "after".to_owned();
        let before_document = Document {
            body: vec![Block::Paragraph(before.clone()).into()],
            ..Document::blank()
        };
        let after_document = Document {
            body: vec![Block::Paragraph(after.clone()).into()],
            ..before_document.clone()
        };
        let edit = DocumentPatch::Paragraphs {
            before: vec![paragraph_state(before, 0)],
            after: vec![paragraph_state(after, 0)],
            merge_group: None,
            merge_epoch: 0,
        };
        let missing_parent = DocumentPatch::ParagraphInsertion {
            parent_environment_ids: vec![NodeId::generate()],
            sibling_index: 0,
            paragraph: Box::new(Paragraph::empty(NodeId::generate())),
        };
        let mut edited = before_document.clone();
        assert!(edit.redo(&mut edited));
        assert_eq!(edited, after_document);
        assert!(edit.undo(&mut edited));
        assert_eq!(edited, before_document);

        let redo = DocumentPatch::Compound(vec![edit.clone(), missing_parent.clone()]);
        let undo = DocumentPatch::Compound(vec![missing_parent, edit]);
        let mut redo_document = before_document.clone();
        let mut undo_document = after_document.clone();
        assert!(!redo.redo(&mut redo_document));
        assert_eq!(redo_document, before_document);
        assert!(!undo.undo(&mut undo_document));
        assert_eq!(undo_document, after_document);
    }

    #[test]
    fn history_removals_reject_same_id_changed_snapshots() {
        let paragraph = Paragraph::empty(NodeId::generate());
        let boundary_patch = DocumentPatch::BlockBoundaryParagraphs {
            container: BlockContainerPath::default(),
            sibling_index: 1,
            paragraphs: vec![paragraph.clone()],
            paragraphs_estimated_bytes: paragraph_estimated_bytes(&paragraph),
        };
        let mut document = Document {
            body: vec![Block::Paragraph(Paragraph::empty(NodeId::generate())).into()],
            ..Document::blank()
        };
        assert!(boundary_patch.redo(&mut document));
        let Some(Block::Paragraph(changed)) = document.body.get_mut(1).map(Arc::make_mut) else {
            panic!("inserted boundary paragraph should exist");
        };
        changed.props.insert("changed".to_owned(), json!(true));
        let unchanged = document.clone();
        assert!(!boundary_patch.undo(&mut document));
        assert_eq!(document, unchanged);

        let source_paragraph = Paragraph::empty(NodeId::generate());
        let environment_id = NodeId::generate();
        let creation_patch = DocumentPatch::EnvironmentCreation {
            container: BlockContainerPath::default(),
            sibling_index: 0,
            paragraph: Box::new(source_paragraph.clone()),
            paragraph_estimated_bytes: paragraph_estimated_bytes(&source_paragraph),
            environment_id: environment_id.clone(),
            kind: BlockEnvironmentKind::Custom,
            alignment: None,
        };
        let mut changed_paragraph = source_paragraph.clone();
        changed_paragraph
            .props
            .insert("changed".to_owned(), json!(true));
        let mut document = Document {
            body: vec![Block::Paragraph(changed_paragraph).into()],
            ..Document::blank()
        };
        let unchanged = document.clone();
        assert!(!creation_patch.redo(&mut document));
        assert_eq!(document, unchanged);

        let mut changed_environment = BlockEnvironment {
            id: environment_id,
            kind: BlockEnvironmentKind::Custom,
            definition_id: None,
            props: Default::default(),
            title: None,
            children: vec![Block::Paragraph(source_paragraph).into()],
            alignment: None,
        };
        changed_environment
            .props
            .insert("changed".to_owned(), json!(true));
        let mut document = Document {
            body: vec![Block::Environment(changed_environment).into()],
            ..Document::blank()
        };
        let unchanged = document.clone();
        assert!(!creation_patch.undo(&mut document));
        assert_eq!(document, unchanged);

        let environment = BlockEnvironment {
            id: NodeId::generate(),
            kind: BlockEnvironmentKind::Custom,
            definition_id: None,
            props: Default::default(),
            title: None,
            children: vec![Block::Paragraph(Paragraph::empty(NodeId::generate())).into()],
            alignment: None,
        };
        let mut changed_environment = environment.clone();
        changed_environment
            .props
            .insert("changed".to_owned(), json!(true));
        let environment_patch = DocumentPatch::EnvironmentInsertion {
            container: BlockContainerPath::default(),
            sibling_index: 0,
            environment: Box::new(environment.clone()),
            environment_estimated_bytes: 0,
        };
        for (patch, undo) in [
            (environment_patch, true),
            (
                DocumentPatch::EnvironmentDeletion {
                    parent_environment_ids: Vec::new(),
                    sibling_index: 0,
                    environment: Box::new(environment.clone()),
                    environment_estimated_bytes: 0,
                    fallback_paragraph: None,
                },
                false,
            ),
            (
                DocumentPatch::EnvironmentUnwrap {
                    container: BlockContainerPath::default(),
                    sibling_index: 0,
                    environment: Box::new(environment),
                    environment_estimated_bytes: 0,
                },
                false,
            ),
        ] {
            let mut document = Document {
                body: vec![Block::Environment(changed_environment.clone()).into()],
                ..Document::blank()
            };
            let unchanged = document.clone();
            let applied = if undo {
                patch.undo(&mut document)
            } else {
                patch.redo(&mut document)
            };
            assert!(!applied);
            assert_eq!(document, unchanged);
        }
    }

    #[test]
    fn math_history_estimate_counts_nodes_and_extension_payloads() {
        let leaf = parsed_tree("x");
        let mut fraction = parsed_tree(r"\frac{a}{b}");
        assert!(math_tree_estimated_bytes(&fraction) > math_tree_estimated_bytes(&leaf));

        let before_payload = math_tree_estimated_bytes(&fraction);
        fraction
            .root
            .content
            .push(caret_doc::MathContent::Opaque(caret_doc::OpaqueNode {
                raw: serde_json::json!({"type": "futureNode", "payload": "x".repeat(1024)}),
            }));
        assert!(math_tree_estimated_bytes(&fraction) >= before_payload + 1024);

        let short_text = parsed_tree(r"\text{x}");
        let long_text = parsed_tree(&format!(r"\text{{{}}}", "x".repeat(256)));
        let Some(MathContent::Text(flow)) = long_text.root.content.first() else {
            panic!("text command should produce a text flow");
        };
        assert_eq!(flow.runs[0].text.len(), 256);
        assert!(math_tree_estimated_bytes(&long_text) > math_tree_estimated_bytes(&short_text));
    }

    #[test]
    fn shared_math_projection_is_counted_once_per_history_estimate() {
        let projection = Arc::new(
            caret_math::parse_projection(&"x".repeat(4096), MathInputKind::Inline)
                .unwrap_or_else(|error| panic!("test source should parse: {error}"))
                .into_parts()
                .1,
        );
        let position = MathEditPosition {
            target: MathEditTarget::Inline {
                paragraph_id: NodeId::generate(),
                math_id: NodeId::generate(),
            },
            projection_identity: Some(Arc::as_ptr(&projection) as usize),
            cursor: 0,
            branch: MathEditBranch::Source,
            source_projection: Some(Arc::clone(&projection)),
        };

        let mut seen = std::collections::HashSet::new();
        let first = position.estimated_bytes(&mut seen);
        let second = position.clone().estimated_bytes(&mut seen);

        assert!(first >= projection.estimated_bytes());
        assert!(first - second >= projection.estimated_bytes());
    }
}
