//! 塑形正文段落和表格，复用符合约束的段落布局。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// 低于该阈值的短文档直接走串行塑形，避免线程调度和克隆字体目录的固定开销。
pub(super) const PARALLEL_SHAPING_MIN_INPUTS: usize = 96;

fn check_parallel_cancelled(
    external: Option<&AtomicBool>,
    local: Option<&AtomicBool>,
) -> Result<(), DocumentLayoutError> {
    check_layout_cancelled(external)?;
    if local.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(DocumentLayoutError::Cancelled);
    }
    Ok(())
}

impl DocumentLayoutService {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn shape_paragraphs_with_workers(
        &mut self,
        document: &Document,
        ordered_inputs: &[LayoutInput<'_>],
        reuse: Option<(&DocumentLayoutSnapshot, Option<&NodeId>)>,
        catalog: &mut FontCatalog,
        settings: ParagraphShapingSettings<'_>,
        cancelled: Option<&AtomicBool>,
        workers: usize,
        contains_math: bool,
    ) -> Result<ShapedParagraphs, DocumentLayoutError> {
        // 单段增量编辑或短文档走原串行快路径，避免线程和冷缓存开销。
        let single_paragraph_reuse = reuse.is_some_and(|(_, changed_id)| changed_id.is_some());
        let shapeable_count = ordered_inputs
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    LayoutInput::Paragraph { .. } | LayoutInput::Table { .. }
                )
            })
            .count();
        if workers <= 1 || single_paragraph_reuse || shapeable_count < PARALLEL_SHAPING_MIN_INPUTS {
            return self.shape_paragraphs_serial(
                document,
                ordered_inputs,
                reuse,
                catalog,
                settings,
                cancelled,
                None,
            );
        }

        let worker_count = workers.min(ordered_inputs.len()).max(1);
        let chunk_size = ordered_inputs.len().div_ceil(worker_count);
        let chunks: Vec<&[LayoutInput<'_>]> = ordered_inputs.chunks(chunk_size).collect();
        if chunks.len() <= 1 {
            return self.shape_paragraphs_serial(
                document,
                ordered_inputs,
                reuse,
                catalog,
                settings,
                cancelled,
                None,
            );
        }

        let local_cancelled = AtomicBool::new(false);
        struct CancelOnPanic<'a>(&'a AtomicBool, bool);
        impl Drop for CancelOnPanic<'_> {
            fn drop(&mut self) {
                if self.1 {
                    self.0.store(true, Ordering::Relaxed);
                }
            }
        }
        let chunk_results: Vec<Result<ShapedParagraphs, DocumentLayoutError>> =
            std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(chunks.len());
                for chunk in chunks {
                    let mut worker_catalog = catalog.clone();
                    let local_cancelled_ref = &local_cancelled;
                    handles.push(scope.spawn(move || {
                        let mut panic_guard = CancelOnPanic(local_cancelled_ref, true);
                        let mut worker_service = DocumentLayoutService::new();
                        if contains_math {
                            worker_service.math_layout_engine = Some(
                                caret_math::layout::MathLayoutEngine::new().map_err(|error| {
                                    local_cancelled_ref.store(true, Ordering::Relaxed);
                                    DocumentLayoutError::Math(error.to_string())
                                })?,
                            );
                        }
                        let result = worker_service.shape_paragraphs_serial(
                            document,
                            chunk,
                            reuse,
                            &mut worker_catalog,
                            settings,
                            cancelled,
                            Some(local_cancelled_ref),
                        );
                        if result.is_err() {
                            local_cancelled_ref.store(true, Ordering::Relaxed);
                        }
                        panic_guard.1 = false;
                        result
                    }));
                }
                handles
                    .into_iter()
                    .map(|handle| {
                        handle.join().unwrap_or_else(|_| {
                            local_cancelled.store(true, Ordering::Relaxed);
                            Err(DocumentLayoutError::Paragraph(
                                "layout.parallel_worker_panicked".to_owned(),
                            ))
                        })
                    })
                    .collect()
            });

        // 外部取消优先回报 Cancelled；否则优先回报真实错误，避免后块出错触发
        // local_cancelled 后被前块返回的 Cancelled 掩盖。
        check_layout_cancelled(cancelled)?;
        let mut first_cancelled: Option<DocumentLayoutError> = None;
        let mut completed_chunks = Vec::with_capacity(chunk_results.len());
        for result in chunk_results {
            match result {
                Ok(chunk) => completed_chunks.push(chunk),
                Err(error @ DocumentLayoutError::Cancelled) => {
                    if first_cancelled.is_none() {
                        first_cancelled = Some(error);
                    }
                }
                Err(error) => return Err(error),
            }
        }
        if let Some(cancelled_error) = first_cancelled {
            return Err(cancelled_error);
        }

        let total_paragraphs: usize = completed_chunks
            .iter()
            .map(|(paragraphs, _, _)| paragraphs.len())
            .sum();
        let total_tables: usize = completed_chunks
            .iter()
            .map(|(_, _, tables)| tables.len())
            .sum();
        let mut paragraphs = Vec::with_capacity(total_paragraphs);
        let mut resolved_styles = Vec::with_capacity(total_paragraphs);
        let mut shaped_tables = Vec::with_capacity(total_tables);
        for (chunk_paragraphs, chunk_styles, mut chunk_tables) in completed_chunks {
            let chunk_base = paragraphs.len();
            paragraphs.extend(chunk_paragraphs);
            resolved_styles.extend(chunk_styles);
            if chunk_base > 0 {
                for table in &mut chunk_tables {
                    for row in &mut table.rows {
                        for cell in &mut row.cells {
                            cell.shift_paragraph_indices(chunk_base);
                        }
                    }
                }
            }
            shaped_tables.extend(chunk_tables);
        }
        Ok((paragraphs, resolved_styles, shaped_tables))
    }

    #[allow(clippy::too_many_arguments)]
    fn shape_paragraphs_serial(
        &mut self,
        document: &Document,
        ordered_inputs: &[LayoutInput<'_>],
        reuse: Option<(&DocumentLayoutSnapshot, Option<&NodeId>)>,
        catalog: &mut FontCatalog,
        settings: ParagraphShapingSettings<'_>,
        cancelled: Option<&AtomicBool>,
        local_cancelled: Option<&AtomicBool>,
    ) -> Result<ShapedParagraphs, DocumentLayoutError> {
        let paragraph_count = ordered_inputs
            .iter()
            .filter(|item| matches!(item, LayoutInput::Paragraph { .. }))
            .count();
        let mut paragraphs = Vec::with_capacity(paragraph_count);
        let mut resolved_styles = Vec::with_capacity(paragraph_count);
        let mut shaped_tables = Vec::new();
        for item in ordered_inputs {
            check_parallel_cancelled(cancelled, local_cancelled)?;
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

    pub(in crate::layout) fn shape_paragraph(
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
    /// 仅重塑一个顶层段落，并复用几何不变的页。
    pub(in crate::layout) fn reuse_single_paragraph_layout(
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
        // 正文文本增删会移动行内公式投影；投影索引当前只在完整排版时重建。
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
            && !can_repaginate_text_suffix(document, previous, changed_id, index)
        {
            return Ok(None);
        }
        if pagination_unchanged {
            shaped.line_locations = Arc::clone(&old.line_locations);
        }
        let mut snapshot = previous.clone();
        snapshot.document_generation = session.document_generation();
        snapshot.source_document = Some(session.shared_document());
        snapshot
            .text_diagnostics
            .retain(|diagnostic| &diagnostic.node_id != changed_id);
        snapshot
            .text_diagnostics
            .extend(collect_text_layout_diagnostics(
                std::slice::from_ref(&shaped),
                &HashMap::new(),
            ));
        sort_text_layout_diagnostics(&mut snapshot.text_diagnostics);
        snapshot.paragraphs[index] = shaped;
        if !pagination_unchanged {
            repaginate_changed_root_paragraph(&mut snapshot, previous, index)?;
        }
        Ok(Some(snapshot))
    }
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

fn can_repaginate_text_suffix(
    document: &Document,
    previous: &DocumentLayoutSnapshot,
    changed_id: &NodeId,
    changed_index: usize,
) -> bool {
    let Some(changed_body_index) = document.body.iter().position(|block| {
        matches!(block.as_ref(), Block::Paragraph(paragraph) if paragraph.id == *changed_id)
    }) else {
        return false;
    };
    if !document.body[changed_body_index..]
        .iter()
        .all(|block| matches!(block.as_ref(), Block::Paragraph(_)))
    {
        return false;
    }
    let (start_page, start_paragraph) = changed_root_repagination_start(previous, changed_index);
    if start_page >= previous.pages.len() || start_paragraph > changed_index {
        return false;
    }

    if changed_index > 0
        && previous.paragraphs[changed_index - 1]
            .resolved_style
            .keep_with_next
    {
        return false;
    }
    if document
        .body
        .iter()
        .all(|block| matches!(block.as_ref(), Block::Paragraph(_)))
        && previous.math_hosts.is_empty()
    {
        return previous.paragraphs[start_paragraph..]
            .iter()
            .all(|paragraph| !paragraph.resolved_style.keep_with_next);
    }

    let mut prefix_math_ids = HashSet::new();
    let mut prefix_table_ids = HashSet::new();
    for page in &previous.pages[..start_page] {
        prefix_math_ids.extend(
            page.layout
                .math_fragments
                .iter()
                .map(|fragment| fragment.math_id.clone()),
        );
        prefix_table_ids.extend(
            page.layout
                .table_fragments
                .iter()
                .map(|fragment| fragment.table_id.clone()),
        );
    }

    for block in &document.body[..changed_body_index] {
        let found_before_restart = match block.as_ref() {
            Block::Paragraph(_) => continue,
            Block::Equation(equation) => prefix_math_ids.contains(&equation.id),
            Block::Align(align) => prefix_math_ids.contains(&align.id),
            Block::Table(table) => prefix_table_ids.contains(&table.id),
            Block::Environment(_) | Block::ExplicitBreak(_) | Block::Opaque(_) => return false,
        };
        if !found_before_restart {
            return false;
        }
    }

    if previous.pages[start_page..].iter().any(|page| {
        !page.layout.math_fragments.is_empty() || !page.layout.table_fragments.is_empty()
    }) || previous
        .environment_ranges
        .iter()
        .any(|range| range.page_index >= start_page)
    {
        return false;
    }
    previous.paragraphs[start_paragraph..]
        .iter()
        .all(|paragraph| {
            paragraph.story == StoryId::Body
                && paragraph.container == BlockContainerPath::default()
                && paragraph.inline_math_ids.is_empty()
                && !paragraph.resolved_style.keep_with_next
        })
}

/// 在变化段落之前的完整段落页边界重启，直至变化后的完整页与原分页再次一致。
fn repaginate_changed_root_paragraph(
    snapshot: &mut DocumentLayoutSnapshot,
    previous: &DocumentLayoutSnapshot,
    changed_index: usize,
) -> Result<(), DocumentLayoutError> {
    let (start_page, start_paragraph) = changed_root_repagination_start(previous, changed_index);
    let first_page = previous
        .pages
        .first()
        .ok_or_else(|| DocumentLayoutError::Pagination("layout.missing_page".into()))?;
    let mut page_template = first_page.clone();
    page_template.table_cell_hit_regions.clear();
    page_template.table_math_placements.clear();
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
            ..page_template.clone()
        });
    }
    if let Some(index) = reuse_from {
        pages.extend_from_slice(&previous.pages[index..]);
    }
    snapshot.pages = Arc::new(pages);
    Ok(())
}

fn changed_root_repagination_start(
    previous: &DocumentLayoutSnapshot,
    changed_index: usize,
) -> (usize, usize) {
    let before_paragraph = &previous.paragraphs[changed_index];
    let old_first_page = before_paragraph
        .line_locations
        .iter()
        .flatten()
        .next()
        .map_or(0, |location| location.page_index);
    // 首段变短时可能回到上一页。跨页段落不能从中间作为新分页的第一项。
    (1..=old_first_page.saturating_sub(1))
        .rev()
        .find_map(|page_index| {
            let fragment = previous.pages.get(page_index)?.layout.fragments.first()?;
            let paragraph = previous.paragraph_lookup.get(&fragment.paragraph_id)?;
            (fragment.line_range.start == 0).then_some((page_index, *paragraph))
        })
        .unwrap_or((0, 0))
}
