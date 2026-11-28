//! 将安全的行内对齐范围放入 Parley 行框，不改变逻辑文本偏移。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use caret_doc::{BlockAlignment, FlowContent, Paragraph, ParagraphContent, TextFlow};
use parley::Layout;
use std::ops::Range;

/// 插入在行内对齐范围起点的零高度推进盒；其索引不引入逻辑文本字节。
#[derive(Debug, Clone)]
pub(crate) struct InlineAlignmentSpacer {
    pub(crate) id: u64,
    pub(crate) index: usize,
    pub(crate) source_range: Range<usize>,
    pub(crate) width_pt: f32,
}

/// 为每条视觉行最多一个简单的 LTR 对齐范围计算推进盒。
///
/// 标签可以位于普通文字之后；右对齐会为其后的文字留出宽度。同一视觉行按逻辑顺序选择
/// 第一个可放置的居中/右对齐标记，后续标记保持自然流。双向文字、行内对象、跨行范围、
/// 无法容纳的推进或不确定的字素边界只让对应行保持自然流。
pub(crate) fn spacers_for_paragraph(
    paragraph: &Paragraph,
    text: &str,
    layout: &Layout<[u8; 4]>,
    grapheme_boundaries: &[usize],
    width_pt: f32,
    block_alignment: Option<BlockAlignment>,
    existing_inline_ids: impl IntoIterator<Item = u64>,
) -> Vec<InlineAlignmentSpacer> {
    if !width_pt.is_finite() || width_pt <= 0.0 || !has_alignment_environment(paragraph) {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut byte_offset = 0usize;
    collect_alignment_ranges(&paragraph.inlines, &mut byte_offset, &mut ranges);
    if byte_offset != text.len() {
        return Vec::new();
    }
    ranges.retain(|(_, alignment)| {
        !matches!(
            alignment,
            BlockAlignment::Left | BlockAlignment::AlignmentPoints
        )
    });
    if ranges.is_empty() {
        return Vec::new();
    }
    ranges.sort_by_key(|(range, _)| range.start);
    ranges.retain(|(range, _)| {
        !range.is_empty()
            && text.get(range.clone()).is_some_and(|range_text| {
                !range_text.contains('\u{fffc}') && !range_text.contains(['\n', '\r'])
            })
            && grapheme_boundaries.binary_search(&range.start).is_ok()
            && grapheme_boundaries.binary_search(&range.end).is_ok()
    });
    if ranges.is_empty() {
        return Vec::new();
    }

    let mut located_ranges = Vec::with_capacity(ranges.len());
    for (range, alignment) in ranges {
        if matches!(
            alignment,
            BlockAlignment::Left | BlockAlignment::AlignmentPoints
        ) {
            continue;
        }
        let start_line = layout.lines().position(|line| {
            let line_range = line.text_range();
            line_range.start <= range.start && range.start < line_range.end
        });
        let end_line = layout.lines().position(|line| {
            let line_range = line.text_range();
            line_range.start < range.end && range.end <= line_range.end
        });
        let (Some(start_line), Some(end_line)) = (start_line, end_line) else {
            continue;
        };
        if start_line == end_line {
            located_ranges.push((start_line, range, alignment));
        }
    }

    let mut used_ids = existing_inline_ids
        .into_iter()
        .collect::<std::collections::HashSet<_>>();
    let mut spacers = Vec::new();
    let mut id_seed = 0u64;
    for line_index in 0..layout.lines().count() {
        let line_ranges = located_ranges
            .iter()
            .filter(|(candidate_line, _, _)| *candidate_line == line_index)
            .cloned()
            .collect::<Vec<_>>();
        if line_ranges.is_empty() {
            continue;
        }
        let Some(line) = layout.get(line_index) else {
            continue;
        };
        let runs = line.runs();
        // 行项还可能包含行内对象；绘制 run 会按下划线等样式拆分，共享同一塑形 run。
        if runs.clone().count() != line.len() || runs.clone().any(|run| run.is_rtl()) {
            continue;
        }
        let clusters = runs
            .flat_map(|run| run.clusters())
            .map(|cluster| (cluster.text_range(), cluster.advance()))
            .collect::<Vec<_>>();

        for (_, range, alignment) in line_ranges {
            let mut range_supported = true;
            let mut prefix_advance = 0.0_f32;
            let mut aligned_advance = 0.0_f32;
            let mut following_advance = 0.0_f32;
            for (cluster_range, advance) in &clusters {
                if cluster_range.end <= range.start {
                    prefix_advance += *advance;
                } else if cluster_range.start >= range.end {
                    following_advance += *advance;
                } else if range.start <= cluster_range.start && cluster_range.end <= range.end {
                    aligned_advance += *advance;
                } else {
                    range_supported = false;
                    break;
                }
            }
            if !range_supported
                || !prefix_advance.is_finite()
                || !aligned_advance.is_finite()
                || !following_advance.is_finite()
                || aligned_advance <= 0.0
            {
                continue;
            }

            let line_advance = line.metrics().advance;
            let line_offset = line.metrics().offset;
            let target_start = match alignment {
                BlockAlignment::Left | BlockAlignment::AlignmentPoints => continue,
                BlockAlignment::Center => (width_pt - following_advance - aligned_advance) / 2.0,
                BlockAlignment::Right => width_pt - following_advance - aligned_advance,
            };
            let current_start = line_offset + prefix_advance;
            let offset_slope = block_alignment.map_or(0.0, |mode| {
                let at_current = crate::alignment::block_alignment_offset_pt(
                    f64::from(width_pt),
                    f64::from(line_advance),
                    mode,
                );
                let after_one = crate::alignment::block_alignment_offset_pt(
                    f64::from(width_pt),
                    f64::from(line_advance + 1.0),
                    mode,
                );
                (after_one - at_current) as f32
            });
            let spacer_coefficient = 1.0 + offset_slope;
            let Some(spacer_width) = (spacer_coefficient.abs() > f32::EPSILON)
                .then_some((target_start - current_start) / spacer_coefficient)
            else {
                continue;
            };
            if spacer_width <= f32::EPSILON || !spacer_width.is_finite() {
                continue;
            }
            let final_offset = block_alignment.map_or(0.0, |mode| {
                (crate::alignment::block_alignment_offset_pt(
                    f64::from(width_pt),
                    f64::from(line_advance + spacer_width),
                    mode,
                ) - crate::alignment::block_alignment_offset_pt(
                    f64::from(width_pt),
                    f64::from(line_advance),
                    mode,
                )) as f32
            });
            let placed_start = current_start + spacer_width + final_offset;
            // 只接受仍处于行内且不覆盖标签后文字的正向空白；其余情况保持自然流。
            if !placed_start.is_finite()
                || (placed_start - target_start).abs() > 0.1
                || placed_start < current_start + final_offset - 0.1
                || placed_start + aligned_advance + following_advance > width_pt + 0.1
                || line_offset + line_advance + spacer_width + final_offset > width_pt + 0.1
            {
                continue;
            }
            let Some(id) = (0..=used_ids.len())
                .filter_map(|offset| u64::MAX.checked_sub(id_seed.saturating_add(offset as u64)))
                .find(|candidate| !used_ids.contains(candidate))
            else {
                continue;
            };
            used_ids.insert(id);
            id_seed = id_seed.saturating_add(1);
            spacers.push(InlineAlignmentSpacer {
                id,
                index: range.start,
                source_range: range,
                width_pt: spacer_width,
            });
            break;
        }
    }
    spacers
}

pub(crate) fn has_alignment_environment(paragraph: &Paragraph) -> bool {
    contains_alignment_environment(&paragraph.inlines)
}

fn contains_alignment_environment(nodes: &[ParagraphContent]) -> bool {
    nodes.iter().any(|node| match node {
        FlowContent::Environment(environment) => {
            environment.alignment().is_some()
                || contains_alignment_environment(&environment.children)
        }
        _ => false,
    })
}

fn collect_alignment_ranges(
    nodes: &[ParagraphContent],
    byte_offset: &mut usize,
    output: &mut Vec<(Range<usize>, BlockAlignment)>,
) {
    for node in nodes {
        match node {
            FlowContent::Text(TextFlow { runs, .. }) => {
                for run in runs {
                    *byte_offset += run.text.len();
                }
            }
            FlowContent::Environment(environment) => {
                let start = *byte_offset;
                collect_alignment_ranges(&environment.children, byte_offset, output);
                if let Some(alignment) = environment.alignment() {
                    output.push((start..*byte_offset, alignment));
                }
            }
            FlowContent::SoftBreak(_) => *byte_offset += 1,
            FlowContent::Opaque(_) | FlowContent::Math(_) => *byte_offset += '\u{fffc}'.len_utf8(),
        }
    }
}
