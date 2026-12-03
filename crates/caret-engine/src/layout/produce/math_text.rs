//! 负责公式文本塑形、源跨度映射与文本布局诊断。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::*;

pub(super) struct EngineMathTextShaper<'a> {
    catalog: &'a mut FontCatalog,
    settings: &'a ResolvedDocumentTextSettings,
    base_style: &'a ShapingStyle,
    text_layouter: &'a mut ParagraphLayouter,
    host: MathTextLayoutHost,
    next_token: u64,
    sidecars: HashMap<u64, MathTextSidecar>,
}

impl<'a> EngineMathTextShaper<'a> {
    pub(super) fn new(
        catalog: &'a mut FontCatalog,
        settings: &'a ResolvedDocumentTextSettings,
        base_style: &'a ShapingStyle,
        text_layouter: &'a mut ParagraphLayouter,
        host: MathTextLayoutHost,
    ) -> Self {
        Self {
            catalog,
            settings,
            base_style,
            text_layouter,
            host,
            next_token: 0,
            sidecars: HashMap::new(),
        }
    }

    pub(super) fn into_sidecars(self) -> HashMap<u64, MathTextSidecar> {
        self.sidecars
    }
}

impl caret_math::layout::MathTextShaper for EngineMathTextShaper<'_> {
    fn shape(
        &mut self,
        request: caret_math::layout::MathTextRequest,
    ) -> Result<caret_math::layout::MathTextShape, caret_math::layout::MathTextShapeError> {
        let font_size_pt = request.font_size_pt as f32;
        if !font_size_pt.is_finite() || font_size_pt <= 0.0 {
            return Err(caret_math::layout::MathTextShapeError::InvalidMetrics);
        }
        let spans = request
            .runs
            .iter()
            .map(|run| math_text_span(run, self.base_style, self.settings))
            .collect::<Vec<_>>();
        let layout = self
            .text_layouter
            .shape_text_island_at_font_size_pt(self.catalog, self.settings, &spans, font_size_pt)
            .map_err(|error| match error {
                caret_layout::TextIslandError::InvalidFontSize => {
                    caret_math::layout::MathTextShapeError::InvalidMetrics
                }
                caret_layout::TextIslandError::InconsistentShaping => {
                    caret_math::layout::MathTextShapeError::Failed
                }
            })?;
        let metrics = layout.metrics;
        let requested_family_missing = layout.requested_family_missing;
        let missing_requested_families = layout.missing_requested_families.clone();
        let has_missing_glyph = layout.has_missing_glyph;
        let empty_caret_metrics = if layout.text.is_empty() {
            let style = spans
                .first()
                .map(|span| span.style.clone())
                .unwrap_or_else(|| self.base_style.clone());
            let metrics_span = [caret_layout::TextIslandSpan {
                text: "M",
                style,
                underline: false,
            }];
            let metrics_layout = self
                .text_layouter
                .shape_text_island_at_font_size_pt(
                    self.catalog,
                    self.settings,
                    &metrics_span,
                    font_size_pt,
                )
                .map_err(|_| caret_math::layout::MathTextShapeError::InvalidMetrics)?;
            Some((
                metrics_layout.metrics.ascent_pt,
                metrics_layout.metrics.descent_pt,
            ))
        } else {
            None
        };
        let fallback_font_size_centipoints = visible_font_size_centipoints(font_size_pt)
            .ok_or(caret_math::layout::MathTextShapeError::InvalidMetrics)?;
        let (runs, containers) = math_text_run_boxes(&request, &layout, metrics);
        let scope_id = request
            .runs
            .iter()
            .find(|run| run.is_text_flow)
            .map(|run| &run.scope_id)
            .or_else(|| {
                request
                    .containers
                    .first()
                    .map(|container| &container.scope_id)
            })
            // SoftBreak/Opaque 可能触发塑形，但不会产生 TextFlow run 或容器。
            .or_else(|| request.runs.first().map(|run| &run.scope_id))
            .ok_or(caret_math::layout::MathTextShapeError::Failed)?;
        let scope_host = self
            .host
            .for_scope(scope_id)
            .ok_or(caret_math::layout::MathTextShapeError::Failed)?;
        let source_spans = math_text_source_spans(&request, scope_host.align_cell)?;
        let token = self.next_token;
        self.next_token = self
            .next_token
            .checked_add(1)
            .ok_or(caret_math::layout::MathTextShapeError::Failed)?;
        if self
            .sidecars
            .insert(
                token,
                MathTextSidecar {
                    layout: Arc::new(layout),
                    color: request.color,
                    target: self.host.target.clone(),
                    host: scope_host.host,
                    source_spans,
                    empty_caret_metrics,
                    fallback_font_size_centipoints,
                    structural_depth: request.structural_depth,
                },
            )
            .is_some()
        {
            return Err(caret_math::layout::MathTextShapeError::Failed);
        }
        Ok(caret_math::layout::MathTextShape {
            token,
            width: f64::from(metrics.advance_pt),
            ascent: f64::from(metrics.ascent_pt),
            descent: f64::from(metrics.descent_pt),
            requested_family_missing,
            missing_requested_families,
            has_missing_glyph,
            runs,
            containers,
        })
    }
}

pub(in crate::layout) fn math_text_span<'a>(
    run: &'a caret_math::layout::MathTextRun,
    base_style: &ShapingStyle,
    settings: &ResolvedDocumentTextSettings,
) -> caret_layout::TextIslandSpan<'a> {
    let mut style = run
        .run
        .as_ref()
        .map_or_else(|| base_style.clone(), |run| base_style.with_run(run));
    // 数学 Font 环境已在 request.style 中解析；Run.props 不保存局部字体。
    style.requested_family = run
        .style
        .font_family
        .clone()
        .or_else(|| base_style.requested_family.clone());
    style.font_role = caret_layout::FontRole::Body;
    style.bold = run.style.bold.unwrap_or(style.bold);
    style.italic = run.style.italic.unwrap_or(style.italic);
    style.language = style
        .language
        .or_else(|| settings.default_language().map(str::to_owned));
    caret_layout::TextIslandSpan {
        text: &run.text,
        style,
        underline: run
            .run
            .as_ref()
            .is_some_and(caret_layout::run_has_underline),
    }
}

fn math_text_run_boxes(
    request: &caret_math::layout::MathTextRequest,
    shaped: &TextIslandLayout,
    metrics: caret_layout::TextIslandMetrics,
) -> (
    Vec<caret_math::layout::MathTextRunBox>,
    Vec<caret_math::layout::MathTextRunBox>,
) {
    if shaped.layout.lines().next().is_none() {
        let runs = request
            .runs
            .iter()
            .map(|run| caret_math::layout::MathTextRunBox {
                id: None,
                scope_id: run.scope_id.clone(),
                path: run.path.clone(),
                run_index: run.run_index,
                is_text_flow: run.is_text_flow,
                is_flow: false,
                is_container: false,
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
                baseline: 0.0,
            })
            .collect();
        let containers = request
            .containers
            .iter()
            .map(|container| caret_math::layout::MathTextRunBox {
                id: container.id.clone(),
                scope_id: container.scope_id.clone(),
                path: container.path.clone(),
                run_index: None,
                is_text_flow: false,
                is_flow: container.is_flow,
                is_container: container.is_container,
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
                baseline: 0.0,
            })
            .collect();
        return (runs, containers);
    }
    let mut spans = Vec::with_capacity(request.runs.len());
    let mut byte_offset = 0_usize;
    for run in &request.runs {
        let end = byte_offset.saturating_add(run.text.len());
        spans.push(byte_offset..end);
        byte_offset = end;
    }
    let first_baseline = shaped
        .layout
        .lines()
        .next()
        .map_or(0.0, |line| line.metrics().baseline);
    let island_top = first_baseline - metrics.ascent_pt;
    let mut clusters = Vec::<(std::ops::Range<usize>, f32, f32, f32, f32, f32, bool)>::new();
    for line in shaped.layout.lines() {
        let mut x = line.metrics().inline_min_coord + line.metrics().offset;
        let y0 = line.metrics().content_block_min_coord - island_top;
        let y1 = line.metrics().content_block_max_coord - island_top;
        let baseline = line.metrics().baseline - island_top;
        for run in line.runs() {
            for cluster in run.visual_clusters() {
                let advance = cluster.advance();
                let range = cluster.text_range();
                if !x.is_finite() || !advance.is_finite() || advance < 0.0 {
                    continue;
                }
                clusters.push((range, x, x + advance, y0, y1, baseline, cluster.is_rtl()));
                x += advance;
            }
        }
    }
    clusters.sort_unstable_by_key(|(range, ..)| (range.start, range.end));
    let ends_with_hard_break = shaped.text.chars().next_back().is_some_and(|character| {
        matches!(
            character,
            '\n' | '\r' | '\u{000b}' | '\u{000c}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
        )
    });
    let bounds_for_range = |span: &std::ops::Range<usize>| {
        let first = clusters.partition_point(|(range, ..)| range.end <= span.start);
        if span.is_empty() {
            if let Some(bounds) =
                shaped.cursor_geometry_at(span.start, VisualAffinity::Downstream, 0.0)
            {
                let midpoint = ((bounds.y0 + bounds.y1) * 0.5) as f32;
                let baseline = shaped
                    .layout
                    .lines()
                    .find_map(|line| {
                        let line_metrics = line.metrics();
                        (line_metrics.block_min_coord <= midpoint
                            && midpoint <= line_metrics.block_max_coord)
                            .then_some(line_metrics.baseline - island_top)
                    })
                    .unwrap_or(metrics.ascent_pt);
                return Some((
                    bounds.x0 as f32,
                    bounds.y0 as f32 - island_top,
                    bounds.x1 as f32,
                    bounds.y1 as f32 - island_top,
                    baseline,
                ));
            }
            let cluster = clusters
                .get(first.wrapping_sub(1))
                .filter(|(range, ..)| range.end == span.start)
                .map(|(_, x0, x1, y0, y1, baseline, is_rtl)| {
                    let x = if *is_rtl { *x0 } else { *x1 };
                    (x, *y0, x, *y1, *baseline)
                })
                .or_else(|| {
                    clusters
                        .get(first)
                        .filter(|(range, ..)| range.start == span.start)
                        .map(|(_, x0, x1, y0, y1, baseline, is_rtl)| {
                            let x = if *is_rtl { *x1 } else { *x0 };
                            (x, *y0, x, *y1, *baseline)
                        })
                });
            return cluster;
        }
        let mut x0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y0 = f32::INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        let mut first_baseline = None;
        for (range, cluster_x0, cluster_x1, cluster_y0, cluster_y1, baseline, _) in
            clusters.iter().skip(first)
        {
            if range.start >= span.end {
                break;
            }
            if span.start < range.end {
                x0 = x0.min(*cluster_x0);
                x1 = x1.max(*cluster_x1);
                y0 = y0.min(*cluster_y0);
                y1 = y1.max(*cluster_y1);
                first_baseline.get_or_insert(*baseline);
            }
        }
        // 最末换行后的空行没有 cluster，但末尾 caret 仍属于结束于此的 Run 和环境。
        if ends_with_hard_break
            && span.end == shaped.text.len()
            && let Some(bounds) =
                shaped.cursor_geometry_at(span.end, VisualAffinity::Downstream, 0.0)
        {
            let caret_x = bounds.x0 as f32;
            let caret_y0 = bounds.y0 as f32 - island_top;
            let caret_y1 = bounds.y1 as f32 - island_top;
            if caret_x.is_finite() && caret_y0.is_finite() && caret_y1.is_finite() {
                x0 = x0.min(caret_x);
                x1 = x1.max(caret_x);
                y0 = y0.min(caret_y0);
                y1 = y1.max(caret_y1);
                if first_baseline.is_none() {
                    let midpoint = ((bounds.y0 + bounds.y1) * 0.5) as f32;
                    first_baseline = shaped.layout.lines().find_map(|line| {
                        let metrics = line.metrics();
                        (metrics.block_min_coord <= midpoint && midpoint <= metrics.block_max_coord)
                            .then_some(metrics.baseline - island_top)
                    });
                }
            }
        }
        if !x0.is_finite() {
            Some((0.0, 0.0, 0.0, 0.0, 0.0))
        } else {
            Some((x0, y0, x1, y1, first_baseline.unwrap_or(y0)))
        }
    };
    let make_box = |id: Option<caret_doc::NodeId>,
                    scope_id: caret_doc::NodeId,
                    path: Vec<caret_doc::MathPathStep>,
                    run_index: Option<usize>,
                    is_text_flow: bool,
                    is_flow: bool,
                    is_container: bool,
                    span: &std::ops::Range<usize>| {
        let (x0, y0, x1, y1, baseline) =
            bounds_for_range(span).unwrap_or((0.0, 0.0, 0.0, 0.0, 0.0));
        caret_math::layout::MathTextRunBox {
            id,
            scope_id,
            path,
            run_index,
            is_text_flow,
            is_flow,
            is_container,
            x: f64::from(x0),
            y: f64::from(y0),
            width: f64::from((x1 - x0).max(0.0)),
            height: f64::from((y1 - y0).max(0.0)),
            baseline: f64::from(baseline - y0),
        }
    };
    let runs = request
        .runs
        .iter()
        .zip(spans)
        .map(|(run, span)| {
            make_box(
                None,
                run.scope_id.clone(),
                run.path.clone(),
                run.run_index,
                run.is_text_flow,
                false,
                false,
                &span,
            )
        })
        .collect();
    let containers = request
        .containers
        .iter()
        .map(|container| {
            make_box(
                container.id.clone(),
                container.scope_id.clone(),
                container.path.clone(),
                None,
                false,
                container.is_flow,
                container.is_container,
                &(container.start_byte..container.end_byte),
            )
        })
        .collect();
    (runs, containers)
}

fn math_text_source_spans(
    request: &caret_math::layout::MathTextRequest,
    align_cell: Option<(usize, usize)>,
) -> Result<Vec<MathTextSourceSpan>, caret_math::layout::MathTextShapeError> {
    let mut spans = Vec::new();
    let mut byte_offset = 0_usize;
    let mut flow_key: Option<(NodeId, Vec<MathPathStep>)> = None;
    let mut flow_offset = 0_usize;
    for run in &request.runs {
        let end = byte_offset
            .checked_add(run.text.len())
            .ok_or(caret_math::layout::MathTextShapeError::Failed)?;
        if run.is_text_flow {
            let key = (run.scope_id.clone(), run.path.clone());
            if flow_key.as_ref() != Some(&key) {
                flow_key = Some(key);
                flow_offset = 0;
            }
            spans.push(MathTextSourceSpan {
                range: byte_offset..end,
                flow_offset,
                path: MathTextFlowPath::from_layout_path(run.path.clone(), align_cell),
            });
            flow_offset = flow_offset
                .checked_add(run.text.len())
                .ok_or(caret_math::layout::MathTextShapeError::Failed)?;
        }
        byte_offset = end;
    }
    Ok(spans)
}

pub(super) fn collect_text_layout_diagnostics(
    paragraphs: &[LaidOutParagraph],
    math_blocks: &HashMap<NodeId, Arc<caret_math::layout::MathLayout>>,
) -> Vec<TextLayoutDiagnostic> {
    let mut diagnostics = Vec::new();
    for paragraph in paragraphs {
        for family in &paragraph.layout.missing_requested_families {
            diagnostics.push(TextLayoutDiagnostic {
                node_id: paragraph.id.clone(),
                node_kind: "paragraph",
                code: "text.font.family_missing",
                detail: family.clone(),
            });
        }
        if paragraph.layout.has_missing_glyph {
            diagnostics.push(TextLayoutDiagnostic {
                node_id: paragraph.id.clone(),
                node_kind: "paragraph",
                code: "text.glyph.missing",
                detail: "paragraph contains an unavailable glyph".to_owned(),
            });
        }
        for (math_id, layout) in paragraph
            .inline_math_ids
            .iter()
            .zip(paragraph.inline_math_layouts.iter())
        {
            diagnostics.extend(
                layout
                    .diagnostics
                    .iter()
                    .map(|diagnostic| TextLayoutDiagnostic {
                        node_id: math_id.clone(),
                        node_kind: "math",
                        code: diagnostic.code,
                        detail: diagnostic.detail.clone(),
                    }),
            );
        }
    }
    diagnostics.extend(math_blocks.iter().flat_map(|(math_id, layout)| {
        layout
            .diagnostics
            .iter()
            .map(|diagnostic| TextLayoutDiagnostic {
                node_id: math_id.clone(),
                node_kind: "math",
                code: diagnostic.code,
                detail: diagnostic.detail.clone(),
            })
    }));
    sort_text_layout_diagnostics(&mut diagnostics);
    diagnostics
}

pub(super) fn sort_text_layout_diagnostics(diagnostics: &mut [TextLayoutDiagnostic]) {
    diagnostics.sort_by(|left, right| {
        left.node_id
            .cmp(&right.node_id)
            .then_with(|| left.node_kind.cmp(right.node_kind))
            .then_with(|| left.code.cmp(right.code))
            .then_with(|| left.detail.cmp(&right.detail))
    });
}
