//! 表格块：行、单元格与单元格内的通用块序列。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::{Block, BlockAlignment, NodeId};
use std::sync::Arc;

/// 行列样式规则使用的轴；范围按所选方向共享一个对齐状态。
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum TableAlignmentAxis {
    Row,
    Column,
}

/// 表格行或列上的零基半开对齐范围。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TableAlignmentRange {
    pub axis: TableAlignmentAxis,
    pub start: usize,
    pub end: usize,
    pub alignment: BlockAlignment,
}

impl Table {
    /// 校验候选行列规则与当前矩形尺寸，不复制表格内容。
    pub fn validate_alignment_ranges(
        &self,
        ranges: &[TableAlignmentRange],
    ) -> Result<(), super::ModelError> {
        let column_count = self
            .rows
            .first()
            .map(|row| row.cells.len())
            .filter(|count| *count > 0)
            .ok_or_else(|| {
                super::ModelError::InvalidDocument(
                    "table alignment ranges require a nonempty rectangular table".to_owned(),
                )
            })?;
        if self.rows.iter().any(|row| row.cells.len() != column_count) {
            return Err(super::ModelError::InvalidDocument(
                "table alignment ranges require a rectangular table".to_owned(),
            ));
        }
        super::validation::validate_table_alignment_ranges(ranges, self.rows.len(), column_count)
    }
}

/// 表格块；行与单元格持有稳定身份，单元格内容是普通块序列。
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub id: NodeId,
    pub rows: Vec<TableRow>,
    pub alignment_ranges: Vec<TableAlignmentRange>,
}

/// 表格行；单元格顺序即列顺序。
#[derive(Debug, Clone, PartialEq)]
pub struct TableRow {
    pub id: NodeId,
    pub cells: Vec<TableCell>,
}

/// 表格单元格；内容与文档正文块流同构，可包含多段、公式与环境。
#[derive(Debug, Clone, PartialEq)]
pub struct TableCell {
    pub id: NodeId,
    pub alignment: Option<BlockAlignment>,
    pub blocks: Vec<Arc<Block>>,
}
