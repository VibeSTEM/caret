//! 表格布局测量、分页展开与单元格内容放置。
//!
//! 表格的纯几何装配在 `caret-layout`；本模块负责把文档单元格内容测量成
//! 行/列输入、在引擎快照中登记网格几何，并把分页片段展开为单元格段落的
//! 同一份页面行放置。新增单元格块类型时扩展此处的测量分支，而不是在
//! engine 其他位置复制表格逻辑。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::produce::{
    DocumentLayoutService, MathLayoutContext, ParagraphShapingRequest, ParagraphShapingSettings,
    math_block_host_metrics, measure_math_block,
};
use super::{
    Block, CaretLineLocation, Document, DocumentLayoutError, DocumentLayoutSnapshot, FontCatalog,
    LaidOutParagraph, MathBlockSource, NodeId, PageLayoutSnapshot, Paragraph,
    ResolvedParagraphStyle, StoryId, TableMathPlacement,
};
use caret_structure::{BlockContainerPath, ContainerStep, TableCellPath};

/// 一次表格布局中已测量的单元格段落索引与网格几何。
pub(super) struct ShapedTable {
    pub(super) table_id: NodeId,
    pub(super) grid: std::sync::Arc<caret_layout::TableGridLayout>,
    pub(super) rows: Vec<ShapedTableRow>,
    pub(super) space_before_pt: f32,
    pub(super) space_after_pt: f32,
}

pub(super) struct ShapedTableRow {
    pub(super) cells: Vec<ShapedTableCell>,
}

/// 单元格内块的测量顺序；与网格块的放置索引一一对应。
pub(super) enum ShapedCellBlock {
    Paragraph(usize),
    Math(usize),
}

pub(super) type ShapedParagraphs = (
    Vec<LaidOutParagraph>,
    Vec<ResolvedParagraphStyle>,
    Vec<ShapedTable>,
);

pub(super) struct ShapedTableCell {
    pub(super) cell_id: NodeId,
    /// 与单元格块序列等长的内容引用；段落/公式按文档顺序排列。
    pub(super) blocks: Vec<ShapedCellBlock>,
    /// 指向本次布局 `paragraphs` 向量的索引。
    paragraphs: Vec<usize>,
    pub(super) math_blocks: Vec<ShapedCellMathBlock>,
}

impl ShapedTableCell {
    /// 表格段落并入全局段落序列后，局部段落下标统一平移到全局基址。
    pub(super) fn shift_paragraph_indices(&mut self, base: usize) {
        for index in &mut self.paragraphs {
            *index += base;
        }
    }
}

pub(super) struct ShapedCellMathBlock {
    pub(super) math_id: NodeId,
    pub(super) source: super::MathBlockSource,
    pub(super) layout: std::sync::Arc<caret_math::layout::MathLayout>,
    pub(super) text_layouts: std::collections::HashMap<u64, super::MathTextSidecar>,
    pub(super) baseline_pt: f64,
    pub(super) caret_height_pt: f64,
    pub(super) x_offset_pt: f32,
}

pub(super) struct TableShapingRequest<'a> {
    pub(super) document: &'a Document,
    pub(super) table: &'a caret_doc::Table,
    pub(super) container: &'a BlockContainerPath,
    pub(super) inherited_alignment: Option<caret_doc::BlockAlignment>,
    pub(super) space_before_pt: f32,
    pub(super) space_after_pt: f32,
    pub(super) reuse: Option<(&'a DocumentLayoutSnapshot, Option<&'a NodeId>)>,
    pub(super) settings: &'a ParagraphShapingSettings<'a>,
}

fn math_id_for_source(source: &MathBlockSource) -> NodeId {
    match source {
        MathBlockSource::Equation(equation) => equation.id.clone(),
        MathBlockSource::Align(align) => align.id.clone(),
    }
}

/// 单元格内按文档顺序展开的布局项；环境标题/正文与公式共享同一测量顺序。
enum CellLayoutItem<'a> {
    Paragraph {
        paragraph: &'a Paragraph,
        story: StoryId,
        container: BlockContainerPath,
        inherited_alignment: Option<caret_doc::BlockAlignment>,
    },
    Math(MathBlockSource),
}

fn flatten_cell_layout_blocks<'a>(
    blocks: &'a [Block],
    container: &BlockContainerPath,
    cell_story: &StoryId,
    inherited_alignment: Option<caret_doc::BlockAlignment>,
    output: &mut Vec<CellLayoutItem<'a>>,
) -> Result<(), DocumentLayoutError> {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => output.push(CellLayoutItem::Paragraph {
                paragraph,
                story: cell_story.clone(),
                container: container.clone(),
                inherited_alignment,
            }),
            Block::Equation(equation) => {
                output.push(CellLayoutItem::Math(MathBlockSource::Equation(
                    equation.clone(),
                )));
            }
            Block::Align(align) => {
                output.push(CellLayoutItem::Math(MathBlockSource::Align(align.clone())));
            }
            Block::Environment(environment) => {
                let inherited_alignment = environment.alignment.or(inherited_alignment);
                let mut child_container = container.clone();
                child_container.push(ContainerStep::Environment(environment.id.clone()));
                if let Some(title) = &environment.title {
                    output.push(CellLayoutItem::Paragraph {
                        paragraph: title,
                        story: StoryId::EnvironmentTitle(environment.id.clone()),
                        container: child_container.clone(),
                        inherited_alignment,
                    });
                }
                flatten_cell_layout_blocks(
                    &environment.children,
                    &child_container,
                    cell_story,
                    inherited_alignment,
                    output,
                )?;
            }
            Block::Table(_) | Block::ExplicitBreak(_) | Block::Opaque(_) => {
                // 嵌套表/单元格内分页符随后续切片接入；当前显式拒绝。
                return Err(DocumentLayoutError::UnsupportedContent);
            }
        }
    }
    Ok(())
}

fn resolved_axis_alignments(
    table: &caret_doc::Table,
    axis: caret_doc::TableAlignmentAxis,
    count: usize,
) -> Vec<Option<caret_doc::BlockAlignment>> {
    let mut alignments = vec![None; count];
    for range in table
        .alignment_ranges
        .iter()
        .filter(|range| range.axis == axis)
    {
        let start = range.start.min(count);
        let end = range.end.min(count);
        for alignment in alignments.get_mut(start..end).into_iter().flatten() {
            *alignment = Some(range.alignment);
        }
    }
    alignments
}

impl DocumentLayoutService {
    pub(super) fn shape_table(
        &mut self,
        catalog: &mut FontCatalog,
        request: TableShapingRequest<'_>,
    ) -> Result<ShapedParagraphs, DocumentLayoutError> {
        let TableShapingRequest {
            document,
            table,
            container,
            inherited_alignment,
            space_before_pt,
            space_after_pt,
            reuse,
            settings,
        } = request;
        let column_count = table.rows.first().map_or(0, |row| row.cells.len());
        if column_count == 0 {
            return Err(DocumentLayoutError::UnsupportedContent);
        }
        let line_grid_metrics = self.resolve_line_grid_metrics(
            catalog,
            settings.text_settings,
            settings.base_style,
            settings.text_settings.default_language(),
        )?;
        let options = caret_layout::TableLayoutOptions::text_defaults(
            f64::from(settings.content_width_pt),
            column_count,
            f64::from(line_grid_metrics.ascent_pt),
            f64::from(line_grid_metrics.descent_pt),
        );
        let column_width_pt = caret_layout::table_column_width_pt(&options)
            .map_err(|error| DocumentLayoutError::Pagination(error.to_string()))?;
        let default_style = caret_layout::resolve_paragraph_style(&document.global_settings, None)
            .map_err(|error| DocumentLayoutError::Paragraph(error.to_string()))?;
        let default_caret_metrics = caret_layout::calculate_line_metrics_with_grid(
            line_grid_metrics,
            &[],
            &[],
            default_style.line_spacing,
        )
        .map_err(|error| DocumentLayoutError::Paragraph(error.to_string()))?;
        let table_id = table.id.clone();
        let row_alignments =
            resolved_axis_alignments(table, caret_doc::TableAlignmentAxis::Row, table.rows.len());
        let column_alignments =
            resolved_axis_alignments(table, caret_doc::TableAlignmentAxis::Column, column_count);
        let mut paragraphs = Vec::new();
        let mut styles = Vec::new();
        let mut measured_rows = Vec::with_capacity(table.rows.len());
        let mut shaped_rows = Vec::with_capacity(table.rows.len());
        for (row_index, row) in table.rows.iter().enumerate() {
            let row_alignment = row_alignments.get(row_index).copied().flatten();
            let mut measured_cells = Vec::with_capacity(row.cells.len());
            let mut shaped_cells = Vec::with_capacity(row.cells.len());
            for (cell_index, cell) in row.cells.iter().enumerate() {
                let inherited_cell_alignment = cell
                    .alignment
                    .or(row_alignment)
                    .or_else(|| column_alignments.get(cell_index).copied().flatten())
                    .or(inherited_alignment);
                let story = StoryId::TableCell {
                    table_id: table_id.clone(),
                    row_id: row.id.clone(),
                    cell_id: cell.id.clone(),
                };
                let mut cell_container = container.clone();
                cell_container.push(ContainerStep::TableCell(TableCellPath::new(
                    table_id.clone(),
                    row.id.clone(),
                    cell.id.clone(),
                    shaped_rows.len(),
                    cell_index,
                )));
                let mut cell_paragraphs = Vec::new();
                let mut measured_blocks = Vec::new();
                let mut math_blocks = Vec::new();
                let mut cell_blocks = Vec::new();
                let mut layout_items = Vec::new();
                flatten_cell_layout_blocks(
                    &cell.blocks,
                    &cell_container,
                    &story,
                    inherited_cell_alignment,
                    &mut layout_items,
                )?;
                for item in layout_items {
                    match item {
                        CellLayoutItem::Math(source) => {
                            let (layout, text_layouts, host_metrics) = {
                                let mut math_context = MathLayoutContext {
                                    engine: self.math_layout_engine.as_ref(),
                                    catalog,
                                    settings: settings.text_settings,
                                    base_style: settings.base_style,
                                    text_layouter: &mut self.layouter,
                                    font_size_centipoints: settings
                                        .base_style
                                        .font_size_centipoints,
                                    content_width_pt: column_width_pt as f32,
                                    line_grid_metrics,
                                    line_spacing: default_style.line_spacing,
                                    space_before_pt: default_style.space_before_pt,
                                    space_after_pt: default_style.space_after_pt,
                                    caret_metrics: default_caret_metrics,
                                };
                                let (layout, text_layouts) = measure_math_block(
                                    &source,
                                    &mut math_context,
                                    reuse.map(|(previous, _)| previous),
                                )?;
                                let host_metrics =
                                    math_block_host_metrics(&source, &layout, &math_context)?;
                                (layout, text_layouts, host_metrics)
                            };
                            let x_offset_pt = caret_layout::alignment_points_offset_pt(
                                column_width_pt,
                                layout.width,
                            ) as f32;
                            math_blocks.push(ShapedCellMathBlock {
                                math_id: math_id_for_source(&source),
                                source,
                                x_offset_pt,
                                layout,
                                text_layouts,
                                baseline_pt: f64::from(host_metrics.baseline_pt),
                                caret_height_pt: f64::from(default_caret_metrics.height_pt),
                            });
                            cell_blocks.push(ShapedCellBlock::Math(math_blocks.len() - 1));
                            measured_blocks.push(caret_layout::MeasuredCellBlock {
                                height_pt: f64::from(host_metrics.height_pt),
                                first_baseline_pt: f64::from(host_metrics.baseline_pt),
                                space_before_pt: f64::from(default_style.space_before_pt),
                                space_after_pt: f64::from(default_style.space_after_pt),
                            });
                        }
                        CellLayoutItem::Paragraph {
                            paragraph,
                            story: paragraph_story,
                            container: paragraph_container,
                            inherited_alignment,
                        } => {
                            let (laid_out, style) = self.shape_paragraph(
                                catalog,
                                ParagraphShapingRequest {
                                    document,
                                    paragraph,
                                    story: paragraph_story,
                                    container: &paragraph_container,
                                    width_pt: column_width_pt as f32,
                                    inherited_alignment,
                                    reuse,
                                    settings,
                                },
                            )?;
                            let index = paragraphs.len();
                            let paragraph_height_pt = laid_out
                                .layout
                                .paragraph
                                .lines
                                .iter()
                                .map(|line| f64::from(line.metrics.height_pt))
                                .sum::<f64>();
                            let first_baseline_pt = laid_out
                                .layout
                                .paragraph
                                .lines
                                .first()
                                .map_or(0.0, |line| f64::from(line.metrics.baseline_pt));
                            measured_blocks.push(caret_layout::MeasuredCellBlock {
                                height_pt: paragraph_height_pt,
                                first_baseline_pt,
                                space_before_pt: f64::from(style.space_before_pt),
                                space_after_pt: f64::from(style.space_after_pt),
                            });
                            paragraphs.push(laid_out);
                            styles.push(style);
                            cell_paragraphs.push(index);
                            cell_blocks.push(ShapedCellBlock::Paragraph(cell_paragraphs.len() - 1));
                        }
                    }
                }
                if cell_paragraphs.is_empty() && math_blocks.is_empty() {
                    return Err(DocumentLayoutError::UnsupportedContent);
                }
                measured_cells.push(caret_layout::TableCellMeasurement {
                    blocks: measured_blocks,
                });
                shaped_cells.push(ShapedTableCell {
                    cell_id: cell.id.clone(),
                    blocks: cell_blocks,
                    paragraphs: cell_paragraphs,
                    math_blocks,
                });
            }
            measured_rows.push(caret_layout::TableRowMeasurement {
                cells: measured_cells,
            });
            shaped_rows.push(ShapedTableRow {
                cells: shaped_cells,
            });
        }
        let grid = std::sync::Arc::new(
            caret_layout::layout_table_grid(&measured_rows, options)
                .map_err(|error| DocumentLayoutError::Pagination(error.to_string()))?,
        );
        Ok((
            paragraphs,
            styles,
            vec![ShapedTable {
                table_id,
                grid,
                rows: shaped_rows,
                space_before_pt,
                space_after_pt,
            }],
        ))
    }
}

/// 把表格片段展开为单元格段落的页面行位置与绘制片段，并写入同一几何来源。
pub(super) fn expand_table_fragments(
    pages: &mut [PageLayoutSnapshot],
    shaped_tables: &[ShapedTable],
    paragraphs: &mut [LaidOutParagraph],
) -> Result<(), DocumentLayoutError> {
    for (page_index, page) in pages.iter_mut().enumerate() {
        let fragments = page.layout.table_fragments.clone();
        for fragment in fragments {
            let Some(shaped) = shaped_tables
                .iter()
                .find(|table| table.table_id == fragment.table_id)
            else {
                return Err(DocumentLayoutError::InvalidDocument("missing table".into()));
            };
            let origin_x_pt = page.margin_left_pt + f64::from(fragment.x_offset_pt);
            let origin_y_pt = page.margin_top_pt + f64::from(fragment.y_offset_pt);
            // 行原子分页不拆分超高行：只发布落在本页版心内的单元格内容行，
            // 避免向 native 发布越页片段；被裁掉的部分在任务文档中记录为 v1 限制。
            let page_content_bottom_pt = page.height_pt - page.margin_bottom_pt;
            for row_index in fragment.row_range.clone() {
                let Some(shaped_row) = shaped.rows.get(row_index) else {
                    continue;
                };
                let Some(grid_row) = shaped.grid.rows.get(row_index) else {
                    continue;
                };
                for (cell_index, shaped_cell) in shaped_row.cells.iter().enumerate() {
                    let Some(grid_cell) = grid_row.cells.get(cell_index) else {
                        continue;
                    };
                    let content_x_pt = origin_x_pt + grid_cell.content_x_pt;
                    let content_y_pt = origin_y_pt + grid_cell.content_y_pt;
                    let clip = [
                        content_x_pt,
                        origin_y_pt + grid_row.top_pt,
                        content_x_pt + grid_cell.content_width_pt,
                        origin_y_pt + grid_row.top_pt + grid_row.height_pt,
                    ];
                    // 命中裁剪覆盖由网格规则定义的单元格外框；caret/选区仍用内容盒。
                    let hit_clip = match (
                        shaped.grid.vertical_rule_positions.get(cell_index),
                        shaped.grid.vertical_rule_positions.get(cell_index + 1),
                        shaped.grid.horizontal_rule_positions.get(row_index),
                        shaped.grid.horizontal_rule_positions.get(row_index + 1),
                    ) {
                        (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) => [
                            origin_x_pt + x0,
                            origin_y_pt + y0,
                            origin_x_pt + x1,
                            origin_y_pt + y1,
                        ],
                        _ => clip,
                    };
                    let hit_x0 = hit_clip[0].clamp(0.0, page.width_pt);
                    let hit_y0 = hit_clip[1].clamp(0.0, page.height_pt);
                    let hit_x1 = hit_clip[2].clamp(0.0, page.width_pt);
                    let hit_y1 = hit_clip[3].clamp(0.0, page.height_pt);
                    if [hit_x0, hit_y0, hit_x1, hit_y1]
                        .into_iter()
                        .all(f64::is_finite)
                        && hit_x1 > hit_x0
                        && hit_y1 > hit_y0
                    {
                        page.table_cell_hit_regions.push(super::PageCellHitRegion {
                            cell_id: shaped_cell.cell_id.clone(),
                            x0_pt: hit_x0,
                            y0_pt: hit_y0,
                            x1_pt: hit_x1,
                            y1_pt: hit_y1,
                        });
                    }
                    let host = caret_layout::FragmentHost::TableCell {
                        table_id: fragment.table_id.clone(),
                        row_index,
                        cell_index,
                    };
                    for (block_offset, block_ref) in shaped_cell.blocks.iter().enumerate() {
                        let Some(grid_block) = grid_cell.blocks.get(block_offset) else {
                            continue;
                        };
                        match block_ref {
                            ShapedCellBlock::Paragraph(paragraph_offset) => {
                                let Some(paragraph_index) =
                                    shaped_cell.paragraphs.get(*paragraph_offset)
                                else {
                                    continue;
                                };
                                let Some(paragraph) = paragraphs.get_mut(*paragraph_index) else {
                                    continue;
                                };
                                let paragraph_y_pt = content_y_pt + grid_block.top_pt;
                                if paragraph_y_pt >= page_content_bottom_pt {
                                    continue;
                                }
                                let mut y0_pt = paragraph_y_pt;
                                for (line_index, line) in
                                    paragraph.layout.paragraph.lines.iter().enumerate()
                                {
                                    if let Some(location) =
                                        paragraph.line_locations.get_mut(line_index)
                                    {
                                        *location = Some(CaretLineLocation {
                                            page_index,
                                            x0_pt: content_x_pt,
                                            y0_pt,
                                            clip: Some(super::PageClip::from_array(clip)),
                                            hit_clip: Some(super::PageClip::from_array(hit_clip)),
                                        });
                                    }
                                    y0_pt += f64::from(line.metrics.height_pt);
                                }
                                page.layout.fragments.push(caret_layout::ParagraphFragment {
                                    paragraph_id: paragraph.id.clone(),
                                    line_range: 0..paragraph.layout.paragraph.lines.len(),
                                    x_offset_pt: (content_x_pt - page.margin_left_pt) as f32,
                                    y_offset_pt: (paragraph_y_pt - page.margin_top_pt) as f32,
                                    host: host.clone(),
                                    clip: Some(caret_layout::FragmentClip {
                                        x0_pt: (clip[0] - page.margin_left_pt) as f32,
                                        y0_pt: (clip[1] - page.margin_top_pt) as f32,
                                        x1_pt: (clip[2] - page.margin_left_pt) as f32,
                                        y1_pt: (clip[3] - page.margin_top_pt) as f32,
                                    }),
                                });
                            }
                            ShapedCellBlock::Math(math_offset) => {
                                let Some(math) = shaped_cell.math_blocks.get(*math_offset) else {
                                    continue;
                                };
                                let block_top_pt = content_y_pt + grid_block.top_pt;
                                if block_top_pt >= page_content_bottom_pt {
                                    continue;
                                }
                                page.table_math_placements.push(TableMathPlacement {
                                    math_id: math.math_id.clone(),
                                    cell_id: shaped_cell.cell_id.clone(),
                                    object_x_pt: content_x_pt + f64::from(math.x_offset_pt),
                                    width_pt: math.layout.width,
                                    ascent_pt: math.layout.ascent,
                                    descent_pt: math.layout.descent,
                                    clip_x_pt: Some([clip[0], clip[2]]),
                                    baseline_y_pt: block_top_pt + math.baseline_pt,
                                    caret_line_top_pt: block_top_pt,
                                    caret_baseline_y_pt: block_top_pt + math.baseline_pt,
                                    caret_height_pt: math.caret_height_pt.max(1.0),
                                    clip_y_pt: Some([clip[1], clip[3]]),
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use caret_doc::{
        Block, BlockAlignment, BlockEnvironment, BlockEnvironmentKind, Document, InlineEnvironment,
        InlineEnvironmentKind, NodeId, Paragraph, ParagraphContent, Run, Table, TableAlignmentAxis,
        TableAlignmentRange, TableCell, TableRow, TextFlow,
    };
    use caret_layout::{FontCatalog, PositionedGlyphLayoutItem, ShapingStyle};

    use super::super::{DocumentLayoutService, DocumentLayoutSnapshot};

    fn paragraph(text: &str) -> Paragraph {
        let mut paragraph = Paragraph::empty(NodeId::generate());
        paragraph.inlines = vec![ParagraphContent::Text(TextFlow {
            runs: vec![Run {
                text: text.to_owned(),
                language: Some("en".to_owned()),
                props: BTreeMap::new(),
                extra: BTreeMap::new(),
            }],
            extra: BTreeMap::new(),
        })];
        paragraph
    }

    fn first_glyph_x(snapshot: &DocumentLayoutSnapshot, paragraph_id: &NodeId) -> f32 {
        snapshot
            .paragraph_by_id(paragraph_id)
            .and_then(|paragraph| paragraph.layout.layout.lines().next())
            .and_then(|line| {
                line.items().find_map(|item| match item {
                    PositionedGlyphLayoutItem::GlyphRun(run) => {
                        run.positioned_glyphs().next().map(|glyph| glyph.x)
                    }
                    PositionedGlyphLayoutItem::InlineBox(_) => None,
                })
            })
            .unwrap_or_else(|| panic!("missing first glyph for paragraph {paragraph_id}"))
    }

    #[test]
    fn table_alignment_ranges_resolve_axes_once_with_explicit_and_nested_precedence() {
        let make_cell = |block| TableCell {
            id: NodeId::generate(),
            alignment: None,
            blocks: vec![block],
        };
        let nested = paragraph("shared cell text");
        let nested_id = nested.id.clone();
        let nested_environment = BlockEnvironment {
            id: NodeId::generate(),
            kind: BlockEnvironmentKind::Custom,
            definition_id: None,
            props: BTreeMap::new(),
            alignment: Some(BlockAlignment::Left),
            title: None,
            children: vec![Block::Paragraph(nested)],
            extra: BTreeMap::new(),
        };
        let row_paragraph = paragraph("shared cell text");
        let row_id = row_paragraph.id.clone();
        let outer_paragraph = paragraph("shared cell text");
        let outer_id = outer_paragraph.id.clone();
        let column_text = "cell prefix Label!";
        let column_prefix = "cell prefix ";
        let mut column_paragraph = paragraph(column_text);
        column_paragraph.layout = Some(caret_doc::ParagraphLayoutOverrides {
            first_line_indent_chars: Some(1),
            ..caret_doc::ParagraphLayoutOverrides::default()
        });
        column_paragraph.inlines = vec![
            ParagraphContent::Text(TextFlow {
                runs: vec![Run {
                    text: column_prefix.to_owned(),
                    language: Some("en".to_owned()),
                    props: BTreeMap::new(),
                    extra: BTreeMap::new(),
                }],
                extra: BTreeMap::new(),
            }),
            ParagraphContent::Environment(InlineEnvironment {
                id: NodeId::generate(),
                kind: InlineEnvironmentKind::Alignment,
                definition_id: None,
                props: BTreeMap::from([(
                    "alignment".to_owned(),
                    serde_json::Value::String("right".to_owned()),
                )]),
                children: vec![ParagraphContent::Text(TextFlow {
                    runs: vec![Run {
                        text: "Label".to_owned(),
                        language: Some("en".to_owned()),
                        props: BTreeMap::new(),
                        extra: BTreeMap::new(),
                    }],
                    extra: BTreeMap::new(),
                })],
                extra: BTreeMap::new(),
            }),
            ParagraphContent::Text(TextFlow {
                runs: vec![Run {
                    text: "!".to_owned(),
                    language: Some("en".to_owned()),
                    props: BTreeMap::new(),
                    extra: BTreeMap::new(),
                }],
                extra: BTreeMap::new(),
            }),
        ];
        let column_id = column_paragraph.id.clone();
        let mut explicit = paragraph("shared cell text");
        explicit.layout = Some(caret_doc::ParagraphLayoutOverrides {
            alignment: Some(BlockAlignment::Right),
            ..caret_doc::ParagraphLayoutOverrides::default()
        });
        let explicit_id = explicit.id.clone();
        let table = Table {
            id: NodeId::generate(),
            rows: vec![
                TableRow {
                    id: NodeId::generate(),
                    cells: vec![
                        make_cell(Block::Environment(nested_environment)),
                        make_cell(Block::Paragraph(row_paragraph)),
                        make_cell(Block::Paragraph(paragraph("shared cell text"))),
                    ],
                },
                TableRow {
                    id: NodeId::generate(),
                    cells: vec![
                        make_cell(Block::Paragraph(outer_paragraph)),
                        make_cell(Block::Paragraph(column_paragraph)),
                        make_cell(Block::Paragraph(explicit)),
                    ],
                },
            ],
            alignment_ranges: vec![
                TableAlignmentRange {
                    axis: TableAlignmentAxis::Row,
                    start: 0,
                    end: 1,
                    alignment: BlockAlignment::Right,
                },
                TableAlignmentRange {
                    axis: TableAlignmentAxis::Column,
                    start: 1,
                    end: 2,
                    alignment: BlockAlignment::Center,
                },
            ],
        };
        let mut document = Document::blank();
        document.body = vec![Block::Environment(BlockEnvironment {
            id: NodeId::generate(),
            kind: BlockEnvironmentKind::Section,
            definition_id: None,
            props: BTreeMap::new(),
            alignment: Some(BlockAlignment::Left),
            title: None,
            children: vec![Block::Table(table)],
            extra: BTreeMap::new(),
        })];
        let section_text = "section prefix Label!";
        let section_prefix = "section prefix ";
        let mut section_paragraph = paragraph(section_text);
        section_paragraph.layout = Some(caret_doc::ParagraphLayoutOverrides {
            first_line_indent_chars: Some(1),
            ..caret_doc::ParagraphLayoutOverrides::default()
        });
        section_paragraph.inlines = vec![
            ParagraphContent::Text(TextFlow {
                runs: vec![Run {
                    text: section_prefix.to_owned(),
                    language: Some("en".to_owned()),
                    props: BTreeMap::new(),
                    extra: BTreeMap::new(),
                }],
                extra: BTreeMap::new(),
            }),
            ParagraphContent::Environment(InlineEnvironment {
                id: NodeId::generate(),
                kind: InlineEnvironmentKind::Alignment,
                definition_id: None,
                props: BTreeMap::from([(
                    "alignment".to_owned(),
                    serde_json::Value::String("right".to_owned()),
                )]),
                children: vec![ParagraphContent::Text(TextFlow {
                    runs: vec![Run {
                        text: "Label".to_owned(),
                        language: Some("en".to_owned()),
                        props: BTreeMap::new(),
                        extra: BTreeMap::new(),
                    }],
                    extra: BTreeMap::new(),
                })],
                extra: BTreeMap::new(),
            }),
            ParagraphContent::Text(TextFlow {
                runs: vec![Run {
                    text: "!".to_owned(),
                    language: Some("en".to_owned()),
                    props: BTreeMap::new(),
                    extra: BTreeMap::new(),
                }],
                extra: BTreeMap::new(),
            }),
        ];
        let section_paragraph_id = section_paragraph.id.clone();
        document.body.push(Block::Environment(BlockEnvironment {
            id: NodeId::generate(),
            kind: BlockEnvironmentKind::Section,
            definition_id: None,
            props: BTreeMap::new(),
            alignment: Some(BlockAlignment::Center),
            title: None,
            children: vec![Block::Paragraph(section_paragraph)],
            extra: BTreeMap::new(),
        }));
        let mut service = DocumentLayoutService::new();
        let mut catalog = FontCatalog::system()
            .unwrap_or_else(|error| panic!("system font catalog failed: {error}"));
        let snapshot = service
            .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
            .unwrap_or_else(|error| panic!("table alignment layout failed: {error}"));

        let nested_x = first_glyph_x(&snapshot, &nested_id);
        let row_x = first_glyph_x(&snapshot, &row_id);
        let outer_x = first_glyph_x(&snapshot, &outer_id);
        let column_x = first_glyph_x(&snapshot, &column_id);
        let explicit_x = first_glyph_x(&snapshot, &explicit_id);
        assert!(nested_x < row_x, "nested alignment overrides the row rule");
        assert!(
            row_x > column_x && column_x > outer_x,
            "row > column > outer precedence must hold"
        );
        assert!(
            explicit_x > outer_x,
            "explicit paragraph alignment overrides table and outer rules"
        );
        let column_layout = snapshot
            .paragraph_by_id(&column_id)
            .unwrap_or_else(|| panic!("missing column paragraph"));
        let label_bounds = column_layout
            .layout
            .selection_geometry(column_prefix.len()..column_prefix.len() + "Label".len())
            .and_then(|rectangles| rectangles.first().map(|(bounds, _)| *bounds))
            .unwrap_or_else(|| panic!("column label has no selection geometry"));
        assert!(
            label_bounds.x1 > f64::from(column_layout.layout_width_pt - 10.0),
            "column Center alignment and paragraph indent must compose with the right label: {label_bounds:?}"
        );
        let section_layout = snapshot
            .paragraph_by_id(&section_paragraph_id)
            .unwrap_or_else(|| panic!("missing section paragraph"));
        let section_label_bounds = section_layout
            .layout
            .selection_geometry(section_prefix.len()..section_prefix.len() + "Label".len())
            .and_then(|rectangles| rectangles.first().map(|(bounds, _)| *bounds))
            .unwrap_or_else(|| panic!("section label has no selection geometry"));
        assert!(
            section_label_bounds.x1 > f64::from(section_layout.layout_width_pt - 10.0),
            "Section Center alignment and paragraph indent must compose with the right label: {section_label_bounds:?}"
        );
    }
}
