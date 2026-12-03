//! 规划结构片段的块级粘贴，重建嵌套容器边界并计算落点。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::copy::validate_copy_block;
use super::{body_has_paragraph, inline_nodes_length, merge_text_flows, text_length_of_inlines};
use crate::editing::paragraph_ops::{BlockContainerPath, ContainerStep};
use crate::editing::paragraph_ops::{
    ParagraphLocation, build_paragraph_index, paragraph_at_location,
};
use crate::editing::session::Session;
use crate::editing::session::history::{DocumentEditSnapshot, DocumentPatch};
use crate::editing::text_map::{TextMap, split_inline_nodes};
use crate::editing::{
    Affinity, Direction, DocumentRangeEndpoint, EditError, Effect, HostCaretKind,
    HostCaretPosition, Pos, Selection,
};
use caret_doc::{Block, ClipboardFragment, NodeId, Paragraph};
use std::sync::Arc;

/// 粘贴目标的单侧边界；块序列在 `container` 的 `index` 处切开。
#[derive(Debug, Clone)]
enum PasteBoundary {
    AtIndex {
        container: BlockContainerPath,
        index: usize,
    },
    InParagraph {
        container: BlockContainerPath,
        child_index: usize,
        paragraph_id: NodeId,
        offset: usize,
    },
}

impl PasteBoundary {
    fn container(&self) -> &BlockContainerPath {
        match self {
            Self::AtIndex { container, .. } | Self::InParagraph { container, .. } => container,
        }
    }
}

/// 粘贴完成后折叠选区的落点提示；正文段落优先，块对象退到块外侧停靠。
#[derive(Debug, Clone)]
enum PasteCaretHint {
    Paragraph { paragraph_id: NodeId, offset: usize },
    Block { block_id: NodeId },
}

/// 在某个容器的块序列里解析后的单侧边界。
enum LocalBoundary {
    AtIndex(usize),
    InParagraph {
        child_index: usize,
        offset: usize,
        paragraph: Paragraph,
    },
    Deeper {
        child_index: usize,
        boundary: PasteBoundary,
    },
}

/// 粘贴规划结果：新正文与折叠选区提示。
struct BodyPastePlan {
    body: Vec<Arc<Block>>,
    caret: PasteCaretHint,
    patch: DocumentPatch,
}

impl Session {
    pub(super) fn paste_block_fragment(
        &mut self,
        fragment: ClipboardFragment,
    ) -> Result<Effect, EditError> {
        if fragment.blocks.is_empty() {
            return Err(EditError::ClipboardHostMismatch);
        }
        for block in &fragment.blocks {
            validate_copy_block(block)?;
        }
        if fragment.start_clipped && !matches!(fragment.blocks.first(), Some(Block::Paragraph(_))) {
            return Err(EditError::ClipboardHostMismatch);
        }
        if fragment.end_clipped && !matches!(fragment.blocks.last(), Some(Block::Paragraph(_))) {
            return Err(EditError::ClipboardHostMismatch);
        }
        let mut blocks = fragment.blocks;
        caret_doc::regenerate_clipboard_ids(&mut blocks);
        let blocks: Vec<_> = blocks.into_iter().map(Arc::new).collect();
        let preserve_text_cuts = fragment.start_clipped || fragment.end_clipped;
        let (start, end) = self.paste_target_boundaries(preserve_text_cuts)?;
        if (start.container().innermost_cell().is_some()
            || end.container().innermost_cell().is_some())
            && blocks_contain_table(&blocks)
        {
            return Err(EditError::ClipboardHostMismatch);
        }
        let mut plan = self.plan_block_paste(
            blocks,
            &start,
            &end,
            fragment.start_clipped,
            fragment.end_clipped,
        )?;
        let mut candidate_document = self.document.as_ref().clone();
        candidate_document.body = plan.body;
        candidate_document
            .validate()
            .map_err(|error| EditError::InvalidDocument(error.to_string()))?;
        if candidate_document == *self.document {
            return Ok(Effect::default());
        }
        let mut candidate_paragraph_index = build_paragraph_index(&candidate_document.body);
        let mut caret_result =
            self.paste_caret_position(&candidate_document, &candidate_paragraph_index, &plan.caret);
        if matches!(plan.caret, PasteCaretHint::Block { .. })
            && !body_has_paragraph(&candidate_document.body)
        {
            // 块级对象成为唯一内容时补一个空段落作为合法 caret 之家，与显示
            // 公式插入的既有约定一致；该段落属于同一次补丁与 Undo。
            let paragraph = Paragraph::empty(NodeId::generate());
            let hint = PasteCaretHint::Paragraph {
                paragraph_id: paragraph.id.clone(),
                offset: 0,
            };
            let sibling_index = candidate_document.body.len();
            candidate_document
                .body
                .push(Block::Paragraph(paragraph.clone()).into());
            let fallback_patch = DocumentPatch::BlockRange {
                container: BlockContainerPath::default(),
                sibling_index,
                before: Vec::new(),
                after: vec![Arc::new(Block::Paragraph(paragraph))],
            };
            plan.patch = DocumentPatch::Compound(vec![plan.patch, fallback_patch]);
            candidate_document
                .validate()
                .map_err(|error| EditError::InvalidDocument(error.to_string()))?;
            candidate_paragraph_index = build_paragraph_index(&candidate_document.body);
            caret_result =
                self.paste_caret_position(&candidate_document, &candidate_paragraph_index, &hint);
        }
        let (caret, host_caret_position) = caret_result?;

        let before_state = self.capture_paste_before_state();
        self.document = candidate_document.into();
        self.install_paragraph_topology(candidate_paragraph_index);
        self.structure_index =
            std::sync::Arc::new(caret_structure::StructureIndex::build(&self.document));
        let affinity = match caret.affinity {
            Affinity::Upstream => crate::VisualAffinity::Upstream,
            Affinity::Downstream => crate::VisualAffinity::Downstream,
        };
        self.selection = Selection {
            anchor: caret.clone(),
            focus: caret,
        };
        self.selection_visual_affinity = affinity;
        self.selection_anchor_visual_affinity = affinity;
        self.set_host_caret_position(host_caret_position);
        self.clear_structure_selection_state();
        self.clear_math_edit();
        self.pending_inline_style.clear();
        self.advance_history_merge_epoch();
        self.commit_document_edit(plan.patch, before_state, DocumentEditSnapshot::Body);
        Ok(Effect {
            document_changed: true,
            selection_changed: true,
            ..Effect::default()
        })
    }

    fn paste_target_boundaries(
        &self,
        preserve_text_cuts: bool,
    ) -> Result<(PasteBoundary, PasteBoundary), EditError> {
        if self.composition.is_some() {
            return Err(EditError::CompositionPending);
        }
        if self.command_line.is_some() {
            return Err(EditError::InvalidPosition);
        }
        if self.math_edit.is_some() {
            return Err(EditError::ClipboardHostMismatch);
        }
        if self.has_structure_selection() {
            let (start, end) = self.ordered_structure_selection()?;
            return Ok((
                self.paste_boundary(start, preserve_text_cuts)?,
                self.paste_boundary(end, preserve_text_cuts)?,
            ));
        }
        if let Some((block_id, direction)) = self.block_boundary_exit() {
            let start = DocumentRangeEndpoint::BlockEdge {
                block_id: block_id.clone(),
                side: direction,
            };
            let end = DocumentRangeEndpoint::BlockEdge {
                block_id,
                side: direction,
            };
            return Ok((
                self.paste_boundary(&start, preserve_text_cuts)?,
                self.paste_boundary(&end, preserve_text_cuts)?,
            ));
        }
        let anchor = self.selection.anchor.clone();
        let focus = self.selection.focus.clone();
        if anchor.story != focus.story {
            return Err(EditError::CrossParagraphSelection);
        }
        let (start, end) = self.ordered_text_range(&anchor, &focus)?;
        Ok((
            self.paste_boundary(&DocumentRangeEndpoint::Text(start), preserve_text_cuts)?,
            self.paste_boundary(&DocumentRangeEndpoint::Text(end), preserve_text_cuts)?,
        ))
    }

    fn paste_boundary(
        &self,
        endpoint: &DocumentRangeEndpoint,
        preserve_text_cuts: bool,
    ) -> Result<PasteBoundary, EditError> {
        match endpoint {
            DocumentRangeEndpoint::Text(position) => {
                let location = self
                    .paragraph_index
                    .get(&position.paragraph_id)
                    .cloned()
                    .ok_or(EditError::InvalidPosition)?;
                if location.story != position.story || location.is_title {
                    return Err(EditError::ClipboardHostMismatch);
                }
                let paragraph = paragraph_at_location(&self.document.body, &location)
                    .ok_or(EditError::InvalidPosition)?;
                let map = TextMap::new(paragraph)?;
                map.validate_pos(position)?;
                let length = map.text.len();
                let child_index = *location
                    .block_path
                    .last()
                    .ok_or(EditError::InvalidPosition)?;
                // 裁切片段可在段首或段尾与零长切口拼接，例如只复制了一个段落换行。
                if !preserve_text_cuts && position.offset == 0 {
                    Ok(PasteBoundary::AtIndex {
                        container: location.container,
                        index: child_index,
                    })
                } else if !preserve_text_cuts && position.offset >= length {
                    Ok(PasteBoundary::AtIndex {
                        container: location.container,
                        index: child_index + 1,
                    })
                } else {
                    Ok(PasteBoundary::InParagraph {
                        container: location.container,
                        child_index,
                        paragraph_id: position.paragraph_id.clone(),
                        offset: position.offset,
                    })
                }
            }
            DocumentRangeEndpoint::BlockEdge { block_id, side } => {
                let location = caret_structure::find_document_node(&self.document, block_id)
                    .ok_or(EditError::InvalidPosition)?;
                if !location.kind.is_range_block() {
                    return Err(EditError::ClipboardHostMismatch);
                }
                let index = location.sibling_index.ok_or(EditError::InvalidPosition)?;
                let index = match side {
                    Direction::Backward => index,
                    Direction::Forward => index + 1,
                };
                Ok(PasteBoundary::AtIndex {
                    container: location.container,
                    index,
                })
            }
            DocumentRangeEndpoint::InlineMathTree { .. }
            | DocumentRangeEndpoint::InlineMathText { .. } => Err(EditError::ClipboardHostMismatch),
        }
    }

    fn plan_block_paste(
        &self,
        fragment: Vec<Arc<Block>>,
        start: &PasteBoundary,
        end: &PasteBoundary,
        start_clipped: bool,
        end_clipped: bool,
    ) -> Result<BodyPastePlan, EditError> {
        let common = common_container_path(start.container(), end.container());
        let children = caret_structure::block_list_by_container(&self.document.body, &common)
            .ok_or(EditError::InvalidPosition)?;
        let mut planned = self.rebuild_at_level(
            children,
            &common,
            start,
            end,
            fragment,
            ClipFlags {
                start_clipped,
                end_clipped,
            },
        )?;
        if planned.caret.is_none() {
            planned.caret = fallback_caret(&mut planned.blocks)?;
        }
        let mut body = self.document.body.clone();
        let patch;
        if let [block] = children
            && let Block::Paragraph(original) = block.as_ref()
            && let Some(location) = self.paragraph_index.get(&original.id)
            && let Some((parent, index)) =
                crate::editing::paragraph_ops::alignment_block_slot(&self.document.body, location)
        {
            let original_siblings =
                caret_structure::block_list_by_container(&self.document.body, &parent)
                    .ok_or(EditError::InvalidPosition)?;
            let original_aligned = original_siblings
                .get(index)
                .ok_or(EditError::InvalidPosition)?;
            let siblings = caret_structure::block_list_by_container_mut(&mut body, &parent)
                .ok_or(EditError::InvalidPosition)?;
            let Some(Block::Environment(environment)) = siblings.get(index).map(Arc::as_ref) else {
                return Err(EditError::InvalidPosition);
            };
            let merged_suffix = end_clipped
                && matches!(end, PasteBoundary::InParagraph { paragraph_id, .. } if *paragraph_id == original.id);
            if let Some(index) =
                retain_aligned_paste_paragraph(&mut planned, original, merged_suffix)
            {
                // 其余粘贴块和拆出的后缀进入外层流。
                let block = &mut planned.blocks[index];
                let mut aligned = environment.clone();
                aligned.children[0] = Arc::clone(block);
                *block = Arc::new(Block::Environment(aligned));
            }
            patch = compact_block_range(
                &parent,
                index,
                std::slice::from_ref(original_aligned),
                &planned.blocks,
            );
            siblings.splice(index..=index, planned.blocks);
        } else {
            patch = compact_block_range(&common, 0, children, &planned.blocks);
            let target = caret_structure::block_list_by_container_mut(&mut body, &common)
                .ok_or(EditError::InvalidPosition)?;
            *target = planned.blocks;
        }
        Ok(BodyPastePlan {
            body,
            caret: planned.caret.ok_or(EditError::InvalidPosition)?,
            patch,
        })
    }

    fn rebuild_at_level(
        &self,
        children: &[Arc<Block>],
        level_container: &BlockContainerPath,
        start: &PasteBoundary,
        end: &PasteBoundary,
        fragment: Vec<Arc<Block>>,
        clipped: ClipFlags,
    ) -> Result<PlannedBlocks, EditError> {
        let ClipFlags {
            start_clipped,
            end_clipped,
        } = clipped;
        let start_local = self.resolve_local_boundary(children, level_container, start)?;
        let end_local = self.resolve_local_boundary(children, level_container, end)?;
        if let (
            LocalBoundary::InParagraph {
                child_index: start_child,
                offset: start_offset,
                paragraph: start_paragraph,
            },
            LocalBoundary::InParagraph {
                child_index: end_child,
                offset: end_offset,
                paragraph: end_paragraph,
            },
        ) = (&start_local, &end_local)
            && start_child == end_child
            && start_paragraph.id == end_paragraph.id
        {
            if start_offset > end_offset {
                return Err(EditError::InvalidPosition);
            }
            let (through_end, right) =
                split_inline_nodes(start_paragraph.inlines.clone(), *end_offset)?;
            let (left, _middle) = split_inline_nodes(through_end, *start_offset)?;
            let mut prefix_blocks = children[..*start_child].to_vec();
            let mut suffix_blocks = Vec::new();
            let keeps_prefix = !left.is_empty() || start_clipped;
            if keeps_prefix {
                let mut prefix = start_paragraph.clone();
                prefix.inlines = left;
                prefix_blocks.push(Arc::new(Block::Paragraph(prefix)));
            }
            if !right.is_empty() || end_clipped {
                let mut suffix = end_paragraph.clone();
                // 首段保留目标段落身份；同一段被切成两个独立段落时，后缀必须
                // 获得新身份，否则整文档校验会报重复节点 ID。
                if keeps_prefix {
                    suffix.id = NodeId::generate();
                }
                suffix.inlines = right;
                suffix_blocks.push(Arc::new(Block::Paragraph(suffix)));
            }
            suffix_blocks.extend(children[*end_child + 1..].iter().cloned());
            return self.splice_fragment(
                prefix_blocks,
                fragment,
                suffix_blocks,
                SpliceOptions {
                    start_merge_allowed: true,
                    end_merge_allowed: true,
                    start_clipped,
                    end_clipped,
                },
            );
        }

        let start_cut;
        let mut prefix_blocks = Vec::new();
        let mut start_merge = false;
        match start_local {
            LocalBoundary::AtIndex(index) => {
                start_cut = index;
                prefix_blocks.extend(children[..index].iter().cloned());
            }
            LocalBoundary::InParagraph {
                child_index,
                offset,
                paragraph,
            } => {
                start_cut = child_index;
                prefix_blocks.extend(children[..child_index].iter().cloned());
                let (left, _) = split_inline_nodes(paragraph.inlines.clone(), offset)?;
                if !left.is_empty() || start_clipped {
                    let mut prefix = paragraph;
                    prefix.inlines = left;
                    prefix_blocks.push(Arc::new(Block::Paragraph(prefix)));
                    start_merge = true;
                }
            }
            LocalBoundary::Deeper {
                child_index,
                boundary,
            } => {
                start_cut = child_index;
                prefix_blocks.extend(children[..child_index].iter().cloned());
                prefix_blocks.extend(self.rebuild_prefix_block(
                    &children[child_index],
                    level_container,
                    &boundary,
                )?);
            }
        }

        let end_cut;
        let end_after;
        let mut suffix_blocks = Vec::new();
        let mut end_merge = false;
        match end_local {
            LocalBoundary::AtIndex(index) => {
                end_cut = index;
                end_after = index;
            }
            LocalBoundary::InParagraph {
                child_index,
                offset,
                paragraph,
            } => {
                end_cut = child_index;
                end_after = child_index + 1;
                let (_, right) = split_inline_nodes(paragraph.inlines.clone(), offset)?;
                if !right.is_empty() || end_clipped {
                    let mut suffix = paragraph;
                    suffix.inlines = right;
                    suffix_blocks.push(Arc::new(Block::Paragraph(suffix)));
                    end_merge = true;
                }
            }
            LocalBoundary::Deeper {
                child_index,
                boundary,
            } => {
                end_cut = child_index;
                end_after = child_index + 1;
                suffix_blocks.extend(self.rebuild_suffix_block(
                    &children[child_index],
                    level_container,
                    &boundary,
                )?);
            }
        }
        if start_cut > end_cut {
            return Err(EditError::InvalidPosition);
        }
        if end_after <= children.len() {
            suffix_blocks.extend(children[end_after..].iter().cloned());
        }
        self.splice_fragment(
            prefix_blocks,
            fragment,
            suffix_blocks,
            SpliceOptions {
                start_merge_allowed: start_merge,
                end_merge_allowed: end_merge,
                start_clipped,
                end_clipped,
            },
        )
    }

    fn resolve_local_boundary(
        &self,
        children: &[Arc<Block>],
        level_container: &BlockContainerPath,
        boundary: &PasteBoundary,
    ) -> Result<LocalBoundary, EditError> {
        let boundary_container = boundary.container();
        if boundary_container == level_container {
            return match boundary {
                PasteBoundary::AtIndex { index, .. } => {
                    if *index > children.len() {
                        return Err(EditError::InvalidPosition);
                    }
                    Ok(LocalBoundary::AtIndex(*index))
                }
                PasteBoundary::InParagraph {
                    child_index,
                    paragraph_id,
                    offset,
                    ..
                } => {
                    let Some(Block::Paragraph(paragraph)) =
                        children.get(*child_index).map(Arc::as_ref)
                    else {
                        return Err(EditError::InvalidPosition);
                    };
                    if paragraph.id != *paragraph_id {
                        return Err(EditError::InvalidPosition);
                    }
                    let map = TextMap::new(paragraph)?;
                    if *offset > map.text.len() {
                        return Err(EditError::InvalidPosition);
                    }
                    Ok(LocalBoundary::InParagraph {
                        child_index: *child_index,
                        offset: *offset,
                        paragraph: paragraph.clone(),
                    })
                }
            };
        }
        if !container_is_prefix(level_container, boundary_container) {
            return Err(EditError::InvalidPosition);
        }
        let ContainerStep::Environment(child_id) =
            next_container_step(level_container, boundary_container)
                .ok_or(EditError::InvalidPosition)?
        else {
            return Err(EditError::InvalidPosition);
        };
        let child_index = children
            .iter()
            .position(|block| matches!(block.as_ref(), Block::Environment(environment) if environment.id == child_id))
            .ok_or(EditError::InvalidPosition)?;
        Ok(LocalBoundary::Deeper {
            child_index,
            boundary: boundary.clone(),
        })
    }

    fn rebuild_prefix_block(
        &self,
        block: &Block,
        parent_container: &BlockContainerPath,
        boundary: &PasteBoundary,
    ) -> Result<Vec<Arc<Block>>, EditError> {
        let Block::Environment(environment) = block else {
            return Err(EditError::InvalidPosition);
        };
        let mut child_level = parent_container.clone();
        child_level.push(ContainerStep::Environment(environment.id.clone()));
        let children =
            self.rebuild_prefix_children(&environment.children, &child_level, boundary)?;
        if children.is_empty() && environment.title.is_none() {
            return Ok(Vec::new());
        }
        let mut updated = environment.clone();
        updated.children = children;
        Ok(vec![Arc::new(Block::Environment(updated))])
    }

    fn rebuild_prefix_children(
        &self,
        children: &[Arc<Block>],
        level_container: &BlockContainerPath,
        boundary: &PasteBoundary,
    ) -> Result<Vec<Arc<Block>>, EditError> {
        match self.resolve_local_boundary(children, level_container, boundary)? {
            LocalBoundary::AtIndex(index) => Ok(children[..index].to_vec()),
            LocalBoundary::InParagraph {
                child_index,
                offset,
                paragraph,
            } => {
                let (left, _) = split_inline_nodes(paragraph.inlines.clone(), offset)?;
                let mut output = children[..child_index].to_vec();
                if !left.is_empty() {
                    let mut prefix = paragraph;
                    prefix.inlines = left;
                    output.push(Arc::new(Block::Paragraph(prefix)));
                }
                Ok(output)
            }
            LocalBoundary::Deeper {
                child_index,
                boundary,
            } => {
                let mut output = children[..child_index].to_vec();
                output.extend(self.rebuild_prefix_block(
                    &children[child_index],
                    level_container,
                    &boundary,
                )?);
                Ok(output)
            }
        }
    }

    fn rebuild_suffix_block(
        &self,
        block: &Block,
        parent_container: &BlockContainerPath,
        boundary: &PasteBoundary,
    ) -> Result<Vec<Arc<Block>>, EditError> {
        let Block::Environment(environment) = block else {
            return Err(EditError::InvalidPosition);
        };
        let mut child_level = parent_container.clone();
        child_level.push(ContainerStep::Environment(environment.id.clone()));
        let children =
            self.rebuild_suffix_children(&environment.children, &child_level, boundary)?;
        if children.is_empty() {
            return Ok(Vec::new());
        }
        let mut updated = environment.clone();
        updated.title = None;
        updated.children = children;
        Ok(vec![Arc::new(Block::Environment(updated))])
    }

    fn rebuild_suffix_children(
        &self,
        children: &[Arc<Block>],
        level_container: &BlockContainerPath,
        boundary: &PasteBoundary,
    ) -> Result<Vec<Arc<Block>>, EditError> {
        match self.resolve_local_boundary(children, level_container, boundary)? {
            LocalBoundary::AtIndex(index) => Ok(children[index..].to_vec()),
            LocalBoundary::InParagraph {
                child_index,
                offset,
                paragraph,
            } => {
                let (_, right) = split_inline_nodes(paragraph.inlines.clone(), offset)?;
                let mut output = Vec::new();
                if !right.is_empty() {
                    let mut suffix = paragraph;
                    suffix.inlines = right;
                    output.push(Arc::new(Block::Paragraph(suffix)));
                }
                output.extend(children[child_index + 1..].iter().cloned());
                Ok(output)
            }
            LocalBoundary::Deeper {
                child_index,
                boundary,
            } => {
                let mut output =
                    self.rebuild_suffix_block(&children[child_index], level_container, &boundary)?;
                output.extend(children[child_index + 1..].iter().cloned());
                Ok(output)
            }
        }
    }

    fn splice_fragment(
        &self,
        mut prefix: Vec<Arc<Block>>,
        mut fragment: Vec<Arc<Block>>,
        mut suffix: Vec<Arc<Block>>,
        options: SpliceOptions,
    ) -> Result<PlannedBlocks, EditError> {
        let SpliceOptions {
            start_merge_allowed,
            end_merge_allowed,
            start_clipped,
            end_clipped,
        } = options;
        if start_clipped && !matches!(fragment.first().map(Arc::as_ref), Some(Block::Paragraph(_)))
        {
            return Err(EditError::ClipboardHostMismatch);
        }
        if end_clipped && !matches!(fragment.last().map(Arc::as_ref), Some(Block::Paragraph(_))) {
            return Err(EditError::ClipboardHostMismatch);
        }
        let mut caret: Option<PasteCaretHint> = None;
        let mut end_merged = false;
        if start_clipped && start_merge_allowed {
            let Some(Block::Paragraph(prefix_paragraph)) = prefix.last_mut().map(Arc::make_mut)
            else {
                return Err(EditError::ClipboardHostMismatch);
            };
            let first = Arc::unwrap_or_clone(fragment.remove(0));
            let Block::Paragraph(first) = first else {
                return Err(EditError::ClipboardHostMismatch);
            };
            prefix_paragraph.inlines.extend(first.inlines);
            merge_text_flows(&mut prefix_paragraph.inlines);
            caret = Some(PasteCaretHint::Paragraph {
                paragraph_id: prefix_paragraph.id.clone(),
                offset: text_length_of_inlines(&prefix_paragraph.inlines)?,
            });
        }
        if end_clipped && end_merge_allowed {
            end_merged = true;
            if fragment.is_empty() {
                let Some(Block::Paragraph(prefix_paragraph)) = prefix.last_mut().map(Arc::make_mut)
                else {
                    return Err(EditError::ClipboardHostMismatch);
                };
                let Some(Block::Paragraph(suffix_paragraph)) = suffix.first().map(Arc::as_ref)
                else {
                    return Err(EditError::ClipboardHostMismatch);
                };
                let offset = text_length_of_inlines(&prefix_paragraph.inlines)?;
                prefix_paragraph
                    .inlines
                    .extend(suffix_paragraph.inlines.clone());
                merge_text_flows(&mut prefix_paragraph.inlines);
                suffix.remove(0);
                caret = Some(PasteCaretHint::Paragraph {
                    paragraph_id: prefix_paragraph.id.clone(),
                    offset,
                });
            } else {
                let Some(Block::Paragraph(fragment_paragraph)) =
                    fragment.last_mut().map(Arc::make_mut)
                else {
                    return Err(EditError::ClipboardHostMismatch);
                };
                let Some(Block::Paragraph(suffix_paragraph)) = suffix.first().map(Arc::as_ref)
                else {
                    return Err(EditError::ClipboardHostMismatch);
                };
                let offset = text_length_of_inlines(&fragment_paragraph.inlines)?;
                fragment_paragraph
                    .inlines
                    .extend(suffix_paragraph.inlines.clone());
                merge_text_flows(&mut fragment_paragraph.inlines);
                suffix.remove(0);
                caret = Some(PasteCaretHint::Paragraph {
                    paragraph_id: fragment_paragraph.id.clone(),
                    offset,
                });
            }
        }
        if matches!(
            fragment.last().map(Arc::as_ref),
            Some(Block::ExplicitBreak(_))
        ) {
            // 片段以页断结束时，caret 落到页断后的首个段落；没有后缀时落在前缀段尾。
            caret = first_paragraph_hint(&suffix)?
                .or(last_paragraph_hint(&prefix)?)
                .or(caret);
        } else if !fragment.is_empty() && !end_merged {
            // start 合并的 caret 在仍有后续块时必须让位给片段末尾；
            // end 合并已把后缀拼进片段末段，caret 应停留在插入接缝。
            caret = caret_hint_for_blocks(&fragment)?.or(caret);
        } else if caret.is_none() {
            caret = caret_hint_for_blocks(&fragment)?;
        }
        let mut blocks = prefix;
        blocks.extend(fragment);
        blocks.extend(suffix);
        Ok(PlannedBlocks { blocks, caret })
    }

    fn paste_caret_position(
        &self,
        document: &caret_doc::Document,
        paragraph_index: &crate::editing::paragraph_ops::ParagraphIndex,
        hint: &PasteCaretHint,
    ) -> Result<(Pos, Option<HostCaretPosition<Pos>>), EditError> {
        match hint {
            PasteCaretHint::Paragraph {
                paragraph_id,
                offset,
            } => {
                let location = paragraph_index
                    .get(paragraph_id)
                    .ok_or(EditError::InvalidPosition)?;
                let paragraph = paragraph_at_location(&document.body, location)
                    .ok_or(EditError::InvalidPosition)?;
                let map = TextMap::new(paragraph)?;
                let offset = map
                    .snap_to_grapheme_boundary((*offset).min(map.text.len()), Affinity::Downstream);
                let position = Pos {
                    story: location.story.clone(),
                    paragraph_id: paragraph_id.clone(),
                    offset,
                    affinity: Affinity::Downstream,
                };
                map.validate_pos(&position)?;
                Ok((position, None))
            }
            PasteCaretHint::Block { block_id } => {
                let block_path =
                    block_path_of(&document.body, block_id).ok_or(EditError::InvalidPosition)?;
                let target_is_table = caret_structure::find_document_node(document, block_id)
                    .is_some_and(|location| {
                        location.kind == caret_structure::DocumentNodeKind::Table
                    });
                let mut before: Option<(&ParagraphLocation, usize)> = None;
                let mut after: Option<(&ParagraphLocation, usize)> = None;
                for location in paragraph_index.values() {
                    if target_is_table
                        && location
                            .container
                            .table_cells()
                            .any(|cell| cell.table_id == *block_id)
                    {
                        continue;
                    }
                    if location.document_path.as_slice() < block_path.as_slice() {
                        let paragraph = paragraph_at_location(&document.body, location)
                            .ok_or(EditError::InvalidPosition)?;
                        let length = TextMap::new(paragraph)?.text.len();
                        if before.as_ref().is_none_or(|(current, _)| {
                            location.document_path > current.document_path
                        }) {
                            before = Some((location, length));
                        }
                    } else if location.document_path.as_slice() > block_path.as_slice()
                        && after.as_ref().is_none_or(|(current, _)| {
                            location.document_path < current.document_path
                        })
                    {
                        after = Some((location, 0));
                    }
                }
                if let Some((location, offset)) = before {
                    let paragraph = paragraph_at_location(&document.body, location)
                        .ok_or(EditError::InvalidPosition)?;
                    let map = TextMap::new(paragraph)?;
                    let position = Pos {
                        story: location.story.clone(),
                        paragraph_id: location.paragraph_id.clone(),
                        offset: map.snap_to_grapheme_boundary(offset, Affinity::Upstream),
                        affinity: Affinity::Upstream,
                    };
                    map.validate_pos(&position)?;
                    return Ok((
                        position,
                        Some(HostCaretPosition::After {
                            host_id: block_id.clone(),
                            kind: HostCaretKind::Block,
                        }),
                    ));
                }
                if let Some((location, offset)) = after {
                    let paragraph = paragraph_at_location(&document.body, location)
                        .ok_or(EditError::InvalidPosition)?;
                    let map = TextMap::new(paragraph)?;
                    let position = Pos {
                        story: location.story.clone(),
                        paragraph_id: location.paragraph_id.clone(),
                        offset,
                        affinity: Affinity::Downstream,
                    };
                    map.validate_pos(&position)?;
                    return Ok((
                        position,
                        Some(HostCaretPosition::Before {
                            host_id: block_id.clone(),
                            kind: HostCaretKind::Block,
                        }),
                    ));
                }
                Err(EditError::InvalidPosition)
            }
        }
    }
}

/// 入站片段的首尾裁切标记。
#[derive(Debug, Clone, Copy)]
struct ClipFlags {
    start_clipped: bool,
    end_clipped: bool,
}

/// 片段拼接时的目标侧合并许可与源侧裁切标记。
#[derive(Debug, Clone, Copy)]
struct SpliceOptions {
    start_merge_allowed: bool,
    end_merge_allowed: bool,
    start_clipped: bool,
    end_clipped: bool,
}

/// 规划后的块序列与折叠选区提示。
struct PlannedBlocks {
    blocks: Vec<Arc<Block>>,
    caret: Option<PasteCaretHint>,
}

fn retain_aligned_paste_paragraph(
    planned: &mut PlannedBlocks,
    original: &Paragraph,
    merged_suffix: bool,
) -> Option<usize> {
    if let Some(index) = planned.blocks.iter().position(
        |block| matches!(block.as_ref(), Block::Paragraph(paragraph) if paragraph.id == original.id),
    ) {
        return Some(index);
    }
    if !merged_suffix {
        return None;
    }
    let PasteCaretHint::Paragraph { paragraph_id, .. } = planned.caret.as_mut()? else {
        return None;
    };
    let index = planned.blocks.iter().position(
        |block| matches!(block.as_ref(), Block::Paragraph(paragraph) if paragraph.id == *paragraph_id),
    )?;
    let Block::Paragraph(joined) = Arc::make_mut(&mut planned.blocks[index]) else {
        return None;
    };
    // 末段裁切的边界会把原后缀并入片段末段。这一接缝仍属于原对齐段落。
    let mut retained = original.clone();
    retained.inlines = std::mem::take(&mut joined.inlines);
    *joined = retained;
    paragraph_id.clone_from(&original.id);
    Some(index)
}

fn first_paragraph_hint(blocks: &[Arc<Block>]) -> Result<Option<PasteCaretHint>, EditError> {
    for block in blocks {
        match block.as_ref() {
            Block::Paragraph(paragraph) => {
                return Ok(Some(PasteCaretHint::Paragraph {
                    paragraph_id: paragraph.id.clone(),
                    offset: 0,
                }));
            }
            Block::Environment(environment) => {
                if let Some(title) = &environment.title {
                    return Ok(Some(PasteCaretHint::Paragraph {
                        paragraph_id: title.id.clone(),
                        offset: 0,
                    }));
                }
                if let Some(result) = first_paragraph_hint(&environment.children)? {
                    return Ok(Some(result));
                }
            }
            Block::Equation(_)
            | Block::Align(_)
            | Block::Table(_)
            | Block::ExplicitBreak(_)
            | Block::Opaque(_) => {}
        }
    }
    Ok(None)
}

fn last_paragraph_hint(blocks: &[Arc<Block>]) -> Result<Option<PasteCaretHint>, EditError> {
    for block in blocks.iter().rev() {
        match block.as_ref() {
            Block::Paragraph(paragraph) => {
                return Ok(Some(PasteCaretHint::Paragraph {
                    paragraph_id: paragraph.id.clone(),
                    offset: inline_nodes_length(&paragraph.inlines)?,
                }));
            }
            Block::Environment(environment) => {
                if let Some(result) = last_paragraph_in_environment(environment)? {
                    return Ok(Some(PasteCaretHint::Paragraph {
                        paragraph_id: result.0,
                        offset: result.1,
                    }));
                }
            }
            Block::Equation(_)
            | Block::Align(_)
            | Block::Table(_)
            | Block::ExplicitBreak(_)
            | Block::Opaque(_) => {}
        }
    }
    Ok(None)
}

fn caret_hint_for_blocks(blocks: &[Arc<Block>]) -> Result<Option<PasteCaretHint>, EditError> {
    let Some(last) = blocks.last() else {
        return Ok(None);
    };
    let hint = match last.as_ref() {
        Block::Paragraph(paragraph) => Some(PasteCaretHint::Paragraph {
            paragraph_id: paragraph.id.clone(),
            offset: inline_nodes_length(&paragraph.inlines)?,
        }),
        Block::Environment(environment) => match last_paragraph_in_environment(environment)? {
            Some((paragraph, offset)) => Some(PasteCaretHint::Paragraph {
                paragraph_id: paragraph,
                offset,
            }),
            None => Some(PasteCaretHint::Block {
                block_id: environment.id.clone(),
            }),
        },
        Block::Equation(equation) => Some(PasteCaretHint::Block {
            block_id: equation.id.clone(),
        }),
        Block::Align(align) => Some(PasteCaretHint::Block {
            block_id: align.id.clone(),
        }),
        Block::Table(table) => Some(PasteCaretHint::Block {
            block_id: table.id.clone(),
        }),
        Block::ExplicitBreak(_) => None,
        Block::Opaque(_) => return Err(EditError::UnsupportedOpaqueContent),
    };
    Ok(hint)
}

fn fallback_caret(blocks: &mut Vec<Arc<Block>>) -> Result<Option<PasteCaretHint>, EditError> {
    let hint = caret_hint_for_blocks(blocks)?;
    if hint.is_some() {
        return Ok(hint);
    }
    let paragraph = Paragraph::empty(NodeId::generate());
    let id = paragraph.id.clone();
    blocks.push(Arc::new(Block::Paragraph(paragraph)));
    Ok(Some(PasteCaretHint::Paragraph {
        paragraph_id: id,
        offset: 0,
    }))
}

fn last_paragraph_in_environment(
    environment: &caret_doc::BlockEnvironment,
) -> Result<Option<(NodeId, usize)>, EditError> {
    for child in environment.children.iter().rev() {
        match &**child {
            Block::Paragraph(paragraph) => {
                return Ok(Some((
                    paragraph.id.clone(),
                    inline_nodes_length(&paragraph.inlines)?,
                )));
            }
            Block::Environment(inner) => {
                if let Some(result) = last_paragraph_in_environment(inner)? {
                    return Ok(Some(result));
                }
            }
            Block::Equation(_)
            | Block::Align(_)
            | Block::Table(_)
            | Block::ExplicitBreak(_)
            | Block::Opaque(_) => {}
        }
    }
    if let Some(title) = &environment.title {
        return Ok(Some((
            title.id.clone(),
            inline_nodes_length(&title.inlines)?,
        )));
    }
    Ok(None)
}

fn block_path_of(blocks: &[Arc<Block>], block_id: &NodeId) -> Option<Vec<usize>> {
    fn visit(blocks: &[Arc<Block>], path: &mut Vec<usize>, target: &NodeId) -> Option<Vec<usize>> {
        for (index, block) in blocks.iter().enumerate() {
            path.push(index);
            match block.as_ref() {
                Block::Environment(environment) => {
                    if &environment.id == target {
                        return Some(path.clone());
                    }
                    if let Some(found) = visit(&environment.children, path, target) {
                        return Some(found);
                    }
                }
                Block::Table(table) if &table.id == target => return Some(path.clone()),
                Block::Equation(equation) if &equation.id == target => return Some(path.clone()),
                Block::Align(align) if &align.id == target => return Some(path.clone()),
                _ => {}
            }
            path.pop();
        }
        None
    }
    visit(blocks, &mut Vec::new(), block_id)
}

fn container_is_prefix(prefix: &BlockContainerPath, path: &BlockContainerPath) -> bool {
    let mut current = path.clone();
    while &current != prefix {
        let Some(parent) = current.without_last() else {
            return false;
        };
        current = parent;
    }
    true
}

fn blocks_contain_table(blocks: &[Arc<Block>]) -> bool {
    blocks.iter().any(|block| match block.as_ref() {
        Block::Table(_) => true,
        Block::Environment(environment) => blocks_contain_table(&environment.children),
        Block::Paragraph(_)
        | Block::Equation(_)
        | Block::Align(_)
        | Block::ExplicitBreak(_)
        | Block::Opaque(_) => false,
    })
}

fn next_container_step(
    parent: &BlockContainerPath,
    child: &BlockContainerPath,
) -> Option<ContainerStep> {
    if parent == child || !container_is_prefix(parent, child) {
        return None;
    }
    let mut current = child.clone();
    loop {
        let previous = current.without_last()?;
        if &previous == parent {
            return current.last_step().cloned();
        }
        current = previous;
    }
}

fn common_container_path(
    left: &BlockContainerPath,
    right: &BlockContainerPath,
) -> BlockContainerPath {
    let mut common = left.clone();
    while !container_is_prefix(&common, right) {
        let Some(parent) = common.without_last() else {
            return BlockContainerPath::default();
        };
        common = parent;
    }
    common
}

/// 仅记录粘贴所在容器中实际变化的连续块范围。
fn compact_block_range(
    container: &BlockContainerPath,
    base_sibling_index: usize,
    before: &[Arc<Block>],
    after: &[Arc<Block>],
) -> DocumentPatch {
    let prefix = before
        .iter()
        .zip(after)
        .take_while(|(left, right)| left == right)
        .count();
    let before_remaining = before.len() - prefix;
    let after_remaining = after.len() - prefix;
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take(before_remaining.min(after_remaining))
        .take_while(|(left, right)| left == right)
        .count();
    let before_end = before.len() - suffix;
    let after_end = after.len() - suffix;
    DocumentPatch::BlockRange {
        container: container.clone(),
        sibling_index: base_sibling_index + prefix,
        before: before[prefix..before_end].to_vec(),
        after: after[prefix..after_end].to_vec(),
    }
}
