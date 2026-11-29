//! 校验文档设置、节点树和语言标签。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::*;
use std::collections::HashSet;

pub const MAX_DOCUMENT_NESTING_DEPTH: usize = 64;

impl Document {
    pub fn validate(&self) -> Result<(), ModelError> {
        self.validate_with_template_semantics(true, false)
    }

    pub(crate) fn validate_for_safe_preview(&self) -> Result<(), ModelError> {
        self.validate_with_template_semantics(false, false)
    }

    /// 校验经 `.cdoc` 解码器确认的载体，包括因未知子节点而保留的已知数学 ID。
    pub(crate) fn validate_decoded(
        &self,
        validate_template_semantics: bool,
    ) -> Result<(), ModelError> {
        self.validate_with_template_semantics(validate_template_semantics, true)
    }

    fn validate_with_template_semantics(
        &self,
        validate_template_semantics: bool,
        scan_decoded_opaque_math_ids: bool,
    ) -> Result<(), ModelError> {
        reject_unknown_extra("Document", &self.extra)?;
        reject_unknown_extra("DocumentSettings", &self.global_settings.extra)?;
        if let Some(theme) = &self.global_settings.theme
            && theme.format_version == crate::CURRENT_THEME_FORMAT_VERSION
        {
            reject_unknown_extra("ThemeSnapshot", &theme.extra)?;
        }
        if self.page_sections.len() != 1 {
            return Err(ModelError::InvalidDocument(format!(
                "M0 requires exactly one PageSection, got {}",
                self.page_sections.len()
            )));
        }
        let mut ids = HashSet::new();
        if let Some(language) = &self.global_settings.default_language {
            validate_language_tag(language)?;
        }
        if self.global_settings.default_font_size_centipoints == 0 {
            return Err(ModelError::InvalidDocument(
                "default font size must be positive".to_owned(),
            ));
        }
        validate_font_family(
            self.global_settings.default_font_family.as_deref(),
            "defaultFontFamily",
        )?;
        validate_font_family(
            self.global_settings.default_cjk_font_family.as_deref(),
            "defaultCjkFontFamily",
        )?;
        validate_font_family(
            self.global_settings.default_math_font_family.as_deref(),
            "defaultMathFontFamily",
        )?;
        if self
            .global_settings
            .default_code_font_family
            .trim()
            .is_empty()
        {
            return Err(ModelError::InvalidDocument(
                "defaultCodeFontFamily must not be empty".to_owned(),
            ));
        }
        self.global_settings.paragraph_layout.validate()?;
        validate_unique_script_keys(self.global_settings.script_font_families.keys())?;
        validate_unique_script_keys(self.global_settings.language_script_font_families.keys())?;
        for family in self.global_settings.script_font_families.values() {
            validate_font_family(Some(family), "scriptFontFamilies")?;
        }
        for languages in self.global_settings.language_script_font_families.values() {
            validate_unique_language_keys(languages.keys())?;
            for family in languages.values() {
                validate_font_family(Some(family), "languageScriptFontFamilies")?;
            }
            for language in languages.keys() {
                validate_language_tag(language)?;
            }
        }
        for section in &self.page_sections {
            reject_unknown_extra("PageSection", &section.extra)?;
            insert_id(&mut ids, &section.id)?;
            section.geometry().map_err(ModelError::from)?;
        }
        let mut count = 0usize;
        for block in &self.body {
            validate_block(
                block,
                0,
                0,
                &mut ids,
                &mut count,
                scan_decoded_opaque_math_ids,
            )?;
        }
        if validate_template_semantics {
            let templates =
                InlineEnvironmentTemplates::from_theme(self.global_settings.theme.as_ref())
                    .map_err(|error| ModelError::InvalidDocument(error.to_string()))?;
            for block in &self.body {
                validate_inline_environment_templates(block, &templates)?;
            }
        }
        Ok(())
    }
}

fn validate_inline_environment_templates(
    block: &Block,
    templates: &InlineEnvironmentTemplates,
) -> Result<(), ModelError> {
    match block {
        Block::Paragraph(paragraph) => {
            for content in &paragraph.inlines {
                validate_paragraph_inline_templates(content, templates)?;
            }
        }
        Block::Environment(environment) => {
            if let Some(title) = &environment.title {
                for content in &title.inlines {
                    validate_paragraph_inline_templates(content, templates)?;
                }
            }
            for child in &environment.children {
                validate_inline_environment_templates(child, templates)?;
            }
        }
        Block::Table(table) => {
            for row in &table.rows {
                for cell in &row.cells {
                    for child in &cell.blocks {
                        validate_inline_environment_templates(child, templates)?;
                    }
                }
            }
        }
        Block::Equation(equation) => {
            validate_math_flow_inline_templates(&equation.math_tree.root, templates)?;
        }
        Block::Align(align) => {
            for cell in align.rows.iter().flat_map(|row| &row.cells) {
                validate_math_flow_inline_templates(&cell.root, templates)?;
            }
        }
        Block::ExplicitBreak(_) | Block::Opaque(_) => {}
    }
    Ok(())
}

fn validate_paragraph_inline_templates(
    content: &ParagraphContent,
    templates: &InlineEnvironmentTemplates,
) -> Result<(), ModelError> {
    match content {
        ParagraphContent::Environment(environment) => {
            if environment.kind != InlineEnvironmentKind::Alignment {
                environment
                    .resolved_text_style(templates)
                    .map_err(|error| ModelError::InvalidDocument(error.to_string()))?;
            }
            for child in &environment.children {
                validate_paragraph_inline_templates(child, templates)?;
            }
        }
        ParagraphContent::Math(math) => {
            validate_math_flow_inline_templates(&math.math_tree.root, templates)?;
        }
        ParagraphContent::Text(_)
        | ParagraphContent::SoftBreak(_)
        | ParagraphContent::Opaque(_) => {}
    }
    Ok(())
}

fn validate_math_flow_inline_templates(
    flow: &MathFlow,
    templates: &InlineEnvironmentTemplates,
) -> Result<(), ModelError> {
    for content in &flow.content {
        match content {
            MathContent::Environment(environment) => {
                if environment.kind != InlineEnvironmentKind::Alignment {
                    environment
                        .resolved_text_style(templates)
                        .map_err(|error| ModelError::InvalidDocument(error.to_string()))?;
                }
                for child in &environment.children {
                    validate_math_content_inline_templates(child, templates)?;
                }
            }
            MathContent::Math(node) => {
                for operand in &node.children {
                    validate_math_flow_inline_templates(operand, templates)?;
                }
            }
            MathContent::Text(_) | MathContent::SoftBreak(_) | MathContent::Opaque(_) => {}
        }
    }
    Ok(())
}

fn validate_math_content_inline_templates(
    content: &MathContent,
    templates: &InlineEnvironmentTemplates,
) -> Result<(), ModelError> {
    match content {
        MathContent::Environment(environment) => {
            if environment.kind != InlineEnvironmentKind::Alignment {
                environment
                    .resolved_text_style(templates)
                    .map_err(|error| ModelError::InvalidDocument(error.to_string()))?;
            }
            for child in &environment.children {
                validate_math_content_inline_templates(child, templates)?;
            }
        }
        MathContent::Math(node) => {
            for operand in &node.children {
                validate_math_flow_inline_templates(operand, templates)?;
            }
        }
        MathContent::Text(_) | MathContent::SoftBreak(_) | MathContent::Opaque(_) => {}
    }
    Ok(())
}

impl MathTree {
    /// 校验独立数学树的 schema、深度、源范围、节点属性、操作数形状和树内 ID 唯一性。
    pub fn validate(&self) -> Result<(), ModelError> {
        validate_math_tree(self, &mut HashSet::new(), &mut 0)
    }
}

impl Align {
    /// 校验独立对齐公式及其所有行/cell 的 schema、资源预算和全局唯一 ID。
    pub fn validate(&self) -> Result<(), ModelError> {
        let mut node_count = 0;
        validate_depth(0, &mut node_count)?;
        validate_align(self, 0, &mut HashSet::new(), &mut node_count)
    }
}

fn validate_font_family(family: Option<&str>, field: &str) -> Result<(), ModelError> {
    if family.is_some_and(|family| family.trim().is_empty()) {
        return Err(ModelError::InvalidDocument(format!(
            "font family in {field} must not be empty"
        )));
    }
    Ok(())
}

fn validate_unique_script_keys<'a>(
    keys: impl Iterator<Item = &'a String>,
) -> Result<(), ModelError> {
    let mut normalized = HashSet::new();
    for key in keys {
        if key.len() != 4 || !key.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Err(ModelError::InvalidDocument(format!(
                "invalid Unicode Script key: {key}"
            )));
        }
        if !normalized.insert(key.to_ascii_lowercase()) {
            return Err(ModelError::InvalidDocument(format!(
                "duplicate Unicode Script key: {key}"
            )));
        }
    }
    Ok(())
}

fn validate_unique_language_keys<'a>(
    keys: impl Iterator<Item = &'a String>,
) -> Result<(), ModelError> {
    let mut normalized = HashSet::new();
    for key in keys {
        if !normalized.insert(key.to_ascii_lowercase()) {
            return Err(ModelError::InvalidDocument(format!(
                "duplicate BCP 47 language key: {key}"
            )));
        }
    }
    Ok(())
}

impl ParagraphLayoutStyle {
    fn validate(&self) -> Result<(), ModelError> {
        reject_unknown_extra("ParagraphLayoutStyle", &self.extra)?;
        validate_line_spacing(&self.line_spacing)?;
        Ok(())
    }
}

impl ParagraphLayoutOverrides {
    fn validate(&self) -> Result<(), ModelError> {
        reject_unknown_extra("ParagraphLayoutOverrides", &self.extra)?;
        validate_non_align_alignment(self.alignment, "ParagraphLayoutOverrides")?;
        if let Some(spacing) = &self.line_spacing {
            validate_line_spacing(spacing)?;
        }
        Ok(())
    }
}

fn validate_line_spacing(spacing: &ParagraphLineSpacing) -> Result<(), ModelError> {
    match spacing {
        ParagraphLineSpacing::Multiple { percent: 0, .. }
        | ParagraphLineSpacing::AtLeast {
            min_centipoints: 0, ..
        }
        | ParagraphLineSpacing::Exactly { centipoints: 0, .. } => {
            return Err(ModelError::InvalidDocument(
                "paragraph line spacing must be positive".to_owned(),
            ));
        }
        ParagraphLineSpacing::Natural { extra }
        | ParagraphLineSpacing::Multiple { extra, .. }
        | ParagraphLineSpacing::AtLeast { extra, .. }
        | ParagraphLineSpacing::Exactly { extra, .. } => {
            reject_unknown_extra("ParagraphLineSpacing", extra)?;
        }
    }
    Ok(())
}

fn insert_id<'a>(ids: &mut HashSet<&'a str>, id: &'a NodeId) -> Result<(), ModelError> {
    if id.0.is_empty() || id.0.len() > 128 || id.0.chars().any(char::is_control) {
        return Err(ModelError::InvalidNodeId(id.0.clone()));
    }
    if !ids.insert(id.0.as_str()) {
        return Err(ModelError::DuplicateNodeId(id.0.clone()));
    }
    Ok(())
}

fn validate_block<'a>(
    block: &'a Block,
    depth: usize,
    table_depth: usize,
    ids: &mut HashSet<&'a str>,
    node_count: &mut usize,
    scan_decoded_opaque_math_ids: bool,
) -> Result<(), ModelError> {
    validate_depth(depth, node_count)?;
    match block {
        Block::Paragraph(paragraph) => validate_paragraph(
            paragraph,
            depth,
            ids,
            node_count,
            scan_decoded_opaque_math_ids,
        ),
        Block::Equation(equation) => {
            reject_unknown_extra("Equation", &equation.extra)?;
            insert_id(ids, &equation.id)?;
            validate_math_tree(&equation.math_tree, ids, node_count)
        }
        Block::Align(align) => validate_align(align, depth, ids, node_count),
        Block::Environment(environment) => {
            reject_unknown_extra("BlockEnvironment", &environment.extra)?;
            let allowed = match environment.kind {
                BlockEnvironmentKind::Custom => &["displayName"][..],
                BlockEnvironmentKind::Section | BlockEnvironmentKind::Alignment => &[],
            };
            validate_registered_props("BlockEnvironment", &environment.props, allowed)?;
            if environment.kind != BlockEnvironmentKind::Alignment {
                validate_non_align_alignment(environment.alignment, "BlockEnvironment")?;
            }
            if environment.kind == BlockEnvironmentKind::Alignment
                && (environment.alignment.is_none()
                    || environment.definition_id.is_some()
                    || !environment.props.is_empty()
                    || environment.title.is_some()
                    || environment.children.len() != 1
                    || !matches!(environment.children.first(), Some(Block::Paragraph(_))))
            {
                return Err(ModelError::InvalidDocument(
                    "Alignment block requires one Paragraph, explicit alignment, and no title or definition"
                        .to_owned(),
                ));
            }
            insert_id(ids, &environment.id)?;
            if environment.kind == BlockEnvironmentKind::Custom
                && environment
                    .props
                    .get("displayName")
                    .is_some_and(|value| !custom_display_name_is_valid(value))
            {
                return Err(ModelError::InvalidDocument(
                    "custom environment displayName must be non-empty text up to 128 characters"
                        .to_owned(),
                ));
            }
            for child in &environment.children {
                validate_block(
                    child,
                    depth + 1,
                    table_depth,
                    ids,
                    node_count,
                    scan_decoded_opaque_math_ids,
                )?;
            }
            if let Some(title) = &environment.title {
                validate_paragraph(
                    title,
                    depth + 1,
                    ids,
                    node_count,
                    scan_decoded_opaque_math_ids,
                )?;
            }
            Ok(())
        }
        Block::Table(table) => validate_table(
            table,
            depth,
            table_depth,
            ids,
            node_count,
            scan_decoded_opaque_math_ids,
        ),
        Block::ExplicitBreak(page_break) => {
            reject_unknown_extra("ExplicitBreak", &page_break.extra)?;
            if !page_break.is_page() {
                return Err(ModelError::InvalidDocument(format!(
                    "unsupported ExplicitBreak kind: {}",
                    page_break.kind
                )));
            }
            Ok(())
        }
        Block::Opaque(node) if scan_decoded_opaque_math_ids => {
            validate_opaque_math_ids(&node.raw, ids)
        }
        Block::Opaque(_) => Ok(()),
    }
}

/// 表格行列上限与嵌套上限见文档位置规范。
const MAX_TABLE_ROWS: usize = 32_767;
const MAX_TABLE_COLUMNS: usize = 63;
const MAX_TABLE_NESTING: usize = 24;

/// 校验表格结构；表格树自身的行/单元格不计文档嵌套深度。
fn validate_table<'a>(
    table: &'a Table,
    depth: usize,
    table_depth: usize,
    ids: &mut HashSet<&'a str>,
    node_count: &mut usize,
    scan_decoded_opaque_math_ids: bool,
) -> Result<(), ModelError> {
    insert_id(ids, &table.id)?;
    if table_depth >= MAX_TABLE_NESTING {
        return Err(ModelError::InvalidDocument(
            "table nesting limit exceeded".to_owned(),
        ));
    }
    if table.rows.is_empty() || table.rows.len() > MAX_TABLE_ROWS {
        return Err(ModelError::InvalidDocument(
            "table must have between 1 and 32767 rows".to_owned(),
        ));
    }
    let column_count = table.rows[0].cells.len();
    if column_count == 0 || column_count > MAX_TABLE_COLUMNS {
        return Err(ModelError::InvalidDocument(
            "table row must have between 1 and 63 cells".to_owned(),
        ));
    }
    table.validate_alignment_ranges(&table.alignment_ranges)?;
    for row in &table.rows {
        insert_id(ids, &row.id)?;
        count_document_node(node_count)?;
        if row.cells.len() != column_count {
            return Err(ModelError::InvalidDocument(
                "table rows must have the same number of cells".to_owned(),
            ));
        }
        for cell in &row.cells {
            validate_non_align_alignment(cell.alignment, "TableCell")?;
            insert_id(ids, &cell.id)?;
            count_document_node(node_count)?;
            if cell.blocks.is_empty() {
                return Err(ModelError::InvalidDocument(
                    "table cell must contain at least one block".to_owned(),
                ));
            }
            for child in &cell.blocks {
                validate_block(
                    child,
                    depth + 1,
                    table_depth + 1,
                    ids,
                    node_count,
                    scan_decoded_opaque_math_ids,
                )?;
            }
        }
    }
    Ok(())
}

pub(super) fn validate_table_alignment_ranges(
    ranges: &[super::TableAlignmentRange],
    row_count: usize,
    column_count: usize,
) -> Result<(), ModelError> {
    use super::TableAlignmentAxis;
    use std::collections::BTreeMap;

    let mut ranges_by_axis = BTreeMap::<TableAlignmentAxis, Vec<(usize, usize)>>::new();
    for range in ranges {
        let limit = match range.axis {
            TableAlignmentAxis::Row => row_count,
            TableAlignmentAxis::Column => column_count,
        };
        if range.start >= range.end || range.end > limit {
            return Err(ModelError::InvalidDocument(
                "table alignment range must be a nonempty in-bounds half-open range".to_owned(),
            ));
        }
        validate_non_align_alignment(Some(range.alignment), "TableAlignmentRange")?;
        ranges_by_axis
            .entry(range.axis)
            .or_default()
            .push((range.start, range.end));
    }
    for ranges in ranges_by_axis.values_mut() {
        ranges.sort_unstable();
        if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
            return Err(ModelError::InvalidDocument(
                "table alignment ranges on the same axis must not overlap".to_owned(),
            ));
        }
    }
    Ok(())
}

fn validate_align<'a>(
    align: &'a Align,
    depth: usize,
    ids: &mut HashSet<&'a str>,
    node_count: &mut usize,
) -> Result<(), ModelError> {
    insert_id(ids, &align.id)?;
    reject_retired_math_fields(&align.extra, &["source"])?;
    reject_unknown_extra("Align", &align.extra)?;
    for row in &align.rows {
        validate_depth(depth + 1, node_count)?;
        reject_unknown_extra("MathAlignRow", &row.extra)?;
        insert_id(ids, &row.id)?;
        for cell in &row.cells {
            validate_math_tree(cell, ids, node_count)?;
        }
    }
    Ok(())
}

fn validate_non_align_alignment(
    alignment: Option<BlockAlignment>,
    node: &str,
) -> Result<(), ModelError> {
    if alignment == Some(BlockAlignment::AlignmentPoints) {
        return Err(ModelError::InvalidDocument(format!(
            "alignmentPoints is invalid on {node}"
        )));
    }
    Ok(())
}

pub(crate) fn custom_display_name_is_valid(value: &Value) -> bool {
    value.as_str().is_some_and(|name| {
        !name.trim().is_empty()
            && name.chars().count() <= 128
            && !name.chars().any(char::is_control)
    })
}

fn validate_paragraph<'a>(
    paragraph: &'a Paragraph,
    depth: usize,
    ids: &mut HashSet<&'a str>,
    node_count: &mut usize,
    scan_decoded_opaque_math_ids: bool,
) -> Result<(), ModelError> {
    validate_depth(depth, node_count)?;
    insert_id(ids, &paragraph.id)?;
    reject_unknown_extra("Paragraph", &paragraph.extra)?;
    if let Some(language) = &paragraph.language {
        validate_language_tag(language)?;
    }
    if let Some(layout) = &paragraph.layout {
        layout.validate()?;
    }
    if !paragraph.mark_style.is_empty() {
        return Err(ModelError::InvalidDocument(
            "Paragraph markStyle must be empty".to_owned(),
        ));
    }
    for property in ["fontFamily", "bold", "italic"] {
        if paragraph.props.contains_key(property) {
            return Err(ModelError::ForbiddenDirectFormat {
                node: "Paragraph".to_owned(),
                property: property.to_owned(),
            });
        }
    }
    validate_registered_props("Paragraph", &paragraph.props, &["outlineLevel"])?;
    if paragraph.props.contains_key("outlineLevel") && paragraph.outline_level().is_none() {
        return Err(ModelError::InvalidDocument(
            "Paragraph outlineLevel must be an integer from 1 through 9".to_owned(),
        ));
    }
    for content in &paragraph.inlines {
        validate_paragraph_content(
            content,
            depth + 1,
            ids,
            node_count,
            scan_decoded_opaque_math_ids,
        )?;
    }
    Ok(())
}

fn validate_paragraph_content<'a>(
    content: &'a ParagraphContent,
    depth: usize,
    ids: &mut HashSet<&'a str>,
    node_count: &mut usize,
    scan_decoded_opaque_math_ids: bool,
) -> Result<(), ModelError> {
    validate_depth(depth, node_count)?;
    match content {
        ParagraphContent::Text(text) => {
            validate_text_flow(text)?;
            for _ in &text.runs {
                count_document_node(node_count)?;
            }
            Ok(())
        }
        ParagraphContent::Math(math) => {
            reject_unknown_extra("InlineMath", &math.extra)?;
            insert_id(ids, &math.id)?;
            validate_math_tree(&math.math_tree, ids, node_count)?;
            validate_inline_math_root(&math.math_tree.root)
        }
        ParagraphContent::Environment(environment) => {
            reject_unknown_extra("InlineEnvironment", &environment.extra)?;
            insert_id(ids, &environment.id)?;
            validate_environment_props(environment.kind, &environment.props)?;
            if environment.kind == InlineEnvironmentKind::Alignment
                && (environment.definition_id.is_some()
                    || environment.children.iter().any(contains_inline_alignment))
            {
                return Err(ModelError::InvalidDocument(
                    "inline Alignment requires one explicit alignment, no definition, and no nested Alignment"
                        .to_owned(),
                ));
            }
            for child in &environment.children {
                validate_paragraph_content(
                    child,
                    depth + 1,
                    ids,
                    node_count,
                    scan_decoded_opaque_math_ids,
                )?;
            }
            Ok(())
        }
        ParagraphContent::SoftBreak(value) => reject_unknown_extra("SoftBreak", &value.extra),
        ParagraphContent::Opaque(node) if scan_decoded_opaque_math_ids => {
            validate_opaque_math_ids(&node.raw, ids)
        }
        ParagraphContent::Opaque(_) => Ok(()),
    }
}

fn validate_opaque_math_ids<'a>(
    raw: &'a Value,
    ids: &mut HashSet<&'a str>,
) -> Result<(), ModelError> {
    if let Some(id) = super::codec::opaque_math_id_conflict(raw, ids) {
        return Err(ModelError::DuplicateNodeId(id.to_owned()));
    }
    Ok(())
}

fn contains_inline_alignment(content: &ParagraphContent) -> bool {
    match content {
        ParagraphContent::Environment(environment) => {
            environment.kind == InlineEnvironmentKind::Alignment
                || environment.children.iter().any(contains_inline_alignment)
        }
        ParagraphContent::Math(_)
        | ParagraphContent::Text(_)
        | ParagraphContent::SoftBreak(_)
        | ParagraphContent::Opaque(_) => false,
    }
}

/// InlineMath 根流中的 TextFlow（包括透明 Row 与根行内环境后）必须提升到 Paragraph。
/// MathNode 固定操作数中的 TextFlow 属于数学树，仍由通用 MathFlow 校验。
fn inline_math_root_text_flow_error() -> ModelError {
    ModelError::InvalidDocument("InlineMath root TextFlow must be promoted to Paragraph".to_owned())
}

fn is_transparent_inline_math_root_row(kind: MathNodeKind) -> bool {
    kind == MathNodeKind::Row
}

fn validate_inline_math_root(flow: &MathFlow) -> Result<(), ModelError> {
    fn validate_content(content: &MathContent) -> Result<(), ModelError> {
        match content {
            MathContent::Text(_) => Err(inline_math_root_text_flow_error()),
            MathContent::Environment(environment) => {
                for child in &environment.children {
                    validate_content(child)?;
                }
                Ok(())
            }
            MathContent::Math(node) if is_transparent_inline_math_root_row(node.kind) => {
                for child_flow in &node.children {
                    for child in &child_flow.content {
                        validate_content(child)?;
                    }
                }
                Ok(())
            }
            MathContent::Math(_) | MathContent::SoftBreak(_) | MathContent::Opaque(_) => Ok(()),
        }
    }

    for content in &flow.content {
        validate_content(content)?;
    }
    Ok(())
}

/// 不透明载体只检查已知透明根节点，不进入未知子树。
pub(super) fn validate_inline_math_root_value(root: &Value) -> Result<(), ModelError> {
    fn visit_content(value: &Value) -> Result<(), ModelError> {
        let Some(object) = value.as_object() else {
            return Ok(());
        };
        match object.get("type").and_then(Value::as_str) {
            Some("text") => Err(inline_math_root_text_flow_error()),
            Some("math") => {
                let kind = object.get("kind").and_then(Value::as_str).and_then(|kind| {
                    serde_json::from_value::<MathNodeKind>(Value::String(kind.to_owned())).ok()
                });
                if kind.is_some_and(is_transparent_inline_math_root_row)
                    && let Some(flows) = object.get("children").and_then(Value::as_array)
                {
                    for flow in flows {
                        if let Some(content) = flow.get("content").and_then(Value::as_array) {
                            for child in content {
                                visit_content(child)?;
                            }
                        }
                    }
                }
                Ok(())
            }
            Some("environment")
                if object.get("scope").and_then(Value::as_str) == Some("inline")
                    && object
                        .get("kind")
                        .and_then(Value::as_str)
                        .and_then(InlineEnvironmentKind::from_storage_name)
                        .is_some() =>
            {
                if let Some(children) = object.get("children").and_then(Value::as_array) {
                    for child in children {
                        visit_content(child)?;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    let Some(content) = root.get("content").and_then(Value::as_array) else {
        return Ok(());
    };
    for item in content {
        visit_content(item)?;
    }
    Ok(())
}

fn validate_math_tree<'a>(
    tree: &'a MathTree,
    ids: &mut HashSet<&'a str>,
    node_count: &mut usize,
) -> Result<(), ModelError> {
    if tree.schema_version != MATH_TREE_SCHEMA_VERSION {
        return Err(ModelError::InvalidDocument(format!(
            "unsupported math tree schema version: {}",
            tree.schema_version
        )));
    }
    reject_retired_math_fields(&tree.extra, &["source"])?;
    reject_unknown_extra("MathTree", &tree.extra)?;
    let mut budget = MathValidationBudget::default();
    validate_math_flow(&tree.root, 0, None, ids, node_count, &mut budget)
}

fn validate_text_flow(text: &TextFlow) -> Result<(), ModelError> {
    reject_unknown_extra("TextFlow", &text.extra)?;
    for run in &text.runs {
        validate_run(run)?;
    }
    Ok(())
}

pub(super) fn validate_math_text_flow(text: &TextFlow) -> Result<(), ModelError> {
    reject_retired_math_fields(&text.extra, &["sourceRange", "sourceMap"])?;
    validate_text_flow(text)
}

pub(super) fn validate_run(run: &Run) -> Result<(), ModelError> {
    if let Some(language) = &run.language {
        validate_language_tag(language)?;
    }
    reject_unknown_extra("Run", &run.extra)?;
    for property in ["fontFamily", "bold", "italic"] {
        if run.props.contains_key(property) {
            return Err(ModelError::ForbiddenDirectFormat {
                node: "Run".to_owned(),
                property: property.to_owned(),
            });
        }
    }
    validate_registered_props("Run", &run.props, &["underline"])?;
    if run.props.contains_key("underline") && !run.has_underline() {
        return Err(ModelError::InvalidDocument(
            "Run underline must be true or absent".to_owned(),
        ));
    }
    Ok(())
}

fn validate_registered_props(
    node: &str,
    props: &BTreeMap<String, Value>,
    supported: &[&str],
) -> Result<(), ModelError> {
    if let Some(property) = props.keys().find(|key| !supported.contains(&key.as_str())) {
        return Err(ModelError::InvalidDocument(format!(
            "unsupported {node} property: {property}"
        )));
    }
    Ok(())
}

#[derive(Default)]
struct MathValidationBudget {
    node_count: usize,
    payload_bytes: usize,
}

fn validate_math_flow<'a>(
    flow: &'a MathFlow,
    depth: usize,
    parent: Option<MathNodeKind>,
    ids: &mut HashSet<&'a str>,
    node_count: &mut usize,
    budget: &mut MathValidationBudget,
) -> Result<(), ModelError> {
    if depth > MAX_MATH_TREE_DEPTH {
        return Err(ModelError::NestingLimit);
    }
    budget.node_count = budget.node_count.saturating_add(1);
    budget.payload_bytes = budget.payload_bytes.saturating_add(flow.id.0.len());
    reject_retired_math_fields(&flow.extra, &["sourceRange"])?;
    reject_unknown_extra("MathFlow", &flow.extra)?;
    validate_depth(depth, node_count)?;
    insert_id(ids, &flow.id)?;
    if budget.node_count > MAX_MATH_TREE_NODES || budget.payload_bytes > MAX_MATH_TREE_PAYLOAD_BYTES
    {
        return Err(ModelError::InvalidDocument(
            "math tree exceeds resource limits".to_owned(),
        ));
    }
    for content in &flow.content {
        match content {
            MathContent::Math(node) => {
                validate_math_node(node, depth + 1, parent, ids, node_count, budget)?
            }
            MathContent::Text(_)
            | MathContent::Environment(_)
            | MathContent::SoftBreak(_)
            | MathContent::Opaque(_) => {
                validate_math_content(content, depth + 1, ids, node_count, budget)?;
            }
        }
        if budget.payload_bytes > MAX_MATH_TREE_PAYLOAD_BYTES {
            return Err(ModelError::InvalidDocument(
                "math tree exceeds resource limits".to_owned(),
            ));
        }
    }
    Ok(())
}

fn validate_math_content<'a>(
    content: &'a MathContent,
    depth: usize,
    ids: &mut HashSet<&'a str>,
    node_count: &mut usize,
    budget: &mut MathValidationBudget,
) -> Result<(), ModelError> {
    if depth > MAX_MATH_TREE_DEPTH {
        return Err(ModelError::NestingLimit);
    }
    validate_depth(depth, node_count)?;
    match content {
        MathContent::Math(node) => validate_math_node(node, depth, None, ids, node_count, budget),
        MathContent::Text(text) => {
            count_math_node(budget)?;
            validate_math_text_flow(text)?;
            for run in &text.runs {
                count_document_node(node_count)?;
                count_math_node(budget)?;
                budget.payload_bytes = budget
                    .payload_bytes
                    .saturating_add(run.text.len())
                    .saturating_add(run.language.as_ref().map_or(0, String::len));
                add_math_property_bytes(&run.props, &mut budget.payload_bytes)?;
            }
            Ok(())
        }
        MathContent::Environment(environment) => {
            if environment.kind == InlineEnvironmentKind::Alignment {
                return Err(ModelError::InvalidDocument(
                    "inline Alignment cannot occur in a math TextFlow".to_owned(),
                ));
            }
            count_math_node(budget)?;
            reject_retired_math_fields(&environment.extra, &["sourceRange"])?;
            reject_unknown_extra("InlineEnvironment", &environment.extra)?;
            insert_id(ids, &environment.id)?;
            budget.payload_bytes = budget
                .payload_bytes
                .saturating_add(environment.id.0.len())
                .saturating_add(environment.definition_id.as_ref().map_or(0, String::len));
            validate_environment_props(environment.kind, &environment.props)?;
            add_math_property_bytes(&environment.props, &mut budget.payload_bytes)?;
            for child in &environment.children {
                validate_math_content(child, depth + 1, ids, node_count, budget)?;
            }
            Ok(())
        }
        MathContent::SoftBreak(value) => {
            count_math_node(budget)?;
            reject_unknown_extra("SoftBreak", &value.extra)
        }
        MathContent::Opaque(_) => count_math_node(budget),
    }
}

pub(super) fn validate_environment_props(
    kind: InlineEnvironmentKind,
    props: &BTreeMap<String, Value>,
) -> Result<(), ModelError> {
    let property = match kind {
        InlineEnvironmentKind::Bold | InlineEnvironmentKind::Italic => "enabled",
        InlineEnvironmentKind::Font => "fontFamily",
        InlineEnvironmentKind::Alignment => "alignment",
    };
    validate_registered_props("InlineEnvironment", props, &[property])?;
    if kind == InlineEnvironmentKind::Alignment
        && super::inline_environment::inline_alignment_from_props(props).is_none()
    {
        return Err(ModelError::InvalidDocument(
            "inline Alignment requires a left, center, or right alignment".to_owned(),
        ));
    }
    if kind.supports_enabled()
        && props
            .get("enabled")
            .is_some_and(|value| !value.is_boolean())
    {
        return Err(ModelError::InvalidDocument(
            "Bold/Italic enabled must be boolean".to_owned(),
        ));
    }
    if kind.supports_font_family()
        && props
            .get("fontFamily")
            .is_some_and(|value| !value.is_string())
    {
        return Err(ModelError::InvalidDocument(
            "Font fontFamily must be a string".to_owned(),
        ));
    }
    Ok(())
}

fn validate_math_node<'a>(
    node: &'a MathNode,
    depth: usize,
    parent: Option<MathNodeKind>,
    ids: &mut HashSet<&'a str>,
    node_count: &mut usize,
    budget: &mut MathValidationBudget,
) -> Result<(), ModelError> {
    if depth > MAX_MATH_TREE_DEPTH {
        return Err(ModelError::NestingLimit);
    }
    count_math_node(budget)?;
    budget.payload_bytes = budget
        .payload_bytes
        .saturating_add(node.id.0.len())
        .saturating_add(node.text.as_ref().map_or(0, String::len))
        .saturating_add(node.attributes.iter().fold(0usize, |bytes, (key, value)| {
            bytes.saturating_add(key.len()).saturating_add(value.len())
        }));
    reject_retired_math_fields(&node.extra, &["sourceRange"])?;
    reject_unknown_extra("MathNode", &node.extra)?;
    if budget.payload_bytes > MAX_MATH_TREE_PAYLOAD_BYTES {
        return Err(ModelError::InvalidDocument(
            "math tree payload exceeds byte limit".to_owned(),
        ));
    }
    validate_depth(depth, node_count)?;
    let child_kinds = node
        .children
        .iter()
        .map(|flow| {
            super::math::operand_primary_kind(&flow.content, |content| match content {
                MathContent::Math(node) => Some(node.kind),
                _ => None,
            })
        })
        .collect::<Vec<_>>();
    if !super::math::math_node_attributes_supported(
        node.kind,
        node.text.as_deref(),
        &node.attributes,
    ) || !super::math::math_node_structure_supported(
        parent,
        node.kind,
        node.text.as_deref(),
        &child_kinds,
    ) {
        return Err(ModelError::InvalidDocument(
            "invalid math node attributes".to_owned(),
        ));
    }
    insert_id(ids, &node.id)?;
    for child in &node.children {
        validate_math_flow(child, depth, Some(node.kind), ids, node_count, budget)?;
    }
    Ok(())
}

fn reject_retired_math_fields(
    extra: &std::collections::BTreeMap<String, Value>,
    fields: &[&str],
) -> Result<(), ModelError> {
    if extra.keys().any(|key| fields.contains(&key.as_str())) {
        return Err(ModelError::InvalidDocument(
            "retired math source fields are not valid in the current schema".to_owned(),
        ));
    }
    Ok(())
}

fn reject_unknown_extra(
    node: &str,
    extra: &std::collections::BTreeMap<String, Value>,
) -> Result<(), ModelError> {
    if extra.is_empty() {
        Ok(())
    } else {
        Err(ModelError::InvalidDocument(format!(
            "unknown fields are not permitted on {node}"
        )))
    }
}

fn count_math_node(budget: &mut MathValidationBudget) -> Result<(), ModelError> {
    budget.node_count = budget.node_count.saturating_add(1);
    if budget.node_count > MAX_MATH_TREE_NODES {
        return Err(ModelError::InvalidDocument(
            "math tree exceeds node limit".to_owned(),
        ));
    }
    Ok(())
}

/// 数学文本的已校验属性仅含字符串和布尔值，按原有键和值的预算计量。
fn add_math_property_bytes(
    props: &BTreeMap<String, Value>,
    total: &mut usize,
) -> Result<(), ModelError> {
    *total = total.saturating_add(props.len());
    for (key, value) in props {
        *total = total
            .saturating_add(key.len())
            .saturating_add(value.as_str().map_or(1, str::len));
    }
    if *total > MAX_MATH_TREE_PAYLOAD_BYTES {
        return Err(ModelError::InvalidDocument(
            "math tree payload exceeds byte limit".to_owned(),
        ));
    }
    Ok(())
}

fn validate_language_tag(tag: &str) -> Result<(), ModelError> {
    if is_valid_language_tag(tag) {
        Ok(())
    } else {
        Err(ModelError::InvalidLanguageTag(tag.to_owned()))
    }
}

pub fn is_valid_language_tag(tag: &str) -> bool {
    const GRANDFATHERED: &[&str] = &[
        "art-lojban",
        "cel-gaulish",
        "en-gb-oed",
        "i-ami",
        "i-bnn",
        "i-default",
        "i-enochian",
        "i-hak",
        "i-klingon",
        "i-lux",
        "i-mingo",
        "i-navajo",
        "i-pwn",
        "i-tao",
        "i-tay",
        "i-tsu",
        "no-bok",
        "no-nyn",
        "sgn-be-fr",
        "sgn-be-nl",
        "sgn-ch-de",
        "zh-guoyu",
        "zh-hakka",
        "zh-min",
        "zh-min-nan",
        "zh-xiang",
    ];
    if GRANDFATHERED
        .iter()
        .any(|known| tag.eq_ignore_ascii_case(known))
    {
        return true;
    }
    if !tag.is_ascii() {
        return false;
    }
    let subtags: Vec<&str> = tag.split('-').collect();
    if subtags.is_empty()
        || subtags.iter().any(|subtag| {
            subtag.is_empty()
                || subtag.len() > 8
                || !subtag.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
    {
        return false;
    }
    if subtags[0].eq_ignore_ascii_case("x") {
        return subtags.len() > 1;
    }
    let language = subtags[0];
    if !(2..=8).contains(&language.len())
        || !language.bytes().all(|byte| byte.is_ascii_alphabetic())
    {
        return false;
    }

    let mut index = 1;
    if language.len() <= 3 {
        let mut extlang_count = 0;
        while index < subtags.len()
            && extlang_count < 3
            && subtags[index].len() == 3
            && subtags[index]
                .bytes()
                .all(|byte| byte.is_ascii_alphabetic())
        {
            index += 1;
            extlang_count += 1;
        }
    }
    if index < subtags.len()
        && subtags[index].len() == 4
        && subtags[index]
            .bytes()
            .all(|byte| byte.is_ascii_alphabetic())
    {
        index += 1;
    }
    if index < subtags.len()
        && ((subtags[index].len() == 2
            && subtags[index]
                .bytes()
                .all(|byte| byte.is_ascii_alphabetic()))
            || (subtags[index].len() == 3
                && subtags[index].bytes().all(|byte| byte.is_ascii_digit())))
    {
        index += 1;
    }
    let mut variants = std::collections::BTreeSet::new();
    while index < subtags.len()
        && ((5..=8).contains(&subtags[index].len())
            || (subtags[index].len() == 4 && subtags[index].as_bytes()[0].is_ascii_digit()))
    {
        if !variants.insert(subtags[index].to_ascii_lowercase()) {
            return false;
        }
        index += 1;
    }

    let mut extensions = std::collections::BTreeSet::new();
    while index < subtags.len() && subtags[index].len() == 1 {
        let singleton = subtags[index].to_ascii_lowercase();
        if singleton == "x" || !extensions.insert(singleton) {
            break;
        }
        index += 1;
        let extension_start = index;
        while index < subtags.len() && (2..=8).contains(&subtags[index].len()) {
            index += 1;
        }
        if index == extension_start {
            return false;
        }
    }
    if index < subtags.len() && subtags[index].eq_ignore_ascii_case("x") {
        index += 1;
        if index == subtags.len() {
            return false;
        }
        while index < subtags.len() && (1..=8).contains(&subtags[index].len()) {
            index += 1;
        }
    }
    index == subtags.len()
}

fn validate_depth(depth: usize, node_count: &mut usize) -> Result<(), ModelError> {
    if depth > MAX_DOCUMENT_NESTING_DEPTH {
        return Err(ModelError::NestingLimit);
    }
    count_document_node(node_count)
}

fn count_document_node(node_count: &mut usize) -> Result<(), ModelError> {
    *node_count = node_count.saturating_add(1);
    if *node_count > 2_000_000 {
        return Err(ModelError::InvalidDocument(
            "node limit exceeded".to_owned(),
        ));
    }
    Ok(())
}
