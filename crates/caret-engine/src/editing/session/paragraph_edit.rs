//! 执行 Enter 段落拆分及跨段选区结构变更。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::super::paragraph_ops::{
    ParagraphLocation, alignment_block_slot, insert_paragraph_after,
    replace_alignment_block_paragraph, replace_paragraph_with_many, split_environment_title,
    take_paragraph_alignment, update_index_after_split,
};
use super::super::text_map::{TextMap, split_inline_nodes};
use super::super::{Affinity, EditError, Effect, Pos, PositionMap, Selection, StoryId};
use super::Session;
use caret_doc::NodeId;

/// Enter 拆分后右侧段落的 Story：标题拆出的正文回到所属容器 Story
///（单元格内为 TableCell，否则 Body），其余沿用原 Story。
fn split_right_story(story: &StoryId, location: &ParagraphLocation) -> StoryId {
    match story {
        StoryId::EnvironmentTitle(_) => location
            .container
            .innermost_cell()
            .map(|cell| StoryId::TableCell {
                table_id: cell.table_id.clone(),
                row_id: cell.row_id.clone(),
                cell_id: cell.cell_id.clone(),
            })
            .unwrap_or(StoryId::Body),
        other => other.clone(),
    }
}

impl Session {
    pub(super) fn split_paragraph(&mut self) -> Result<Effect, EditError> {
        if self.composition.is_some() {
            return Err(EditError::CompositionPending);
        }
        let (anchor, focus) = self.edit_range()?;
        if anchor.paragraph_id != focus.paragraph_id {
            let super::range_edit::MergedCrossParagraphRange { start, end, result } =
                self.merge_cross_paragraph_range(&anchor, &focus)?;
            let target = Pos {
                paragraph_id: result.paragraph_id.clone(),
                offset: result.start_offset,
                ..start.clone()
            };
            let mut source = self.paragraph_for(&target)?.clone();
            let result_boundaries = TextMap::new(&source)?.grapheme_boundaries;
            let (left, right) =
                split_inline_nodes(std::mem::take(&mut source.inlines), start.offset)?;
            let mut left_paragraph = source.clone();
            left_paragraph.inlines = left;
            let mut right_paragraph = source;
            take_paragraph_alignment(&mut right_paragraph);
            right_paragraph.id = NodeId::generate();
            right_paragraph.inlines = right;
            let right_id = right_paragraph.id.clone();
            let location = self
                .paragraph_index
                .get(&result.paragraph_id)
                .cloned()
                .ok_or_else(|| EditError::UnknownParagraph(result.paragraph_id.to_string()))?;
            let mut replacements = vec![left_paragraph, right_paragraph];
            if !replace_paragraph_with_many(
                &mut std::sync::Arc::make_mut(&mut self.document).body,
                &location,
                &mut replacements,
            ) {
                return Err(EditError::UnknownParagraph(result.paragraph_id.to_string()));
            }
            self.rebuild_paragraph_topology();
            let right_story = split_right_story(&start.story, &location);
            let position = Pos {
                story: right_story.clone(),
                paragraph_id: right_id.clone(),
                offset: 0,
                affinity: Affinity::Downstream,
            };
            self.selection = Selection {
                anchor: position.clone(),
                focus: position,
            };
            self.clear_pending_inline_alignment();
            return Ok(Effect {
                document_changed: true,
                selection_changed: true,
                position_map: Some(PositionMap::Composite(vec![
                    PositionMap::ParagraphRangeMerge {
                        paragraph_id: result.paragraph_id,
                        end_paragraph_id: end.paragraph_id,
                        removed_ids: result.removed_ids,
                        start_offset: result.start_offset,
                        end_offset: result.end_offset,
                        snap_graphemes: false,
                        result_boundaries,
                    },
                    PositionMap::ParagraphSplit {
                        source_id: target.paragraph_id,
                        right_id,
                        split_offset: start.offset,
                        source_story: start.story.clone(),
                        right_story,
                    },
                ])),
                ..Effect::default()
            });
        }
        let mut source = self.paragraph_for(&anchor)?.clone();
        let map = TextMap::new(&source)?;
        map.validate_pos(&anchor)?;
        map.validate_pos(&focus)?;
        let split_offset = anchor.offset.min(focus.offset);
        if anchor.offset != focus.offset {
            map.delete_range(
                &mut source,
                anchor.offset.min(focus.offset),
                anchor.offset.max(focus.offset),
            )?;
        }
        let result_map = TextMap::new(&source)?;
        let result_boundaries = result_map.grapheme_boundaries;
        if !source.extra.is_empty() {
            return Err(EditError::UnsupportedOpaqueContent);
        }
        let (left, right) = split_inline_nodes(std::mem::take(&mut source.inlines), split_offset)?;
        let mut left_paragraph = source.clone();
        left_paragraph.inlines = left;
        let mut right_paragraph = source;
        take_paragraph_alignment(&mut right_paragraph);
        right_paragraph.id = NodeId::generate();
        right_paragraph.inlines = right;
        right_paragraph.extra.clear();
        let right_id = right_paragraph.id.clone();
        let source_id = anchor.paragraph_id.clone();
        let source_story = anchor.story.clone();
        let replaced_start = anchor.offset.min(focus.offset);
        let replaced_end = anchor.offset.max(focus.offset);
        let mut left_paragraph = Some(left_paragraph);
        let mut right_paragraph = Some(right_paragraph);
        let location = self
            .paragraph_index
            .get(&anchor.paragraph_id)
            .cloned()
            .ok_or_else(|| EditError::UnknownParagraph(anchor.paragraph_id.to_string()))?;
        let right_story = split_right_story(&anchor.story, &location);
        let alignment_block = alignment_block_slot(&self.document.body, &location);

        if let Some((container, index)) = &alignment_block {
            let left = left_paragraph.take().ok_or(EditError::InvalidPosition)?;
            let right = right_paragraph.take().ok_or(EditError::InvalidPosition)?;
            if !replace_alignment_block_paragraph(
                &mut std::sync::Arc::make_mut(&mut self.document).body,
                container,
                *index,
                &mut vec![left, right],
            ) {
                return Err(EditError::InvalidPosition);
            }
        } else {
            match &anchor.story {
                StoryId::Body | StoryId::TableCell { .. } => {
                    if !insert_paragraph_after(
                        &mut std::sync::Arc::make_mut(&mut self.document).body,
                        &location,
                        &mut left_paragraph,
                        &mut right_paragraph,
                    ) {
                        return Err(EditError::UnknownParagraph(anchor.paragraph_id.to_string()));
                    }
                }
                StoryId::EnvironmentTitle(_) => {
                    if !split_environment_title(
                        &mut std::sync::Arc::make_mut(&mut self.document).body,
                        &location,
                        &mut left_paragraph,
                        &mut right_paragraph,
                    ) {
                        return Err(EditError::UnknownParagraph(anchor.paragraph_id.to_string()));
                    }
                }
            }
        }
        if alignment_block.is_some() {
            self.rebuild_paragraph_topology();
        } else {
            self.refresh_paragraph_topology(|document, index| {
                update_index_after_split(&document.body, index, &right_id, &location);
            });
        }
        let pos = Pos {
            story: right_story.clone(),
            paragraph_id: right_id.clone(),
            offset: 0,
            affinity: Affinity::Downstream,
        };
        self.selection = Selection {
            anchor: pos.clone(),
            focus: pos,
        };
        self.clear_pending_inline_alignment();
        Ok(Effect {
            document_changed: true,
            selection_changed: true,
            composition_changed: false,
            changed_paragraph_id: None,
            reuse_shaped_paragraphs: false,
            clipboard_action: None,
            position_map: Some(if replaced_start == replaced_end {
                PositionMap::ParagraphSplit {
                    source_id,
                    right_id,
                    split_offset,
                    source_story,
                    right_story: right_story.clone(),
                }
            } else {
                PositionMap::Composite(vec![
                    PositionMap::TextEdit {
                        paragraph_id: source_id.clone(),
                        start: replaced_start,
                        end: replaced_end,
                        inserted_len: 0,
                        snap_graphemes: false,
                        result_boundaries,
                    },
                    PositionMap::ParagraphSplit {
                        source_id,
                        right_id,
                        split_offset,
                        source_story: source_story.clone(),
                        right_story: right_story.clone(),
                    },
                ])
            }),
        })
    }
}
