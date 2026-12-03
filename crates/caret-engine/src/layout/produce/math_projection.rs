//! 汇总数学宿主并把页面布局投影为公式页面索引。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::*;

impl MathProjectionIndex {
    pub(super) fn new(projections: Vec<MathPageProjection>) -> Self {
        let by_page_and_id = projections
            .iter()
            .enumerate()
            .map(|(index, projection)| ((projection.page_index, projection.math_id.clone()), index))
            .collect();
        let mut by_id: HashMap<NodeId, Vec<usize>> = HashMap::new();
        for (index, projection) in projections.iter().enumerate() {
            by_id
                .entry(projection.math_id.clone())
                .or_default()
                .push(index);
        }
        Self {
            projections,
            by_page_and_id,
            by_id,
        }
    }
}

pub(super) fn collect_math_hosts(
    blocks: &[Arc<Block>],
    hosts: &mut HashMap<NodeId, MathTextLayoutHost>,
) {
    fn inline(
        nodes: &[ParagraphContent],
        paragraph_id: &NodeId,
        hosts: &mut HashMap<NodeId, MathTextLayoutHost>,
    ) {
        for node in nodes {
            match node {
                FlowContent::Math(math) => {
                    hosts.insert(
                        math.id.clone(),
                        MathTextLayoutHost::inline(
                            paragraph_id.clone(),
                            math.id.clone(),
                            math.math_tree.root.id.clone(),
                        ),
                    );
                }
                FlowContent::Environment(environment) => {
                    inline(&environment.children, paragraph_id, hosts)
                }
                _ => {}
            }
        }
    }
    for shared_block in blocks {
        let block = shared_block.as_ref();
        match block {
            Block::Paragraph(paragraph) => inline(&paragraph.inlines, &paragraph.id, hosts),
            Block::Environment(environment) => {
                if let Some(title) = &environment.title {
                    inline(&title.inlines, &title.id, hosts);
                }
                collect_math_hosts(&environment.children, hosts);
            }
            Block::Equation(equation) => {
                hosts.insert(
                    equation.id.clone(),
                    MathTextLayoutHost::equation(
                        equation.id.clone(),
                        equation.math_tree.root.id.clone(),
                    ),
                );
            }
            Block::Align(align) => {
                hosts.insert(
                    align.id.clone(),
                    MathTextLayoutHost::align(align.id.clone(), align),
                );
            }
            Block::Table(table) => {
                for row in &table.rows {
                    for cell in &row.cells {
                        collect_math_hosts(&cell.blocks, hosts);
                    }
                }
            }
            _ => {}
        }
    }
}

pub(super) fn collect_math_projections(
    pages: &[PageLayoutSnapshot],
    paragraphs: &[LaidOutParagraph],
    paragraph_lookup: &HashMap<NodeId, usize>,
    math_blocks: &HashMap<NodeId, Arc<caret_math::layout::MathLayout>>,
) -> Vec<MathPageProjection> {
    let mut projections = Vec::new();
    for (page_index, page) in pages.iter().enumerate() {
        for fragment in &page.layout.math_fragments {
            let baseline_y_pt = page.margin_top_pt
                + f64::from(fragment.y_offset_pt)
                + f64::from(fragment.baseline_pt);
            let (row_clips, row_baselines) = math_blocks
                .get(&fragment.math_id)
                .map(|layout| project_math_rows(layout, baseline_y_pt))
                .unwrap_or_default();
            projections.push(MathPageProjection {
                math_id: fragment.math_id.clone(),
                cell_id: None,
                page_index,
                object_x_pt: page.margin_left_pt + f64::from(fragment.x_offset_pt),
                clip_x_pt: None,
                baseline_y_pt,
                caret_line_top_pt: page.margin_top_pt + f64::from(fragment.y_offset_pt),
                caret_baseline_y_pt: page.margin_top_pt
                    + f64::from(fragment.y_offset_pt)
                    + f64::from(fragment.caret_baseline_pt),
                caret_height_pt: f64::from(fragment.caret_height_pt),
                clip_y_pt: fragment.clip_ink_to_line_height.then_some([
                    page.margin_top_pt + f64::from(fragment.y_offset_pt),
                    page.margin_top_pt
                        + f64::from(fragment.y_offset_pt)
                        + f64::from(fragment.height_pt),
                ]),
                row_clips,
                row_baselines,
                inline_index: None,
            });
        }
        for placement in &page.table_math_placements {
            let (row_clips, row_baselines) = math_blocks
                .get(&placement.math_id)
                .map(|layout| project_math_rows(layout, placement.baseline_y_pt))
                .unwrap_or_default();
            projections.push(MathPageProjection {
                math_id: placement.math_id.clone(),
                cell_id: Some(placement.cell_id.clone()),
                page_index,
                object_x_pt: placement.object_x_pt,
                baseline_y_pt: placement.baseline_y_pt,
                caret_line_top_pt: placement.caret_line_top_pt,
                caret_baseline_y_pt: placement.caret_baseline_y_pt,
                caret_height_pt: placement.caret_height_pt,
                clip_y_pt: placement.clip_y_pt,
                clip_x_pt: placement.clip_x_pt,
                row_clips,
                row_baselines,
                inline_index: None,
            });
        }
        for fragment in &page.layout.fragments {
            let Some(paragraph) = paragraph_lookup
                .get(&fragment.paragraph_id)
                .and_then(|index| paragraphs.get(*index))
            else {
                continue;
            };
            for line_index in fragment.line_range.clone() {
                let Some(line_box) = paragraph.layout.paragraph.lines.get(line_index) else {
                    continue;
                };
                let Some(location) = paragraph
                    .line_locations
                    .get(line_index)
                    .and_then(Option::as_ref)
                else {
                    continue;
                };
                let line_top = location.y0_pt;
                let line_x = location.x0_pt;
                let height = f64::from(line_box.metrics.height_pt);
                if let Some(line) = paragraph.layout.layout.get(line_index) {
                    for item in line.items() {
                        let PositionedGlyphLayoutItem::InlineBox(inline_box) = item else {
                            continue;
                        };
                        let Ok(index) = usize::try_from(inline_box.id) else {
                            continue;
                        };
                        let Some(math_id) = paragraph.inline_math_ids.get(index) else {
                            continue;
                        };
                        let Some(baseline_y_pt) = paragraph.layout.page_local_baseline_pt(
                            line_index,
                            line_top,
                            inline_box.y + inline_box.baseline.unwrap_or(inline_box.height),
                        ) else {
                            continue;
                        };
                        projections.push(MathPageProjection {
                            math_id: math_id.clone(),
                            cell_id: paragraph
                                .container
                                .innermost_cell()
                                .map(|cell| cell.cell_id.clone()),
                            page_index,
                            object_x_pt: line_x + f64::from(inline_box.x),
                            clip_x_pt: location.clip.map(|clip| [clip.x0_pt, clip.x1_pt]),
                            baseline_y_pt,
                            caret_line_top_pt: line_top,
                            caret_baseline_y_pt: line_top
                                + f64::from(paragraph.math_caret_baseline_pt),
                            caret_height_pt: f64::from(paragraph.math_caret_height_pt),
                            clip_y_pt: line_box
                                .metrics
                                .clip_ink_to_line_height
                                .then_some([line_top, line_top + height])
                                .or_else(|| {
                                    location.clip.map(|clip| {
                                        [
                                            clip.y0_pt.max(line_top),
                                            clip.y1_pt.min(line_top + height),
                                        ]
                                    })
                                }),
                            row_clips: Vec::new(),
                            row_baselines: Vec::new(),
                            inline_index: Some(index),
                        });
                    }
                }
            }
        }
    }
    projections
}

fn project_math_rows(
    layout: &caret_math::layout::MathLayout,
    baseline_y_pt: f64,
) -> (Vec<MathPageRowClip>, Vec<MathPageRowBaseline>) {
    let row_clips = layout
        .row_clips
        .iter()
        .filter_map(|clip| {
            Some(MathPageRowClip {
                row_id: clip.row_id.clone()?,
                y0_pt: baseline_y_pt + clip.y0,
                y1_pt: baseline_y_pt + clip.y1,
            })
        })
        .collect();
    let row_baselines = layout
        .row_baselines
        .iter()
        .map(|row| MathPageRowBaseline {
            baseline_y_pt: baseline_y_pt + row.baseline,
        })
        .collect();
    (row_clips, row_baselines)
}
