//! 校验并应用历史补丁，保持组合事务的原子撤销与重做。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::*;
use caret_doc::{
    Block, BlockEnvironment, BlockEnvironmentKind, Document, DocumentFontTarget, DocumentSettings,
    NodeId, PageGeometry, Paragraph, TableAlignmentRange,
};
use std::sync::Arc;
use undo::{Edit, Merged};

#[derive(Clone, Copy)]
enum HistoryDirection {
    Undo,
    Redo,
}

impl HistoryDirection {
    fn is_undo(self) -> bool {
        matches!(self, Self::Undo)
    }

    fn is_redo(self) -> bool {
        matches!(self, Self::Redo)
    }

    /// 按方向返回待校验的当前快照与恢复目标。
    fn snapshots<'a, T>(self, before: &'a T, after: &'a T) -> (&'a T, &'a T) {
        if self.is_undo() {
            (after, before)
        } else {
            (before, after)
        }
    }
}

fn restore_document_font_family(
    document: &mut Document,
    target: &DocumentFontTarget,
    family: Option<String>,
) -> bool {
    // 撤销记录只由已校验的编辑命令创建，重放时目标应始终有效。
    let mut settings = document.global_settings.clone();
    let restored = settings.set_font_family(target, family);
    debug_assert!(restored.is_ok(), "history contains an invalid font target");
    if restored.is_err() || settings == document.global_settings {
        return false;
    }
    document.global_settings = settings;
    true
}

impl LatinFontFamilyState {
    fn restore(&self, settings: &mut DocumentSettings) {
        settings
            .default_font_family
            .clone_from(&self.default_family);
        settings
            .script_font_families
            .retain(|script, _| !script.eq_ignore_ascii_case("Latn"));
        settings
            .script_font_families
            .extend(self.legacy_script_entries.iter().cloned());
    }
}

impl SessionHistoryEdit {
    pub fn new(
        patch: DocumentPatch,
        before: SessionHistoryState,
        after: SessionHistoryState,
    ) -> Self {
        let mut edit = Self {
            patch,
            before,
            after,
            cached_base_bytes: 0,
        };
        edit.refresh_cached_base_bytes();
        edit
    }

    fn before_transition(&self) -> HistoryTransition {
        HistoryTransition {
            selection: self.before.selection.clone(),
            anchor_visual_affinity: self.before.anchor_visual_affinity,
            visual_affinity: self.before.visual_affinity,
            pending_style: self.before.pending_style.clone(),
            math_edit: self.before.math_edit.clone(),
            host_caret_position: self.before.host_caret_position.clone(),
            inline_range: self.before.inline_range.clone(),
            state_id: self.before.state_id,
            changed_paragraph_id: self.patch.single_changed_paragraph_id(),
            document_changed: self.patch.affects_document(),
            reuse_shaped_paragraphs: self.patch.reuse_shaped_paragraphs(),
            valid: true,
        }
    }

    fn after_transition(&self) -> HistoryTransition {
        HistoryTransition {
            selection: self.after.selection.clone(),
            anchor_visual_affinity: self.after.anchor_visual_affinity,
            visual_affinity: self.after.visual_affinity,
            pending_style: self.after.pending_style.clone(),
            math_edit: self.after.math_edit.clone(),
            host_caret_position: self.after.host_caret_position.clone(),
            inline_range: self.after.inline_range.clone(),
            state_id: self.after.state_id,
            changed_paragraph_id: self.patch.single_changed_paragraph_id(),
            document_changed: self.patch.affects_document(),
            reuse_shaped_paragraphs: self.patch.reuse_shaped_paragraphs(),
            valid: true,
        }
    }
}

impl Edit for SessionHistoryEdit {
    type Target = Arc<Document>;
    type Output = HistoryTransition;

    // 首次记录时命令已修改文档；只登记历史，不能重复执行补丁。
    fn edit(&mut self, _: &mut Arc<Document>) -> Self::Output {
        self.after_transition()
    }

    fn undo(&mut self, document: &mut Arc<Document>) -> Self::Output {
        let mut transition = self.before_transition();
        transition.valid = !transition.document_changed || self.patch.undo(Arc::make_mut(document));
        transition
    }

    fn redo(&mut self, document: &mut Arc<Document>) -> Self::Output {
        let mut transition = self.after_transition();
        transition.valid = !transition.document_changed || self.patch.redo(Arc::make_mut(document));
        transition
    }

    fn merge(&mut self, other: Self) -> Merged<Self> {
        let (
            DocumentPatch::Paragraphs {
                after: current_after,
                merge_group: current_group,
                merge_epoch: current_epoch,
                ..
            },
            DocumentPatch::Paragraphs {
                before: next_before,
                after: next_after,
                merge_group: next_group,
                merge_epoch: next_epoch,
            },
        ) = (&mut self.patch, &other.patch)
        else {
            return Merged::No(other);
        };
        if current_group.is_none()
            || current_group != next_group
            || current_epoch != next_epoch
            || self.after.state_id != other.before.state_id
            || self.after.selection != other.before.selection
            || self.after.visual_affinity != other.before.visual_affinity
            || self.after.math_edit != other.before.math_edit
            || self.before.selection.anchor == self.before.selection.focus
                && other.before.selection.anchor != other.before.selection.focus
            || current_after.len() != 1
            || next_before.len() != 1
            || next_after.len() != 1
            || current_after[0].id != next_before[0].id
            || current_after[0].parent_environment_ids != next_before[0].parent_environment_ids
            || current_after[0].sibling_index != next_before[0].sibling_index
        {
            return Merged::No(other);
        }
        let DocumentPatch::Paragraphs {
            after: next_after, ..
        } = other.patch
        else {
            unreachable!("merge compatibility was checked above");
        };
        *current_after = next_after;
        self.after = other.after;
        self.refresh_cached_base_bytes();
        Merged::Yes
    }
}

impl DocumentPatch {
    pub(super) fn affects_document(&self) -> bool {
        !matches!(self, Self::PendingStyle)
    }

    pub(in crate::editing::session) fn single_changed_paragraph_id(&self) -> Option<NodeId> {
        match self {
            Self::Paragraphs { before, after, .. }
                if before.len() == 1 && after.len() == 1 && before[0].id == after[0].id =>
            {
                Some(before[0].id.clone())
            }
            Self::BlockRange { before, after, .. }
                if before.len() == 1
                    && after.len() == 1
                    && matches!(
                        (before[0].as_ref(), after[0].as_ref()),
                        (Block::Paragraph(before), Block::Paragraph(after))
                            if before.id == after.id
                    ) =>
            {
                let Block::Paragraph(paragraph) = before[0].as_ref() else {
                    unreachable!("guard verified paragraph")
                };
                Some(paragraph.id.clone())
            }
            _ => None,
        }
    }

    fn reuse_shaped_paragraphs(&self) -> bool {
        // 结构补丁可能改变段落集合；布局按稳定 ID 与源段落内容逐项校验，
        // 因此同 ID 内容变化会重塑，未变化的段落仍可复用。
        match self {
            Self::Compound(patches) => patches.iter().any(Self::reuse_shaped_paragraphs),
            Self::Paragraphs { .. }
            | Self::ParagraphInsertion { .. }
            | Self::BlockRange { .. }
            | Self::Alignment { .. }
            | Self::TableAlignmentRanges { .. } => true,
            _ => false,
        }
    }

    pub(in crate::editing::session) fn undo(&self, document: &mut Document) -> bool {
        self.apply_transactionally(document, HistoryDirection::Undo)
    }

    pub(in crate::editing::session) fn redo(&self, document: &mut Document) -> bool {
        self.apply_transactionally(document, HistoryDirection::Redo)
    }

    fn apply_transactionally(&self, document: &mut Document, direction: HistoryDirection) -> bool {
        if matches!(self, Self::PendingStyle) {
            return true;
        }
        // 这两种补丁在单次写入前完成路径、旧值和新值校验。
        if matches!(
            self,
            Self::Alignment { .. } | Self::TableAlignmentRanges { .. }
        ) {
            return self.apply_unchecked(document, direction);
        }
        let mut candidate = document.clone();
        let changed = self.apply_to_candidate(&mut candidate, direction)
            && !same_document(&candidate, document);
        if changed {
            *document = candidate;
        }
        changed
    }

    /// 候选仅在整个补丁成功时发布；单个子补丁直接修改该候选。
    fn apply_to_candidate(&self, document: &mut Document, direction: HistoryDirection) -> bool {
        match self {
            Self::PendingStyle => false,
            Self::Compound(patches) => {
                let apply = |patch: &Self| {
                    if matches!(patch, Self::Compound(_)) {
                        patch.apply_transactionally(document, direction)
                    } else {
                        patch.apply_to_candidate(document, direction)
                    }
                };
                if direction.is_undo() {
                    patches.iter().rev().all(apply)
                } else {
                    patches.iter().all(apply)
                }
            }
            _ => self.apply_unchecked(document, direction),
        }
    }

    fn apply_unchecked(&self, document: &mut Document, direction: HistoryDirection) -> bool {
        match self {
            Self::PendingStyle => true,
            Self::Compound(_) => unreachable!("compound patches are applied to a candidate"),
            Self::Paragraphs { before, after, .. } => {
                let (expected, target) = direction.snapshots(before, after);
                !same_paragraph_states(expected, target)
                    && apply_paragraph_states_in_place(document, expected, target)
            }
            Self::ParagraphInsertion {
                parent_environment_ids,
                sibling_index,
                paragraph,
            } => apply_paragraph_insertion(
                document,
                parent_environment_ids,
                *sibling_index,
                paragraph,
                direction.is_redo(),
            ),
            Self::PageGeometry { before, after } => {
                set_page_geometry(document, *direction.snapshots(before, after).1)
            }
            Self::LatinFontFamily { before, after } => {
                let settings = &mut document.global_settings;
                let target = direction.snapshots(before, after).1;
                if LatinFontFamilyState::capture(settings) == *target {
                    return false;
                }
                target.restore(settings);
                true
            }
            Self::DocumentFontFamily {
                target,
                before,
                after,
            } => {
                let replacement = direction.snapshots(before, after).1.clone();
                restore_document_font_family(document, target, replacement)
            }
            Self::EnvironmentCreation {
                container,
                sibling_index,
                paragraph,
                environment_id,
                kind,
                alignment,
                ..
            } => apply_environment_creation(
                document,
                container,
                *sibling_index,
                paragraph,
                environment_id,
                (*kind, *alignment),
                direction.is_redo(),
            ),
            Self::BlockRange {
                container,
                sibling_index,
                before,
                after,
            } => {
                let (expected, target) = direction.snapshots(before, after);
                apply_block_range(document, container, *sibling_index, expected, target)
            }
            Self::Alignment {
                target,
                before,
                after,
            } => {
                let (expected, target_value) = direction.snapshots(before, after);
                apply_alignment(document, target, *expected, *target_value)
            }
            Self::TableAlignmentRanges {
                container,
                sibling_index,
                table_id,
                before,
                after,
            } => {
                let (expected, target) = direction.snapshots(before, after);
                apply_table_alignment_ranges(
                    document,
                    container,
                    *sibling_index,
                    table_id,
                    expected,
                    target,
                )
            }
            Self::EnvironmentInsertion {
                container,
                sibling_index,
                environment,
                ..
            } => apply_environment_insertion(
                document,
                container,
                *sibling_index,
                environment,
                direction.is_redo(),
            ),
            Self::BlockBoundaryParagraphs {
                container,
                sibling_index,
                paragraphs,
                ..
            } => apply_environment_boundary_paragraphs(
                document,
                container,
                *sibling_index,
                paragraphs,
                direction.is_redo(),
            ),
            Self::EnvironmentDeletion {
                parent_environment_ids,
                sibling_index,
                environment,
                fallback_paragraph,
                ..
            } => apply_environment_deletion(
                document,
                parent_environment_ids,
                *sibling_index,
                environment,
                fallback_paragraph.as_deref(),
                direction.is_undo(),
            ),
            Self::EnvironmentUnwrap {
                container,
                sibling_index,
                environment,
                ..
            } => apply_environment_unwrap(
                document,
                container,
                *sibling_index,
                environment,
                direction.is_undo(),
            ),
        }
    }
}

fn same_paragraph_states(left: &[ParagraphState], right: &[ParagraphState]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let same = |left: &ParagraphState, right: &ParagraphState| {
        left.paragraph == right.paragraph
            && left.container == right.container
            && left.is_title == right.is_title
            && left.sibling_index == right.sibling_index
    };
    if left
        .iter()
        .zip(right)
        .all(|(left, right)| left.id == right.id)
    {
        return left
            .iter()
            .zip(right)
            .all(|(left, right)| same(left, right));
    }
    let by_id: std::collections::HashMap<_, _> =
        left.iter().map(|state| (&state.id, state)).collect();
    right
        .iter()
        .all(|state| by_id.get(&state.id).is_some_and(|other| same(other, state)))
}

pub(in crate::editing::session) fn apply_paragraph_states_in_place(
    document: &mut Document,
    current: &[ParagraphState],
    target: &[ParagraphState],
) -> bool {
    let current_ids = current
        .iter()
        .map(|state| state.id.clone())
        .collect::<std::collections::HashSet<_>>();
    let target_ids = target
        .iter()
        .map(|state| state.id.clone())
        .collect::<std::collections::HashSet<_>>();
    if current_ids.len() != current.len() || target_ids.len() != target.len() {
        return false;
    }
    let mut removals = current.iter().collect::<Vec<_>>();
    removals.sort_by(|left, right| right.document_path.cmp(&left.document_path));
    for state in removals {
        if !remove_paragraph_state(document, state) {
            return false;
        }
    }
    for state in target.iter().filter(|state| state.is_title) {
        let Some(environment) =
            title_environment_in_container_mut(&mut document.body, &state.container)
        else {
            return false;
        };
        if environment.title.is_some() {
            return false;
        }
        environment.title = Some(state.paragraph.clone());
    }
    let mut paragraphs = target
        .iter()
        .filter(|state| !state.is_title)
        .collect::<Vec<_>>();
    paragraphs.sort_by(|left, right| left.document_path.cmp(&right.document_path));
    for state in paragraphs {
        let Some(blocks) = block_list_in_container_mut(&mut document.body, &state.container) else {
            return false;
        };
        if state.sibling_index > blocks.len() {
            return false;
        }
        blocks.insert(
            state.sibling_index,
            Arc::new(Block::Paragraph(state.paragraph.clone())),
        );
    }
    true
}

fn remove_paragraph_state(document: &mut Document, state: &ParagraphState) -> bool {
    if state.is_title {
        let Some(environment) =
            title_environment_in_container_mut(&mut document.body, &state.container)
        else {
            return false;
        };
        if !environment
            .title
            .as_ref()
            .is_some_and(|title| title.id == state.id && title == &state.paragraph)
        {
            return false;
        }
        environment.title = None;
        return true;
    }

    let Some(siblings) = block_list_in_container_mut(&mut document.body, &state.container) else {
        return false;
    };
    if !matches!(
        siblings.get(state.sibling_index).map(Arc::as_ref),
        Some(Block::Paragraph(paragraph)) if paragraph.id == state.id && paragraph == &state.paragraph
    ) {
        return false;
    }
    siblings.remove(state.sibling_index);
    true
}

fn block_list_mut<'a>(
    blocks: &'a mut Vec<Arc<Block>>,
    environment_ids: &[NodeId],
) -> Option<&'a mut Vec<Arc<Block>>> {
    caret_structure::block_list_by_environment_ids_mut(blocks, environment_ids)
}

fn apply_paragraph_insertion(
    document: &mut Document,
    parent_environment_ids: &[NodeId],
    sibling_index: usize,
    paragraph: &Paragraph,
    insert: bool,
) -> bool {
    let Some(blocks) = block_list_mut(&mut document.body, parent_environment_ids) else {
        return false;
    };
    if insert {
        if blocks
            .iter()
            .any(|block| matches!(block.as_ref(), Block::Paragraph(existing) if existing.id == paragraph.id))
        {
            return false;
        }
        if sibling_index <= blocks.len() {
            blocks.insert(sibling_index, Arc::new(Block::Paragraph(paragraph.clone())));
            true
        } else {
            false
        }
    } else if matches!(blocks.get(sibling_index).map(Arc::as_ref), Some(Block::Paragraph(current)) if current == paragraph)
    {
        let index = sibling_index;
        blocks.remove(index);
        true
    } else {
        false
    }
}

fn apply_environment_creation(
    document: &mut Document,
    container: &BlockContainerPath,
    sibling_index: usize,
    paragraph: &Paragraph,
    environment_id: &NodeId,
    (kind, alignment): (BlockEnvironmentKind, Option<BlockAlignment>),
    create: bool,
) -> bool {
    let Some(blocks) = block_list_in_container_mut(&mut document.body, container) else {
        return false;
    };
    let Some(current) = blocks.get(sibling_index) else {
        return false;
    };
    let expected_environment =
        environment_from_paragraph(environment_id.clone(), kind, paragraph.clone(), alignment);
    let expected = if create {
        matches!(current.as_ref(), Block::Paragraph(value) if value == paragraph)
    } else {
        matches!(current.as_ref(), Block::Environment(value) if value == &expected_environment)
    };
    if !expected {
        return false;
    }
    blocks[sibling_index] = Arc::new(if create {
        Block::Environment(expected_environment)
    } else {
        Block::Paragraph(paragraph.clone())
    });
    true
}

fn apply_environment_insertion(
    document: &mut Document,
    container: &BlockContainerPath,
    sibling_index: usize,
    environment: &BlockEnvironment,
    insert: bool,
) -> bool {
    let Some(blocks) = block_list_in_container_mut(&mut document.body, container) else {
        return false;
    };
    if insert {
        if sibling_index <= blocks.len() {
            blocks.insert(
                sibling_index,
                Arc::new(Block::Environment(environment.clone())),
            );
            true
        } else {
            false
        }
    } else if matches!(blocks.get(sibling_index).map(Arc::as_ref), Some(Block::Environment(value)) if value == environment)
    {
        blocks.remove(sibling_index);
        true
    } else {
        false
    }
}

/// 把 `current` 所在的连续块替换为 `replacement`；位置或内容不符时不改文档。
fn apply_block_range(
    document: &mut Document,
    container: &BlockContainerPath,
    sibling_index: usize,
    current: &[Arc<Block>],
    replacement: &[Arc<Block>],
) -> bool {
    let Some(blocks) = block_list_in_container_mut(&mut document.body, container) else {
        return false;
    };
    let Some(end) = sibling_index.checked_add(current.len()) else {
        return false;
    };
    if !blocks
        .get(sibling_index..end)
        .is_some_and(|actual| same_blocks(actual, current) && !same_blocks(actual, replacement))
    {
        return false;
    }
    blocks.splice(sibling_index..end, replacement.iter().cloned());
    true
}

/// 按稳定容器路径验证目标身份与当前值，再应用对齐覆盖。
fn apply_alignment(
    document: &mut Document,
    target: &AlignmentTarget,
    expected: Option<BlockAlignment>,
    replacement: Option<BlockAlignment>,
) -> bool {
    if expected == replacement {
        return false;
    }
    match target {
        AlignmentTarget::Environment {
            container,
            sibling_index,
            environment_id,
        } => {
            let Some(blocks) =
                caret_structure::block_list_by_container_mut(&mut document.body, container)
            else {
                return false;
            };
            let Some(Block::Environment(environment)) =
                blocks.get_mut(*sibling_index).map(Arc::make_mut)
            else {
                return false;
            };
            if environment.id != *environment_id
                || environment.alignment != expected
                || (environment.kind == BlockEnvironmentKind::Alignment && replacement.is_none())
                || (environment.kind != BlockEnvironmentKind::Alignment
                    && replacement == Some(BlockAlignment::AlignmentPoints))
            {
                return false;
            }
            environment.alignment = replacement;
            true
        }
        AlignmentTarget::Cell {
            table_container,
            table_sibling_index,
            cell,
        } => {
            let Some(blocks) =
                caret_structure::block_list_by_container_mut(&mut document.body, table_container)
            else {
                return false;
            };
            let Some(Block::Table(table)) = blocks.get_mut(*table_sibling_index).map(Arc::make_mut)
            else {
                return false;
            };
            if table.id != cell.table_id {
                return false;
            }
            let Some(row) = table.rows.get_mut(cell.row_index) else {
                return false;
            };
            if row.id != cell.row_id {
                return false;
            }
            let Some(target_cell) = row.cells.get_mut(cell.cell_index) else {
                return false;
            };
            if target_cell.id != cell.cell_id
                || target_cell.alignment != expected
                || replacement == Some(BlockAlignment::AlignmentPoints)
            {
                return false;
            }
            target_cell.alignment = replacement;
            true
        }
    }
}

fn apply_table_alignment_ranges(
    document: &mut Document,
    container: &BlockContainerPath,
    sibling_index: usize,
    table_id: &NodeId,
    expected: &[TableAlignmentRange],
    replacement: &[TableAlignmentRange],
) -> bool {
    let Some(Block::Table(table)) = block_list_in_container_mut(&mut document.body, container)
        .and_then(|blocks| blocks.get_mut(sibling_index))
        .map(Arc::make_mut)
    else {
        return false;
    };
    if table.id != *table_id
        || table.alignment_ranges != expected
        || expected == replacement
        || table.validate_alignment_ranges(replacement).is_err()
    {
        return false;
    }
    table.alignment_ranges = replacement.to_vec();
    true
}

// 排除组合补丁互相抵消的情况。未修改的块用共享身份比较，无需走整棵语义树。
fn same_document(left: &Document, right: &Document) -> bool {
    left.global_settings == right.global_settings
        && left.page_sections == right.page_sections
        && same_blocks(&left.body, &right.body)
}

fn same_blocks(left: &[Arc<Block>], right: &[Arc<Block>]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(left, right)| Arc::ptr_eq(left, right) || same_block(left, right))
}

fn same_block(left: &Block, right: &Block) -> bool {
    match (left, right) {
        (Block::Environment(left), Block::Environment(right)) => {
            let BlockEnvironment {
                id,
                kind,
                definition_id,
                props,
                alignment,
                title,
                children,
            } = left;
            *id == right.id
                && *kind == right.kind
                && *definition_id == right.definition_id
                && *props == right.props
                && *alignment == right.alignment
                && *title == right.title
                && same_blocks(children, &right.children)
        }
        (Block::Table(left), Block::Table(right)) => {
            let caret_doc::Table {
                id,
                rows,
                alignment_ranges,
            } = left;
            *id == right.id
                && *alignment_ranges == right.alignment_ranges
                && rows.len() == right.rows.len()
                && rows.iter().zip(&right.rows).all(|(left, right)| {
                    left.id == right.id
                        && left.cells.len() == right.cells.len()
                        && left.cells.iter().zip(&right.cells).all(|(left, right)| {
                            left.id == right.id
                                && left.alignment == right.alignment
                                && same_blocks(&left.blocks, &right.blocks)
                        })
                })
        }
        _ => left == right,
    }
}

fn apply_environment_boundary_paragraphs(
    document: &mut Document,
    container: &BlockContainerPath,
    sibling_index: usize,
    paragraphs: &[Paragraph],
    insert: bool,
) -> bool {
    let Some(blocks) = caret_structure::block_list_by_container_mut(&mut document.body, container)
    else {
        return false;
    };
    if insert {
        if sibling_index <= blocks.len() {
            blocks.splice(
                sibling_index..sibling_index,
                paragraphs
                    .iter()
                    .cloned()
                    .map(Block::Paragraph)
                    .map(Arc::new),
            );
            true
        } else {
            false
        }
    } else {
        let end = sibling_index.saturating_add(paragraphs.len());
        let matches_inserted = blocks.get(sibling_index..end).is_some_and(|actual| {
            match actual {
                [] => false,
                actual => actual.iter().zip(paragraphs).all(|(block, expected)| {
                    matches!(block.as_ref(), Block::Paragraph(paragraph) if paragraph == expected)
                }),
            }
        });
        if matches_inserted {
            blocks.drain(sibling_index..end);
            true
        } else {
            false
        }
    }
}

fn apply_environment_deletion(
    document: &mut Document,
    parent_environment_ids: &[NodeId],
    sibling_index: usize,
    environment: &BlockEnvironment,
    fallback_paragraph: Option<&Paragraph>,
    restore: bool,
) -> bool {
    let Some(blocks) = block_list_mut(&mut document.body, parent_environment_ids) else {
        return false;
    };
    if restore {
        if let Some(paragraph) = fallback_paragraph {
            if !matches!(blocks.get(sibling_index).map(Arc::as_ref), Some(Block::Paragraph(value)) if value == paragraph)
            {
                return false;
            }
            blocks.remove(sibling_index);
        } else if sibling_index > blocks.len() {
            return false;
        }
        if blocks
            .iter()
            .any(|block| matches!(block.as_ref(), Block::Environment(value) if value.id == environment.id))
        {
            return false;
        }
        if sibling_index <= blocks.len() {
            blocks.insert(
                sibling_index,
                Arc::new(Block::Environment(environment.clone())),
            );
            true
        } else {
            false
        }
    } else if matches!(blocks.get(sibling_index).map(Arc::as_ref), Some(Block::Environment(value)) if value == environment)
    {
        blocks.remove(sibling_index);
        if let Some(paragraph) = fallback_paragraph
            && sibling_index <= blocks.len()
        {
            blocks.insert(sibling_index, Arc::new(Block::Paragraph(paragraph.clone())));
        }
        true
    } else {
        false
    }
}

fn apply_environment_unwrap(
    document: &mut Document,
    container: &BlockContainerPath,
    sibling_index: usize,
    environment: &BlockEnvironment,
    restore: bool,
) -> bool {
    let Some(blocks) = block_list_in_container_mut(&mut document.body, container) else {
        return false;
    };
    if restore {
        let mut flattened = Vec::with_capacity(environment.children.len() + 1);
        if let Some(title) = &environment.title {
            flattened.push(Arc::new(Block::Paragraph(title.clone())));
        }
        flattened.extend(environment.children.iter().cloned());
        let end = sibling_index.saturating_add(flattened.len());
        if end <= blocks.len() && blocks[sibling_index..end] == flattened {
            blocks.splice(
                sibling_index..end,
                [Arc::new(Block::Environment(environment.clone()))],
            );
            return true;
        }
        return false;
    }
    if !matches!(blocks.get(sibling_index).map(Arc::as_ref), Some(Block::Environment(value)) if value == environment)
    {
        return false;
    }
    let mut flattened = Vec::with_capacity(environment.children.len() + 1);
    if let Some(title) = &environment.title {
        flattened.push(Arc::new(Block::Paragraph(title.clone())));
    }
    flattened.extend(environment.children.iter().cloned());
    blocks.splice(sibling_index..=sibling_index, flattened);
    true
}

fn set_page_geometry(document: &mut Document, geometry: PageGeometry) -> bool {
    let Some(section) = document.page_sections.first_mut() else {
        return false;
    };
    let mut replacement = section.clone();
    if replacement.set_geometry(geometry).is_err() || replacement == *section {
        return false;
    }
    *section = replacement;
    true
}
