//! 定义局部文档补丁及其合并分组。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::super::alignment::AlignmentTarget;
use super::{LatinFontFamilyState, ParagraphState, paragraph_estimated_bytes};
use crate::editing::paragraph_ops::{
    BlockContainerPath, ParagraphIndex, validated_paragraph_location,
};
use caret_doc::{
    Block, BlockAlignment, BlockEnvironment, BlockEnvironmentKind, Document, DocumentFontTarget,
    NodeId, PageGeometry, Paragraph, TableAlignmentRange,
};

use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub(in crate::editing::session) enum DocumentPatch {
    PendingStyle,
    Compound(Vec<DocumentPatch>),
    Paragraphs {
        before: Vec<ParagraphState>,
        after: Vec<ParagraphState>,
        merge_group: Option<EditGroup>,
        merge_epoch: u64,
    },
    ParagraphInsertion {
        parent_environment_ids: Vec<NodeId>,
        sibling_index: usize,
        paragraph: Box<Paragraph>,
    },
    PageGeometry {
        before: PageGeometry,
        after: PageGeometry,
    },
    LatinFontFamily {
        before: LatinFontFamilyState,
        after: LatinFontFamilyState,
    },
    DocumentFontFamily {
        target: DocumentFontTarget,
        before: Option<String>,
        after: Option<String>,
    },
    EnvironmentCreation {
        container: BlockContainerPath,
        sibling_index: usize,
        paragraph: Box<Paragraph>,
        paragraph_estimated_bytes: usize,
        environment_id: NodeId,
        kind: BlockEnvironmentKind,
        alignment: Option<BlockAlignment>,
    },
    EnvironmentInsertion {
        container: BlockContainerPath,
        sibling_index: usize,
        environment: Box<BlockEnvironment>,
        environment_estimated_bytes: usize,
    },
    BlockBoundaryParagraphs {
        container: BlockContainerPath,
        sibling_index: usize,
        paragraphs: Vec<Paragraph>,
        paragraphs_estimated_bytes: usize,
    },
    EnvironmentDeletion {
        parent_environment_ids: Vec<NodeId>,
        sibling_index: usize,
        environment: Box<BlockEnvironment>,
        environment_estimated_bytes: usize,
        fallback_paragraph: Option<Box<Paragraph>>,
    },
    EnvironmentUnwrap {
        container: BlockContainerPath,
        sibling_index: usize,
        environment: Box<BlockEnvironment>,
        environment_estimated_bytes: usize,
    },
    /// 同一块容器内一段连续块的整体替换；用于插入或修改显示公式、对齐公式块。
    BlockRange {
        container: BlockContainerPath,
        sibling_index: usize,
        before: Vec<Arc<Block>>,
        after: Vec<Arc<Block>>,
    },
    /// 仅记录对齐值与稳定目标路径，避免格式历史复制整个段落或表格子树。
    Alignment {
        target: AlignmentTarget,
        before: Option<BlockAlignment>,
        after: Option<BlockAlignment>,
    },
    /// 行列范围与单元格内容独立，历史仅保留受影响表格的样式规则。
    TableAlignmentRanges {
        container: BlockContainerPath,
        sibling_index: usize,
        table_id: NodeId,
        before: Vec<TableAlignmentRange>,
        after: Vec<TableAlignmentRange>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::editing::session) enum EditGroup {
    InsertText,
    DeleteBackward,
    DeleteForward,
    Composition,
}

impl ParagraphState {
    pub(in crate::editing::session) fn capture(
        document: &Document,
        paragraph_index: &ParagraphIndex,
        paragraph_id: &NodeId,
    ) -> Option<Self> {
        let location = paragraph_index.get(paragraph_id)?;
        if location.paragraph_id != *paragraph_id {
            return None;
        }
        let (paragraph, parent_environment_ids, sibling_index) =
            validated_paragraph_location(&document.body, location)?;
        let paragraph = paragraph.clone();
        let estimated_paragraph_bytes = paragraph_estimated_bytes(&paragraph);
        Some(Self {
            id: paragraph_id.clone(),
            paragraph,
            estimated_paragraph_bytes,
            parent_environment_ids,
            sibling_index,
            is_title: location.is_title,
            container: location.container.clone(),
            document_path: location.document_path.clone(),
        })
    }
}
