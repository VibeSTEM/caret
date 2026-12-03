//! 将同一对齐命令路由到独立块、行内分区或已有宿主。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::Session;
use super::history::{DocumentEditSnapshot, DocumentPatch, SessionHistoryState};
use crate::editing::{EditError, Effect};
use caret_doc::{Block, BlockAlignment, BlockEnvironmentKind, FlowContent, NodeId};
use caret_structure::{
    BlockContainerPath, ContainerStep, DocumentNodeKind, TableCellPath, block_list_by_container,
    find_block_node,
};
use std::sync::Arc;

/// 命令与历史记录使用同一稳定宿主地址。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AlignmentTarget {
    Environment {
        container: BlockContainerPath,
        sibling_index: usize,
        environment_id: NodeId,
    },
    Cell {
        cell: TableCellPath,
        table_container: BlockContainerPath,
        table_sibling_index: usize,
    },
}

enum AlignmentScope {
    Existing(AlignmentTarget),
    NewBlock,
    Inline,
}

impl AlignmentTarget {
    fn owner_path(&self) -> (&BlockContainerPath, usize) {
        match self {
            Self::Environment {
                container,
                sibling_index,
                ..
            } => (container, *sibling_index),
            Self::Cell {
                table_container,
                table_sibling_index,
                ..
            } => (table_container, *table_sibling_index),
        }
    }

    fn current(&self, owner: &Block) -> Option<Option<BlockAlignment>> {
        match self {
            Self::Environment { environment_id, .. } => match owner {
                Block::Environment(environment) if environment.id == *environment_id => {
                    Some(environment.alignment)
                }
                _ => None,
            },
            Self::Cell { cell, .. } => {
                let Block::Table(table) = owner else {
                    return None;
                };
                if table.id != cell.table_id {
                    return None;
                }
                let row = table.rows.get(cell.row_index)?;
                if row.id != cell.row_id {
                    return None;
                }
                let target = row.cells.get(cell.cell_index)?;
                (target.id == cell.cell_id).then_some(target.alignment)
            }
        }
    }
}

impl Session {
    /// 命令面板按当前宿主判定对齐命令是否可用。
    pub(super) fn can_set_alignment(&self) -> bool {
        self.alignment_scope(BlockAlignment::Left).is_some()
    }

    pub(super) fn set_alignment(&mut self, alignment: BlockAlignment) -> Result<Effect, EditError> {
        if self.composition.is_some() {
            return Err(EditError::CompositionPending);
        }
        match self.alignment_scope(alignment) {
            Some(AlignmentScope::Existing(target)) => {
                self.set_existing_alignment(target, alignment)
            }
            Some(AlignmentScope::NewBlock) => self.create_block_environment_with_alignment(
                BlockEnvironmentKind::Alignment,
                Some(alignment),
            ),
            Some(AlignmentScope::Inline) => self.set_inline_alignment(alignment),
            None => Err(EditError::InvalidPosition),
        }
    }

    fn set_existing_alignment(
        &mut self,
        target: AlignmentTarget,
        alignment: BlockAlignment,
    ) -> Result<Effect, EditError> {
        let (container, sibling_index) = target.owner_path();
        let before_block = block_list_by_container(&self.document.body, container)
            .and_then(|blocks| blocks.get(sibling_index))
            .ok_or(EditError::InvalidPosition)?;
        let before_alignment = target
            .current(before_block)
            .ok_or(EditError::InvalidPosition)?;
        if before_alignment == Some(alignment) {
            return Ok(Effect::default());
        }
        let before_state = SessionHistoryState::new(
            self.selection.clone(),
            self.selection_visual_affinity,
            self.pending_inline_style.clone(),
            self.history.state_id(),
        )
        .with_anchor_visual_affinity(self.selection_anchor_visual_affinity)
        .with_host_caret_position(self.host_caret_position.clone());
        let patch = DocumentPatch::Alignment {
            target,
            before: before_alignment,
            after: Some(alignment),
        };
        if !patch.redo(std::sync::Arc::make_mut(&mut self.document)) {
            return Err(EditError::InvalidPosition);
        }
        self.commit_document_edit(patch, before_state, DocumentEditSnapshot::Body);
        Ok(Effect {
            document_changed: true,
            reuse_shaped_paragraphs: true,
            ..Effect::default()
        })
    }

    fn alignment_scope(&self, alignment: BlockAlignment) -> Option<AlignmentScope> {
        if self.composition.is_some() || self.math_edit.is_some() || self.has_structure_selection()
        {
            return None;
        }
        let uses_points = alignment == BlockAlignment::AlignmentPoints;
        if let Some((block_id, _side)) = self.block_boundary_exit() {
            let location = find_block_node(&self.document.body, &block_id)?;
            if location.kind != DocumentNodeKind::Environment {
                return None;
            }
            return environment_target(
                &self.document.body,
                &block_id,
                location.container,
                location.sibling_index?,
                alignment,
            )
            .map(AlignmentScope::Existing);
        }
        if self.selection.anchor.paragraph_id != self.selection.focus.paragraph_id
            || self.selection.anchor.story != self.selection.focus.story
        {
            return None;
        }
        let has_text_selection = !self
            .selection
            .anchor
            .same_text_position(&self.selection.focus);
        let position = self
            .command_line()
            .map(|line| &line.at)
            .unwrap_or(&self.selection.focus);
        let indexed = self.paragraph_index.get(&position.paragraph_id)?;
        if indexed.story != position.story {
            return None;
        }

        let paragraph =
            super::super::paragraph_ops::paragraph_at_location(&self.document.body, indexed)?;
        if !uses_points
            && !indexed.is_title
            && (has_text_selection
                || (paragraph
                    .inlines
                    .iter()
                    .any(|node| matches!(node, FlowContent::Environment(_)))
                    && self.has_current_inline_alignment()))
        {
            return self
                .can_set_inline_alignment()
                .then_some(AlignmentScope::Inline);
        }

        let mut container = indexed.container.clone();
        while let Some(step) = container.last_step() {
            match step {
                ContainerStep::TableCell(path) => {
                    if uses_points {
                        return None;
                    }
                    let table_container = container.container_before_innermost_cell()?;
                    return table_target(&self.document.body, path, table_container)
                        .map(AlignmentScope::Existing);
                }
                ContainerStep::Environment(id) => {
                    let parent_container = container.without_last()?;
                    let Some(environment_index) = unique_block_index_by_id(
                        block_list_by_container(&self.document.body, &parent_container)?,
                        id,
                        |block| matches!(block, Block::Environment(_)),
                    ) else {
                        container = parent_container;
                        continue;
                    };
                    let Some(target) = environment_target(
                        &self.document.body,
                        id,
                        parent_container.clone(),
                        environment_index,
                        alignment,
                    ) else {
                        if uses_points {
                            return None;
                        }
                        container = parent_container;
                        continue;
                    };
                    return Some(AlignmentScope::Existing(target));
                }
            }
        }
        if indexed.is_title {
            return None;
        }
        let has_content = paragraph
            .inlines
            .iter()
            .try_fold(false, |nonempty, node| {
                super::super::text_map::inline_length(node).map(|length| nonempty || length > 0)
            })
            .ok()?;
        if has_content {
            (!uses_points && self.can_set_inline_alignment()).then_some(AlignmentScope::Inline)
        } else {
            Some(AlignmentScope::NewBlock)
        }
    }
}

fn unique_block_index_by_id(
    blocks: &[Arc<Block>],
    id: &NodeId,
    matches_kind: impl Fn(&Block) -> bool,
) -> Option<usize> {
    let mut matches = blocks.iter().enumerate().filter(|(_, block)| {
        matches_kind(block)
            && super::block_navigation::block_identity(block)
                .is_some_and(|(block_id, _)| block_id == id)
    });
    let index = matches.next()?.0;
    matches.next().is_none().then_some(index)
}

fn environment_target(
    blocks: &[Arc<Block>],
    id: &NodeId,
    container: BlockContainerPath,
    sibling_index: usize,
    alignment: BlockAlignment,
) -> Option<AlignmentTarget> {
    let environment = block_list_by_container(blocks, &container)?
        .get(sibling_index)?
        .as_ref();
    let Block::Environment(environment) = environment else {
        return None;
    };
    if &environment.id != id
        || (alignment == BlockAlignment::AlignmentPoints
            && environment.kind != BlockEnvironmentKind::Alignment)
    {
        return None;
    }
    Some(AlignmentTarget::Environment {
        container,
        sibling_index,
        environment_id: id.clone(),
    })
}

fn table_target(
    blocks: &[Arc<Block>],
    path: &TableCellPath,
    table_container: BlockContainerPath,
) -> Option<AlignmentTarget> {
    let table_blocks = block_list_by_container(blocks, &table_container)?;
    let table_sibling_index = unique_block_index_by_id(table_blocks, &path.table_id, |block| {
        matches!(block, Block::Table(_))
    })?;
    let Block::Table(table) = &*table_blocks[table_sibling_index] else {
        return None;
    };
    let row = table.rows.get(path.row_index)?;
    if row.id != path.row_id {
        return None;
    }
    let cell = row.cells.get(path.cell_index)?;
    if cell.id != path.cell_id {
        return None;
    }
    Some(AlignmentTarget::Cell {
        cell: path.clone(),
        table_container,
        table_sibling_index,
    })
}

#[cfg(test)]
mod tests;
