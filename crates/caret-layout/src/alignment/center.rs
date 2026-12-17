//! 规定内容相对容器中线的对齐。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::PhysicalAlignment;

pub(super) const PLACEMENT: PhysicalAlignment = PhysicalAlignment {
    grid: vibestem_grid_layout::HorizontalAlignment::Center,
    paragraph: parley::Alignment::Center,
};
