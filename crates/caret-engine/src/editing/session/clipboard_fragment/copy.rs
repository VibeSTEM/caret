//! 处理结构选区复制、片段裁切及剪贴板文本投影。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::ClipboardCopy;
use crate::editing::session::Session;
use crate::editing::text_map::{TextMap, split_inline_nodes};
use crate::editing::{EditError, Pos};
use caret_doc::{
    Align, Block, ClipboardFragment, ClipboardFragmentShape, MathTree, NodeId, Paragraph,
    ParagraphContent, ParagraphLineSpacing,
};
use caret_math::{MathFragment, MathInputKind, ParsedMath};

/// 一个复制单元：已按选区裁切的规范块。
struct CopyUnit {
    block: Block,
    clipped_start: bool,
    clipped_end: bool,
}

/// 复制遍历上下文；`start`/`end` 与段落序号描述同一文本范围。
struct CopyContext<'a> {
    start: Option<&'a Pos>,
    end: Option<&'a Pos>,
    start_ordinal: Option<usize>,
    end_ordinal: Option<usize>,
    environments: Vec<NodeId>,
    atomic_blocks: Vec<NodeId>,
    preserve_empty_text_edges: bool,
}

impl CopyContext<'_> {
    fn has_text_bounds(&self) -> bool {
        self.start.is_some() && self.end.is_some()
    }
}

impl Session {
    pub(super) fn copy_text_range(
        &self,
        anchor: &Pos,
        focus: &Pos,
    ) -> Result<Option<ClipboardCopy>, EditError> {
        if anchor == focus {
            return Ok(None);
        }
        if anchor.story != focus.story {
            return Err(EditError::CrossParagraphSelection);
        }
        let (start, end) = self.ordered_text_range(anchor, focus)?;
        if start.paragraph_id == end.paragraph_id {
            return self.copy_inline_range(&start, &end);
        }
        let start_ordinal = self
            .structure_index
            .paragraph_ordinal(&start.paragraph_id)
            .ok_or(EditError::InvalidPosition)?;
        let end_ordinal = self
            .structure_index
            .paragraph_ordinal(&end.paragraph_id)
            .ok_or(EditError::InvalidPosition)?;
        let (environments, atomic_blocks) = self.covered_block_nodes_for_text_pair(&start, &end)?;
        let preserve_empty_text_edges = environments.is_empty() && atomic_blocks.is_empty();
        let context = CopyContext {
            start: Some(&start),
            end: Some(&end),
            start_ordinal: Some(start_ordinal),
            end_ordinal: Some(end_ordinal),
            environments,
            atomic_blocks,
            preserve_empty_text_edges,
        };
        self.assemble_copy_units(&context)
    }

    pub(super) fn copy_structure_selection(&self) -> Result<Option<ClipboardCopy>, EditError> {
        let (environments, atomic_blocks) = self.structure_range_block_nodes()?;
        if environments.is_empty() && atomic_blocks.is_empty() {
            return Err(EditError::ClipboardHostMismatch);
        }
        let text_bounds = self.usable_structure_text_bounds()?;
        let (start, end, start_ordinal, end_ordinal) = match &text_bounds {
            Some((start, end, start_ordinal, end_ordinal)) => (
                Some(start.clone()),
                Some(end.clone()),
                Some(*start_ordinal),
                Some(*end_ordinal),
            ),
            None => (None, None, None, None),
        };
        let context = CopyContext {
            start: start.as_ref(),
            end: end.as_ref(),
            start_ordinal,
            end_ordinal,
            environments,
            atomic_blocks,
            preserve_empty_text_edges: false,
        };
        self.assemble_copy_units(&context)
    }

    fn copy_inline_range(
        &self,
        start: &Pos,
        end: &Pos,
    ) -> Result<Option<ClipboardCopy>, EditError> {
        let paragraph = self.paragraph_for(start)?.clone();
        let map = TextMap::new(&paragraph)?;
        map.validate_pos(start)?;
        map.validate_pos(end)?;
        let start_offset = start.offset.min(end.offset);
        let end_offset = start.offset.max(end.offset);
        if start_offset == end_offset {
            return Ok(None);
        }
        let (through_end, _) = split_inline_nodes(paragraph.inlines.clone(), end_offset)?;
        let (_, content) = split_inline_nodes(through_end, start_offset)?;
        let mut clipped = paragraph;
        clipped.inlines = content;
        validate_copy_paragraph(&clipped)?;
        let plain_text = paragraph_clipboard_text(&clipped)?;
        Ok(Some(ClipboardCopy {
            fragment: ClipboardFragment {
                shape: ClipboardFragmentShape::Inline,
                start_clipped: start_offset > 0,
                end_clipped: end_offset < map.text.len(),
                blocks: vec![Block::Paragraph(clipped)],
            },
            plain_text,
        }))
    }

    fn assemble_copy_units(
        &self,
        context: &CopyContext<'_>,
    ) -> Result<Option<ClipboardCopy>, EditError> {
        let units = self.collect_copy_units(&self.document.body, &mut Vec::new(), context)?;
        if units.is_empty() {
            return Ok(None);
        }
        let start_clipped = units.first().is_some_and(|unit| unit.clipped_start);
        let end_clipped = units.last().is_some_and(|unit| unit.clipped_end);
        let same_paragraph = context
            .start_ordinal
            .zip(context.end_ordinal)
            .is_some_and(|(start, end)| start == end);
        if units.len() == 1
            && same_paragraph
            && let Block::Paragraph(paragraph) = &units[0].block
        {
            if paragraph.inlines.is_empty() {
                return Ok(None);
            }
            let plain_text = paragraph_clipboard_text(paragraph)?;
            return Ok(Some(ClipboardCopy {
                fragment: ClipboardFragment {
                    shape: ClipboardFragmentShape::Inline,
                    start_clipped,
                    end_clipped,
                    blocks: vec![Block::Paragraph(paragraph.clone())],
                },
                plain_text,
            }));
        }
        let mut blocks = Vec::with_capacity(units.len());
        for unit in units {
            blocks.push(unit.block);
        }
        let mut lines = Vec::with_capacity(blocks.len());
        for block in &blocks {
            lines.push(block_clipboard_text(block)?);
        }
        Ok(Some(ClipboardCopy {
            fragment: ClipboardFragment {
                shape: ClipboardFragmentShape::Blocks,
                start_clipped,
                end_clipped,
                blocks,
            },
            plain_text: lines.join("\n"),
        }))
    }

    /// 判断是否要遍历表格单元格，提取范围内的部分内容。
    fn table_intersects_copy_range(
        &self,
        table_id: &NodeId,
        context: &CopyContext<'_>,
    ) -> Result<bool, EditError> {
        let (Some(start), Some(end)) = (context.start_ordinal, context.end_ordinal) else {
            return Ok(true);
        };
        let Some(entry) = self.structure_index.get(table_id) else {
            return Ok(true);
        };
        let range = &entry.range.paragraph_ordinals;
        if range.start == range.end {
            let (Some(start_position), Some(end_position)) = (context.start, context.end) else {
                return Ok(true);
            };
            let before_start = caret_structure::compare_document_node_edges(
                &self.document,
                table_id,
                caret_structure::DocumentNodeEdge::After,
                &start_position.paragraph_id,
                caret_structure::DocumentNodeEdge::Before,
            );
            let table_before_start = matches!(
                before_start,
                Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)
            );
            let after_end = caret_structure::compare_document_node_edges(
                &self.document,
                table_id,
                caret_structure::DocumentNodeEdge::Before,
                &end_position.paragraph_id,
                caret_structure::DocumentNodeEdge::After,
            );
            let table_after_end = matches!(
                after_end,
                Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
            );
            Ok(!(table_before_start || table_after_end))
        } else {
            Ok(range.start <= end && range.end > start)
        }
    }

    fn collect_copy_units(
        &self,
        blocks: &[Block],
        path: &mut Vec<usize>,
        context: &CopyContext<'_>,
    ) -> Result<Vec<CopyUnit>, EditError> {
        let mut units = Vec::new();
        for (index, block) in blocks.iter().enumerate() {
            path.push(index);
            match block {
                Block::Table(table) => {
                    if context.atomic_blocks.contains(&table.id) {
                        validate_copy_block(block)?;
                        units.push(CopyUnit {
                            block: block.clone(),
                            clipped_start: false,
                            clipped_end: false,
                        });
                    } else if self.table_intersects_copy_range(&table.id, context)? {
                        for (row_index, row) in table.rows.iter().enumerate() {
                            path.push(row_index + 1);
                            for (cell_index, cell) in row.cells.iter().enumerate() {
                                path.push(cell_index + 1);
                                units.extend(self.collect_copy_units(
                                    &cell.blocks,
                                    path,
                                    context,
                                )?);
                                path.pop();
                            }
                            path.pop();
                        }
                    }
                }
                Block::Paragraph(paragraph) => {
                    if let Some(unit) = self.copy_paragraph_unit(paragraph, context)? {
                        units.push(unit);
                    }
                }
                Block::Environment(environment) => {
                    if context.environments.contains(&environment.id) {
                        validate_copy_block(block)?;
                        units.push(CopyUnit {
                            block: block.clone(),
                            clipped_start: false,
                            clipped_end: false,
                        });
                    } else {
                        if let Some(title) = &environment.title
                            && let Some(unit) = self.copy_paragraph_unit(title, context)?
                        {
                            units.push(unit);
                        }
                        units.extend(self.collect_copy_units(
                            &environment.children,
                            path,
                            context,
                        )?);
                    }
                }
                Block::Equation(_) | Block::Align(_) => {
                    if self.block_selected_for_copy(block, path, context)? {
                        validate_copy_block(block)?;
                        units.push(CopyUnit {
                            block: block.clone(),
                            clipped_start: false,
                            clipped_end: false,
                        });
                    }
                }
                Block::ExplicitBreak(_) => {
                    if self.block_path_strictly_inside(path, context)? {
                        validate_copy_block(block)?;
                        units.push(CopyUnit {
                            block: block.clone(),
                            clipped_start: false,
                            clipped_end: false,
                        });
                    }
                }
                Block::Opaque(_) => {
                    // 没有文本切口时无法按段落路径判定匿名块是否在范围中。
                    if !context.has_text_bounds()
                        || self.block_path_strictly_inside(path, context)?
                    {
                        return Err(EditError::UnsupportedOpaqueContent);
                    }
                }
            }
            path.pop();
        }
        Ok(units)
    }

    fn copy_paragraph_unit(
        &self,
        paragraph: &Paragraph,
        context: &CopyContext<'_>,
    ) -> Result<Option<CopyUnit>, EditError> {
        if !context.has_text_bounds() {
            return Ok(None);
        }
        let Some(start) = context.start else {
            return Ok(None);
        };
        let Some(end) = context.end else {
            return Ok(None);
        };
        let Some(start_ordinal) = context.start_ordinal else {
            return Ok(None);
        };
        let Some(end_ordinal) = context.end_ordinal else {
            return Ok(None);
        };
        let ordinal = self
            .structure_index
            .paragraph_ordinal(&paragraph.id)
            .ok_or(EditError::InvalidPosition)?;
        if ordinal < start_ordinal || ordinal > end_ordinal {
            return Ok(None);
        }
        let map = TextMap::new(paragraph)?;
        let text_len = map.text.len();
        let start_offset = if ordinal == start_ordinal {
            start.offset
        } else {
            0
        };
        let end_offset = if ordinal == end_ordinal {
            end.offset
        } else {
            text_len
        };
        if !context.preserve_empty_text_edges
            && start_ordinal != end_ordinal
            && ((ordinal == start_ordinal && start_offset >= text_len)
                || (ordinal == end_ordinal && end_offset == 0))
        {
            return Ok(None);
        }
        let end_offset = end_offset.min(text_len);
        let start_offset = start_offset.min(end_offset);
        if start_offset == 0 && end_offset == text_len {
            validate_copy_paragraph(paragraph)?;
            return Ok(Some(CopyUnit {
                block: Block::Paragraph(paragraph.clone()),
                clipped_start: context.preserve_empty_text_edges
                    && text_len == 0
                    && ordinal == start_ordinal
                    && ordinal != end_ordinal,
                clipped_end: context.preserve_empty_text_edges
                    && text_len == 0
                    && ordinal == end_ordinal
                    && ordinal != start_ordinal,
            }));
        }
        let (through_end, _) = split_inline_nodes(paragraph.inlines.clone(), end_offset)?;
        let (_, content) = split_inline_nodes(through_end, start_offset)?;
        let mut clipped = paragraph.clone();
        clipped.inlines = content;
        validate_copy_paragraph(&clipped)?;
        Ok(Some(CopyUnit {
            block: Block::Paragraph(clipped),
            clipped_start: start_offset > 0,
            clipped_end: end_offset < text_len,
        }))
    }

    fn block_selected_for_copy(
        &self,
        block: &Block,
        path: &[usize],
        context: &CopyContext<'_>,
    ) -> Result<bool, EditError> {
        let block_id = match block {
            Block::Equation(equation) => &equation.id,
            Block::Align(align) => &align.id,
            _ => return Ok(false),
        };
        if context.atomic_blocks.contains(block_id) {
            return Ok(true);
        }
        self.block_path_strictly_inside(path, context)
    }

    fn block_path_strictly_inside(
        &self,
        path: &[usize],
        context: &CopyContext<'_>,
    ) -> Result<bool, EditError> {
        let (Some(start), Some(end)) = (context.start, context.end) else {
            return Ok(false);
        };
        let start_location = self
            .paragraph_index
            .get(&start.paragraph_id)
            .ok_or(EditError::InvalidPosition)?;
        let end_location = self
            .paragraph_index
            .get(&end.paragraph_id)
            .ok_or(EditError::InvalidPosition)?;
        Ok(path > start_location.document_path.as_slice()
            && path < end_location.document_path.as_slice())
    }
}

fn clipboard_math_loss(error: caret_math::MathFragmentError) -> EditError {
    EditError::ClipboardMathLoss(error.to_string())
}

fn checked_tex(math: &MathTree, kind: MathInputKind) -> Result<String, EditError> {
    let fragment = MathFragment::from_math(kind, ParsedMath::Tree(math.clone()))
        .map_err(clipboard_math_loss)?;
    let tex = fragment.to_tex().map_err(clipboard_math_loss)?;
    Ok(caret_math::wrap_tex(&tex, kind))
}

fn checked_align_tex(align: &Align) -> Result<String, EditError> {
    let fragment = MathFragment::from_math(MathInputKind::Align, ParsedMath::Align(align.clone()))
        .map_err(clipboard_math_loss)?;
    let tex = fragment.to_tex().map_err(clipboard_math_loss)?;
    Ok(caret_math::wrap_tex(&tex, MathInputKind::Align))
}

fn ensure_empty_extra(
    extra: &std::collections::BTreeMap<String, serde_json::Value>,
) -> Result<(), EditError> {
    if extra.is_empty() {
        Ok(())
    } else {
        Err(EditError::UnsupportedOpaqueContent)
    }
}

pub(super) fn validate_copy_paragraph(paragraph: &Paragraph) -> Result<(), EditError> {
    ensure_empty_extra(&paragraph.extra)?;
    if let Some(layout) = &paragraph.layout {
        ensure_empty_extra(&layout.extra)?;
        if let Some(line_spacing) = &layout.line_spacing {
            let extra = match line_spacing {
                ParagraphLineSpacing::Natural { extra }
                | ParagraphLineSpacing::Multiple { extra, .. }
                | ParagraphLineSpacing::AtLeast { extra, .. }
                | ParagraphLineSpacing::Exactly { extra, .. } => extra,
            };
            ensure_empty_extra(extra)?;
        }
    }
    validate_copy_inlines(&paragraph.inlines)
}

fn validate_copy_inlines(inlines: &[ParagraphContent]) -> Result<(), EditError> {
    for content in inlines {
        match content {
            ParagraphContent::Text(flow) => {
                ensure_empty_extra(&flow.extra)?;
                for run in &flow.runs {
                    ensure_empty_extra(&run.extra)?;
                }
            }
            ParagraphContent::Environment(environment) => {
                ensure_empty_extra(&environment.extra)?;
                validate_copy_inlines(&environment.children)?;
            }
            ParagraphContent::SoftBreak(soft_break) => {
                ensure_empty_extra(&soft_break.extra)?;
            }
            ParagraphContent::Math(math) => {
                if !math.extra.is_empty() {
                    return Err(EditError::ClipboardMathLoss(
                        "inline math has unknown extension fields".to_owned(),
                    ));
                }
            }
            ParagraphContent::Opaque(_) => return Err(EditError::UnsupportedOpaqueContent),
        }
    }
    Ok(())
}

pub(super) fn validate_copy_block(block: &Block) -> Result<(), EditError> {
    match block {
        Block::Paragraph(paragraph) => validate_copy_paragraph(paragraph),
        Block::Environment(environment) => {
            ensure_empty_extra(&environment.extra)?;
            if let Some(title) = &environment.title {
                validate_copy_paragraph(title)?;
            }
            for child in &environment.children {
                validate_copy_block(child)?;
            }
            Ok(())
        }
        Block::Equation(equation) => {
            if !equation.extra.is_empty() {
                return Err(EditError::ClipboardMathLoss(
                    "equation has unknown extension fields".to_owned(),
                ));
            }
            Ok(())
        }
        Block::Align(align) => {
            if !align.extra.is_empty() {
                return Err(EditError::ClipboardMathLoss(
                    "align has unknown extension fields".to_owned(),
                ));
            }
            Ok(())
        }
        Block::Table(table) => {
            for row in &table.rows {
                for cell in &row.cells {
                    for child in &cell.blocks {
                        validate_copy_block(child)?;
                    }
                }
            }
            Ok(())
        }
        Block::ExplicitBreak(explicit_break) => ensure_empty_extra(&explicit_break.extra),
        Block::Opaque(_) => Err(EditError::UnsupportedOpaqueContent),
    }
}

fn paragraph_clipboard_text(paragraph: &Paragraph) -> Result<String, EditError> {
    let mut text = String::new();
    push_inline_clipboard_text(&paragraph.inlines, &mut text)?;
    Ok(text)
}

fn push_inline_clipboard_text(
    inlines: &[ParagraphContent],
    text: &mut String,
) -> Result<(), EditError> {
    for content in inlines {
        match content {
            ParagraphContent::Text(flow) => {
                for run in &flow.runs {
                    text.push_str(&run.text);
                }
            }
            ParagraphContent::Environment(environment) => {
                push_inline_clipboard_text(&environment.children, text)?;
            }
            ParagraphContent::SoftBreak(_) => text.push('\n'),
            ParagraphContent::Math(math) => {
                let tex = checked_tex(&math.math_tree, MathInputKind::Inline)?;
                text.push_str(&tex);
            }
            ParagraphContent::Opaque(_) => return Err(EditError::UnsupportedOpaqueContent),
        }
    }
    Ok(())
}

fn block_clipboard_text(block: &Block) -> Result<String, EditError> {
    match block {
        Block::Paragraph(paragraph) => paragraph_clipboard_text(paragraph),
        Block::Equation(equation) => checked_tex(&equation.math_tree, MathInputKind::Equation),
        Block::Align(align) => checked_align_tex(align),
        Block::Environment(environment) => {
            ensure_empty_extra(&environment.extra)?;
            let mut parts = Vec::new();
            if let Some(title) = &environment.title {
                parts.push(paragraph_clipboard_text(title)?);
            }
            for child in &environment.children {
                parts.push(block_clipboard_text(child)?);
            }
            Ok(parts.join("\n"))
        }
        Block::Table(table) => {
            let mut rows = Vec::with_capacity(table.rows.len());
            for row in &table.rows {
                let mut cells = Vec::with_capacity(row.cells.len());
                for cell in &row.cells {
                    let mut blocks = Vec::with_capacity(cell.blocks.len());
                    for block in &cell.blocks {
                        blocks.push(block_clipboard_text(block)?);
                    }
                    cells.push(blocks.join("\n"));
                }
                rows.push(cells.join("\t"));
            }
            Ok(rows.join("\n"))
        }
        Block::ExplicitBreak(_) => Ok(String::new()),
        Block::Opaque(_) => Err(EditError::UnsupportedOpaqueContent),
    }
}
