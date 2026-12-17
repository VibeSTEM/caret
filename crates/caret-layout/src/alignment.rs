//! 将块的文档对齐值转换成物理水平放置。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use caret_doc::BlockAlignment;
use parley::{Alignment, AlignmentOptions, Layout};
use vibestem_grid_layout::{HorizontalAlignment, horizontal_alignment_offset};

mod center;
mod helpers;
mod left;
mod points;
mod right;

pub(crate) use helpers::{InlineAlignmentSpacer, has_alignment_environment, spacers_for_paragraph};
pub use points::alignment_points_offset_pt;

struct PhysicalAlignment {
    grid: HorizontalAlignment,
    paragraph: Alignment,
}

fn physical_alignment(alignment: BlockAlignment) -> PhysicalAlignment {
    match alignment {
        BlockAlignment::Left => left::PLACEMENT,
        BlockAlignment::Center => center::PLACEMENT,
        BlockAlignment::Right => right::PLACEMENT,
        BlockAlignment::AlignmentPoints => points::SINGLE_SLOT_PLACEMENT,
    }
}

/// 返回固定宽度宿主内的有符号偏移，内容溢出时保留其对齐锚点。
pub fn block_alignment_offset_pt(
    host_width_pt: f64,
    content_width_pt: f64,
    alignment: BlockAlignment,
) -> f64 {
    horizontal_alignment_offset(
        host_width_pt,
        content_width_pt,
        physical_alignment(alignment).grid,
    )
}

/// 显式段落对齐保留超宽行的物理锚点，缺省缩进沿用文字起始侧。
pub(crate) fn align_paragraph(
    layout: &mut Layout<[u8; 4]>,
    alignment: Option<BlockAlignment>,
    has_first_line_indent: bool,
    max_advance: f32,
) {
    if let Some(mode) = alignment.map(physical_alignment) {
        layout.set_alignment(
            mode.paragraph,
            AlignmentOptions {
                align_when_overflowing: true,
                ..AlignmentOptions::default()
            },
        );
        layout.break_all_lines(Some(max_advance));
    } else if has_first_line_indent {
        layout.set_alignment(Alignment::Start, AlignmentOptions::default());
        layout.break_all_lines(Some(max_advance));
    }
}
