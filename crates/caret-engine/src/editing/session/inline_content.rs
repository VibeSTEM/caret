//! 处理 Paragraph 内的文本、软换行与行内公式插入。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::super::text_map::{OBJECT_REPLACEMENT, TextMap};
use super::super::{Affinity, EditError, Effect, Pos, PositionMap, Selection};
use super::Session;
use super::math_edit::find_inline_math;
use super::math_edit::inline_root_split::{
    InlineRootFocus, replace_inline_math_with_split, split_inline_math_root_with_map,
};

impl Session {
    pub(super) fn insert_text(&mut self, text: &str) -> Result<Effect, EditError> {
        if text.contains(['\n', '\r']) {
            return Err(EditError::UnsupportedNewline);
        }
        if self.composition.is_some() {
            return Err(EditError::CompositionPending);
        }
        let (anchor, focus) = self.edit_range()?;
        if anchor.paragraph_id != focus.paragraph_id {
            return self.insert_text_across_paragraphs(anchor, focus, text);
        }
        if text.is_empty() && anchor.offset == focus.offset {
            return Ok(Effect::default());
        }
        let start = if anchor.offset <= focus.offset {
            &anchor
        } else {
            &focus
        };
        let insert_offset = anchor.offset.min(focus.offset);
        let mut paragraph = self.paragraph_for(&anchor)?.clone();
        let entered_empty_inline_environment =
            self.host_caret_position
                .as_ref()
                .is_some_and(|position| match position {
                    crate::editing::HostCaretPosition::Inside {
                        host_id,
                        kind: crate::editing::HostCaretKind::Inline,
                        local,
                    } if local == start => TextMap::new(&paragraph)
                        .ok()
                        .is_some_and(|map| map.is_empty_inline_environment(insert_offset, host_id)),
                    _ => false,
                });
        let empty_inline_host_id =
            self.host_caret_position
                .as_ref()
                .and_then(|position| match position {
                    crate::editing::HostCaretPosition::Inside {
                        host_id,
                        kind: crate::editing::HostCaretKind::Inline,
                        local,
                    } if local == start && anchor.offset == focus.offset => Some(host_id.clone()),
                    _ => None,
                });
        if anchor.offset == focus.offset {
            let map = TextMap::new(&paragraph)?;
            map.validate_pos(&anchor)?;
            let inserted_in_empty_environment = if let Some(host_id) = &empty_inline_host_id {
                map.insert_into_empty_environment(&mut paragraph, host_id, text)?
            } else {
                false
            };
            if !inserted_in_empty_environment {
                map.insert_text(&mut paragraph, insert_offset, start.affinity, text)?;
            }
        } else {
            let map = TextMap::new(&paragraph)?;
            map.validate_pos(&anchor)?;
            map.validate_pos(&focus)?;
            map.delete_range(
                &mut paragraph,
                anchor.offset.min(focus.offset),
                anchor.offset.max(focus.offset),
            )?;
            let updated_map = TextMap::new(&paragraph)?;
            updated_map.insert_text(&mut paragraph, insert_offset, start.affinity, text)?;
        }
        if !text.is_empty() {
            self.apply_pending_style_to_paragraph(
                &mut paragraph,
                insert_offset,
                insert_offset + text.len(),
                self.inline_depth_for_paragraph(&anchor.paragraph_id)?,
            )?;
        }
        self.replace_paragraph(&anchor, paragraph)?;
        let paragraph_id = anchor.paragraph_id.clone();
        let replaced_start = anchor.offset.min(focus.offset);
        let replaced_end = anchor.offset.max(focus.offset);
        self.text_map_cache.clear();
        let result_map = self.text_map_for(&Pos {
            offset: insert_offset + text.len(),
            ..start.clone()
        })?;
        let position_offset =
            result_map.snap_to_grapheme_boundary(insert_offset + text.len(), Affinity::Downstream);
        let result_boundaries = result_map.grapheme_boundaries.clone();
        let affinity = if self.pending_inline_style.is_active() || entered_empty_inline_environment
        {
            Affinity::Upstream
        } else {
            start.affinity
        };
        let new_pos = Pos {
            offset: position_offset,
            affinity,
            ..anchor
        };
        self.selection = Selection {
            anchor: new_pos.clone(),
            focus: new_pos,
        };
        Ok(Effect {
            document_changed: !text.is_empty() || anchor.offset != focus.offset,
            selection_changed: true,
            composition_changed: false,
            changed_paragraph_id: None,
            reuse_shaped_paragraphs: false,
            clipboard_action: None,
            position_map: Some(PositionMap::TextEdit {
                paragraph_id,
                start: replaced_start,
                end: replaced_end,
                inserted_len: text.len(),
                snap_graphemes: true,
                result_boundaries,
            }),
        })
    }

    pub(super) fn insert_soft_break(&mut self) -> Result<Effect, EditError> {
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
            let mut paragraph = self.paragraph_for(&target)?.clone();
            TextMap::new(&paragraph)?.insert_soft_break(
                &mut paragraph,
                result.start_offset,
                start.affinity,
            )?;
            self.replace_paragraph(&target, paragraph)?;
            self.text_map_cache.clear();
            let result_map = self.text_map_for(&target)?;
            let caret_offset =
                result_map.snap_to_grapheme_boundary(result.start_offset + 1, Affinity::Downstream);
            let result_boundaries = result_map.grapheme_boundaries.clone();
            let position = Pos {
                offset: caret_offset,
                affinity: Affinity::Downstream,
                ..target.clone()
            };
            self.selection = Selection {
                anchor: position.clone(),
                focus: position,
            };
            return Ok(Effect {
                document_changed: true,
                selection_changed: true,
                position_map: Some(PositionMap::Composite(vec![
                    PositionMap::ParagraphRangeMerge {
                        paragraph_id: result.paragraph_id.clone(),
                        end_paragraph_id: end.paragraph_id,
                        removed_ids: result.removed_ids,
                        start_offset: result.start_offset,
                        end_offset: result.end_offset,
                        snap_graphemes: false,
                        result_boundaries: result.result_boundaries,
                    },
                    PositionMap::TextEdit {
                        paragraph_id: result.paragraph_id,
                        start: result.start_offset,
                        end: result.start_offset,
                        inserted_len: 1,
                        snap_graphemes: true,
                        result_boundaries,
                    },
                ])),
                ..Effect::default()
            });
        }
        let mut paragraph = self.paragraph_for(&anchor)?.clone();
        let map = TextMap::new(&paragraph)?;
        map.validate_pos(&anchor)?;
        map.validate_pos(&focus)?;
        let offset = anchor.offset.min(focus.offset);
        if anchor.offset != focus.offset {
            map.delete_range(
                &mut paragraph,
                anchor.offset.min(focus.offset),
                anchor.offset.max(focus.offset),
            )?;
        }
        let affinity = if anchor.offset <= focus.offset {
            anchor.affinity
        } else {
            focus.affinity
        };
        let paragraph_id = anchor.paragraph_id.clone();
        let replaced_start = anchor.offset.min(focus.offset);
        let replaced_end = anchor.offset.max(focus.offset);
        TextMap::new(&paragraph)?.insert_soft_break(&mut paragraph, offset, affinity)?;
        self.replace_paragraph(&anchor, paragraph)?;
        self.text_map_cache.clear();
        let result_boundaries = TextMap::new(self.paragraph_for(&anchor)?)?.grapheme_boundaries;
        let pos = Pos {
            offset: offset + 1,
            affinity: anchor.affinity,
            ..anchor
        };
        self.selection = Selection {
            anchor: pos.clone(),
            focus: pos,
        };
        Ok(Effect {
            document_changed: true,
            selection_changed: true,
            composition_changed: false,
            changed_paragraph_id: None,
            reuse_shaped_paragraphs: false,
            clipboard_action: None,
            position_map: Some(PositionMap::TextEdit {
                paragraph_id,
                start: replaced_start,
                end: replaced_end,
                inserted_len: 1,
                snap_graphemes: true,
                result_boundaries,
            }),
        })
    }

    /// 解析 LaTeX 源文本并以 U+FFFC 原子对象插入；解析失败时正文不变。
    pub(super) fn insert_inline_math_with_edit_target(
        &mut self,
        source: &str,
        enter_edit: bool,
    ) -> Result<Effect, EditError> {
        if self.composition.is_some() {
            return Err(EditError::CompositionPending);
        }
        let projection = caret_math::parse_projection(source, caret_math::MathInputKind::Inline)
            .map_err(|error| EditError::InvalidMath(error.to_string()))?;
        let (projected, source_projection) = projection.into_parts();
        let caret_math::ProjectedMath::Tree(math_tree) = projected else {
            return Err(EditError::InvalidMath("expected inline math".to_owned()));
        };
        let edit_body = if enter_edit {
            Some(
                caret_math::input_body_range(source, caret_math::MathInputKind::Inline)
                    .map_err(|error| EditError::InvalidMath(error.to_string()))?,
            )
        } else {
            None
        };
        let (anchor, focus) = self.edit_range()?;
        if anchor.paragraph_id != focus.paragraph_id {
            return Err(EditError::CrossParagraphSelection);
        }
        let mut paragraph = self.paragraph_for(&anchor)?.clone();
        let map = TextMap::new(&paragraph)?;
        map.validate_pos(&anchor)?;
        map.validate_pos(&focus)?;
        let offset = anchor.offset.min(focus.offset);
        let end = anchor.offset.max(focus.offset);
        if offset != end {
            map.delete_range(&mut paragraph, offset, end)?;
        }
        let affinity = if anchor.offset <= focus.offset {
            anchor.affinity
        } else {
            focus.affinity
        };
        let math = caret_doc::InlineMath {
            id: caret_doc::NodeId::generate(),
            math_tree,
            extra: Default::default(),
        };
        let math_id = math.id.clone();
        let node = caret_doc::ParagraphContent::Math(math);
        TextMap::new(&paragraph)?.insert_atomic(&mut paragraph, offset, affinity, node)?;
        let root_cursor = edit_body.as_ref().map_or_else(
            || {
                caret_math::input_body_range(source, caret_math::MathInputKind::Inline)
                    .map(|body| body.end)
                    .unwrap_or(source.len())
            },
            |body| body.start,
        );
        let math =
            find_inline_math(&paragraph.inlines, &math_id).ok_or(EditError::InvalidPosition)?;
        let source_map = source_projection.tree().ok_or(EditError::InvalidPosition)?;
        let root_split =
            split_inline_math_root_with_map(math, source_map, root_cursor, root_cursor, source)?;
        if let Some(split) = &root_split
            && !replace_inline_math_with_split(
                &mut paragraph.inlines,
                &math_id,
                split.contents.clone(),
            )
        {
            return Err(EditError::InvalidPosition);
        }
        let paragraph_id = anchor.paragraph_id.clone();
        let result_map = TextMap::new(&paragraph)?;
        let result_boundaries = result_map.grapheme_boundaries.clone();
        let inserted_len = root_split
            .as_ref()
            .map_or(OBJECT_REPLACEMENT.len_utf8(), |split| split.inserted_len);
        let has_root_split = root_split.is_some();
        let mut next_selection;
        let mut next_math_edit = self.math_edit.clone();
        let mut next_visual_affinity = self.selection_visual_affinity;
        match root_split.map(|split| split.focus) {
            Some(InlineRootFocus::Text {
                anchor_offset,
                cursor_offset,
            }) => {
                let anchor_pos = Pos {
                    offset: offset + anchor_offset,
                    affinity: Affinity::Downstream,
                    ..anchor.clone()
                };
                let cursor_pos = Pos {
                    offset: offset + cursor_offset,
                    affinity: Affinity::Downstream,
                    ..anchor.clone()
                };
                result_map.validate_pos(&anchor_pos)?;
                result_map.validate_pos(&cursor_pos)?;
                next_selection = Selection {
                    anchor: anchor_pos,
                    focus: cursor_pos,
                };
                next_math_edit = None;
                next_visual_affinity = crate::VisualAffinity::Downstream;
            }
            Some(InlineRootFocus::Math {
                math_id,
                source: math_source,
                cursor,
                paragraph_offset,
            }) => {
                let pos = Pos {
                    offset: offset + paragraph_offset + OBJECT_REPLACEMENT.len_utf8(),
                    affinity: Affinity::Upstream,
                    ..anchor.clone()
                };
                result_map.validate_pos(&pos)?;
                next_selection = Selection {
                    anchor: pos.clone(),
                    focus: pos,
                };
                let projection =
                    caret_math::parse_projection(&math_source, caret_math::MathInputKind::Inline)
                        .map_err(|error| EditError::InvalidMath(error.to_string()))?;
                let (parsed, mut source_projection) = projection.into_parts();
                let caret_math::ProjectedMath::Tree(parsed_tree) = parsed else {
                    return Err(EditError::InvalidMath("expected inline math".to_owned()));
                };
                let retained_tree = find_inline_math(&paragraph.inlines, &math_id)
                    .map(|math| &math.math_tree)
                    .ok_or(EditError::InvalidPosition)?;
                if !crate::math_validation::bind_tree_sidecar(
                    &mut source_projection,
                    &parsed_tree,
                    retained_tree,
                    None,
                ) {
                    return Err(EditError::InvalidMath(
                        "split formula cannot be bound to its source map".to_owned(),
                    ));
                }
                next_math_edit = Some(super::math_edit::MathEdit::editing_source(
                    super::math_edit::MathEditTarget::Inline {
                        paragraph_id: paragraph_id.clone(),
                        math_id,
                    },
                    Some(std::sync::Arc::new(source_projection)),
                    cursor,
                    self.current_math_edit_revision(),
                ));
                next_visual_affinity = crate::VisualAffinity::Upstream;
            }
            None => {
                let pos = Pos {
                    offset: offset + inserted_len,
                    affinity: Affinity::Upstream,
                    ..anchor.clone()
                };
                next_selection = Selection {
                    anchor: pos.clone(),
                    focus: pos,
                };
                if let Some(body) = edit_body {
                    let (source_projection, cursor, branch) = if source.is_empty() {
                        let position = super::math_edit::MathTreePosition {
                            host: super::math_edit::MathPositionHost::InlineMath {
                                owner_id: math_id.clone(),
                            },
                            path: super::math_edit::MathSequencePath::root(),
                            offset: 0,
                            affinity: super::math_edit::MathPositionAffinity::Downstream,
                        };
                        (
                            None,
                            0,
                            super::math_edit::MathEditBranch::Tree {
                                path: position.path.clone(),
                                anchor: position,
                            },
                        )
                    } else {
                        (
                            Some(std::sync::Arc::new(source_projection.clone())),
                            body.start,
                            super::math_edit::MathEditBranch::Source,
                        )
                    };
                    let target = super::math_edit::MathEditTarget::Inline {
                        paragraph_id: paragraph_id.clone(),
                        math_id,
                    };
                    let revision = self.current_math_edit_revision();
                    next_math_edit = Some(match branch {
                        super::math_edit::MathEditBranch::Source => {
                            super::math_edit::MathEdit::editing_source(
                                target,
                                source_projection,
                                cursor,
                                revision,
                            )
                        }
                        branch => {
                            super::math_edit::MathEdit::entering(target, cursor, branch, revision)
                        }
                    });
                }
            }
        }
        if !enter_edit && has_root_split {
            let pos = Pos {
                offset: offset + inserted_len,
                affinity: Affinity::Upstream,
                ..anchor.clone()
            };
            result_map.validate_pos(&pos)?;
            next_selection = Selection {
                anchor: pos.clone(),
                focus: pos,
            };
            next_math_edit = None;
            next_visual_affinity = crate::VisualAffinity::Upstream;
        }
        let document_before = self.document.clone();
        self.replace_paragraph(&anchor, paragraph)?;
        if let Err(error) = caret_doc::CdocFile::new(self.document.as_ref().clone()) {
            self.document = document_before;
            self.text_map_cache.clear();
            return Err(EditError::InvalidDocument(error.to_string()));
        }
        self.text_map_cache.clear();
        self.selection = next_selection;
        self.set_math_edit(next_math_edit);
        self.sync_math_edit_revision();
        self.selection_visual_affinity = next_visual_affinity;
        Ok(Effect {
            document_changed: true,
            selection_changed: true,
            composition_changed: false,
            changed_paragraph_id: None,
            reuse_shaped_paragraphs: false,
            clipboard_action: None,
            position_map: Some(PositionMap::TextEdit {
                paragraph_id,
                start: offset,
                end,
                inserted_len,
                snap_graphemes: true,
                result_boundaries,
            }),
        })
    }
}
