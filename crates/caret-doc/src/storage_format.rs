//! 验证 `.cdoc` 外层格式、必需能力并提供安全预览/读写类型。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use crate::model::{Block, Document, MathNodeKind, Media, ModelError, deserialize_empty_extra};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
mod math_capabilities;
use math_capabilities::{missing_math_capability, validate_raw_math_feature_declarations};
use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};

pub const CURRENT_FORMAT_VERSION: u32 = 1;
pub const CURRENT_THEME_FORMAT_VERSION: u32 = 1;
const MAX_MEDIA_BYTES: usize = 32 * 1024 * 1024;
const MAX_MEDIA_BASE64_BYTES: usize = MAX_MEDIA_BYTES.div_ceil(3) * 4;
// 模型校验限制文档嵌套深度为 64、数学树深度为 32。JSON 每层需多个容器，
// 因此采用独立的更大上限，同时约束不透明载荷在 serde 中的递归深度。
const MAX_CDOC_JSON_NESTING_DEPTH: usize = 512;
const DEEP_JSON_STACK_BYTES: usize = 8 * 1024 * 1024;

// 数学内容的可编辑性由必需能力声明和对应布局能力共同决定。
const KNOWN_FEATURES: &[&str] = &[
    "caret.env.bold",
    "caret.env.explicit-format-state",
    "caret.env.font",
    "caret.env.inline-text-templates.v1",
    "caret.env.italic",
    "caret.env.section",
    "caret.env.custom",
    "caret.env.templates",
    "caret.font.family-preferences",
    Document::MATH_FEATURE_ALIGN,
    Document::MATH_FEATURE_CONTENT_FLOW_V2,
    Document::MATH_FEATURE_EQUATION,
    Document::MATH_FEATURE_INLINE,
    Document::MATH_FEATURE_SYNTAX_V1,
    Document::BLOCK_ALIGNMENT_FEATURE,
    "caret.paragraph.content-flow.v1",
    "caret.paragraph.layout-settings",
    Document::TABLE_FEATURE,
    "caret.text.default-font-size",
    "caret.text.language-tags",
    "caret.text.underline",
    "caret.theme.snapshot",
];

/// 必须由 envelope 显式声明、否则拒绝打开的能力；数学部分复用统一策略。
fn requires_explicit_feature_declaration(feature: &str) -> bool {
    matches!(
        feature,
        "caret.paragraph.content-flow.v1"
            | "caret.env.inline-text-templates.v1"
            | "caret.text.underline"
            | Document::TABLE_FEATURE
            | Document::BLOCK_ALIGNMENT_FEATURE
    ) || Document::requires_explicit_math_declaration(feature)
}

/// 可供编辑并保存的当前 `.cdoc` 文档。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CdocFile {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub required_features: Vec<String>,
    #[serde(default)]
    pub media: Vec<Media>,
    pub document: Document,
    #[serde(flatten, deserialize_with = "deserialize_empty_extra")]
    pub extra: BTreeMap<String, Value>,
}

/// `.cdoc` 容器信息。编辑会话可单独持有正文，在保存时借用其当前版本。
pub struct CdocFileMetadata {
    format: String,
    version: u32,
    required_features: Vec<String>,
    media: Vec<Media>,
    extra: BTreeMap<String, Value>,
}

impl CdocFileMetadata {
    /// 校验并编码当前正文与原容器信息，按当前正文重新生成必需能力声明。
    pub fn to_bytes(&self, document: &Document) -> Result<Vec<u8>, DocumentError> {
        CdocFileRaw {
            format: &self.format,
            version: self.version,
            required_features: &self.required_features,
            media: &self.media,
            document,
        }
        .encode(&self.extra)
    }
}

impl CdocFile {
    pub fn new(document: Document) -> Result<Self, DocumentError> {
        let mut file = Self {
            format: "caret".to_owned(),
            version: CURRENT_FORMAT_VERSION,
            required_features: Vec::new(),
            media: Vec::new(),
            document,
            extra: BTreeMap::new(),
        };
        file.refresh_required_features();
        file.validate()?;
        Ok(file)
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.document
    }

    pub fn required_features(&self) -> &[String] {
        &self.required_features
    }

    /// 将正文移交给编辑会话，同时保留保存所需的文件元数据。
    pub fn into_parts(self) -> (CdocFileMetadata, Document) {
        (
            CdocFileMetadata {
                format: self.format,
                version: self.version,
                required_features: self.required_features,
                media: self.media,
                extra: self.extra,
            },
            self.document,
        )
    }

    pub fn validate(&self) -> Result<(), DocumentError> {
        let raw = CdocFileRaw::from(self);
        raw.validate_fields(&self.extra)?;
        let declared_features = self
            .required_features
            .iter()
            .map(String::as_str)
            .collect::<std::collections::HashSet<_>>();
        if self.document.required_features().iter().any(|feature| {
            requires_explicit_feature_declaration(feature)
                && !declared_features.contains(feature.as_str())
        }) {
            return Err(DocumentError::ReadOnlyPreview);
        }
        raw.validate_supported()
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, DocumentError> {
        CdocFileRaw::from(self).encode(&self.extra)
    }

    fn refresh_required_features(&mut self) {
        self.required_features = self.document.required_features();
    }
}

impl Serialize for CdocFile {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.validate().map_err(serde::ser::Error::custom)?;
        CdocFileRaw::from(self).serialize(serializer)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CdocFileRaw<'a> {
    format: &'a str,
    version: u32,
    required_features: &'a [String],
    media: &'a [Media],
    document: &'a Document,
}

impl CdocFileRaw<'_> {
    fn validate_fields(&self, extra: &BTreeMap<String, Value>) -> Result<(), DocumentError> {
        if let Some(field) = extra.keys().next() {
            return Err(DocumentError::InvalidDocument(format!(
                "unsupported field in current schema: {field}"
            )));
        }
        if self.format != "caret" {
            return Err(DocumentError::InvalidFormat(self.format.to_owned()));
        }
        if self.version != CURRENT_FORMAT_VERSION {
            return Err(DocumentError::UnsupportedDocumentVersion(self.version));
        }
        self.document.validate()?;
        validate_media(self.media)?;
        validate_feature_list(self.required_features)
    }

    fn validate_supported(&self) -> Result<(), DocumentError> {
        if self
            .required_features
            .iter()
            .any(|feature| !KNOWN_FEATURES.contains(&feature.as_str()))
            || contains_opaque_block(&self.document.body)
        {
            return Err(DocumentError::ReadOnlyPreview);
        }
        if let Some(theme) = self
            .document
            .global_settings
            .theme
            .as_ref()
            .filter(|theme| theme.format_version != CURRENT_THEME_FORMAT_VERSION)
        {
            return Err(DocumentError::UnsupportedThemeVersion(theme.format_version));
        }
        Ok(())
    }

    fn encode(self, extra: &BTreeMap<String, Value>) -> Result<Vec<u8>, DocumentError> {
        validate_feature_list(self.required_features)?;
        if self
            .required_features
            .iter()
            .any(|feature| !KNOWN_FEATURES.contains(&feature.as_str()))
        {
            return Err(DocumentError::ReadOnlyPreview);
        }
        let required_features = self.document.required_features();
        let candidate = CdocFileRaw {
            required_features: &required_features,
            ..self
        };
        candidate.validate_fields(extra)?;
        candidate.validate_supported()?;
        let bytes = serde_json::to_vec_pretty(&candidate)
            .map_err(|error| DocumentError::Serialization(error.to_string()))?;
        validate_json_nesting_depth(&bytes)
            .map_err(|error| DocumentError::Serialization(error.to_string()))?;
        Ok(bytes)
    }
}

impl<'a> From<&'a CdocFile> for CdocFileRaw<'a> {
    fn from(file: &'a CdocFile) -> Self {
        Self {
            format: &file.format,
            version: file.version,
            required_features: &file.required_features,
            media: &file.media,
            document: &file.document,
        }
    }
}

/// 读取 `.cdoc` 的结果；安全预览不能通过该 API 保存。
#[derive(Debug, Clone, PartialEq)]
pub enum OpenedDocument {
    Editable(CdocFile),
    SafePreview(ReadOnlyPreview),
}

impl OpenedDocument {
    pub fn document(&self) -> &Document {
        match self {
            Self::Editable(file) => file.document(),
            Self::SafePreview(preview) => preview.document(),
        }
    }

    pub fn is_read_only(&self) -> bool {
        matches!(self, Self::SafePreview(_))
    }
}

/// 只读安全预览保留完整 DTO 与不透明节点；通用 JSON 视图按需生成。
#[derive(Debug, Clone, PartialEq)]
pub struct ReadOnlyPreview {
    file: CdocFile,
    pub reasons: Vec<PreviewReason>,
}

impl ReadOnlyPreview {
    pub fn document(&self) -> &Document {
        self.file.document()
    }

    /// 仅在调用方需要 JSON 视图时创建，避免打开预览时复制整份文档。
    pub fn to_json_value(&self) -> Result<Value, DocumentError> {
        serde_json::to_value(CdocFileRaw::from(&self.file))
            .map_err(|error| DocumentError::Serialization(error.to_string()))
    }

    pub fn can_save(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewReason {
    UnsupportedRequiredFeature(String),
    MissingRequiredFeature(String),
    UnsupportedNodeKind,
    UnsupportedThemeVersion(u32),
}

/// `.cdoc` 读取、验证或编码失败原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentError {
    InvalidJson(String),
    InvalidFormat(String),
    InvalidDocument(String),
    UnsupportedDocumentVersion(u32),
    UnsupportedThemeVersion(u32),
    InvalidRequiredFeatures(String),
    InvalidMedia(String),
    ReadOnlyPreview,
    Serialization(String),
}

impl Display for DocumentError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidJson(reason) => write!(formatter, "cdoc.invalid_json: {reason}"),
            Self::InvalidFormat(format) => write!(formatter, "cdoc.invalid_format: {format}"),
            Self::InvalidDocument(reason) => write!(formatter, "cdoc.invalid_document: {reason}"),
            Self::UnsupportedDocumentVersion(version) => {
                write!(formatter, "cdoc.unsupported_version: {version}")
            }
            Self::UnsupportedThemeVersion(version) => {
                write!(formatter, "cdoc.unsupported_theme_version: {version}")
            }
            Self::InvalidRequiredFeatures(reason) => {
                write!(formatter, "cdoc.invalid_required_features: {reason}")
            }
            Self::InvalidMedia(reason) => write!(formatter, "cdoc.invalid_media: {reason}"),
            Self::ReadOnlyPreview => write!(formatter, "cdoc.safe_preview_read_only"),
            Self::Serialization(reason) => write!(formatter, "cdoc.serialization: {reason}"),
        }
    }
}

impl std::error::Error for DocumentError {}

impl From<ModelError> for DocumentError {
    fn from(error: ModelError) -> Self {
        Self::InvalidDocument(error.to_string())
    }
}

pub fn open(bytes: &[u8]) -> Result<OpenedDocument, DocumentError> {
    match serde_json::from_slice(bytes) {
        Ok(raw) => return open_raw(raw),
        Err(error) if error.classify() != serde_json::error::Category::Syntax => {
            return Err(DocumentError::InvalidJson(error.to_string()));
        }
        Err(error) => {
            let depth = validate_json_nesting_depth(bytes)?;
            if depth < 128 {
                return Err(DocumentError::InvalidJson(error.to_string()));
            }
        }
    }

    // 模型合法的深层文档可能超过 serde_json 默认递归限制；仅在此例外路径使用
    // 有界的独立栈，避免消耗调用方线程的栈空间。
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("caret-cdoc-decode".to_owned())
            .stack_size(DEEP_JSON_STACK_BYTES)
            .spawn_scoped(scope, || open_bounded_json(bytes))
            .map_err(|error| {
                DocumentError::InvalidJson(format!("could not start bounded decoder: {error}"))
            })?
            .join()
            .map_err(|_| DocumentError::InvalidJson("bounded decoder panicked".to_owned()))?
    })
}

fn validate_json_nesting_depth(bytes: &[u8]) -> Result<usize, DocumentError> {
    let mut depth = 0usize;
    let mut max_depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for byte in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match *byte {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth = depth.saturating_add(1);
                max_depth = max_depth.max(depth);
                if max_depth > MAX_CDOC_JSON_NESTING_DEPTH {
                    return Err(DocumentError::InvalidJson(format!(
                        "JSON nesting limit exceeded (maximum {MAX_CDOC_JSON_NESTING_DEPTH})"
                    )));
                }
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    Ok(max_depth)
}

fn open_bounded_json(bytes: &[u8]) -> Result<OpenedDocument, DocumentError> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    deserializer.disable_recursion_limit();
    let raw = Value::deserialize(&mut deserializer)
        .map_err(|error| DocumentError::InvalidJson(error.to_string()))?;
    deserializer
        .end()
        .map_err(|error| DocumentError::InvalidJson(error.to_string()))?;
    open_raw(raw)
}

fn open_raw(raw: Value) -> Result<OpenedDocument, DocumentError> {
    let object = raw
        .as_object()
        .ok_or_else(|| DocumentError::InvalidDocument("envelope must be an object".to_owned()))?;
    let format = object
        .get("format")
        .and_then(Value::as_str)
        .ok_or_else(|| DocumentError::InvalidFormat("missing or not a string".to_owned()))?;
    if format != "caret" {
        return Err(DocumentError::InvalidFormat(format.to_owned()));
    }
    let version = object
        .get("version")
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| {
            DocumentError::InvalidDocument("version must be a positive integer".to_owned())
        })?;
    if version > CURRENT_FORMAT_VERSION {
        return Err(DocumentError::UnsupportedDocumentVersion(version));
    }
    if version < CURRENT_FORMAT_VERSION {
        return Err(DocumentError::UnsupportedDocumentVersion(version));
    }
    let features = parse_features(object.get("requiredFeatures"))?;
    validate_current_math_encoding(&raw)?;
    validate_raw_math_feature_declarations(&raw, &features)?;
    if features.iter().any(|feature| {
        matches!(
            feature.as_str(),
            "caret.math.content-flow.v1" | "caret.math.text-flow-source-map.v1"
        )
    }) {
        return Err(DocumentError::InvalidDocument(
            "retired math storage capability is not supported".to_owned(),
        ));
    }
    let mut file: CdocFile = serde_json::from_value(raw)
        .map_err(|error| DocumentError::InvalidDocument(error.to_string()))?;
    if file.format != "caret" {
        return Err(DocumentError::InvalidFormat(file.format));
    }
    let required_features = file.document.required_features();
    let declares_inline_templates = features
        .iter()
        .any(|feature| feature == "caret.env.inline-text-templates.v1");
    let uses_inline_templates = required_features
        .iter()
        .any(|feature| feature == "caret.env.inline-text-templates.v1");
    let has_unknown_features = features
        .iter()
        .any(|feature| !KNOWN_FEATURES.contains(&feature.as_str()));
    // 当前主题明确声明了模板能力时，其他未知能力只影响可编辑性。
    let can_validate_template_schema = (declares_inline_templates
        || (!uses_inline_templates && !has_unknown_features))
        && file
            .document
            .global_settings
            .theme
            .as_ref()
            .is_none_or(|theme| theme.format_version == CURRENT_THEME_FORMAT_VERSION);
    file.document
        .validate_decoded(can_validate_template_schema)?;
    validate_media(&file.media)?;
    let mut reasons: Vec<PreviewReason> = features
        .iter()
        .filter(|feature| !KNOWN_FEATURES.contains(&feature.as_str()))
        .map(|feature| PreviewReason::UnsupportedRequiredFeature(feature.clone()))
        .collect();
    let declared_features = features
        .iter()
        .map(String::as_str)
        .collect::<std::collections::HashSet<_>>();
    for feature in required_features {
        if requires_explicit_feature_declaration(&feature)
            && !declared_features.contains(feature.as_str())
        {
            if Document::requires_explicit_math_declaration(&feature) {
                return Err(missing_math_capability(&feature));
            }
            reasons.push(PreviewReason::MissingRequiredFeature(feature.clone()));
        } else if !KNOWN_FEATURES.contains(&feature.as_str())
            && !declared_features.contains(feature.as_str())
        {
            reasons.push(PreviewReason::UnsupportedRequiredFeature(feature.clone()));
        }
    }
    if contains_opaque_block(&file.document.body) {
        reasons.push(PreviewReason::UnsupportedNodeKind);
    }
    if let Some(theme) = file
        .document
        .global_settings
        .theme
        .as_ref()
        .filter(|theme| theme.format_version != CURRENT_THEME_FORMAT_VERSION)
    {
        reasons.push(PreviewReason::UnsupportedThemeVersion(theme.format_version));
    }
    if reasons.is_empty() {
        // 正文、媒体和特性列表已在上方校验；避免对整棵文档树重复遍历。
        file.refresh_required_features();
        Ok(OpenedDocument::Editable(file))
    } else {
        Ok(OpenedDocument::SafePreview(ReadOnlyPreview {
            file,
            reasons,
        }))
    }
}

fn validate_current_math_encoding(raw: &Value) -> Result<(), DocumentError> {
    visit_known_document_nodes(raw, |event| match event {
        KnownDocumentNode::MathCarrier { carrier, raw } => match carrier {
            MathCarrierKind::Equation | MathCarrierKind::InlineMath => {
                inspect_math_tree_encoding(raw.get("mathTree"))
            }
            MathCarrierKind::Align => {
                // 先按单元格检查 schema 版本与编码，再报退役 source 字段，保持原错误顺序。
                for cell in raw_cells(raw) {
                    inspect_math_tree_encoding(Some(cell))?;
                }
                if raw.contains_key("source") {
                    return Err(retired_math_field("align.source"));
                }
                Ok(())
            }
        },
        KnownDocumentNode::ParagraphText(raw) => reject_legacy_text_node(raw),
        KnownDocumentNode::LegacyInlineRun => Err(retired_math_field("legacy inline run node")),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MathCarrierKind {
    Equation,
    Align,
    InlineMath,
}

pub(super) enum KnownDocumentNode<'a> {
    MathCarrier {
        carrier: MathCarrierKind,
        raw: &'a Map<String, Value>,
    },
    ParagraphText(&'a Map<String, Value>),
    LegacyInlineRun,
}

fn raw_cells(object: &Map<String, Value>) -> impl Iterator<Item = &Value> {
    object
        .get("rows")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("cells").and_then(Value::as_array))
        .flatten()
}

/// 沿文档中的已知容器导航并只发出已知节点事件；未知节点及其后代是边界。
/// 子节点顺序保持存储顺序，块环境按正文后标题遍历，与退役字段校验原顺序一致。
pub(super) fn visit_known_document_nodes<E>(
    raw: &Value,
    mut visit: impl FnMut(KnownDocumentNode<'_>) -> Result<(), E>,
) -> Result<(), E> {
    fn visit_blocks<'a, E>(
        blocks: &'a [Value],
        visit: &mut impl FnMut(KnownDocumentNode<'a>) -> Result<(), E>,
    ) -> Result<(), E> {
        for block in blocks {
            let Some(object) = block.as_object() else {
                continue;
            };
            match object.get("type").and_then(Value::as_str) {
                Some("equation") => visit(KnownDocumentNode::MathCarrier {
                    carrier: MathCarrierKind::Equation,
                    raw: object,
                })?,
                Some("align") => visit(KnownDocumentNode::MathCarrier {
                    carrier: MathCarrierKind::Align,
                    raw: object,
                })?,
                Some("paragraph") => {
                    visit_inlines(object.get("inlines").and_then(Value::as_array), visit)?
                }
                Some("table") => {
                    for cell in raw_cells(object) {
                        if let Some(children) = cell.get("blocks").and_then(Value::as_array) {
                            visit_blocks(children, visit)?;
                        }
                    }
                }
                Some("environment")
                    if matches!(
                        crate::model::known_environment_kind(object),
                        Some(crate::model::KnownEnvironmentKind::Block(_))
                    ) =>
                {
                    if let Some(children) = object.get("children").and_then(Value::as_array) {
                        visit_blocks(children, visit)?;
                    }
                    if let Some(title) = object.get("title") {
                        visit_inlines(title.get("inlines").and_then(Value::as_array), visit)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn visit_inlines<'a, E>(
        inlines: Option<&'a Vec<Value>>,
        visit: &mut impl FnMut(KnownDocumentNode<'a>) -> Result<(), E>,
    ) -> Result<(), E> {
        let Some(inlines) = inlines else {
            return Ok(());
        };
        for inline in inlines {
            let Some(object) = inline.as_object() else {
                continue;
            };
            match object.get("type").and_then(Value::as_str) {
                Some("inlineMath") => visit(KnownDocumentNode::MathCarrier {
                    carrier: MathCarrierKind::InlineMath,
                    raw: object,
                })?,
                Some("text") => visit(KnownDocumentNode::ParagraphText(object))?,
                Some("run") => visit(KnownDocumentNode::LegacyInlineRun)?,
                Some("environment") if is_known_inline_environment(object) => {
                    visit_inlines(object.get("children").and_then(Value::as_array), visit)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    if let Some(body) = raw
        .get("document")
        .and_then(|document| document.get("body"))
        .and_then(Value::as_array)
    {
        visit_blocks(body, &mut visit)?;
    }
    Ok(())
}

fn inspect_math_tree_encoding(value: Option<&Value>) -> Result<(), DocumentError> {
    let Some(tree) = value.and_then(Value::as_object) else {
        return Ok(());
    };
    let current_version = crate::model::MATH_TREE_SCHEMA_VERSION as u64;
    let Some(version) = tree.get("schemaVersion").and_then(Value::as_u64) else {
        return Err(DocumentError::InvalidDocument(
            "math tree schema version is missing or not an integer".to_owned(),
        ));
    };
    if version < current_version {
        return Err(DocumentError::InvalidDocument(
            "retired math tree schema is not supported".to_owned(),
        ));
    }
    if version > current_version {
        // 更高版本不做向前兼容，也不作为 Opaque 保留或进入只读安全预览。
        return Err(DocumentError::InvalidDocument(format!(
            "future math tree schema {version} is not supported"
        )));
    }
    // 只有当前 schema 才继续检查退役字段与已知节点编码。
    if tree.contains_key("source") {
        return Err(retired_math_field("mathTree.source"));
    }
    if crate::model::supported_math_tree(value) == crate::model::MathTreeSupport::Invalid {
        return Err(DocumentError::InvalidDocument(
            "invalid known math node encoding".to_owned(),
        ));
    }
    inspect_math_flow_encoding(tree.get("root"))
}

fn inspect_math_flow_encoding(value: Option<&Value>) -> Result<(), DocumentError> {
    inspect_math_flow_encoding_with_parent(value, None)
}

fn inspect_math_flow_encoding_with_parent(
    value: Option<&Value>,
    parent: Option<MathNodeKind>,
) -> Result<(), DocumentError> {
    let Some(flow) = value.and_then(Value::as_object) else {
        return Ok(());
    };
    if flow.contains_key("sourceRange") {
        return Err(retired_math_field("MathFlow.sourceRange"));
    }
    if let Some(items) = flow.get("content").and_then(Value::as_array) {
        for item in items {
            let Some(object) = item.as_object() else {
                continue;
            };
            match object.get("type").and_then(Value::as_str) {
                Some("math") => {
                    // 未知 kind 或未知节点保持不透明，退役字段扫描不递归进入其中。
                    let Some(kind) = MathNodeKind::supported_from_storage(object, parent) else {
                        continue;
                    };
                    if object.contains_key("sourceRange") {
                        return Err(retired_math_field("MathNode.sourceRange"));
                    }
                    if let Some(children) = object.get("children").and_then(Value::as_array) {
                        for child in children {
                            inspect_math_flow_encoding_with_parent(Some(child), Some(kind))?;
                        }
                    }
                }
                Some("text") => {
                    reject_legacy_text_node(object)?;
                    inspect_text_flow_encoding(object)?;
                }
                Some("run") => return Err(retired_math_field("legacy inline run node")),
                Some("environment") if is_known_inline_environment(object) => {
                    if object.contains_key("sourceRange") {
                        return Err(retired_math_field("inline environment sourceRange"));
                    }
                    if let Some(children) = object.get("children").and_then(Value::as_array) {
                        for child in children {
                            inspect_math_content_encoding(child)?;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn inspect_math_content_encoding(value: &Value) -> Result<(), DocumentError> {
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    match object.get("type").and_then(Value::as_str) {
        Some("math") => {
            // 未知 kind 或未知节点保持不透明，退役字段扫描不递归进入其中。
            let Some(kind) = MathNodeKind::supported_from_storage(object, None) else {
                return Ok(());
            };
            if object.contains_key("sourceRange") {
                return Err(retired_math_field("MathNode.sourceRange"));
            }
            if let Some(children) = object.get("children").and_then(Value::as_array) {
                for child in children {
                    inspect_math_flow_encoding_with_parent(Some(child), Some(kind))?;
                }
            }
            Ok(())
        }
        Some("text") => {
            reject_legacy_text_node(object)?;
            inspect_text_flow_encoding(object)
        }
        Some("run") => Err(retired_math_field("legacy inline run node")),
        Some("environment") if is_known_inline_environment(object) => {
            if object.contains_key("sourceRange") {
                return Err(retired_math_field("inline environment sourceRange"));
            }
            if let Some(children) = object.get("children").and_then(Value::as_array) {
                for child in children {
                    inspect_math_content_encoding(child)?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(super) fn is_known_inline_environment(object: &serde_json::Map<String, Value>) -> bool {
    matches!(
        crate::model::known_environment_kind(object),
        Some(crate::model::KnownEnvironmentKind::Inline(_))
    )
}

fn inspect_text_flow_encoding(
    object: &serde_json::Map<String, Value>,
) -> Result<(), DocumentError> {
    if object.contains_key("sourceRange") {
        return Err(retired_math_field("TextFlow.sourceRange"));
    }
    if object.contains_key("sourceMap") {
        return Err(retired_math_field("TextFlow.sourceMap"));
    }
    Ok(())
}

fn reject_legacy_text_node(object: &serde_json::Map<String, Value>) -> Result<(), DocumentError> {
    if object.contains_key("text") {
        return Err(retired_math_field("legacy string TextContent"));
    }
    Ok(())
}

fn retired_math_field(name: &str) -> DocumentError {
    DocumentError::InvalidDocument(format!("retired math field is not supported: {name}"))
}

fn parse_features(raw: Option<&Value>) -> Result<Vec<String>, DocumentError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let Some(values) = raw.as_array() else {
        return Err(DocumentError::InvalidRequiredFeatures(
            "requiredFeatures must be an array".to_owned(),
        ));
    };
    let mut features = Vec::<String>::with_capacity(values.len());
    for value in values {
        let Some(feature) = value.as_str() else {
            return Err(DocumentError::InvalidRequiredFeatures(
                "feature identifiers must be strings".to_owned(),
            ));
        };
        if feature.is_empty() {
            return Err(DocumentError::InvalidRequiredFeatures(format!(
                "empty feature identifier {feature:?}"
            )));
        }
        if features
            .last()
            .is_some_and(|previous| previous.as_str() >= feature)
        {
            return Err(DocumentError::InvalidRequiredFeatures(
                "feature identifiers must be sorted and unique".to_owned(),
            ));
        }
        features.push(feature.to_owned());
    }
    Ok(features)
}

fn validate_feature_list(features: &[String]) -> Result<(), DocumentError> {
    if features.iter().any(String::is_empty)
        || features.windows(2).any(|window| window[0] >= window[1])
    {
        return Err(DocumentError::InvalidRequiredFeatures(
            "feature identifiers must be non-empty, sorted, and unique".to_owned(),
        ));
    }
    Ok(())
}

fn validate_media(media: &[Media]) -> Result<(), DocumentError> {
    let mut ids = std::collections::BTreeSet::new();
    for item in media {
        if let Some(field) = item.extra.keys().next() {
            return Err(DocumentError::InvalidDocument(format!(
                "Media has unknown field: {field}"
            )));
        }
        if item.id.is_empty() || !ids.insert(&item.id) {
            return Err(DocumentError::InvalidMedia(format!(
                "empty or duplicate media id {:?}",
                item.id
            )));
        }
        if item.media_type.is_empty() {
            return Err(DocumentError::InvalidMedia("mediaType is empty".to_owned()));
        }
        validate_base64(&item.data)?;
    }
    Ok(())
}

fn validate_base64(data: &str) -> Result<(), DocumentError> {
    if data.len() > MAX_MEDIA_BASE64_BYTES {
        return Err(DocumentError::InvalidMedia(
            "base64 payload is malformed or exceeds 32 MiB".to_owned(),
        ));
    }

    let mut decoder = base64::read::DecoderReader::new(
        data.as_bytes(),
        &base64::engine::general_purpose::STANDARD,
    );
    let decoded_bytes = std::io::copy(&mut decoder, &mut std::io::sink())
        .map_err(|_| DocumentError::InvalidMedia("base64 payload is malformed".to_owned()))?;
    if decoded_bytes > MAX_MEDIA_BYTES as u64 {
        return Err(DocumentError::InvalidMedia(
            "decoded media payload exceeds 32 MiB".to_owned(),
        ));
    }
    Ok(())
}

fn contains_opaque_block(blocks: &[Block]) -> bool {
    blocks.iter().any(|block| match block {
        Block::Opaque(_) => true,
        Block::Paragraph(paragraph) => paragraph.inlines.iter().any(contains_opaque_inline),
        Block::Environment(environment) => {
            environment
                .title
                .as_ref()
                .is_some_and(|title| title.inlines.iter().any(contains_opaque_inline))
                || contains_opaque_block(&environment.children)
        }
        Block::Equation(equation) => contains_opaque_math_flow(&equation.math_tree.root),
        Block::Align(align) => align.rows.iter().any(|row| {
            row.cells
                .iter()
                .any(|tree| contains_opaque_math_flow(&tree.root))
        }),
        Block::Table(table) => table.rows.iter().any(|row| {
            row.cells
                .iter()
                .any(|cell| contains_opaque_block(&cell.blocks))
        }),
        Block::ExplicitBreak(_) => false,
    })
}

fn contains_opaque_inline(content: &crate::model::ParagraphContent) -> bool {
    use crate::model::ParagraphContent;
    match content {
        ParagraphContent::Opaque(_) => true,
        ParagraphContent::Environment(environment) => {
            environment.children.iter().any(contains_opaque_inline)
        }
        ParagraphContent::Math(math) => contains_opaque_math_flow(&math.math_tree.root),
        ParagraphContent::Text(_) | ParagraphContent::SoftBreak(_) => false,
    }
}

fn contains_opaque_math_flow(flow: &crate::model::MathFlow) -> bool {
    flow.content.iter().any(contains_opaque_math_content)
}

fn contains_opaque_math_content(content: &crate::model::MathContent) -> bool {
    use crate::model::MathContent;
    match content {
        MathContent::Opaque(_) => true,
        MathContent::Math(node) => node.children.iter().any(contains_opaque_math_flow),
        MathContent::Environment(environment) => environment
            .children
            .iter()
            .any(contains_opaque_math_content),
        MathContent::Text(_) | MathContent::SoftBreak(_) => false,
    }
}

#[cfg(test)]
mod tests;
