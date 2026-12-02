//! 编辑表格的可继承行列范围并随表格结构维护区间。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::*;
use caret_doc::{BlockAlignment, TableAlignmentRange};
use std::ops::Range;

impl Session {
    /// 设置当前单元格所属表格的行/列对齐覆盖；仅记录规则差异，不复制整表历史。
    pub(super) fn set_table_range_alignment(
        &mut self,
        axis: TableAlignmentAxis,
        range: Range<usize>,
        alignment: BlockAlignment,
    ) -> Result<Effect, EditError> {
        if self.composition.is_some() || alignment == BlockAlignment::AlignmentPoints {
            return Err(EditError::InvalidPosition);
        }
        let context = self.table_context().ok_or(EditError::InvalidPosition)?;
        let table = self.current_table(&context)?;
        let axis_len = match axis {
            TableAlignmentAxis::Row => table.rows.len(),
            TableAlignmentAxis::Column => table
                .rows
                .first()
                .ok_or(EditError::InvalidPosition)?
                .cells
                .len(),
        };
        if range.start >= range.end || range.end > axis_len {
            return Err(EditError::InvalidPosition);
        }
        let before = table.alignment_ranges.clone();
        let after = set_alignment_range(&before, axis, range, alignment);
        if before == after {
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
        let patch = DocumentPatch::TableAlignmentRanges {
            container: context.table_container,
            sibling_index: context.table_sibling_index,
            table_id: context.cell.table_id,
            before,
            after,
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
}

fn set_alignment_range(
    existing: &[TableAlignmentRange],
    axis: TableAlignmentAxis,
    range: Range<usize>,
    alignment: BlockAlignment,
) -> Vec<TableAlignmentRange> {
    let mut result = Vec::with_capacity(existing.len() + 3);
    for current in existing.iter().copied() {
        if current.axis != axis || current.end <= range.start || current.start >= range.end {
            result.push(current);
            continue;
        }
        if current.start < range.start {
            result.push(TableAlignmentRange {
                end: range.start,
                ..current
            });
        }
        if current.end > range.end {
            result.push(TableAlignmentRange {
                start: range.end,
                ..current
            });
        }
    }
    result.push(TableAlignmentRange {
        axis,
        start: range.start,
        end: range.end,
        alignment,
    });
    normalize_alignment_ranges(result)
}

pub(super) fn adjust_table_alignment_ranges(
    table: &mut Table,
    axis: TableAlignmentAxis,
    index: usize,
    insert: bool,
) {
    let mut adjusted = Vec::with_capacity(table.alignment_ranges.len());
    for mut range in table.alignment_ranges.iter().copied() {
        if range.axis != axis {
            adjusted.push(range);
            continue;
        }
        if insert {
            if index <= range.start {
                range.start += 1;
                range.end += 1;
            } else if index < range.end {
                range.end += 1;
            }
            adjusted.push(range);
        } else {
            if range.start > index {
                range.start -= 1;
            }
            if range.end > index {
                range.end -= 1;
            }
            if range.start < range.end {
                adjusted.push(range);
            }
        }
    }
    table.alignment_ranges = normalize_alignment_ranges(adjusted);
}

fn normalize_alignment_ranges(mut ranges: Vec<TableAlignmentRange>) -> Vec<TableAlignmentRange> {
    ranges.sort_by_key(|range| (range.axis, range.start, range.end));
    let mut merged: Vec<TableAlignmentRange> = Vec::with_capacity(ranges.len());
    for range in ranges {
        if let Some(previous) = merged.last_mut()
            && previous.axis == range.axis
            && previous.end == range.start
            && previous.alignment == range.alignment
        {
            previous.end = range.end;
        } else {
            merged.push(range);
        }
    }
    merged
}

#[cfg(test)]
mod tests;
