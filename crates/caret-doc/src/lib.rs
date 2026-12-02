//! Caret 文档的领域模型与 `.cdoc` 编解码。
//!
//! 本 crate 不执行文件 I/O，也不依赖 Qt、布局或会话状态。未知可选字段
//! 随对应对象保留；未知节点或必需能力产生只读安全预览。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

mod document_units;
mod fragment;
mod model;
mod page_geometry;
mod storage_format;

pub use document_units::DocumentUnits;
pub use fragment::{
    ClipboardFragment, ClipboardFragmentShape, clipboard_fragment_contains_id,
    decode_clipboard_fragment_json, encode_clipboard_fragment_json, regenerate_clipboard_ids,
};
pub use model::{
    Align, Block, BlockAlignment, BlockEnvironment, BlockEnvironmentKind, DEFAULT_FONT_FAMILY,
    DEFAULT_MATH_MATRIX_STYLE, Document, DocumentFontTarget, DocumentSettings, Equation,
    ExplicitBreak, FlowContent, InlineEnvironment, InlineEnvironmentKind,
    InlineEnvironmentTemplateError, InlineEnvironmentTemplates, InlineMath, InlineTextStyle,
    MATH_ACCENTS, MATH_ALIGNED_MATRIX_STYLE, MATH_ATOM_CLASSES, MATH_DELIMITER_SIZES,
    MATH_DELIMITER_VALUES, MATH_MATRIX_STYLES, MATH_TREE_SCHEMA_VERSION,
    MAX_DOCUMENT_NESTING_DEPTH, MAX_MATH_TREE_DEPTH, MAX_MATH_TREE_NODES,
    MAX_MATH_TREE_PAYLOAD_BYTES, MathAccent, MathAccentPlacement, MathAccentRendering,
    MathAlignRow, MathAtomClass, MathContent, MathDelimiterSize, MathFlow, MathMatrixAlignment,
    MathMatrixCellSize, MathMatrixColumnGap, MathMatrixStyle, MathNode, MathNodeKind, MathPathStep,
    MathTree, Media, ModelError, NodeId, OpaqueNode, PageSection, Paragraph, ParagraphContent,
    ParagraphLayoutOverrides, ParagraphLayoutStyle, ParagraphLineSpacing, Run, SoftBreak, Table,
    TableAlignmentAxis, TableAlignmentRange, TableCell, TableRow, TextFlow, ThemeSnapshot,
    default_font_size_centipoints, is_valid_language_tag, is_valid_math_delimiter,
    math_accent_by_command, math_accent_by_value, math_matrix_style,
};
pub use page_geometry::{
    Orientation, PageGeometry, PageGeometryError, PageMargins, PaperSize, millimeters_to_points,
    points_to_millimeters,
};
pub use storage_format::{
    CURRENT_FORMAT_VERSION, CURRENT_THEME_FORMAT_VERSION, CdocFile, CdocFileMetadata,
    DocumentError, OpenedDocument, PreviewReason, ReadOnlyPreview, open,
};
