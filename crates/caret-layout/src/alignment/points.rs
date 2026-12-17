//! 放置已经按共享对齐点测量的内容网格。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use vibestem_grid_layout::horizontal_alignment_offset;

use super::{PhysicalAlignment, center};

pub(super) const SINGLE_SLOT_PLACEMENT: PhysicalAlignment = center::PLACEMENT;

/// 将对齐点网格整体居中，保留内部列位置。Equation 的单格网格也沿用该规则。
pub fn alignment_points_offset_pt(host_width_pt: f64, grid_width_pt: f64) -> f64 {
    horizontal_alignment_offset(host_width_pt, grid_width_pt, SINGLE_SLOT_PLACEMENT.grid)
}
