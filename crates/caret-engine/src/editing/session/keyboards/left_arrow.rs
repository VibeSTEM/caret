//! 管理 Left 及 Shift+Left 的上下文分派和导航候选提交。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::super::Session;
use crate::editing::{Direction, EditError, Effect, NavigationCandidate};

impl Session {
    pub(super) fn handle_left_arrow(
        &mut self,
        candidate: Option<NavigationCandidate>,
        extend: bool,
    ) -> Result<Effect, EditError> {
        self.handle_horizontal_arrow(Direction::Backward, candidate, extend)
    }
}

impl Session {
    /// Alt+Left：在单元格左侧插入列。
    pub(super) fn handle_left_arrow_table_insert_column(&mut self) -> Result<Effect, EditError> {
        if !super::helpers::table::table_cell_keyboard_available(self) {
            return Ok(Effect::default());
        }
        self.insert_table_column(Direction::Backward)
    }
}
