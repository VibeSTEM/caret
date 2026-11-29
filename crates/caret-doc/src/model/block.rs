//! 定义文档级块序列、块环境与显式分页节点。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::{Align, Equation, NodeId, OpaqueNode, Paragraph, Table};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// 文档或块环境正文中的块级节点。
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Paragraph(Paragraph),
    Equation(Equation),
    Align(Align),
    Environment(BlockEnvironment),
    Table(Table),
    ExplicitBreak(ExplicitBreak),
    Opaque(OpaqueNode),
}

/// 内置块环境类型；Section 管理章节内容，Custom 与 Alignment 提供可嵌套的块宿主。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockEnvironmentKind {
    Section,
    Custom,
    Alignment,
}

/// 块内容的水平对齐方式；未设置时由容器或既有默认值决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockAlignment {
    Left,
    Center,
    Right,
    #[serde(rename = "alignmentPoints")]
    AlignmentPoints,
}

/// 可嵌套的块环境；标题独立于其有序正文子项。
#[derive(Debug, Clone, PartialEq)]
pub struct BlockEnvironment {
    pub id: NodeId,
    pub kind: BlockEnvironmentKind,
    pub definition_id: Option<String>,
    pub props: BTreeMap<String, Value>,
    pub alignment: Option<BlockAlignment>,
    pub title: Option<Paragraph>,
    pub children: Vec<Block>,
    pub extra: BTreeMap<String, Value>,
}

/// 段落流中的显式分页节点。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExplicitBreak {
    #[serde(default)]
    pub kind: String,
    #[serde(
        flatten,
        deserialize_with = "super::deserialize_empty_extra",
        serialize_with = "super::serialize_empty_extra"
    )]
    pub extra: BTreeMap<String, Value>,
}

impl ExplicitBreak {
    /// 缺省 kind 和显式 page 均表示分页。
    pub fn is_page(&self) -> bool {
        self.kind.is_empty() || self.kind == "page"
    }
}
