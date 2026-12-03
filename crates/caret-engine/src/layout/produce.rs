//! 生产带版本信息的文档布局快照，并装配页面与投影索引。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::table_layout::{ShapedParagraphs, ShapedTable, expand_table_fragments};
use super::*;
use caret_structure::{BlockContainerPath, ContainerStep};

mod math_text;
#[cfg(test)]
pub(super) use math_text::math_text_span;
use math_text::{EngineMathTextShaper, collect_text_layout_diagnostics};
mod math_projection;
use math_projection::{collect_math_hosts, collect_math_projections};

impl LaidOutParagraph {
    fn new(input: LaidOutParagraphInput) -> Self {
        let mut utf16_checkpoints = vec![(0, 0)];
        let mut utf16_offset = 0;
        let mut last_checkpoint = 0;
        for (byte_offset, character) in input.text.char_indices() {
            if byte_offset.saturating_sub(last_checkpoint) >= UTF16_CHECKPOINT_STRIDE_BYTES {
                utf16_checkpoints.push((byte_offset, utf16_offset));
                last_checkpoint = byte_offset;
            }
            utf16_offset += character.len_utf16();
        }
        let line_locations = vec![None; input.layout.paragraph.lines.len()];
        Self {
            id: input.source_paragraph.id.clone(),
            story: input.story,
            container: input.container,
            source_paragraph: Arc::new(input.source_paragraph),
            resolved_style: input.resolved_style,
            layout_width_pt: input.layout_width_pt,
            math_caret_height_pt: input.math_caret_height_pt,
            math_caret_baseline_pt: input.math_caret_baseline_pt,
            text: Arc::from(input.text),
            layout: Arc::new(input.layout),
            inline_math_layouts: Arc::from(input.inline_math_layouts),
            inline_math_ids: Arc::from(input.inline_math_ids),
            inline_math_source_ranges: Arc::from(input.inline_math_source_ranges),
            inline_math_text_layouts: Arc::from(input.inline_math_text_layouts),
            utf16_checkpoints: Arc::from(utf16_checkpoints),
            line_locations: Arc::new(line_locations),
        }
    }

    fn can_reuse(
        &self,
        story: &StoryId,
        container: &BlockContainerPath,
        paragraph: &Paragraph,
        resolved_style: ResolvedParagraphStyle,
        layout_width_pt: f32,
    ) -> bool {
        self.story == *story
            && &self.container == container
            && self.source_paragraph.as_ref() == paragraph
            && self.resolved_style == resolved_style
            && self.layout_width_pt == layout_width_pt
    }

    pub(super) fn reused_for_layout(&self, story: StoryId, container: &BlockContainerPath) -> Self {
        Self {
            id: self.id.clone(),
            story,
            container: container.clone(),
            source_paragraph: Arc::clone(&self.source_paragraph),
            resolved_style: self.resolved_style,
            layout_width_pt: self.layout_width_pt,
            math_caret_height_pt: self.math_caret_height_pt,
            math_caret_baseline_pt: self.math_caret_baseline_pt,
            text: Arc::clone(&self.text),
            layout: Arc::clone(&self.layout),
            inline_math_layouts: Arc::clone(&self.inline_math_layouts),
            inline_math_ids: Arc::clone(&self.inline_math_ids),
            inline_math_source_ranges: Arc::clone(&self.inline_math_source_ranges),
            inline_math_text_layouts: Arc::clone(&self.inline_math_text_layouts),
            utf16_checkpoints: Arc::clone(&self.utf16_checkpoints),
            line_locations: Arc::new(vec![None; self.layout.paragraph.lines.len()]),
        }
    }

    /// 将 Rust UTF-8 字节位置映射到 Qt UTF-16 代码单元位置。
    pub fn utf16_offset(&self, byte_offset: usize) -> Option<usize> {
        self.text.get(..byte_offset)?;
        let checkpoint_index = self
            .utf16_checkpoints
            .partition_point(|(byte, _)| *byte <= byte_offset)
            .saturating_sub(1);
        let (checkpoint_byte, checkpoint_utf16) = self
            .utf16_checkpoints
            .get(checkpoint_index)
            .copied()
            .unwrap_or((0, 0));
        let checkpoint_prefix = self.text.get(checkpoint_byte..byte_offset)?;
        Some(checkpoint_utf16 + checkpoint_prefix.encode_utf16().count())
    }
}

const LINE_GRID_LATIN_SAMPLE: char = 'M';
// 零推进行内文本岛使用独立的透明推进，保留可与相邻正文区分的点击槽位。
const EMPTY_INLINE_MATH_CARET_ADVANCE_PT: f32 = 1.5;

/// 可复用塑形器；调用方跨文档代际复用字体目录，避免按段落扫描系统字体。
#[derive(Default)]
pub struct DocumentLayoutService {
    pub(super) layouter: ParagraphLayouter,
    line_grid_metrics_cache: Option<LineGridMetricsCache>,
    pub(super) math_layout_engine: Option<caret_math::layout::MathLayoutEngine>,
}

#[derive(Debug, Clone, PartialEq)]
struct LineGridMetricsCache {
    font_generation: u64,
    settings: ResolvedDocumentTextSettings,
    style: ShapingStyle,
    metrics: caret_layout::FontLineMetrics,
}

pub(super) struct ParagraphShapingSettings<'a> {
    pub(super) base_style: &'a ShapingStyle,
    pub(super) text_settings: &'a ResolvedDocumentTextSettings,
    pub(super) content_width_pt: f32,
}

/// 单个段落的塑形请求；把可选复用、文档与样式设置收束成一条稳定入口。
pub(super) struct ParagraphShapingRequest<'a> {
    pub(super) document: &'a Document,
    pub(super) paragraph: &'a Paragraph,
    pub(super) story: StoryId,
    pub(super) container: &'a BlockContainerPath,
    pub(super) width_pt: f32,
    pub(super) inherited_alignment: Option<caret_doc::BlockAlignment>,
    pub(super) reuse: Option<(&'a DocumentLayoutSnapshot, Option<&'a NodeId>)>,
    pub(super) settings: &'a ParagraphShapingSettings<'a>,
}

fn changed_root_paragraph<'a>(
    old: &Document,
    new: &'a Document,
    changed_id: &NodeId,
) -> Option<&'a Paragraph> {
    let mut changed = None;
    for (before, after) in old.body.iter().zip(&new.body) {
        if Arc::ptr_eq(before, after) {
            continue;
        }
        if changed.is_some() {
            return None;
        }
        let (Block::Paragraph(before), Block::Paragraph(after)) = (before.as_ref(), after.as_ref())
        else {
            return None;
        };
        if before.id != *changed_id || after.id != *changed_id {
            return None;
        }
        changed = Some(after);
    }
    changed
}

/// 在变化段落之前的完整段落页边界重启，直至变化后的完整页与原分页再次一致。
fn repaginate_changed_root_paragraph(
    snapshot: &mut DocumentLayoutSnapshot,
    previous: &DocumentLayoutSnapshot,
    changed_index: usize,
) -> Result<(), DocumentLayoutError> {
    let before_paragraph = &previous.paragraphs[changed_index];
    let old_first_page = before_paragraph
        .line_locations
        .iter()
        .flatten()
        .next()
        .map_or(0, |location| location.page_index);
    // 首段变短时可能回到上一页。跨页段落不能从中间作为新分页的第一项。
    let (start_page, start_paragraph) = (1..=old_first_page.saturating_sub(1))
        .rev()
        .find_map(|page_index| {
            let fragment = previous.pages.get(page_index)?.layout.fragments.first()?;
            let paragraph = previous.paragraph_lookup.get(&fragment.paragraph_id)?;
            (fragment.line_range.start == 0).then_some((page_index, *paragraph))
        })
        .unwrap_or((0, 0));
    let first_page = previous
        .pages
        .first()
        .ok_or_else(|| DocumentLayoutError::Pagination("layout.missing_page".into()))?;
    let mut prior_pages = (start_page..).zip(previous.pages.iter().skip(start_page));
    let mut reuse_from = None;
    let inputs: Vec<_> = snapshot.paragraphs[start_paragraph..]
        .iter()
        .map(|paragraph| {
            PaginationItem::Paragraph(ParagraphPaginationInput::with_style(
                &paragraph.id,
                &paragraph.layout.paragraph,
                paragraph.resolved_style,
            ))
        })
        .collect();
    let page_height =
        (first_page.height_pt - first_page.margin_top_pt - first_page.margin_bottom_pt) as f32;
    let changed_pages = caret_layout::paginate_paragraphs_until(&inputs, page_height, |page| {
        let Some((index, previous_page)) = prior_pages.next() else {
            return false;
        };
        let after_changed_paragraph = page
            .fragments
            .first()
            .and_then(|fragment| previous.paragraph_lookup.get(&fragment.paragraph_id))
            .is_some_and(|&paragraph| paragraph > changed_index);
        if after_changed_paragraph && page == &previous_page.layout {
            reuse_from = Some(index + 1);
            return true;
        }
        false
    })
    .map_err(|error| DocumentLayoutError::Pagination(error.to_string()))?;
    let mut pages = previous.pages[..start_page].to_vec();
    for layout in changed_pages {
        let page_index = pages.len();
        for fragment in &layout.fragments {
            let paragraph_index = snapshot.paragraph_lookup[&fragment.paragraph_id];
            let paragraph = &mut snapshot.paragraphs[paragraph_index];
            let positions = Arc::make_mut(&mut paragraph.line_locations);
            let mut y0_pt = first_page.margin_top_pt + f64::from(fragment.y_offset_pt);
            for line_index in fragment.line_range.clone() {
                positions[line_index] = Some(CaretLineLocation {
                    page_index,
                    x0_pt: first_page.margin_left_pt + f64::from(fragment.x_offset_pt),
                    y0_pt,
                    clip: None,
                    hit_clip: None,
                });
                y0_pt += f64::from(
                    paragraph.layout.paragraph.lines[line_index]
                        .metrics
                        .height_pt,
                );
            }
        }
        pages.push(PageLayoutSnapshot {
            layout,
            ..first_page.clone()
        });
    }
    if let Some(index) = reuse_from {
        pages.extend_from_slice(&previous.pages[index..]);
    }
    snapshot.pages = Arc::new(pages);
    Ok(())
}

struct LayoutReuseOptions<'a> {
    document_generation: u64,
    reuse: Option<(&'a DocumentLayoutSnapshot, Option<&'a NodeId>)>,
    validate_document: bool,
}

impl DocumentLayoutService {
    pub fn new() -> Self {
        Self::default()
    }

    pub(super) fn resolve_line_grid_metrics(
        &mut self,
        catalog: &mut FontCatalog,
        settings: &ResolvedDocumentTextSettings,
        style: &ShapingStyle,
        language: Option<&str>,
    ) -> Result<caret_layout::FontLineMetrics, DocumentLayoutError> {
        let font_generation = catalog.generation();
        if let Some(cache) = &self.line_grid_metrics_cache
            && cache.font_generation == font_generation
            && cache.settings == *settings
            && cache.style == *style
        {
            return Ok(cache.metrics);
        }
        let metrics = self
            .layouter
            .measure_font_metrics(
                catalog,
                settings,
                style,
                language,
                Some(LINE_GRID_LATIN_SAMPLE),
            )
            .map_err(|error| DocumentLayoutError::Shaping(error.to_string()))?;
        self.line_grid_metrics_cache = Some(LineGridMetricsCache {
            font_generation,
            settings: settings.clone(),
            style: style.clone(),
            metrics,
        });
        Ok(metrics)
    }

    /// 从 Session 同步读取文档与代际，避免调用方把旧/新文档与错误 generation 配对。
    pub fn layout_session(
        &mut self,
        session: &Session,
        catalog: &mut FontCatalog,
        base_style: &ShapingStyle,
    ) -> Result<DocumentLayoutSnapshot, DocumentLayoutError> {
        let mut snapshot = self.layout_with_reuse(
            session.document(),
            catalog,
            base_style,
            LayoutReuseOptions {
                document_generation: session.document_generation(),
                reuse: None,
                validate_document: false,
            },
        )?;
        snapshot.session_id = Some(session.session_id().clone());
        snapshot.source_document = Some(session.shared_document());
        Ok(snapshot)
    }

    /// 重排一个发生暂态变化的段落，复用同一文档其他段落的已塑形结果。
    pub fn layout_session_reusing(
        &mut self,
        session: &Session,
        previous: &DocumentLayoutSnapshot,
        changed_paragraph_id: &NodeId,
        catalog: &mut FontCatalog,
        base_style: &ShapingStyle,
    ) -> Result<DocumentLayoutSnapshot, DocumentLayoutError> {
        self.layout_session_reusing_paragraphs(
            session,
            previous,
            Some(changed_paragraph_id),
            catalog,
            base_style,
        )
    }

    /// 复用所有正文段落塑形结果，并重算含块级公式的页面几何。
    pub fn layout_session_reusing_all_paragraphs(
        &mut self,
        session: &Session,
        previous: &DocumentLayoutSnapshot,
        catalog: &mut FontCatalog,
        base_style: &ShapingStyle,
    ) -> Result<DocumentLayoutSnapshot, DocumentLayoutError> {
        self.layout_session_reusing_paragraphs(session, previous, None, catalog, base_style)
    }

    fn layout_session_reusing_paragraphs(
        &mut self,
        session: &Session,
        previous: &DocumentLayoutSnapshot,
        changed_paragraph_id: Option<&NodeId>,
        catalog: &mut FontCatalog,
        base_style: &ShapingStyle,
    ) -> Result<DocumentLayoutSnapshot, DocumentLayoutError> {
        let current_settings = ResolvedDocumentTextSettings::from_document_settings(
            &session.document().global_settings,
        )
        .map_err(|error| DocumentLayoutError::FontPreferences(error.to_string()))?;
        let current_content_width_pt = session
            .document()
            .page_sections
            .first()
            .and_then(|section| section.geometry().ok())
            .and_then(|geometry| geometry.content_size_pt().ok())
            .map(|(width, _)| width as f32);
        if previous.session_id.as_ref() != Some(session.session_id())
            || previous.font_generation != catalog.generation()
            || previous.resolved_text_settings != current_settings
            || previous.base_style != *base_style
            || Some(previous.content_width_pt) != current_content_width_pt
        {
            return self.layout_session(session, catalog, base_style);
        }
        if let Some(changed_paragraph_id) = changed_paragraph_id
            && let Some(snapshot) = self.reuse_single_paragraph_layout(
                session,
                previous,
                changed_paragraph_id,
                catalog,
                base_style,
            )?
        {
            return Ok(snapshot);
        }
        let mut snapshot = self.layout_with_reuse(
            session.document(),
            catalog,
            base_style,
            LayoutReuseOptions {
                document_generation: session.document_generation(),
                reuse: Some((previous, changed_paragraph_id)),
                validate_document: false,
            },
        )?;
        snapshot.session_id = Some(session.session_id().clone());
        snapshot.source_document = Some(session.shared_document());
        Ok(snapshot)
    }

    /// 仅重塑一个顶层段落，并复用几何不变的页。
    fn reuse_single_paragraph_layout(
        &mut self,
        session: &Session,
        previous: &DocumentLayoutSnapshot,
        changed_id: &NodeId,
        catalog: &mut FontCatalog,
        base_style: &ShapingStyle,
    ) -> Result<Option<DocumentLayoutSnapshot>, DocumentLayoutError> {
        let Some(source) = &previous.source_document else {
            return Ok(None);
        };
        let document = session.document();
        if source.global_settings != document.global_settings
            || source.page_sections != document.page_sections
            || source.body.len() != document.body.len()
            || !previous.text_diagnostics.is_empty()
        {
            return Ok(None);
        }
        let Some(paragraph) = changed_root_paragraph(source, document, changed_id) else {
            return Ok(None);
        };
        let Some(&index) = previous.paragraph_lookup.get(changed_id) else {
            return Ok(None);
        };
        let Some(old) = previous.paragraphs.get(index) else {
            return Ok(None);
        };
        if !old.inline_math_ids.is_empty() || contains_inline_math(&paragraph.inlines) {
            return Ok(None);
        }
        let (mut shaped, _) = self.shape_paragraph(
            catalog,
            ParagraphShapingRequest {
                document,
                paragraph,
                story: StoryId::Body,
                container: &BlockContainerPath::default(),
                width_pt: previous.content_width_pt,
                inherited_alignment: None,
                reuse: None,
                settings: &ParagraphShapingSettings {
                    base_style,
                    text_settings: &previous.resolved_text_settings,
                    content_width_pt: previous.content_width_pt,
                },
            },
        )?;
        let old_lines = &old.layout.paragraph.lines;
        let new_lines = &shaped.layout.paragraph.lines;
        let pagination_unchanged = old.resolved_style == shaped.resolved_style
            && old_lines.len() == new_lines.len()
            && old_lines
                .iter()
                .zip(new_lines)
                .all(|(left, right)| left.metrics.height_pt == right.metrics.height_pt);
        if !pagination_unchanged
            && (!document
                .body
                .iter()
                .all(|block| matches!(block.as_ref(), Block::Paragraph(_)))
                || !previous.math_hosts.is_empty()
                || previous
                    .paragraphs
                    .iter()
                    .any(|paragraph| paragraph.resolved_style.keep_with_next)
                || shaped.resolved_style.keep_with_next)
        {
            return Ok(None);
        }
        if pagination_unchanged {
            shaped.line_locations = Arc::clone(&old.line_locations);
        }
        let mut snapshot = previous.clone();
        snapshot.document_generation = session.document_generation();
        snapshot.source_document = Some(session.shared_document());
        snapshot.text_diagnostics =
            collect_text_layout_diagnostics(std::slice::from_ref(&shaped), &HashMap::new());
        snapshot.paragraphs[index] = shaped;
        if !pagination_unchanged {
            repaginate_changed_root_paragraph(&mut snapshot, previous, index)?;
        }
        Ok(Some(snapshot))
    }

    /// 根据单一 PageSection 布局正文。未知块先拒绝整次布局，避免静默漏画内容。
    pub fn layout(
        &mut self,
        document: &Document,
        document_generation: u64,
        catalog: &mut FontCatalog,
        base_style: &ShapingStyle,
    ) -> Result<DocumentLayoutSnapshot, DocumentLayoutError> {
        self.layout_with_reuse(
            document,
            catalog,
            base_style,
            LayoutReuseOptions {
                document_generation,
                reuse: None,
                validate_document: true,
            },
        )
    }

    fn shape_paragraphs(
        &mut self,
        document: &Document,
        ordered_inputs: &[LayoutInput<'_>],
        reuse: Option<(&DocumentLayoutSnapshot, Option<&NodeId>)>,
        catalog: &mut FontCatalog,
        settings: ParagraphShapingSettings<'_>,
    ) -> Result<ShapedParagraphs, DocumentLayoutError> {
        let paragraph_count = ordered_inputs
            .iter()
            .filter(|item| matches!(item, LayoutInput::Paragraph { .. }))
            .count();
        let mut paragraphs = Vec::with_capacity(paragraph_count);
        let mut resolved_styles = Vec::with_capacity(paragraph_count);
        let mut shaped_tables = Vec::new();
        for item in ordered_inputs {
            match item {
                LayoutInput::Paragraph {
                    paragraph,
                    story,
                    container,
                    width_pt,
                    inherited_alignment,
                } => {
                    let (laid_out, style) = self.shape_paragraph(
                        catalog,
                        ParagraphShapingRequest {
                            document,
                            paragraph,
                            story: story.clone(),
                            container,
                            width_pt: *width_pt,
                            inherited_alignment: *inherited_alignment,
                            reuse,
                            settings: &settings,
                        },
                    )?;
                    paragraphs.push(laid_out);
                    resolved_styles.push(style);
                }
                LayoutInput::Table {
                    table,
                    container,
                    inherited_alignment,
                    space_before_pt,
                    space_after_pt,
                } => {
                    let paragraph_base = paragraphs.len();
                    let (laid_out, styles, mut shaped) = self.shape_table(
                        catalog,
                        super::table_layout::TableShapingRequest {
                            document,
                            table,
                            container,
                            inherited_alignment: *inherited_alignment,
                            space_before_pt: *space_before_pt,
                            space_after_pt: *space_after_pt,
                            reuse,
                            settings: &settings,
                        },
                    )?;
                    for (paragraph, style) in laid_out.into_iter().zip(styles) {
                        paragraphs.push(paragraph);
                        resolved_styles.push(style);
                    }
                    // shape_table 内部使用表内局部段落下标；并入全局段落序列时统一加基址，
                    // 避免表格前有正文段落时 cell 片段索引指向错误段落。
                    for table in &mut shaped {
                        for row in &mut table.rows {
                            for cell in &mut row.cells {
                                cell.shift_paragraph_indices(paragraph_base);
                            }
                        }
                    }
                    shaped_tables.extend(shaped);
                }
                LayoutInput::ExplicitBreak | LayoutInput::MathBlock { .. } => {}
            }
        }

        Ok((paragraphs, resolved_styles, shaped_tables))
    }

    pub(super) fn shape_paragraph(
        &mut self,
        catalog: &mut FontCatalog,
        request: ParagraphShapingRequest<'_>,
    ) -> Result<(LaidOutParagraph, ResolvedParagraphStyle), DocumentLayoutError> {
        let ParagraphShapingRequest {
            document,
            paragraph,
            story,
            container,
            width_pt,
            inherited_alignment,
            reuse,
            settings,
        } = request;
        let ParagraphShapingSettings {
            base_style,
            text_settings,
            ..
        } = settings;
        let style = caret_layout::resolve_paragraph_style_with_alignment(
            &document.global_settings,
            paragraph.layout.as_ref(),
            inherited_alignment,
        )
        .map_err(|error| DocumentLayoutError::Paragraph(error.to_string()))?;
        if let Some((previous, changed_paragraph_id)) = reuse
            && changed_paragraph_id.is_none_or(|changed_id| &paragraph.id != changed_id)
            && let Some(previous_paragraph) = previous.paragraph_by_id(&paragraph.id)
            && previous_paragraph.can_reuse(&story, container, paragraph, style, width_pt)
        {
            return Ok((
                previous_paragraph.reused_for_layout(story, container),
                style,
            ));
        }
        let line_grid_metrics = self.resolve_line_grid_metrics(
            catalog,
            text_settings,
            base_style,
            text_settings.default_language(),
        )?;
        let paragraph_caret_metrics =
            calculate_line_metrics_with_grid(line_grid_metrics, &[], &[], style.line_spacing)
                .map_err(|error| DocumentLayoutError::Paragraph(error.to_string()))?;
        let needs_mark_metrics = paragraph_has_empty_line(paragraph);
        if needs_mark_metrics && !paragraph.mark_style.is_empty() {
            return Err(DocumentLayoutError::UnsupportedParagraphMarkStyle);
        }
        let inline_layouts = if let Some(engine) = self.math_layout_engine.as_ref() {
            let mut inline_context = MathLayoutContext {
                engine: Some(engine),
                catalog,
                settings: text_settings,
                base_style,
                text_layouter: &mut self.layouter,
                font_size_centipoints: base_style.font_size_centipoints,
                content_width_pt: width_pt,
                line_grid_metrics,
                line_spacing: style.line_spacing,
                space_before_pt: style.space_before_pt,
                space_after_pt: style.space_after_pt,
                caret_metrics: paragraph_caret_metrics,
            };
            let previous_paragraph =
                reuse.and_then(|(previous, _)| previous.paragraph_by_id(&paragraph.id));
            collect_inline_math_layouts(paragraph, &mut inline_context, previous_paragraph)?
        } else {
            InlineMathLayouts {
                objects: Vec::new(),
                layouts: Vec::new(),
                ids: Vec::new(),
                text_layouts: Vec::new(),
            }
        };
        let InlineMathLayouts {
            objects: inline_object_layouts,
            layouts: inline_math_layouts,
            ids: inline_math_ids,
            text_layouts: inline_math_text_layouts,
        } = inline_layouts;
        let (text, layout) = self
            .layouter
            .layout_with_inline_objects(
                catalog,
                paragraph,
                text_settings,
                base_style,
                ParagraphLayoutOptions {
                    width_pt,
                    spacing: style.line_spacing,
                    line_grid_metrics,
                    line_grid_font_size_centipoints: base_style.font_size_centipoints,
                    first_line_indent_chars: style.first_line_indent_chars,
                    alignment: style.alignment,
                },
                &inline_object_layouts,
            )
            .map_err(|error| DocumentLayoutError::Paragraph(error.to_string()))?;
        Ok((
            LaidOutParagraph::new(LaidOutParagraphInput {
                source_paragraph: paragraph.clone(),
                story,
                container: container.clone(),
                resolved_style: style,
                layout_width_pt: width_pt,
                math_caret_height_pt: paragraph_caret_metrics.height_pt,
                math_caret_baseline_pt: paragraph_caret_metrics.baseline_pt,
                text,
                layout,
                inline_math_layouts,
                inline_math_ids,
                inline_math_source_ranges: inline_object_layouts
                    .iter()
                    .map(|object| object.source_bytes.clone())
                    .collect(),
                inline_math_text_layouts,
            }),
            style,
        ))
    }

    fn layout_with_reuse(
        &mut self,
        document: &Document,
        catalog: &mut FontCatalog,
        base_style: &ShapingStyle,
        options: LayoutReuseOptions<'_>,
    ) -> Result<DocumentLayoutSnapshot, DocumentLayoutError> {
        let LayoutReuseOptions {
            document_generation,
            reuse,
            validate_document,
        } = options;
        // Session 创建时已校验文档，后续命令维持结构不变量，避免每次排版重复遍历整树。
        if validate_document {
            document
                .validate()
                .map_err(|error| DocumentLayoutError::InvalidDocument(error.to_string()))?;
        }
        let section = document
            .page_sections
            .first()
            .ok_or_else(|| DocumentLayoutError::InvalidDocument("missing PageSection".into()))?;
        let geometry = section
            .geometry()
            .map_err(|error| DocumentLayoutError::InvalidDocument(error.to_string()))?;
        let (page_width_pt, page_height_pt) = geometry.page_size_pt();
        let (content_width_pt, content_height_pt) = geometry
            .content_size_pt()
            .map_err(|error| DocumentLayoutError::InvalidDocument(error.to_string()))?;
        let text_settings =
            ResolvedDocumentTextSettings::from_document_settings(&document.global_settings)
                .map_err(|error| DocumentLayoutError::FontPreferences(error.to_string()))?;
        let contains_math = document_contains_math(&document.body);
        let math_font_diagnostic = contains_math
            .then(|| text_settings.font_preferences().math_family())
            .flatten()
            .filter(|family| {
                !family.eq_ignore_ascii_case(caret_font_roles::DEFAULT_MATH_FONT_FAMILY)
            })
            .map(|requested_family| MathFontDiagnostic {
                code: if catalog
                    .families()
                    .iter()
                    .any(|family| family.name.eq_ignore_ascii_case(requested_family))
                {
                    "math.font.unsupported_family"
                } else {
                    "math.font.family_missing"
                },
                requested_family: requested_family.to_owned(),
            });
        if contains_math && self.math_layout_engine.is_none() {
            self.math_layout_engine = Some(
                caret_math::layout::MathLayoutEngine::new()
                    .map_err(|error| DocumentLayoutError::Math(error.to_string()))?,
            );
        }
        let default_paragraph_style = resolve_paragraph_style(&document.global_settings, None)
            .map_err(|error| DocumentLayoutError::Paragraph(error.to_string()))?;
        let ordered_inputs = self.collect_layout_inputs(
            document,
            catalog,
            ParagraphShapingSettings {
                base_style,
                text_settings: &text_settings,
                content_width_pt: content_width_pt as f32,
            },
            default_paragraph_style,
            reuse.map(|(previous, _)| previous),
        )?;

        let (mut paragraphs, resolved_styles, shaped_tables) = self.shape_paragraphs(
            document,
            &ordered_inputs,
            reuse,
            catalog,
            ParagraphShapingSettings {
                base_style,
                text_settings: &text_settings,
                content_width_pt: content_width_pt as f32,
            },
        )?;

        let page_geometries = PageGeometries::paginate_and_index(
            &ordered_inputs,
            &shaped_tables,
            &mut paragraphs,
            &resolved_styles,
            PaginationGeometry {
                page_width_pt,
                page_height_pt,
                margins_pt: [
                    geometry.margins.left,
                    geometry.margins.top,
                    geometry.margins.right,
                    geometry.margins.bottom,
                ],
                content_height_pt,
            },
        )?;

        let indexes = build_layout_indexes(
            document,
            ordered_inputs,
            &paragraphs,
            &shaped_tables,
            &page_geometries,
        );
        Ok(DocumentLayoutSnapshot {
            session_id: None,
            source_document: None,
            document_generation,
            font_generation: catalog.generation(),
            math_font_diagnostic,
            text_diagnostics: indexes.text_diagnostics,
            default_font_size_centipoints: base_style.font_size_centipoints,
            content_width_pt: content_width_pt as f32,
            resolved_text_settings: text_settings,
            base_style: base_style.clone(),
            paragraph_lookup: Arc::new(page_geometries.paragraph_lookup),
            paragraphs,
            pages: Arc::new(page_geometries.pages),
            environment_ranges: page_geometries.environment_ranges,
            math_blocks: indexes.math_blocks,
            table_layouts: indexes.table_layouts,
            table_math_ids: indexes.table_math_ids,
            math_block_text_layouts: indexes.math_block_text_layouts,
            math_block_sources: indexes.math_block_sources,
            math_hosts: indexes.math_hosts,
            math_projection_index: indexes.math_projection_index,
        })
    }

    /// 在正文塑形前按文档顺序收集排版输入及可复用的块级公式。
    fn collect_layout_inputs<'doc>(
        &mut self,
        document: &'doc Document,
        catalog: &mut FontCatalog,
        settings: ParagraphShapingSettings<'_>,
        default_paragraph_style: ResolvedParagraphStyle,
        reuse: Option<&DocumentLayoutSnapshot>,
    ) -> Result<Vec<LayoutInput<'doc>>, DocumentLayoutError> {
        let ParagraphShapingSettings {
            base_style,
            text_settings,
            content_width_pt,
        } = settings;
        let line_grid_metrics = self.resolve_line_grid_metrics(
            catalog,
            text_settings,
            base_style,
            text_settings.default_language(),
        )?;
        let default_caret_metrics = calculate_line_metrics_with_grid(
            line_grid_metrics,
            &[],
            &[],
            default_paragraph_style.line_spacing,
        )
        .map_err(|error| DocumentLayoutError::Paragraph(error.to_string()))?;
        let mut ordered_inputs = Vec::new();
        let mut math_context = MathLayoutContext {
            engine: self.math_layout_engine.as_ref(),
            catalog,
            settings: text_settings,
            base_style,
            text_layouter: &mut self.layouter,
            font_size_centipoints: base_style.font_size_centipoints,
            content_width_pt,
            line_grid_metrics,
            line_spacing: default_paragraph_style.line_spacing,
            space_before_pt: default_paragraph_style.space_before_pt,
            space_after_pt: default_paragraph_style.space_after_pt,
            caret_metrics: default_caret_metrics,
        };
        collect_blocks(
            &document.body,
            &mut ordered_inputs,
            &mut BlockContainerPath::default(),
            None,
            &mut math_context,
            reuse,
        )?;
        Ok(ordered_inputs)
    }
}

struct PaginationGeometry {
    page_width_pt: f64,
    page_height_pt: f64,
    margins_pt: [f64; 4],
    content_height_pt: f64,
}

struct LayoutIndexes {
    math_blocks: HashMap<NodeId, std::sync::Arc<caret_math::layout::MathLayout>>,
    table_layouts: HashMap<NodeId, std::sync::Arc<caret_layout::TableGridLayout>>,
    table_math_ids: HashSet<NodeId>,
    math_block_text_layouts: HashMap<NodeId, HashMap<u64, MathTextSidecar>>,
    math_block_sources: HashMap<NodeId, MathBlockSource>,
    math_hosts: HashMap<NodeId, MathTextLayoutHost>,
    math_projection_index: MathProjectionIndex,
    text_diagnostics: Vec<TextLayoutDiagnostic>,
}

/// 在分页完成后构建布局查询所需的索引。
fn build_layout_indexes(
    document: &Document,
    ordered_inputs: Vec<LayoutInput<'_>>,
    paragraphs: &[LaidOutParagraph],
    shaped_tables: &[ShapedTable],
    page_geometries: &PageGeometries,
) -> LayoutIndexes {
    // 按原顺序消费排版输入，建立块级公式映射。
    let mut math_blocks = HashMap::new();
    let mut math_block_text_layouts = HashMap::new();
    let mut math_block_sources = HashMap::new();
    for item in ordered_inputs {
        let LayoutInput::MathBlock {
            math_id,
            source,
            layout,
            text_layouts,
            ..
        } = item
        else {
            continue;
        };
        math_blocks.insert(math_id.clone(), layout);
        math_block_text_layouts.insert(math_id.clone(), text_layouts);
        math_block_sources.insert(math_id, *source);
    }
    for table in shaped_tables {
        for row in &table.rows {
            for cell in &row.cells {
                for math in &cell.math_blocks {
                    math_blocks
                        .entry(math.math_id.clone())
                        .or_insert_with(|| std::sync::Arc::clone(&math.layout));
                    math_block_text_layouts
                        .entry(math.math_id.clone())
                        .or_insert_with(|| math.text_layouts.clone());
                    math_block_sources
                        .entry(math.math_id.clone())
                        .or_insert_with(|| math.source.clone());
                }
            }
        }
    }
    let mut math_hosts = HashMap::new();
    collect_math_hosts(&document.body, &mut math_hosts);
    let math_projections = collect_math_projections(
        &page_geometries.pages,
        paragraphs,
        &page_geometries.paragraph_lookup,
        &math_blocks,
    );
    let math_projection_index = MathProjectionIndex::new(math_projections);
    let text_diagnostics = collect_text_layout_diagnostics(paragraphs, &math_blocks);
    let table_layouts = shaped_tables
        .iter()
        .map(|table| (table.table_id.clone(), std::sync::Arc::clone(&table.grid)))
        .collect();
    let table_math_ids = shaped_tables
        .iter()
        .flat_map(|table| &table.rows)
        .flat_map(|row| &row.cells)
        .flat_map(|cell| &cell.math_blocks)
        .map(|math| math.math_id.clone())
        .collect();
    LayoutIndexes {
        math_blocks,
        table_layouts,
        table_math_ids,
        math_block_text_layouts,
        math_block_sources,
        math_hosts,
        math_projection_index,
        text_diagnostics,
    }
}

impl PageGeometries {
    fn paginate_and_index(
        ordered_inputs: &[LayoutInput<'_>],
        shaped_tables: &[ShapedTable],
        paragraphs: &mut [LaidOutParagraph],
        resolved_styles: &[ResolvedParagraphStyle],
        geometry: PaginationGeometry,
    ) -> Result<Self, DocumentLayoutError> {
        let PaginationGeometry {
            page_width_pt,
            page_height_pt,
            margins_pt,
            content_height_pt,
        } = geometry;
        let content_width_pt = page_width_pt - margins_pt[0] - margins_pt[2];
        let mut math_block_environment_ids = HashMap::new();
        let paragraph_positions: std::collections::HashMap<NodeId, usize> = paragraphs
            .iter()
            .enumerate()
            .map(|(index, paragraph)| (paragraph.id.clone(), index))
            .collect();
        let page_layouts = {
            let mut pagination_items = Vec::with_capacity(ordered_inputs.len());
            let mut table_index = 0;
            for item in ordered_inputs {
                match item {
                    LayoutInput::ExplicitBreak => {
                        pagination_items.push(PaginationItem::ExplicitPageBreak);
                    }
                    LayoutInput::Table { .. } => {
                        let shaped = shaped_tables.get(table_index).ok_or_else(|| {
                            DocumentLayoutError::InvalidDocument("missing laid out table".into())
                        })?;
                        table_index += 1;
                        let width_pt = shaped.grid.width_pt as f32;
                        let x_offset_pt =
                            table_horizontal_offset_pt(content_width_pt, f64::from(width_pt));
                        pagination_items.push(PaginationItem::Table(
                            caret_layout::TablePaginationInput {
                                table_id: &shaped.table_id,
                                x_offset_pt,
                                layout: shaped.grid.as_ref(),
                                space_before_pt: shaped.space_before_pt,
                                space_after_pt: shaped.space_after_pt,
                            },
                        ));
                    }
                    LayoutInput::Paragraph { paragraph, .. } => {
                        let paragraph_index = paragraph_positions
                            .get(&paragraph.id)
                            .copied()
                            .ok_or_else(|| {
                                DocumentLayoutError::InvalidDocument(
                                    "missing laid out paragraph".into(),
                                )
                            })?;
                        let paragraph = paragraphs.get(paragraph_index).ok_or_else(|| {
                            DocumentLayoutError::InvalidDocument(
                                "missing laid out paragraph".into(),
                            )
                        })?;
                        let style = resolved_styles.get(paragraph_index).ok_or_else(|| {
                            DocumentLayoutError::InvalidDocument("missing paragraph style".into())
                        })?;
                        pagination_items.push(PaginationItem::Paragraph(
                            ParagraphPaginationInput::with_style(
                                &paragraph.id,
                                &paragraph.layout.paragraph,
                                *style,
                            ),
                        ));
                    }
                    LayoutInput::MathBlock {
                        math_id,
                        environment_ids,
                        x_offset_pt,
                        width_pt,
                        height_pt,
                        baseline_pt,
                        caret_baseline_pt,
                        caret_height_pt,
                        clip_ink_to_line_height,
                        space_before_pt,
                        space_after_pt,
                        ..
                    } => {
                        math_block_environment_ids.insert(math_id, environment_ids.as_slice());
                        pagination_items.push(PaginationItem::MathBlock(
                            caret_layout::MathBlockPaginationInput {
                                math_id,
                                x_offset_pt: *x_offset_pt,
                                width_pt: *width_pt,
                                height_pt: *height_pt,
                                baseline_pt: *baseline_pt,
                                caret_baseline_pt: *caret_baseline_pt,
                                caret_height_pt: *caret_height_pt,
                                clip_ink_to_line_height: *clip_ink_to_line_height,
                                space_before_pt: *space_before_pt,
                                space_after_pt: *space_after_pt,
                            },
                        ));
                    }
                }
            }
            paginate_paragraphs(&pagination_items, content_height_pt as f32)
                .map_err(|error| DocumentLayoutError::Pagination(error.to_string()))?
        };
        let mut pages: Vec<_> = page_layouts
            .into_iter()
            .map(|layout| PageLayoutSnapshot {
                width_pt: page_width_pt,
                height_pt: page_height_pt,
                margin_left_pt: margins_pt[0],
                margin_top_pt: margins_pt[1],
                margin_right_pt: margins_pt[2],
                margin_bottom_pt: margins_pt[3],
                layout,
                table_cell_hit_regions: Vec::new(),
                table_math_placements: Vec::new(),
            })
            .collect();
        let paragraph_lookup: HashMap<_, _> = paragraphs
            .iter()
            .enumerate()
            .map(|(index, paragraph)| (paragraph.id.clone(), index))
            .collect();
        for (page_index, page) in pages.iter().enumerate() {
            for fragment in &page.layout.fragments {
                let Some(&paragraph_index) = paragraph_lookup.get(&fragment.paragraph_id) else {
                    continue;
                };
                let Some(paragraph) = paragraphs.get_mut(paragraph_index) else {
                    continue;
                };
                let mut y0_pt = page.margin_top_pt + f64::from(fragment.y_offset_pt);
                let x0_pt = page.margin_left_pt + f64::from(fragment.x_offset_pt);
                let clip = fragment.clip.map(|clip| {
                    PageClip::from_array([
                        page.margin_left_pt + f64::from(clip.x0_pt),
                        page.margin_top_pt + f64::from(clip.y0_pt),
                        page.margin_left_pt + f64::from(clip.x1_pt),
                        page.margin_top_pt + f64::from(clip.y1_pt),
                    ])
                });
                for line_index in fragment.line_range.clone() {
                    let Some(line) = paragraph.layout.paragraph.lines.get(line_index) else {
                        continue;
                    };
                    if let Some(location) =
                        Arc::make_mut(&mut paragraph.line_locations).get_mut(line_index)
                    {
                        *location = Some(CaretLineLocation {
                            page_index,
                            x0_pt,
                            y0_pt,
                            clip,
                            hit_clip: None,
                        });
                    }
                    y0_pt += f64::from(line.metrics.height_pt);
                }
            }
        }
        expand_table_fragments(&mut pages, shaped_tables, paragraphs)?;
        let environment_ranges = collect_environment_ranges(
            &pages,
            paragraphs,
            &paragraph_lookup,
            &math_block_environment_ids,
        );
        Ok(Self {
            pages,
            paragraph_lookup,
            environment_ranges,
        })
    }
}

fn collect_environment_ranges(
    pages: &[PageLayoutSnapshot],
    paragraphs: &[LaidOutParagraph],
    paragraph_lookup: &HashMap<NodeId, usize>,
    math_block_environment_ids: &HashMap<&NodeId, &[NodeId]>,
) -> Vec<PageEnvironmentRange> {
    let mut ranges = HashMap::<(NodeId, usize), (f64, f64)>::new();
    for (page_index, page) in pages.iter().enumerate() {
        for fragment in &page.layout.fragments {
            let Some(&paragraph_index) = paragraph_lookup.get(&fragment.paragraph_id) else {
                continue;
            };
            let Some(paragraph) = paragraphs.get(paragraph_index) else {
                continue;
            };
            let Some(first_line) = paragraph
                .line_locations
                .get(fragment.line_range.start)
                .and_then(Option::as_ref)
            else {
                continue;
            };
            let Some(last_line) = fragment
                .line_range
                .end
                .checked_sub(1)
                .and_then(|index| paragraph.line_locations.get(index))
                .and_then(Option::as_ref)
            else {
                continue;
            };
            let Some(line) = paragraph
                .layout
                .paragraph
                .lines
                .get(fragment.line_range.end.saturating_sub(1))
            else {
                continue;
            };
            let y0_pt = first_line.y0_pt;
            let y1_pt = last_line.y0_pt + f64::from(line.metrics.height_pt);
            for environment_id in paragraph.container.environment_ids().iter() {
                ranges
                    .entry((environment_id.clone(), page_index))
                    .and_modify(|range| {
                        range.0 = range.0.min(y0_pt);
                        range.1 = range.1.max(y1_pt);
                    })
                    .or_insert((y0_pt, y1_pt));
            }
        }
        for fragment in &page.layout.math_fragments {
            let Some(environment_ids) = math_block_environment_ids.get(&fragment.math_id) else {
                continue;
            };
            let y0_pt = page.margin_top_pt + f64::from(fragment.y_offset_pt);
            let y1_pt = y0_pt + f64::from(fragment.height_pt);
            for environment_id in *environment_ids {
                ranges
                    .entry((environment_id.clone(), page_index))
                    .and_modify(|range| {
                        range.0 = range.0.min(y0_pt);
                        range.1 = range.1.max(y1_pt);
                    })
                    .or_insert((y0_pt, y1_pt));
            }
        }
    }
    let mut result = ranges
        .into_iter()
        .filter_map(|((environment_id, page_index), (y0_pt, y1_pt))| {
            let page = pages.get(page_index)?;
            Some(PageEnvironmentRange {
                environment_id,
                page_index,
                x0_pt: page.margin_left_pt,
                y0_pt,
                x1_pt: page.width_pt - page.margin_right_pt,
                y1_pt,
            })
        })
        .collect::<Vec<_>>();
    result.sort_by_key(|range| (range.page_index, range.environment_id.clone()));
    result
}

/// 持有系统字体目录与复用布局器的会话级布局运行时。
pub struct DocumentLayoutRuntime {
    catalog: FontCatalog,
    service: DocumentLayoutService,
}

impl DocumentLayoutRuntime {
    /// 扫描系统字体一次，并复用目录与布局器处理后续文档修订。
    pub fn new_system() -> Result<Self, DocumentLayoutError> {
        Ok(Self {
            catalog: FontCatalog::system()?,
            service: DocumentLayoutService::new(),
        })
    }

    /// 使用同一字体代际创建后台布局运行时，各自维护塑形状态。
    pub fn clone_for_worker(&self) -> Self {
        Self {
            catalog: self.catalog.clone(),
            service: DocumentLayoutService::new(),
        }
    }

    /// 对足够长的普通正文优先排版可见部分；开放的尾页交给完整布局。
    pub fn layout_open_prefix(
        &mut self,
        session: &Session,
    ) -> Result<Option<DocumentLayoutSnapshot>, DocumentLayoutError> {
        const PREFIX_BLOCKS: usize = 96;
        let document = session.document();
        if document.body.len() <= PREFIX_BLOCKS {
            return Ok(None);
        }
        for block in &document.body[..PREFIX_BLOCKS] {
            let Block::Paragraph(paragraph) = block.as_ref() else {
                return Ok(None);
            };
            if contains_inline_math(&paragraph.inlines) {
                return Ok(None);
            }
            let style =
                resolve_paragraph_style(&document.global_settings, paragraph.layout.as_ref())
                    .map_err(|error| DocumentLayoutError::Paragraph(error.to_string()))?;
            if style.keep_with_next {
                return Ok(None);
            }
        }
        let prefix = Document {
            body: document.body[..PREFIX_BLOCKS].to_vec(),
            global_settings: document.global_settings.clone(),
            page_sections: document.page_sections.clone(),
        };
        let base_style = ShapingStyle::new(document.global_settings.default_font_size_centipoints);
        let mut snapshot = self.service.layout_with_reuse(
            &prefix,
            &mut self.catalog,
            &base_style,
            LayoutReuseOptions {
                document_generation: session.document_generation(),
                reuse: None,
                validate_document: false,
            },
        )?;
        if snapshot.pages.len() < 2 {
            return Ok(None);
        }
        std::sync::Arc::make_mut(&mut snapshot.pages).pop();
        for paragraph in &mut snapshot.paragraphs {
            for location in std::sync::Arc::make_mut(&mut paragraph.line_locations) {
                if location.is_some_and(|position| position.page_index >= snapshot.pages.len()) {
                    *location = None;
                }
            }
        }
        snapshot.session_id = Some(session.session_id().clone());
        Ok(Some(snapshot))
    }

    /// 使用当前文档和字体代际生成布局快照。
    pub fn layout_session(
        &mut self,
        session: &Session,
    ) -> Result<DocumentLayoutSnapshot, DocumentLayoutError> {
        let base_style = ShapingStyle::new(
            session
                .document()
                .global_settings
                .default_font_size_centipoints,
        );
        self.service
            .layout_session(session, &mut self.catalog, &base_style)
    }

    /// 复用未变段落的塑形结果，仅重新布局指定段落并计算新的分页。
    pub fn layout_session_reusing(
        &mut self,
        session: &Session,
        previous: &DocumentLayoutSnapshot,
        changed_paragraph_id: &NodeId,
    ) -> Result<DocumentLayoutSnapshot, DocumentLayoutError> {
        let base_style = ShapingStyle::new(
            session
                .document()
                .global_settings
                .default_font_size_centipoints,
        );
        self.service.layout_session_reusing(
            session,
            previous,
            changed_paragraph_id,
            &mut self.catalog,
            &base_style,
        )
    }

    /// 复用全部正文段落塑形结果，并按当前公式重新计算分页和页面投影。
    pub fn layout_session_reusing_all_paragraphs(
        &mut self,
        session: &Session,
        previous: &DocumentLayoutSnapshot,
    ) -> Result<DocumentLayoutSnapshot, DocumentLayoutError> {
        let base_style = ShapingStyle::new(
            session
                .document()
                .global_settings
                .default_font_size_centipoints,
        );
        self.service.layout_session_reusing_all_paragraphs(
            session,
            previous,
            &mut self.catalog,
            &base_style,
        )
    }

    /// 当前字体目录代际，用于丢弃过期异步结果。
    pub const fn font_generation(&self) -> u64 {
        self.catalog.generation()
    }

    /// 复制已排序的本机字体族名称，供命令选择器创建短生命周期候选快照。
    pub fn font_family_names(&self) -> Vec<String> {
        self.catalog
            .families()
            .iter()
            .map(|family| family.name.clone())
            .collect()
    }

    /// 当前 ICU Unicode 数据定义的脚本组，供文档默认字体选择器展示。
    pub fn font_script_choices(&self) -> Vec<(String, String)> {
        caret_layout::font_selection::unicode_script_choices()
    }
}

fn contains_inline_math(nodes: &[ParagraphContent]) -> bool {
    nodes.iter().any(|node| match node {
        FlowContent::Math(_) => true,
        FlowContent::Environment(environment) => contains_inline_math(&environment.children),
        FlowContent::Text(_) | FlowContent::SoftBreak(_) | FlowContent::Opaque(_) => false,
    })
}

/// 判断公式根流是否为空宿主：内容为空或仅一个根占位符。
///
/// 与 caret-math `is_empty_host_flow` 的判据保持一致；空宿主在行内流中不占推进，
/// 只保留 MathNodeBox 作为公式 caret/命中锚点。
pub(crate) fn math_flow_is_empty_host(flow: &MathFlow) -> bool {
    flow.content.is_empty()
        || matches!(
            flow.content.as_slice(),
            [MathContent::Math(node)] if node.kind == caret_doc::MathNodeKind::Placeholder
        )
}

pub(super) fn math_flow_contains_text(flow: &MathFlow) -> bool {
    flow.content.iter().any(|content| match content {
        MathContent::Text(_) => true,
        MathContent::Math(node) => node.children.iter().any(math_flow_contains_text),
        MathContent::Environment(environment) => math_inline_contains_text(&environment.children),
        MathContent::SoftBreak(_) | MathContent::Opaque(_) => true,
    })
}

fn math_inline_contains_text(nodes: &[FlowContent<caret_doc::MathNode>]) -> bool {
    nodes.iter().any(|node| match node {
        FlowContent::Text(_) => true,
        FlowContent::Math(math) => math.children.iter().any(math_flow_contains_text),
        FlowContent::Environment(environment) => math_inline_contains_text(&environment.children),
        FlowContent::SoftBreak(_) | FlowContent::Opaque(_) => true,
    })
}

fn document_contains_math(blocks: &[Arc<Block>]) -> bool {
    blocks.iter().any(|block| match block.as_ref() {
        Block::Paragraph(paragraph) => contains_inline_math(&paragraph.inlines),
        Block::Environment(environment) => {
            environment
                .title
                .as_ref()
                .is_some_and(|paragraph| contains_inline_math(&paragraph.inlines))
                || document_contains_math(&environment.children)
        }
        Block::Equation(_) | Block::Align(_) => true,
        Block::Table(table) => table.rows.iter().any(|row| {
            row.cells
                .iter()
                .any(|cell| document_contains_math(&cell.blocks))
        }),
        Block::ExplicitBreak(_) | Block::Opaque(_) => false,
    })
}

struct InlineMathLayouts {
    objects: Vec<InlineObjectLayout>,
    layouts: Vec<Arc<caret_math::layout::MathLayout>>,
    ids: Vec<NodeId>,
    text_layouts: Vec<HashMap<u64, MathTextSidecar>>,
}

struct InlineMathLayoutBuilder<'c, 'a> {
    context: &'c mut MathLayoutContext<'a>,
    base_style: &'c ShapingStyle,
    paragraph_id: NodeId,
    previous: Option<&'c LaidOutParagraph>,
    previous_inline_math: HashMap<NodeId, (usize, &'c caret_doc::InlineMath)>,
    font_size_pt: f64,
    offset: usize,
    objects: Vec<InlineObjectLayout>,
    layouts: Vec<Arc<caret_math::layout::MathLayout>>,
    ids: Vec<NodeId>,
    text_layouts: Vec<HashMap<u64, MathTextSidecar>>,
}

impl InlineMathLayoutBuilder<'_, '_> {
    fn visit(&mut self, nodes: &[ParagraphContent]) -> Result<(), DocumentLayoutError> {
        for node in nodes {
            match node {
                FlowContent::Text(text) => {
                    for run in &text.runs {
                        self.offset = self.offset.checked_add(run.text.len()).ok_or_else(|| {
                            DocumentLayoutError::Math("inline text offset overflow".to_owned())
                        })?;
                    }
                }
                FlowContent::Math(math) => {
                    let start = self.offset;
                    self.offset =
                        self.offset
                            .checked_add('\u{fffc}'.len_utf8())
                            .ok_or_else(|| {
                                DocumentLayoutError::Math("inline math offset overflow".to_owned())
                            })?;
                    let engine = self
                        .context
                        .engine
                        .ok_or(DocumentLayoutError::UnsupportedContent)?;
                    let reused = self.previous.and_then(|previous| {
                        let (index, source) = self.previous_inline_math.get(&math.id)?;
                        if *source != math {
                            return None;
                        }
                        Some((
                            Arc::clone(previous.inline_math_layouts.get(*index)?),
                            previous.inline_math_text_layouts.get(*index)?.clone(),
                        ))
                    });
                    let (layout, sidecars) = if let Some(reused) = reused {
                        reused
                    } else if math_flow_contains_text(&math.math_tree.root) {
                        let mut shaper = EngineMathTextShaper::new(
                            self.context.catalog,
                            self.context.settings,
                            self.base_style,
                            self.context.text_layouter,
                            MathTextLayoutHost::inline(
                                self.paragraph_id.clone(),
                                math.id.clone(),
                                math.math_tree.root.id.clone(),
                            ),
                        );
                        let layout = engine
                            .layout_with_text_shaper_and_templates(
                                &math.math_tree.root,
                                self.font_size_pt,
                                caret_math::layout::MathStyle::Inline,
                                self.context.settings.inline_environment_templates(),
                                &mut shaper,
                            )
                            .map_err(|error| DocumentLayoutError::Math(error.to_string()))?;
                        (layout, shaper.into_sidecars())
                    } else if !self
                        .context
                        .settings
                        .inline_environment_templates()
                        .is_empty()
                    {
                        (
                            Arc::new(
                                caret_math::layout::layout_math_with_templates(
                                    engine.font(),
                                    &math.math_tree.root,
                                    self.font_size_pt,
                                    caret_math::layout::MathStyle::Inline,
                                    self.context.settings.inline_environment_templates(),
                                )
                                .map_err(|error| DocumentLayoutError::Math(error.to_string()))?,
                            ),
                            HashMap::new(),
                        )
                    } else {
                        (
                            engine
                                .layout(
                                    &math.math_tree.root,
                                    self.font_size_pt,
                                    caret_math::layout::MathStyle::Inline,
                                )
                                .map_err(|error| DocumentLayoutError::Math(error.to_string()))?,
                            HashMap::new(),
                        )
                    };
                    let as_f32 = |value: f64| {
                        let value = value as f32;
                        value.is_finite().then_some(value)
                    };
                    // 空宿主只保留节点盒供 caret/命中使用，不占正文推进；
                    // 零推进文本岛仍用透明最小推进保留点击槽位。
                    let advance_pt = as_f32(layout.inline_advance)
                        .ok_or_else(|| {
                            DocumentLayoutError::Math("invalid inline math advance".to_owned())
                        })?
                        .max(0.0);
                    let advance_pt = if advance_pt == 0.0
                        && sidecars
                            .values()
                            .any(|sidecar| sidecar.layout.metrics.advance_pt <= 0.0)
                    {
                        EMPTY_INLINE_MATH_CARET_ADVANCE_PT
                    } else {
                        advance_pt
                    };
                    let ascent_pt = as_f32(layout.ascent)
                        .ok_or_else(|| {
                            DocumentLayoutError::Math("invalid inline math ascent".to_owned())
                        })?
                        .max(0.0);
                    let descent_pt = as_f32(layout.descent)
                        .ok_or_else(|| {
                            DocumentLayoutError::Math("invalid inline math descent".to_owned())
                        })?
                        .max(0.0);
                    let id = u64::try_from(self.layouts.len()).map_err(|_| {
                        DocumentLayoutError::Math("too many inline math objects".to_owned())
                    })?;
                    self.objects.push(InlineObjectLayout {
                        id,
                        source_bytes: start..self.offset,
                        advance_pt,
                        ascent_pt,
                        descent_pt,
                    });
                    self.layouts.push(layout);
                    self.ids.push(math.id.clone());
                    self.text_layouts.push(sidecars);
                }
                FlowContent::Environment(environment) => self.visit(&environment.children)?,
                FlowContent::SoftBreak(_) => {
                    self.offset = self.offset.checked_add('\n'.len_utf8()).ok_or_else(|| {
                        DocumentLayoutError::Math("inline break offset overflow".to_owned())
                    })?;
                }
                FlowContent::Opaque(_) => {
                    self.offset =
                        self.offset
                            .checked_add('\u{fffc}'.len_utf8())
                            .ok_or_else(|| {
                                DocumentLayoutError::Math(
                                    "opaque inline offset overflow".to_owned(),
                                )
                            })?;
                }
            }
        }
        Ok(())
    }
}

fn index_previous_inline_math(
    previous: &LaidOutParagraph,
) -> HashMap<NodeId, (usize, &caret_doc::InlineMath)> {
    fn collect<'a>(
        nodes: &'a [ParagraphContent],
        sources: &mut HashMap<NodeId, &'a caret_doc::InlineMath>,
    ) {
        for node in nodes {
            match node {
                FlowContent::Math(math) => {
                    sources.insert(math.id.clone(), math);
                }
                FlowContent::Environment(environment) => collect(&environment.children, sources),
                FlowContent::Text(_) | FlowContent::SoftBreak(_) | FlowContent::Opaque(_) => {}
            }
        }
    }

    let mut sources = HashMap::new();
    collect(&previous.source_paragraph.inlines, &mut sources);
    previous
        .inline_math_ids
        .iter()
        .enumerate()
        .filter_map(|(index, id)| {
            sources
                .remove(id)
                .map(|source| (id.clone(), (index, source)))
        })
        .collect()
}

fn collect_inline_math_layouts(
    paragraph: &Paragraph,
    context: &mut MathLayoutContext<'_>,
    previous: Option<&LaidOutParagraph>,
) -> Result<InlineMathLayouts, DocumentLayoutError> {
    let font_size_pt =
        DocumentUnits::centipoints_to_points(u32::from(context.font_size_centipoints));
    let math_base_style = resolved_math_base_style(
        context.base_style,
        context.settings,
        paragraph.language.as_deref(),
    );
    let previous =
        previous.filter(|previous| previous.source_paragraph.language == paragraph.language);
    let previous_inline_math = previous.map(index_previous_inline_math).unwrap_or_default();
    let mut builder = InlineMathLayoutBuilder {
        context,
        base_style: &math_base_style,
        paragraph_id: paragraph.id.clone(),
        previous,
        previous_inline_math,
        font_size_pt,
        offset: 0,
        objects: Vec::new(),
        layouts: Vec::new(),
        ids: Vec::new(),
        text_layouts: Vec::new(),
    };
    builder.visit(&paragraph.inlines)?;
    Ok(InlineMathLayouts {
        objects: builder.objects,
        layouts: builder.layouts,
        ids: builder.ids,
        text_layouts: builder.text_layouts,
    })
}

pub(super) fn resolved_math_base_style(
    base_style: &ShapingStyle,
    settings: &ResolvedDocumentTextSettings,
    paragraph_language: Option<&str>,
) -> ShapingStyle {
    let mut style = base_style.clone();
    style.language = paragraph_language
        .map(str::to_owned)
        .or_else(|| settings.default_language().map(str::to_owned))
        .or_else(|| base_style.language.clone());
    style
}

pub(super) struct MathLayoutContext<'a> {
    pub(super) engine: Option<&'a caret_math::layout::MathLayoutEngine>,
    pub(super) catalog: &'a mut FontCatalog,
    pub(super) settings: &'a ResolvedDocumentTextSettings,
    pub(super) base_style: &'a ShapingStyle,
    pub(super) text_layouter: &'a mut ParagraphLayouter,
    pub(super) font_size_centipoints: u16,
    pub(super) content_width_pt: f32,
    pub(super) line_grid_metrics: FontLineMetrics,
    pub(super) line_spacing: LineSpacing,
    pub(super) space_before_pt: f32,
    pub(super) space_after_pt: f32,
    pub(super) caret_metrics: LineMetrics,
}

enum LayoutInput<'a> {
    Paragraph {
        paragraph: &'a Paragraph,
        story: StoryId,
        container: BlockContainerPath,
        /// 该段落可用的版心宽度；正文为全局版心，单元格为列内容宽度。
        width_pt: f32,
        inherited_alignment: Option<caret_doc::BlockAlignment>,
    },
    Table {
        table: &'a caret_doc::Table,
        container: BlockContainerPath,
        inherited_alignment: Option<caret_doc::BlockAlignment>,
        space_before_pt: f32,
        space_after_pt: f32,
    },
    ExplicitBreak,
    MathBlock {
        math_id: NodeId,
        source: Box<MathBlockSource>,
        layout: Arc<caret_math::layout::MathLayout>,
        text_layouts: HashMap<u64, MathTextSidecar>,
        environment_ids: Vec<NodeId>,
        x_offset_pt: f32,
        width_pt: f32,
        height_pt: f32,
        baseline_pt: f32,
        caret_baseline_pt: f32,
        caret_height_pt: f32,
        clip_ink_to_line_height: bool,
        space_before_pt: f32,
        space_after_pt: f32,
    },
}

fn reuse_math_block(
    previous: Option<&DocumentLayoutSnapshot>,
    math_id: &NodeId,
    source: &MathBlockSource,
) -> Option<(
    Arc<caret_math::layout::MathLayout>,
    HashMap<u64, MathTextSidecar>,
)> {
    let previous = previous?;
    if previous.math_block_sources.get(math_id) != Some(source) {
        return None;
    }
    Some((
        Arc::clone(previous.math_blocks.get(math_id)?),
        previous.math_block_text_layouts.get(math_id)?.clone(),
    ))
}

fn collect_blocks<'a>(
    blocks: &'a [Arc<Block>],
    ordered: &mut Vec<LayoutInput<'a>>,
    container: &mut BlockContainerPath,
    inherited_alignment: Option<caret_doc::BlockAlignment>,
    context: &mut MathLayoutContext<'_>,
    previous: Option<&DocumentLayoutSnapshot>,
) -> Result<(), DocumentLayoutError> {
    for shared_block in blocks {
        let block = shared_block.as_ref();
        match block {
            Block::Paragraph(paragraph) => ordered.push(LayoutInput::Paragraph {
                paragraph,
                story: StoryId::Body,
                container: container.clone(),
                width_pt: context.content_width_pt,
                inherited_alignment,
            }),
            Block::Environment(environment) => {
                let inherited_alignment = environment.alignment.or(inherited_alignment);
                container.push(ContainerStep::Environment(environment.id.clone()));
                if let Some(title) = &environment.title {
                    ordered.push(LayoutInput::Paragraph {
                        paragraph: title,
                        story: StoryId::EnvironmentTitle(environment.id.clone()),
                        container: container.clone(),
                        width_pt: context.content_width_pt,
                        inherited_alignment,
                    });
                }
                collect_blocks(
                    &environment.children,
                    ordered,
                    container,
                    inherited_alignment,
                    context,
                    previous,
                )?;
                container.pop();
            }
            Block::ExplicitBreak(page_break) => {
                if !page_break.is_page() {
                    return Err(DocumentLayoutError::UnknownBreakKind(
                        page_break.kind.clone(),
                    ));
                }
                ordered.push(LayoutInput::ExplicitBreak);
            }
            Block::Equation(equation) => {
                let source = MathBlockSource::Equation(equation.clone());
                let (layout, text_layouts) = measure_math_block(&source, context, previous)?;
                push_math_block(
                    ordered,
                    source,
                    layout,
                    text_layouts,
                    container.environment_ids(),
                    context,
                )?;
            }
            Block::Align(align) => {
                let source = MathBlockSource::Align(align.clone());
                let (layout, text_layouts) = measure_math_block(&source, context, previous)?;
                push_math_block(
                    ordered,
                    source,
                    layout,
                    text_layouts,
                    container.environment_ids(),
                    context,
                )?;
            }
            Block::Table(table) => ordered.push(LayoutInput::Table {
                table,
                container: container.clone(),
                inherited_alignment,
                space_before_pt: context.space_before_pt,
                space_after_pt: context.space_after_pt,
            }),
            Block::Opaque(_) => return Err(DocumentLayoutError::UnsupportedContent),
        }
    }
    Ok(())
}

/// 测量显示公式（Equation/Align）；正文与单元格共用同一塑形/复用路径。
pub(super) fn measure_math_block(
    source: &MathBlockSource,
    context: &mut MathLayoutContext<'_>,
    previous: Option<&DocumentLayoutSnapshot>,
) -> Result<
    (
        Arc<caret_math::layout::MathLayout>,
        HashMap<u64, MathTextSidecar>,
    ),
    DocumentLayoutError,
> {
    let math_id = match source {
        MathBlockSource::Equation(equation) => &equation.id,
        MathBlockSource::Align(align) => &align.id,
    };
    if let Some(reused) = reuse_math_block(previous, math_id, source) {
        return Ok(reused);
    }
    let engine = context
        .engine
        .ok_or(DocumentLayoutError::UnsupportedContent)?;
    match source {
        MathBlockSource::Equation(equation) => {
            if math_flow_contains_text(&equation.math_tree.root) {
                let math_base_style =
                    resolved_math_base_style(context.base_style, context.settings, None);
                let mut shaper = EngineMathTextShaper::new(
                    context.catalog,
                    context.settings,
                    &math_base_style,
                    context.text_layouter,
                    MathTextLayoutHost::equation(
                        equation.id.clone(),
                        equation.math_tree.root.id.clone(),
                    ),
                );
                let layout = engine
                    .layout_with_text_shaper_and_templates(
                        &equation.math_tree.root,
                        DocumentUnits::centipoints_to_points(u32::from(
                            context.font_size_centipoints,
                        )),
                        caret_math::layout::MathStyle::Display,
                        context.settings.inline_environment_templates(),
                        &mut shaper,
                    )
                    .map_err(|error| DocumentLayoutError::Math(error.to_string()))?;
                Ok((layout, shaper.into_sidecars()))
            } else if !context.settings.inline_environment_templates().is_empty() {
                Ok((
                    Arc::new(
                        caret_math::layout::layout_math_with_templates(
                            engine.font(),
                            &equation.math_tree.root,
                            DocumentUnits::centipoints_to_points(u32::from(
                                context.font_size_centipoints,
                            )),
                            caret_math::layout::MathStyle::Display,
                            context.settings.inline_environment_templates(),
                        )
                        .map_err(|error| DocumentLayoutError::Math(error.to_string()))?,
                    ),
                    HashMap::new(),
                ))
            } else {
                Ok((
                    engine
                        .layout(
                            &equation.math_tree.root,
                            DocumentUnits::centipoints_to_points(u32::from(
                                context.font_size_centipoints,
                            )),
                            caret_math::layout::MathStyle::Display,
                        )
                        .map_err(|error| DocumentLayoutError::Math(error.to_string()))?,
                    HashMap::new(),
                ))
            }
        }
        MathBlockSource::Align(align) => {
            let contains_text = align
                .rows
                .iter()
                .flat_map(|row| &row.cells)
                .any(|cell| math_flow_contains_text(&cell.root));
            let host_row_grid = math_host_row_grid(
                context.line_grid_metrics,
                context.caret_metrics,
                context.line_spacing,
            )?;
            if contains_text {
                let math_base_style =
                    resolved_math_base_style(context.base_style, context.settings, None);
                let mut shaper = EngineMathTextShaper::new(
                    context.catalog,
                    context.settings,
                    &math_base_style,
                    context.text_layouter,
                    MathTextLayoutHost::align(align.id.clone(), align),
                );
                Ok((
                    Arc::new(
                        caret_math::layout::layout_align_with_host_row_grid(
                            engine.font(),
                            align,
                            DocumentUnits::centipoints_to_points(u32::from(
                                context.font_size_centipoints,
                            )),
                            context.settings.inline_environment_templates(),
                            Some(&mut shaper),
                            host_row_grid,
                        )
                        .map_err(|error| DocumentLayoutError::Math(error.to_string()))?,
                    ),
                    shaper.into_sidecars(),
                ))
            } else {
                Ok((
                    Arc::new(
                        caret_math::layout::layout_align_with_host_row_grid(
                            engine.font(),
                            align,
                            DocumentUnits::centipoints_to_points(u32::from(
                                context.font_size_centipoints,
                            )),
                            context.settings.inline_environment_templates(),
                            None,
                            host_row_grid,
                        )
                        .map_err(|error| DocumentLayoutError::Math(error.to_string()))?,
                    ),
                    HashMap::new(),
                ))
            }
        }
    }
}

fn push_math_block<'a>(
    ordered: &mut Vec<LayoutInput<'a>>,
    source: MathBlockSource,
    layout: Arc<caret_math::layout::MathLayout>,
    text_layouts: HashMap<u64, MathTextSidecar>,
    environment_ids: Vec<NodeId>,
    context: &MathLayoutContext<'_>,
) -> Result<(), DocumentLayoutError> {
    let math_id = match &source {
        MathBlockSource::Equation(equation) => equation.id.clone(),
        MathBlockSource::Align(align) => align.id.clone(),
    };
    let width_pt = layout.width as f32;
    let host_metrics = math_block_host_metrics(&source, &layout, context)?;
    let height_pt = host_metrics.height_pt;
    if !context.content_width_pt.is_finite()
        || context.content_width_pt <= 0.0
        || !width_pt.is_finite()
        || width_pt < 0.0
        || !height_pt.is_finite()
        || height_pt < 0.0
    {
        return Err(DocumentLayoutError::Math(
            "invalid display math geometry".to_owned(),
        ));
    }
    ordered.push(LayoutInput::MathBlock {
        math_id,
        source: Box::new(source),
        layout,
        text_layouts,
        environment_ids,
        x_offset_pt: caret_layout::alignment_points_offset_pt(
            f64::from(context.content_width_pt),
            f64::from(width_pt),
        ) as f32,
        width_pt,
        height_pt,
        baseline_pt: host_metrics.baseline_pt,
        caret_baseline_pt: context.caret_metrics.baseline_pt,
        caret_height_pt: context.caret_metrics.height_pt,
        clip_ink_to_line_height: host_metrics.clip_ink_to_line_height,
        space_before_pt: context.space_before_pt,
        space_after_pt: context.space_after_pt,
    });
    Ok(())
}

pub(super) fn table_horizontal_offset_pt(content_width_pt: f64, table_width_pt: f64) -> f32 {
    caret_layout::block_alignment_offset_pt(
        content_width_pt,
        table_width_pt,
        caret_doc::BlockAlignment::Center,
    )
    .max(0.0) as f32
}

/// 显示公式宿主行框度量；Equation 与 Align 共用同一入口。
pub(super) fn math_block_host_metrics(
    source: &MathBlockSource,
    layout: &caret_math::layout::MathLayout,
    context: &MathLayoutContext<'_>,
) -> Result<LineMetrics, DocumentLayoutError> {
    match source {
        MathBlockSource::Equation(equation)
            if !math_flow_contains_soft_break(&equation.math_tree.root) =>
        {
            calculate_math_host_metrics(layout, context.line_grid_metrics, context.line_spacing)
        }
        MathBlockSource::Equation(_) | MathBlockSource::Align(_) => {
            calculate_math_align_host_metrics(layout)
        }
    }
}

pub(super) fn calculate_math_host_metrics(
    layout: &caret_math::layout::MathLayout,
    line_grid_metrics: FontLineMetrics,
    line_spacing: LineSpacing,
) -> Result<LineMetrics, DocumentLayoutError> {
    let width_pt = layout.width as f32;
    let ascent_pt = layout.ascent as f32;
    let descent_pt = layout.descent as f32;
    if !width_pt.is_finite() || !ascent_pt.is_finite() || !descent_pt.is_finite() || width_pt < 0.0
    {
        return Err(DocumentLayoutError::Math(
            "invalid display math line metrics".to_owned(),
        ));
    }
    calculate_content_line_metrics_with_grid(line_grid_metrics, ascent_pt, descent_pt, line_spacing)
        .map_err(|error| DocumentLayoutError::Paragraph(error.to_string()))
}

pub(super) fn calculate_math_align_host_metrics(
    layout: &caret_math::layout::MathLayout,
) -> Result<LineMetrics, DocumentLayoutError> {
    let height_pt = (layout.ascent + layout.descent) as f32;
    let baseline_pt = layout.ascent as f32;
    if !height_pt.is_finite() || height_pt <= 0.0 || !baseline_pt.is_finite() {
        return Err(DocumentLayoutError::Math(
            "invalid Align grid metrics".to_owned(),
        ));
    }
    Ok(LineMetrics {
        height_pt,
        baseline_pt,
        content_metrics_overflow_line_box: false,
        object_ink_overflows_line_box: false,
        // Exactly 行距的逐行裁切已附在 MathLayout 的行项范围上。
        clip_ink_to_line_height: false,
    })
}

pub(super) fn math_host_row_grid(
    line_grid: FontLineMetrics,
    body_metrics: LineMetrics,
    spacing: LineSpacing,
) -> Result<caret_math::layout::MathHostRowGrid, DocumentLayoutError> {
    Ok(caret_math::layout::MathHostRowGrid {
        ascent: f64::from(line_grid.ascent_pt),
        descent: f64::from(line_grid.descent_pt),
        leading: f64::from(line_grid.leading_pt),
        spacing: caret_layout::row_spacing_for_content_line_spacing(
            spacing,
            body_metrics.height_pt,
            body_metrics.baseline_pt,
        )
        .map_err(|error| DocumentLayoutError::Paragraph(error.to_string()))?,
    })
}

fn math_flow_contains_soft_break(flow: &MathFlow) -> bool {
    flow.content.iter().any(|content| match content {
        MathContent::SoftBreak(_) => true,
        MathContent::Math(node) => node.children.iter().any(math_flow_contains_soft_break),
        MathContent::Environment(environment) => environment
            .children
            .iter()
            .any(math_content_contains_soft_break),
        MathContent::Text(_) | MathContent::Opaque(_) => false,
    })
}

fn math_content_contains_soft_break(content: &MathContent) -> bool {
    match content {
        MathContent::SoftBreak(_) => true,
        MathContent::Math(node) => node.children.iter().any(math_flow_contains_soft_break),
        MathContent::Environment(environment) => environment
            .children
            .iter()
            .any(math_content_contains_soft_break),
        MathContent::Text(_) | MathContent::Opaque(_) => false,
    }
}
