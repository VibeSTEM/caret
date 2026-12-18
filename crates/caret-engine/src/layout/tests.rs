//! 验证文档布局、分页和命中测试。
//! 调用 `test_system_font_catalog` 的测试经文档布局服务计算正文行框；空白、ASCII 和纯数学文档也依赖正文字体度量。
//! FontCatalog 当前只提供系统目录构造入口；仓库内嵌字体仅承担代码和数学角色，不能代表正文默认字体。
//! 仅使用内嵌字体的试跑中，空白页命中和空白/中文正文行框用例返回 layout.inconsistent_parley_output；多语言回退还需要中日韩字形。

use crate::{
    Affinity, Command, EditError, MathEditTarget, MathPositionAffinity, MathPositionHost,
    MathSequencePath, MathSequenceStep, MathTextPosition, MathTreePosition, Pos, Selection,
    Session, StoryId,
};
use caret_doc::{
    Align, Block, BlockAlignment, BlockEnvironment, BlockEnvironmentKind, Document, Equation,
    ExplicitBreak, InlineEnvironment, InlineEnvironmentKind, InlineMath, MathAlignRow, NodeId,
    OpaqueNode, Orientation, PageGeometry, PageMargins, PaperSize, Paragraph, ParagraphContent,
    ParagraphLayoutOverrides, Run, SoftBreak, Table, TableCell, TableRow, TextFlow,
};
use caret_layout::{FontCatalog, FontCatalogError, HitAffinity, ShapingStyle, VisualAffinity};
use std::collections::BTreeMap;

use super::{DocumentLayoutError, DocumentLayoutService};

fn test_system_font_catalog() -> FontCatalog {
    crate::DocumentLayoutRuntime::test_system_font_catalog()
}

#[test]
fn math_tree_sequence_caret_uses_affinity_order_at_sibling_boundaries() {
    assert_eq!(
        super::shared::math_sequence_edge_child_indices(1, 2, MathPositionAffinity::Upstream,),
        [Some(0), Some(1)]
    );
    assert_eq!(
        super::shared::math_sequence_edge_child_indices(1, 2, MathPositionAffinity::Downstream,),
        [Some(1), Some(0)]
    );
    assert_eq!(
        super::shared::math_sequence_edge_child_indices(0, 2, MathPositionAffinity::Upstream),
        [None, Some(0)]
    );
    assert_eq!(
        super::shared::math_sequence_edge_child_indices(2, 2, MathPositionAffinity::Downstream),
        [None, Some(1)]
    );
}

fn paragraph(text: &str) -> Paragraph {
    let mut paragraph = Paragraph::empty(NodeId::generate());
    paragraph.inlines = vec![text_flow(Run {
        text: text.to_owned(),
        language: None,
        props: BTreeMap::new(),
    })];
    paragraph
}

/// 内容为空的公式树，用于验证退化公式宿主仍产出正高度宿主行框。
fn empty_math_tree() -> caret_doc::MathTree {
    caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: NodeId::generate(),
            content: Vec::new(),
        },
    }
}

fn layout_document(document: &Document) -> super::DocumentLayoutSnapshot {
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    service
        .layout(document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"))
}

#[test]
fn math_text_base_language_uses_paragraph_then_document_then_base_priority() {
    let mut document = Document::blank();
    document.global_settings.default_language = Some("en".to_owned());
    let settings = caret_layout::ResolvedDocumentTextSettings::from_document_settings(
        &document.global_settings,
    )
    .unwrap_or_else(|error| panic!("document text settings should resolve: {error}"));
    let mut base_style = ShapingStyle::new(1200);
    base_style.language = Some("fr".to_owned());

    assert_eq!(
        super::produce::resolved_math_base_style(&base_style, &settings, Some("zh")).language,
        Some("zh".to_owned())
    );
    assert_eq!(
        super::produce::resolved_math_base_style(&base_style, &settings, None).language,
        Some("en".to_owned())
    );

    document.global_settings.default_language = None;
    let settings = caret_layout::ResolvedDocumentTextSettings::from_document_settings(
        &document.global_settings,
    )
    .unwrap_or_else(|error| panic!("document text settings should resolve: {error}"));
    assert_eq!(
        super::produce::resolved_math_base_style(&base_style, &settings, None).language,
        Some("fr".to_owned())
    );
}

#[test]
fn math_run_style_uses_shared_run_properties_and_font_environment() {
    let document = Document::blank();
    let settings = caret_layout::ResolvedDocumentTextSettings::from_document_settings(
        &document.global_settings,
    )
    .unwrap_or_else(|error| panic!("document text settings should resolve: {error}"));
    let mut base = ShapingStyle::new(1200);
    base.requested_family = Some("Base Family".to_owned());
    let run = Run {
        text: "文本".to_owned(),
        language: Some("zh-Hans".to_owned()),
        props: BTreeMap::from([
            (
                "fontFamily".to_owned(),
                serde_json::json!("Unsupported Run Font"),
            ),
            ("underline".to_owned(), serde_json::json!(true)),
        ]),
    };
    let mut math_run = caret_math::layout::MathTextRun {
        run: Some(run),
        text: "文本".to_owned(),
        scope_id: NodeId::generate(),
        path: Vec::new(),
        run_index: Some(0),
        is_text_flow: true,
        style: Default::default(),
    };

    let span = super::produce::math_text_span(&math_run, &base, &settings);
    assert_eq!(span.style.requested_family.as_deref(), Some("Base Family"));
    assert_eq!(span.style.language.as_deref(), Some("zh-Hans"));
    assert!(span.underline);

    math_run.style.font_family = Some("Environment Font".to_owned());
    let span = super::produce::math_text_span(&math_run, &base, &settings);
    assert_eq!(
        span.style.requested_family.as_deref(),
        Some("Environment Font")
    );
}

#[test]
fn body_and_equation_textflow_share_run_language_fallback_and_glyphs() {
    let mut document = Document::blank();
    document.global_settings.default_language = Some("en".to_owned());
    let mut body_paragraph = paragraph("");
    let run = Run {
        text: "office 中文".to_owned(),
        language: Some("zh-Hans".to_owned()),
        props: BTreeMap::from([("underline".to_owned(), serde_json::json!(true))]),
    };
    body_paragraph.inlines = vec![text_flow(run.clone())];
    let paragraph_id = body_paragraph.id.clone();

    let mut math_tree =
        match caret_math::parse(r"\text{placeholder}", caret_math::MathInputKind::Inline)
            .unwrap_or_else(|error| panic!("formula text should parse: {error}"))
        {
            caret_math::ParsedMath::Tree(tree) => tree,
            caret_math::ParsedMath::Align(_) => panic!("inline input should not parse as Align"),
        };
    math_tree.root.content = vec![caret_doc::MathContent::Text(TextFlow { runs: vec![run] })];
    let equation_id = NodeId::generate();
    document.body = vec![
        Block::Paragraph(body_paragraph).into(),
        Block::Equation(caret_doc::Equation {
            id: equation_id.clone(),
            math_tree,
        })
        .into(),
    ];

    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("body and equation should lay out: {error}"));
    let body = laid_out_paragraph(&snapshot, &paragraph_id);
    let math_text = snapshot
        .math_text_layouts_for_block(&equation_id)
        .and_then(|sidecars| sidecars.values().next())
        .unwrap_or_else(|| panic!("equation TextFlow should have a Parley sidecar"));

    assert!(!body.layout.requested_family_missing);
    assert!(
        !snapshot
            .math_blocks
            .get(&equation_id)
            .unwrap_or_else(|| panic!("equation should be laid out"))
            .requested_text_family_missing
    );
    let mut body_glyphs = Vec::new();
    for line in body.layout.layout.lines() {
        for item in line.items() {
            if let caret_layout::PositionedGlyphLayoutItem::GlyphRun(run) = item {
                body_glyphs.extend(
                    run.positioned_glyphs()
                        .map(|glyph| (glyph.id, glyph.x, glyph.y, glyph.advance)),
                );
            }
        }
    }
    let mut math_glyphs = Vec::new();
    for line in math_text.layout.layout.lines() {
        for item in line.items() {
            if let caret_layout::PositionedGlyphLayoutItem::GlyphRun(run) = item {
                math_glyphs.extend(
                    run.positioned_glyphs()
                        .map(|glyph| (glyph.id, glyph.x, glyph.y, glyph.advance)),
                );
            }
        }
    }
    assert_eq!(
        body_glyphs, math_glyphs,
        "supported Run language and underline properties should preserve identical shaping"
    );
}

fn laid_out_paragraph<'a>(
    snapshot: &'a super::DocumentLayoutSnapshot,
    paragraph_id: &NodeId,
) -> &'a super::LaidOutParagraph {
    snapshot
        .paragraph_by_id(paragraph_id)
        .unwrap_or_else(|| panic!("paragraph {paragraph_id} should be laid out"))
}

fn single_line_y_offset(snapshot: &super::DocumentLayoutSnapshot, paragraph_id: &NodeId) -> f32 {
    snapshot.pages[0]
        .layout
        .fragments
        .iter()
        .find(|fragment| &fragment.paragraph_id == paragraph_id)
        .unwrap_or_else(|| panic!("paragraph {paragraph_id} is missing from the first page"))
        .y_offset_pt
}

fn text_flow(run: Run) -> ParagraphContent {
    ParagraphContent::Text(TextFlow { runs: vec![run] })
}

fn math_flow_contains_underlined_x(flow: &caret_doc::MathFlow) -> bool {
    flow.content.iter().any(math_content_contains_underlined_x)
}

fn math_content_contains_underlined_x(content: &caret_doc::MathContent) -> bool {
    match content {
        caret_doc::MathContent::Text(text) => text.runs.iter().any(|run| {
            run.text == "X" && run.props.get("underline") == Some(&serde_json::Value::Bool(true))
        }),
        caret_doc::MathContent::Math(node) => {
            node.children.iter().any(math_flow_contains_underlined_x)
        }
        caret_doc::MathContent::Environment(environment) => environment
            .children
            .iter()
            .any(math_content_contains_underlined_x),
        caret_doc::MathContent::SoftBreak(_) | caret_doc::MathContent::Opaque(_) => false,
    }
}

fn inline_math(source: &str) -> ParagraphContent {
    let caret_math::ParsedMath::Tree(math_tree) =
        caret_math::parse(source, caret_math::MathInputKind::Inline)
            .unwrap_or_else(|error| panic!("inline math should parse: {error}"))
    else {
        panic!("inline source should produce a math tree")
    };
    ParagraphContent::Math(caret_doc::InlineMath {
        id: NodeId::generate(),
        math_tree,
    })
}

fn text_hit_point(
    object_x_pt: f64,
    object_baseline_y_pt: f64,
    items: &[caret_math::layout::MathItem],
    sidecars: &std::collections::HashMap<u64, super::MathTextSidecar>,
) -> (f64, f64, MathTextPosition, VisualAffinity) {
    for item in items {
        let caret_math::layout::MathItem::TextIsland {
            token,
            x,
            baseline_y,
            ..
        } = item
        else {
            continue;
        };
        let Some(sidecar) = sidecars.get(token) else {
            continue;
        };
        let Some(line) = sidecar.layout.layout.lines().next() else {
            continue;
        };
        let local_x = sidecar.layout.metrics.advance_pt * 0.7;
        let local_y = line.metrics().baseline;
        let Some(hit) = sidecar.layout.cursor_from_point(local_x, local_y) else {
            continue;
        };
        let affinity = match hit.logical_affinity {
            HitAffinity::Upstream => MathPositionAffinity::Upstream,
            HitAffinity::Downstream => MathPositionAffinity::Downstream,
        };
        let Some(position) = sidecar.position_at_offset(hit.cursor.byte_index(), affinity) else {
            continue;
        };
        return (
            object_x_pt + x + f64::from(local_x),
            object_baseline_y_pt + baseline_y,
            position,
            hit.cursor.affinity(),
        );
    }
    panic!("MathLayout should contain a mappable nonempty text island");
}

#[test]
fn math_softbreak_and_opaque_nodes_require_text_shaping_even_with_empty_text_flow() {
    let empty_text = || caret_doc::MathContent::Text(TextFlow { runs: Vec::new() });
    let flow = |content| caret_doc::MathFlow {
        id: NodeId::generate(),
        content,
    };
    let soft_break = || caret_doc::MathContent::SoftBreak(SoftBreak::default());
    let opaque = || {
        caret_doc::MathContent::Opaque(OpaqueNode {
            raw: serde_json::json!({"type": "future"}),
        })
    };

    for (name, boundary) in [("soft break", soft_break()), ("opaque", opaque())] {
        let without_empty_text = flow(vec![boundary.clone()]);
        let with_empty_text = flow(vec![boundary, empty_text()]);
        assert!(
            super::produce::math_flow_contains_text(&without_empty_text),
            "{name} must activate the text shaper"
        );
        assert_eq!(
            super::produce::math_flow_contains_text(&without_empty_text),
            super::produce::math_flow_contains_text(&with_empty_text),
            "adding an empty TextFlow must not change the shaping path for {name}"
        );
    }

    let tree = |content| caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: flow(content),
    };
    let soft_break_id = NodeId::generate();
    let opaque_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.extend([
        Block::Equation(Equation {
            id: soft_break_id.clone(),
            math_tree: tree(vec![soft_break()]),
        })
        .into(),
        Block::Equation(Equation {
            id: opaque_id.clone(),
            math_tree: tree(vec![opaque()]),
        })
        .into(),
    ]);
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 8, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("boundary-only math flows should layout: {error}"));

    assert!(snapshot.math_blocks.contains_key(&soft_break_id));
    assert!(snapshot.math_blocks.contains_key(&opaque_id));
}

#[test]
fn equation_soft_break_uses_two_lines_and_preserves_text_caret_paths() {
    let text = |value: &str| {
        caret_doc::MathContent::Text(TextFlow {
            runs: vec![Run {
                text: value.to_owned(),
                language: None,
                props: Default::default(),
            }],
        })
    };
    let block_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: block_id.clone(),
            math_tree: caret_doc::MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root: caret_doc::MathFlow {
                    id: NodeId::generate(),
                    content: vec![
                        text("a"),
                        caret_doc::MathContent::SoftBreak(SoftBreak::default()),
                        text("b"),
                    ],
                },
            },
        })
        .into(),
    );
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 8, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("equation should layout: {error}"));
    let sidecars = &snapshot
        .math_text_layouts_for_block(&block_id)
        .unwrap_or_else(|| panic!("block sidecars should exist"));
    assert_eq!(sidecars.len(), 1);
    let sidecar = sidecars
        .values()
        .next()
        .unwrap_or_else(|| panic!("equation should publish text geometry"));
    assert_eq!(sidecar.layout.text, "a\nb");
    assert_eq!(sidecar.layout.layout.lines().count(), 2);

    let target = MathEditTarget::Block {
        block_id,
        align: false,
    };
    let position = |index, offset, affinity| {
        MathTextPosition::new(
            crate::MathTextFlowPath::from_layout_path(
                vec![caret_doc::MathPathStep::Content(index)],
                None,
            ),
            offset,
            affinity,
        )
    };
    let before = position(0, 1, MathPositionAffinity::Upstream);
    let after = position(2, 0, MathPositionAffinity::Downstream);
    let first = snapshot
        .math_text_caret_geometry(&target, &before, VisualAffinity::Upstream)
        .unwrap_or_else(|| panic!("caret before SoftBreak should be published"));
    let second = snapshot
        .math_text_caret_geometry(&target, &after, VisualAffinity::Downstream)
        .unwrap_or_else(|| panic!("caret after SoftBreak should be published"));
    assert!(second.y0_pt > first.y0_pt);
    let first_start = snapshot
        .math_text_caret_geometry(
            &target,
            &position(0, 0, MathPositionAffinity::Downstream),
            VisualAffinity::Downstream,
        )
        .unwrap_or_else(|| panic!("first line start should be published"));
    let second_end = snapshot
        .math_text_caret_geometry(
            &target,
            &position(2, 1, MathPositionAffinity::Upstream),
            VisualAffinity::Upstream,
        )
        .unwrap_or_else(|| panic!("second line end should be published"));
    for (caret, other, path) in [
        (first, first_start, before.path),
        (second, second_end, after.path),
    ] {
        let hit = snapshot
            .hit_test_math_text(
                caret.page_index,
                (caret.x_pt + other.x_pt) / 2.0,
                (caret.y0_pt + caret.y1_pt) / 2.0,
            )
            .unwrap_or_else(|| panic!("each line should be hittable"));
        assert_eq!(hit.position.path, path);
    }
}

#[test]
fn display_math_uses_the_body_line_grid_as_its_stable_base() {
    let mut catalog = test_system_font_catalog();
    let mut service = DocumentLayoutService::new();
    let mut measure = |source: &str| {
        let caret_math::ParsedMath::Tree(math_tree) =
            caret_math::parse(source, caret_math::MathInputKind::Equation)
                .unwrap_or_else(|error| panic!("valid equation should parse: {error}"))
        else {
            panic!("equation source should produce a math tree")
        };
        let equation_id = NodeId::generate();
        let mut document = Document::blank();
        document.body.push(
            Block::Equation(Equation {
                id: equation_id.clone(),
                math_tree,
            })
            .into(),
        );
        let snapshot = service
            .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
            .unwrap_or_else(|error| panic!("equation should layout: {error}"));
        let fragment = &snapshot.pages[0].layout.math_fragments[0];
        let projection = &snapshot.math_page_projections()[0];
        let target = MathEditTarget::Block {
            block_id: equation_id.clone(),
            align: false,
        };
        let position = crate::MathTreePosition {
            host: MathPositionHost::Equation {
                owner_id: equation_id,
            },
            path: crate::MathSequencePath::new(Vec::new()),
            offset: 0,
            affinity: MathPositionAffinity::Downstream,
        };
        let caret = snapshot
            .math_tree_caret(&target, &position)
            .unwrap_or_else(|| panic!("equation root should have a caret"))
            .0;
        (
            fragment.height_pt,
            caret.y1_pt - caret.y0_pt,
            projection.caret_baseline_y_pt - projection.caret_line_top_pt,
            caret.y0_pt,
        )
    };

    let x = measure("x");
    let q = measure("q");
    let fraction = measure(r"\frac{x}{q}");
    assert!(
        (x.0 - q.0).abs() < 0.01,
        "ordinary glyphs share a stable host line"
    );
    assert!(
        (x.1 - q.1).abs() < 0.01,
        "ordinary glyph carets have equal height"
    );
    assert!(
        (x.2 - q.2).abs() < 0.01,
        "ordinary glyphs share the body baseline"
    );
    assert!(
        (x.3 - q.3).abs() < 0.01,
        "MathTree carets stay on one line box"
    );
    assert!(fraction.0 > x.0, "fractions expand the host when required");
    assert_eq!(
        fraction.1, x.1,
        "formula structure does not replace the caret base height"
    );
    drop(measure);

    let mut inline_measure = |source: &str| {
        let mut document = Document::blank();
        let mut paragraph = Paragraph::empty(NodeId::generate());
        paragraph.inlines.push(inline_math(source));
        document.body.push(Block::Paragraph(paragraph).into());
        let snapshot = service
            .layout(&document, 2, &mut catalog, &ShapingStyle::new(1200))
            .unwrap_or_else(|error| panic!("inline equation should layout: {error}"));
        let projection = &snapshot.math_page_projections()[0];
        (
            snapshot.paragraphs[0].layout.paragraph.lines[0]
                .metrics
                .height_pt,
            projection.caret_height_pt,
        )
    };
    let inline_x = inline_measure("x");
    let inline_q = inline_measure("q");
    let inline_fraction = inline_measure(r"\frac{x}{q}");
    assert!((inline_x.0 - inline_q.0).abs() < 0.01);
    assert!((inline_x.1 - inline_q.1).abs() < 0.01);
    assert!(inline_fraction.0 >= inline_x.0);
    assert_eq!(inline_fraction.1, inline_x.1);
}

#[test]
fn align_layout_accepts_exact_spacing_shorter_than_the_body_font_metrics() {
    let caret_math::ParsedMath::Align(align) = caret_math::parse(
        r"\begin{aligned}x\\y\end{aligned}",
        caret_math::MathInputKind::Align,
    )
    .unwrap_or_else(|error| panic!("valid Align source should parse: {error}")) else {
        panic!("Align source should produce an Align model")
    };
    let mut document = Document::blank();
    document.global_settings.paragraph_layout.line_spacing =
        caret_doc::ParagraphLineSpacing::Exactly { centipoints: 100 };
    document.body.push(Block::Align(align).into());
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("short Exactly Align should layout: {error}"));

    assert_eq!(snapshot.pages[0].layout.math_fragments.len(), 1);
    assert_eq!(
        snapshot
            .math_blocks
            .values()
            .next()
            .map(|layout| layout.row_clips.len()),
        Some(2)
    );
}

#[test]
fn align_outer_boundary_uses_first_and_last_row_under_natural_spacing() {
    let caret_math::ParsedMath::Align(align) = caret_math::parse(
        r"\begin{aligned}x\\y\end{aligned}",
        caret_math::MathInputKind::Align,
    )
    .unwrap_or_else(|error| panic!("valid Align source should parse: {error}")) else {
        panic!("Align source should produce an Align model")
    };
    let align_id = align.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(Paragraph::empty(NodeId::generate())).into(),
        Block::Align(align).into(),
    ];
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("multiline Align should layout: {error}"));
    let projection = snapshot
        .math_page_projections()
        .iter()
        .find(|projection| projection.math_id == align_id)
        .unwrap_or_else(|| panic!("Align should have a page projection"));
    assert_eq!(projection.row_baselines.len(), 2);
    let fallback = super::PageCaretGeometry {
        page_index: projection.page_index,
        x_pt: 0.0,
        y0_pt: 0.0,
        y1_pt: 1.0,
    };
    let first = snapshot
        .math_block_boundary_caret(&align_id, crate::editing::Direction::Backward)
        .unwrap_or(fallback);
    let last = snapshot
        .math_block_boundary_caret(&align_id, crate::editing::Direction::Forward)
        .unwrap_or(fallback);
    assert!(last.y0_pt > first.y0_pt + 5.0);
    assert!(((first.y1_pt - first.y0_pt) - (last.y1_pt - last.y0_pt)).abs() < 0.001);
}

#[test]
fn display_math_host_spacing_matches_body_line_spacing_rules() {
    let layout = caret_math::layout::MathLayout {
        width: 24.0,
        ascent: 20.0,
        descent: 2.0,
        ..caret_math::layout::MathLayout::default()
    };
    let grid = caret_layout::FontLineMetrics {
        ascent_pt: 8.0,
        descent_pt: 2.0,
        leading_pt: 2.0,
    };
    let natural = super::produce::calculate_math_host_metrics(
        &layout,
        grid,
        caret_layout::LineSpacing::Natural,
    )
    .unwrap_or_else(|error| panic!("natural math metrics should resolve: {error}"));
    let multiple = super::produce::calculate_math_host_metrics(
        &layout,
        grid,
        caret_layout::LineSpacing::Multiple { percent: 115 },
    )
    .unwrap_or_else(|error| panic!("multiple math metrics should resolve: {error}"));
    let at_least = super::produce::calculate_math_host_metrics(
        &layout,
        grid,
        caret_layout::LineSpacing::AtLeast {
            min_centipoints: 3000,
        },
    )
    .unwrap_or_else(|error| panic!("at-least math metrics should resolve: {error}"));
    let exactly = super::produce::calculate_math_host_metrics(
        &layout,
        grid,
        caret_layout::LineSpacing::Exactly { centipoints: 500 },
    )
    .unwrap_or_else(|error| panic!("exact math metrics should resolve: {error}"));

    assert_eq!(natural.height_pt, 23.0);
    assert!((multiple.height_pt - 23.9).abs() < 0.001);
    assert_eq!(at_least.height_pt, 32.0);
    assert_eq!(exactly.height_pt, 5.0);
    assert!(exactly.clip_ink_to_line_height);
}

#[test]
fn display_math_uses_the_same_collapsed_paragraph_spacing_as_sections() {
    let parsed = caret_math::parse("x", caret_math::MathInputKind::Equation)
        .unwrap_or_else(|error| panic!("equation should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("equation should produce a MathTree")
    };
    let paragraph = |text: &str| {
        let mut paragraph = Paragraph::empty(NodeId::generate());
        paragraph.inlines.push(text_flow(Run {
            text: text.to_owned(),
            language: None,
            props: Default::default(),
        }));
        paragraph
    };
    let equation_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph("before")).into(),
        Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree,
        })
        .into(),
        Block::Paragraph(paragraph("after")).into(),
    ];
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("display math should layout: {error}"));
    let page = &snapshot.pages[0];
    let before = &snapshot.paragraphs[0];
    let after = &snapshot.paragraphs[1];
    let before_fragment = page
        .layout
        .fragments
        .iter()
        .find(|fragment| fragment.paragraph_id == before.id)
        .unwrap_or_else(|| panic!("preceding paragraph should be on the page"));
    let after_fragment = page
        .layout
        .fragments
        .iter()
        .find(|fragment| fragment.paragraph_id == after.id)
        .unwrap_or_else(|| panic!("following paragraph should be on the page"));
    let math_fragment = page
        .layout
        .math_fragments
        .iter()
        .find(|fragment| fragment.math_id == equation_id)
        .unwrap_or_else(|| panic!("equation should be on the page"));
    let before_line_height = before.layout.paragraph.lines[0].metrics.height_pt;
    let after_line_height = after.layout.paragraph.lines[0].metrics.height_pt;
    let paragraph_gap = 8.0;

    assert!(
        (math_fragment.y_offset_pt
            - before_fragment.y_offset_pt
            - before_line_height
            - paragraph_gap)
            .abs()
            < 0.01
    );
    assert!(
        (after_fragment.y_offset_pt
            - math_fragment.y_offset_pt
            - math_fragment.height_pt
            - paragraph_gap)
            .abs()
            < 0.01
    );
    assert!(
        (page.layout.used_height_pt - after_fragment.y_offset_pt - after_line_height).abs() < 0.01
    );
}

#[test]
fn align_cell_soft_break_keeps_both_text_caret_paths() {
    let caret_math::ParsedMath::Align(mut align) = caret_math::parse(
        r"\begin{aligned}x\end{aligned}",
        caret_math::MathInputKind::Align,
    )
    .unwrap_or_else(|error| panic!("align should parse: {error}")) else {
        panic!("source should produce an Align");
    };
    let text = |value: &str| {
        caret_doc::MathContent::Text(TextFlow {
            runs: vec![Run {
                text: value.to_owned(),
                language: None,
                props: Default::default(),
            }],
        })
    };
    align.rows[0].cells[0].root.content = vec![
        text("a"),
        caret_doc::MathContent::SoftBreak(SoftBreak::default()),
        text("b"),
    ];
    let target = MathEditTarget::Block {
        block_id: align.id.clone(),
        align: true,
    };
    let mut document = Document::blank();
    document.body.push(Block::Align(align).into());
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 8, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("align should layout: {error}"));
    let MathEditTarget::Block { block_id, .. } = &target else {
        unreachable!();
    };
    let sidecars = snapshot
        .math_text_layouts_for_block(block_id)
        .unwrap_or_else(|| panic!("block should publish sidecars"));
    let sidecar = sidecars
        .values()
        .next()
        .unwrap_or_else(|| panic!("align cell should publish text geometry"));
    assert_eq!(sidecar.layout.text, "a\nb");
    assert_eq!(sidecar.layout.layout.lines().count(), 2);
    let position = |index, offset, affinity| {
        MathTextPosition::new(
            crate::MathTextFlowPath::from_layout_path(
                vec![caret_doc::MathPathStep::Content(index)],
                Some((0, 0)),
            ),
            offset,
            affinity,
        )
    };
    let first = snapshot
        .math_text_caret_geometry(
            &target,
            &position(0, 1, MathPositionAffinity::Upstream),
            VisualAffinity::Upstream,
        )
        .unwrap_or_else(|| panic!("first line caret should be published"));
    let second = snapshot
        .math_text_caret_geometry(
            &target,
            &position(2, 0, MathPositionAffinity::Downstream),
            VisualAffinity::Downstream,
        )
        .unwrap_or_else(|| panic!("second line caret should be published"));
    assert!(second.y0_pt > first.y0_pt);
}

#[test]
fn inline_math_uses_one_box_and_preserves_logical_source_positions() {
    let mut paragraph = paragraph("a");
    paragraph.inlines = vec![
        text_flow(Run {
            text: "a ".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }),
        inline_math("="),
        text_flow(Run {
            text: " b".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }),
    ];
    let paragraph_id = paragraph.id.clone();
    let mut document = Document::blank();
    document.body.push(Block::Paragraph(paragraph).into());
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| {
            panic!("negative signed MathLayout metrics must not fail paragraph layout: {error}")
        });
    let laid_out_paragraph = snapshot
        .paragraph_by_id(&paragraph_id)
        .unwrap_or_else(|| panic!("paragraph {paragraph_id} should be laid out"));
    assert!(
        laid_out_paragraph.inline_math_layouts[0].descent < 0.0,
        "the STIX equals glyph exercises signed descent"
    );
    let layout = &laid_out_paragraph.layout;
    assert_eq!(layout.paragraph.lines[0].source_bytes, 0..7);

    let mut boxes = Vec::new();
    let mut formula_glyph_cluster_count = 0;
    let mut item_advance = 0.0f32;
    for line in layout.layout.lines() {
        for item in line.items() {
            match item {
                caret_layout::PositionedGlyphLayoutItem::InlineBox(inline_box) => {
                    item_advance += inline_box.width;
                    boxes.push(inline_box);
                }
                caret_layout::PositionedGlyphLayoutItem::GlyphRun(run) => {
                    item_advance += run.advance();
                    formula_glyph_cluster_count += run
                        .run()
                        .clusters()
                        .filter(|cluster| cluster.text_range() == (2..5))
                        .count();
                }
            }
        }
    }
    assert_eq!(boxes.len(), 1, "the formula contributes one inline box");
    assert_eq!(
        formula_glyph_cluster_count, 0,
        "the inline formula must not contribute an independent glyph cluster"
    );
    assert!((layout.paragraph.lines[0].advance_pt - item_advance).abs() < 0.01);
    assert!(boxes[0].width.is_finite() && boxes[0].width >= 0.0);
    assert!(boxes[0].height.is_finite() && boxes[0].height >= 0.0);
    assert!(
        boxes[0]
            .baseline
            .is_some_and(|baseline| baseline.is_finite() && baseline >= 0.0)
    );

    assert!(layout.cursor_at(2, VisualAffinity::Downstream).is_some());
    assert!(layout.cursor_at(5, VisualAffinity::Downstream).is_some());
}

#[test]
fn inline_math_text_hit_uses_its_published_parley_geometry_and_source_path() {
    let math = inline_math(r"x^{\text{ab}}");
    let ParagraphContent::Math(math_source) = &math else {
        panic!("inline math helper must create a math node");
    };
    let math_id = math_source.id.clone();
    let paragraph = Paragraph {
        inlines: vec![math],
        ..Paragraph::empty(NodeId::generate())
    };
    let paragraph_id = paragraph.id.clone();
    let mut document = Document::blank();
    document.body.push(Block::Paragraph(paragraph).into());
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 7, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("inline math text should layout: {error}"));

    let paragraph = snapshot
        .paragraph_by_id(&paragraph_id)
        .unwrap_or_else(|| panic!("paragraph should be present in snapshot"));
    let page = &snapshot.pages[0];
    let fragment = page
        .layout
        .fragments
        .iter()
        .find(|fragment| fragment.paragraph_id == paragraph_id)
        .unwrap_or_else(|| panic!("inline paragraph should be paginated"));
    let line_index = fragment.line_range.start;
    let line = paragraph
        .layout
        .layout
        .get(line_index)
        .unwrap_or_else(|| panic!("inline paragraph line should exist"));
    let inline_box = line
        .items()
        .find_map(|item| match item {
            caret_layout::PositionedGlyphLayoutItem::InlineBox(inline_box) => Some(inline_box),
            caret_layout::PositionedGlyphLayoutItem::GlyphRun(_) => None,
        })
        .unwrap_or_else(|| panic!("inline math should have a Parley object box"));
    let math_layout = &paragraph.inline_math_layouts[0];
    let text_item = math_layout
        .items
        .iter()
        .find_map(|item| match item {
            caret_math::layout::MathItem::TextIsland {
                token,
                x,
                baseline_y,
                ..
            } => Some((*token, *x, *baseline_y)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("text formula should contain a TextIsland"));
    let sidecar = paragraph.inline_math_text_layouts[0]
        .get(&text_item.0)
        .unwrap_or_else(|| panic!("text shaping sidecar should share the layout token"));
    let island_line = sidecar
        .layout
        .layout
        .lines()
        .next()
        .unwrap_or_else(|| panic!("nonempty text island should have a Parley line"));
    let page_line_top = page.margin_top_pt + f64::from(fragment.y_offset_pt);
    let object_baseline = page_line_top
        + f64::from(inline_box.y)
        + f64::from(inline_box.baseline.unwrap_or(inline_box.height))
        - f64::from(paragraph.layout.parley_line_tops_pt[line_index])
        + f64::from(paragraph.layout.baseline_adjustments_pt[line_index]);
    let island_x = page.margin_left_pt + f64::from(inline_box.x) + text_item.1;
    let island_baseline = object_baseline + text_item.2;
    let local_x = sidecar.layout.metrics.advance_pt * 0.7;
    let local_y = island_line.metrics().baseline;
    let expected_hit = sidecar
        .layout
        .cursor_from_point(local_x, local_y)
        .unwrap_or_else(|| panic!("local Parley hit should resolve"));
    let expected_position = sidecar
        .position_at_offset(
            expected_hit.cursor.byte_index(),
            match expected_hit.logical_affinity {
                HitAffinity::Upstream => MathPositionAffinity::Upstream,
                HitAffinity::Downstream => MathPositionAffinity::Downstream,
            },
        )
        .unwrap_or_else(|| panic!("local hit should map to its source TextFlow"));
    let hit = snapshot
        .hit_test_math_text(0, island_x + f64::from(local_x), island_baseline)
        .unwrap_or_else(|| panic!("published inline text geometry should be hittable"));

    assert_eq!(
        hit.target,
        MathEditTarget::Inline {
            paragraph_id,
            math_id: math_id.clone()
        }
    );
    assert_eq!(hit.host, MathPositionHost::InlineMath { owner_id: math_id });
    assert_eq!(hit.position, expected_position);
    assert_eq!(hit.visual_affinity, expected_hit.cursor.affinity());
    assert_eq!(hit.caret.page_index, 0);
    assert!(hit.caret.y1_pt > hit.caret.y0_pt);
}

#[test]
fn equation_text_hit_keeps_block_host_and_text_flow_path() {
    let parsed = caret_math::parse(r"x^{\text{ab}}", caret_math::MathInputKind::Equation)
        .unwrap_or_else(|error| panic!("equation text should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("equation source should produce a MathTree");
    };
    let block_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: block_id.clone(),
            math_tree,
        })
        .into(),
    );
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 8, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("equation text should layout: {error}"));
    let page = &snapshot.pages[0];
    let fragment = &page.layout.math_fragments[0];
    let layout = &snapshot.math_blocks[&block_id];
    let sidecars = &snapshot
        .math_text_layouts_for_block(&block_id)
        .unwrap_or_else(|| panic!("block sidecars should exist"));
    let (x_pt, y_pt, expected_position, expected_visual_affinity) = text_hit_point(
        page.margin_left_pt + f64::from(fragment.x_offset_pt),
        page.margin_top_pt + f64::from(fragment.y_offset_pt) + layout.ascent,
        &layout.items,
        sidecars,
    );
    let hit = snapshot
        .hit_test_math_text(0, x_pt, y_pt)
        .unwrap_or_else(|| panic!("equation text geometry should be hittable"));

    assert_eq!(
        hit.target,
        MathEditTarget::Block {
            block_id: block_id.clone(),
            align: false
        }
    );
    assert_eq!(hit.host, MathPositionHost::Equation { owner_id: block_id });
    assert_eq!(hit.position, expected_position);
    assert_eq!(hit.visual_affinity, expected_visual_affinity);
}

#[test]
fn equation_empty_math_operand_uses_its_published_structure_slot_geometry() {
    let parsed = caret_math::parse(r"\frac{}{x}", caret_math::MathInputKind::Equation)
        .unwrap_or_else(|error| panic!("equation with empty operand should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("equation source should produce a MathTree");
    };
    let math_root = math_tree.root.clone();
    let block_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: block_id.clone(),
            math_tree,
        })
        .into(),
    );
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 11, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("equation should layout: {error}"));
    let page = &snapshot.pages[0];
    let fragment = &page.layout.math_fragments[0];
    let layout = &snapshot.math_blocks[&block_id];
    let slot = layout
        .nodes
        .iter()
        .find(|node| {
            node.is_flow
                && !node.is_text_flow
                && super::shared::math_flow_at_layout_path(&math_root, &node.path)
                    .is_some_and(|flow| {
                        flow.content.is_empty()
                            || matches!(flow.content.as_slice(), [caret_doc::MathContent::Math(node)] if node.kind == caret_doc::MathNodeKind::Placeholder)
                    })
        })
        .unwrap_or_else(|| panic!("empty required operand should retain a flow box"));
    let x_origin_pt = page.margin_left_pt + f64::from(fragment.x_offset_pt) + slot.x;
    let y_pt = page.margin_top_pt
        + f64::from(fragment.y_offset_pt)
        + layout.ascent
        + slot.y
        + (slot.height / 2.0);
    let x_pt = x_origin_pt + (slot.width / 2.0);
    let hit = snapshot
        .hit_test_math_structure(0, x_pt, y_pt)
        .unwrap_or_else(|| panic!("empty operand slot should be hittable"));

    assert_eq!(
        hit.target,
        MathEditTarget::Block {
            block_id: block_id.clone(),
            align: false,
        }
    );
    assert_eq!(
        hit.position.host,
        MathPositionHost::Equation { owner_id: block_id }
    );
    assert_eq!(
        hit.position.path.steps(),
        &[crate::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 0,
        }]
    );
    assert_eq!(hit.position.offset, 0);
    assert!(hit.caret.y1_pt > hit.caret.y0_pt);

    let just_outside_slot = x_origin_pt + slot.width + 0.1;
    let outside_hit = snapshot
        .hit_test_math_structure(0, just_outside_slot, y_pt)
        .unwrap_or_else(|| panic!("operator gap should fall back to its parent sequence"));
    assert!(outside_hit.position.path.steps().is_empty());
}

#[test]
fn optional_placeholder_identity_markers_are_not_structural_hit_targets() {
    let parsed = caret_math::parse(r"\sqrt{x}", caret_math::MathInputKind::Equation)
        .unwrap_or_else(|error| panic!("radical should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("equation source should produce a MathTree");
    };
    let math_root = math_tree.root.clone();
    let block_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: block_id.clone(),
            math_tree,
        })
        .into(),
    );
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 12, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("radical should layout: {error}"));
    let page = &snapshot.pages[0];
    let fragment = &page.layout.math_fragments[0];
    let layout = &snapshot.math_blocks[&block_id];
    let marker = layout
        .nodes
        .iter()
        .find(|node| {
            node.is_flow
                && !node.is_text_flow
                && super::shared::math_flow_at_layout_path(&math_root, &node.path).is_some_and(|flow| {
                    matches!(flow.content.as_slice(), [caret_doc::MathContent::Math(node)] if node.kind == caret_doc::MathNodeKind::Placeholder)
                })
        })
        .unwrap_or_else(|| panic!("optional radical slot should retain its identity marker"));
    assert_eq!(marker.width, 0.0);
    assert_eq!(marker.height, 0.0);
    let x_pt = page.margin_left_pt + f64::from(fragment.x_offset_pt) + marker.x;
    let y_pt = page.margin_top_pt + f64::from(fragment.y_offset_pt) + layout.ascent + marker.y;

    let fallback = snapshot
        .hit_test_math_structure(0, x_pt, y_pt)
        .unwrap_or_else(|| panic!("visible radical geometry should retain a parent hit"));
    assert!(fallback.position.path.steps().is_empty());
}

#[test]
fn session_focuses_and_edits_only_a_current_empty_math_structure_hit() -> Result<(), EditError> {
    let parsed = caret_math::parse(r"\frac{}{x}", caret_math::MathInputKind::Equation)
        .unwrap_or_else(|error| panic!("equation with empty operand should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("equation source should produce a MathTree");
    };
    let math_root = math_tree.root.clone();
    let block_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: block_id.clone(),
            math_tree,
        })
        .into(),
    );
    let mut session = Session::new(document)?;
    let original_selection = session.selection().clone();
    let mut catalog = test_system_font_catalog();
    let mut service = DocumentLayoutService::new();
    let snapshot = service
        .layout_session(&session, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("equation should layout: {error}"));
    let page = &snapshot.pages[0];
    let fragment = &page.layout.math_fragments[0];
    let layout = &snapshot.math_blocks[&block_id];
    let slot = layout
        .nodes
        .iter()
        .find(|node| {
            node.is_flow
                && !node.is_text_flow
                && super::shared::math_flow_at_layout_path(&math_root, &node.path).is_some_and(|flow| {
                    flow.content.is_empty()
                        || matches!(flow.content.as_slice(), [caret_doc::MathContent::Math(node)] if node.kind == caret_doc::MathNodeKind::Placeholder)
                })
        })
        .unwrap_or_else(|| panic!("empty required operand should retain a flow box"));
    let x_pt = page.margin_left_pt + f64::from(fragment.x_offset_pt) + slot.x + 1.0;
    let y_pt = page.margin_top_pt
        + f64::from(fragment.y_offset_pt)
        + layout.ascent
        + slot.y
        + (slot.height.max(8.0) / 2.0);
    let hit = snapshot
        .hit_test_math_structure(0, x_pt, y_pt)
        .unwrap_or_else(|| panic!("empty operand slot should be hittable"));

    let mut stale_hit = hit.clone();
    stale_hit.document_generation = stale_hit.document_generation.saturating_add(1);
    assert!(
        session
            .focus_math_structure_hit(&stale_hit, catalog.generation())
            .is_err()
    );
    assert_eq!(session.selection(), &original_selection);
    assert!(session.math_edit().is_none());

    let effect = session.focus_math_structure_hit(&hit, catalog.generation())?;
    assert!(effect.selection_changed);
    assert!(matches!(
        session.math_edit().map(|edit| &edit.branch),
        Some(crate::MathEditBranch::Tree { path, anchor })
            if path == &hit.position.path && anchor == &hit.position
    ));
    let document_before_ignored_input = session.document().clone();
    let generation_before_ignored_input = session.document_generation();
    let history_before_ignored_input = session.history_state_id();
    session.run(Command::InsertText(" ".to_owned()))?;
    session.run(Command::InsertText(String::new()))?;
    session.run(Command::InsertText(" \u{0301}".to_owned()))?;
    assert_eq!(session.document(), &document_before_ignored_input);
    assert_eq!(
        session.document_generation(),
        generation_before_ignored_input
    );
    assert_eq!(session.history_state_id(), history_before_ignored_input);
    assert!(session.math_tree_input_context().is_some());
    let generation = session.document_generation();
    session.run(Command::InsertText("n".to_owned()))?;
    assert_eq!(session.document_generation(), generation + 1);
    let equation = session
        .document()
        .body
        .iter()
        .find_map(|block| match &**block {
            Block::Equation(equation) if equation.id == block_id => Some(equation),
            _ => None,
        })
        .unwrap_or_else(|| panic!("equation should remain in the document"));
    let caret_doc::MathContent::Math(fraction) = &equation.math_tree.root.content[0] else {
        panic!("equation should keep its fraction node");
    };
    assert!(!matches!(
        fraction.children[0].content.as_slice(),
        [caret_doc::MathContent::Math(node)] if node.kind == caret_doc::MathNodeKind::Placeholder
    ));
    Ok(())
}

#[test]
fn math_tree_caret_uses_inline_environment_children_geometry() {
    let equation_id = NodeId::generate();
    let environment_id = NodeId::generate();
    let root_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree: caret_doc::MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root: caret_doc::MathFlow {
                    id: root_id,
                    content: vec![caret_doc::MathContent::Environment(
                        caret_doc::InlineEnvironment {
                            id: environment_id,
                            kind: caret_doc::InlineEnvironmentKind::Bold,
                            definition_id: None,
                            props: BTreeMap::new(),
                            children: vec![
                                caret_doc::MathContent::Math(caret_doc::MathNode {
                                    id: NodeId::generate(),
                                    kind: caret_doc::MathNodeKind::Symbol,
                                    text: Some("x".to_owned()),
                                    attributes: BTreeMap::new(),
                                    children: Vec::new(),
                                }),
                                caret_doc::MathContent::Text(TextFlow {
                                    runs: vec![Run {
                                        text: "aaaa\nb".to_owned(),
                                        language: None,
                                        props: BTreeMap::new(),
                                    }],
                                }),
                            ],
                        },
                    )],
                },
            },
        })
        .into(),
    );
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 17, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("equation should layout: {error}"));
    let mut position = crate::MathTreePosition {
        host: MathPositionHost::Equation {
            owner_id: equation_id.clone(),
        },
        path: crate::MathSequencePath::new(vec![crate::MathSequenceStep::EnvironmentChildren {
            content_index: 0,
        }]),
        offset: 1,
        affinity: MathPositionAffinity::Upstream,
    };
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let caret = snapshot
        .math_tree_caret(&target, &position)
        .unwrap_or_else(|| panic!("environment child insertion point should have caret geometry"));
    let symbol = snapshot.math_blocks[&equation_id]
        .nodes
        .iter()
        .find(|node| {
            node.path
                == [
                    caret_doc::MathPathStep::Content(0),
                    caret_doc::MathPathStep::EnvironmentChild(0),
                ]
        })
        .unwrap_or_else(|| panic!("first environment symbol should have a layout box"));
    let projection = snapshot
        .math_page_projections()
        .iter()
        .find(|projection| projection.math_id == equation_id)
        .unwrap_or_else(|| panic!("equation should have a page projection"));
    assert!((caret.0.x_pt - (projection.object_x_pt + symbol.x + symbol.width)).abs() < 1e-9);
    assert!(
        (caret.0.y1_pt - caret.0.y0_pt - projection.caret_height_pt).abs() < 1e-9,
        "math caret uses the shared body line height"
    );

    position.affinity = MathPositionAffinity::Downstream;
    let downstream = snapshot
        .math_tree_caret(&target, &position)
        .unwrap_or_else(|| panic!("downstream environment boundary should have caret geometry"));
    let text_path = crate::MathTextFlowPath::from_layout_path(
        vec![
            caret_doc::MathPathStep::Content(0),
            caret_doc::MathPathStep::EnvironmentChild(1),
        ],
        None,
    );
    let text_start = snapshot
        .math_text_caret(
            &target,
            &MathTextPosition::new(text_path, 0, MathPositionAffinity::Downstream),
            VisualAffinity::Downstream,
        )
        .unwrap_or_else(|| panic!("multiline TextFlow start should have caret geometry"));
    assert_eq!(downstream.0, text_start.0);

    let text_end = snapshot
        .math_text_caret(
            &target,
            &MathTextPosition::new(
                crate::MathTextFlowPath::from_layout_path(
                    vec![
                        caret_doc::MathPathStep::Content(0),
                        caret_doc::MathPathStep::EnvironmentChild(1),
                    ],
                    None,
                ),
                "aaaa\nb".len(),
                MathPositionAffinity::Upstream,
            ),
            VisualAffinity::Upstream,
        )
        .unwrap_or_else(|| panic!("multiline TextFlow end should have caret geometry"));
    let outer_boundary = snapshot
        .math_tree_caret(
            &target,
            &crate::MathTreePosition {
                host: MathPositionHost::Equation {
                    owner_id: equation_id,
                },
                path: crate::MathSequencePath::root(),
                offset: 1,
                affinity: MathPositionAffinity::Upstream,
            },
        )
        .unwrap_or_else(|| panic!("outer boundary after environment should have caret geometry"));
    assert_eq!(outer_boundary.0, text_end.0);
    assert_eq!(caret.1, 1200);
}

#[test]
fn math_tree_selection_geometry_matches_equation_symbol_carets() {
    let equation_id = NodeId::generate();
    let caret_math::ParsedMath::Tree(math_tree) =
        caret_math::parse("x+y", caret_math::MathInputKind::Equation)
            .unwrap_or_else(|error| panic!("equation source should parse: {error}"))
    else {
        panic!("equation source should produce a math tree")
    };
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree,
        })
        .into(),
    );
    let snapshot = layout_document(&document);
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let host = MathPositionHost::Equation {
        owner_id: equation_id.clone(),
    };
    let anchor = MathTreePosition {
        host,
        path: MathSequencePath::root(),
        offset: 0,
        affinity: MathPositionAffinity::Downstream,
    };
    let focus = MathTreePosition {
        offset: 1,
        ..anchor.clone()
    };

    let rectangles = snapshot
        .math_tree_selection_geometry(&target, &anchor, &focus)
        .unwrap_or_else(|| panic!("first equation symbol should have selection geometry"));
    assert_eq!(rectangles.len(), 1);
    let (start_caret, _) = snapshot
        .math_tree_caret(&target, &anchor)
        .unwrap_or_else(|| panic!("first equation symbol start should have caret geometry"));
    let projection = snapshot
        .math_page_projections()
        .iter()
        .find(|projection| projection.math_id == equation_id)
        .unwrap_or_else(|| panic!("equation should have a page projection"));
    let symbol = snapshot.math_blocks[&equation_id]
        .nodes
        .iter()
        .find(|node| node.path == [caret_doc::MathPathStep::Content(0)])
        .unwrap_or_else(|| panic!("first symbol should have a layout box"));
    assert!((rectangles[0].x0_pt - (projection.object_x_pt + symbol.x)).abs() < 1e-9);
    assert!(
        (rectangles[0].x1_pt - (projection.object_x_pt + symbol.x + symbol.width)).abs() < 1e-9
    );
    assert!((rectangles[0].x0_pt - start_caret.x_pt).abs() < 1e-9);
    assert!((rectangles[0].y0_pt - start_caret.y0_pt).abs() < 1e-9);
    assert!((rectangles[0].y1_pt - start_caret.y1_pt).abs() < 1e-9);
    assert_eq!(rectangles[0].page_index, start_caret.page_index);

    // 反向端点得到同一矩形；空范围不是过期投影。
    assert_eq!(
        snapshot.math_tree_selection_geometry(&target, &focus, &anchor),
        Some(rectangles)
    );
    assert_eq!(
        snapshot.math_tree_selection_geometry(&target, &anchor, &anchor),
        Some(Vec::new())
    );
    // 跨序列路径或越界偏移不能由本查询伪造范围。
    let other_path = MathTreePosition {
        path: MathSequencePath::new(vec![MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 0,
        }]),
        ..anchor.clone()
    };
    assert_eq!(
        snapshot.math_tree_selection_geometry(&target, &anchor, &other_path),
        None
    );
    let out_of_bounds = MathTreePosition {
        offset: 99,
        ..anchor.clone()
    };
    assert_eq!(
        snapshot.math_tree_selection_geometry(&target, &anchor, &out_of_bounds),
        None
    );
}

#[test]
fn math_tree_selection_geometry_matches_inline_math_symbol_carets() {
    let paragraph_id = NodeId::generate();
    let mut paragraph = Paragraph::empty(paragraph_id.clone());
    paragraph.inlines = vec![inline_math("x+y")];
    let math_id = paragraph
        .inlines
        .iter()
        .find_map(|content| match content {
            ParagraphContent::Math(math) => Some(math.id.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("inline math should be present"));
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];
    let snapshot = layout_document(&document);
    let target = MathEditTarget::Inline {
        paragraph_id,
        math_id: math_id.clone(),
    };
    let anchor = MathTreePosition {
        host: MathPositionHost::InlineMath {
            owner_id: math_id.clone(),
        },
        path: MathSequencePath::root(),
        offset: 0,
        affinity: MathPositionAffinity::Downstream,
    };
    let focus = MathTreePosition {
        offset: 1,
        ..anchor.clone()
    };
    let rectangles = snapshot
        .math_tree_selection_geometry(&target, &anchor, &focus)
        .unwrap_or_else(|| panic!("inline math symbol should have selection geometry"));
    assert_eq!(rectangles.len(), 1);
    let (start_caret, _) = snapshot
        .math_tree_caret(&target, &anchor)
        .unwrap_or_else(|| panic!("inline math start should have caret geometry"));
    let projection = snapshot
        .math_page_projections()
        .iter()
        .find(|projection| projection.math_id == math_id)
        .unwrap_or_else(|| panic!("inline math should have a page projection"));
    let symbol = snapshot.paragraphs[0]
        .inline_math_layouts
        .first()
        .and_then(|layout| {
            layout
                .nodes
                .iter()
                .find(|node| node.path == [caret_doc::MathPathStep::Content(0)])
        })
        .unwrap_or_else(|| panic!("first inline symbol should have a layout box"));
    assert!((rectangles[0].x0_pt - (projection.object_x_pt + symbol.x)).abs() < 1e-9);
    assert!(
        (rectangles[0].x1_pt - (projection.object_x_pt + symbol.x + symbol.width)).abs() < 1e-9
    );
    assert!((rectangles[0].x0_pt - start_caret.x_pt).abs() < 1e-9);
    assert!((rectangles[0].y0_pt - start_caret.y0_pt).abs() < 1e-9);
    assert!((rectangles[0].y1_pt - start_caret.y1_pt).abs() < 1e-9);
}

#[test]
fn math_tree_selection_geometry_clips_align_selection_to_its_row() {
    let caret_math::ParsedMath::Align(align) = caret_math::parse(
        r"\begin{aligned}a+b\\c+d\end{aligned}",
        caret_math::MathInputKind::Align,
    )
    .unwrap_or_else(|error| panic!("valid Align source should parse: {error}")) else {
        panic!("Align source should produce an Align model")
    };
    let align_id = align.id.clone();
    let first_row_id = align.rows[0].id.clone();
    let first_cell_id = align.rows[0].cells[0].root.id.clone();
    let mut document = Document::blank();
    // Exactly 行距产生固定的行墨迹裁切区，用于断言选区不越出所属 Align 行。
    document.global_settings.paragraph_layout.line_spacing =
        caret_doc::ParagraphLineSpacing::Exactly { centipoints: 100 };
    document.body.push(Block::Align(align).into());
    let snapshot = layout_document(&document);
    let target = MathEditTarget::Block {
        block_id: align_id.clone(),
        align: true,
    };
    let anchor = MathTreePosition {
        host: MathPositionHost::AlignCell {
            row_id: first_row_id.clone(),
            cell_id: first_cell_id,
        },
        path: MathSequencePath::root(),
        offset: 0,
        affinity: MathPositionAffinity::Downstream,
    };
    let focus = MathTreePosition {
        offset: 1,
        ..anchor.clone()
    };
    let rectangles = snapshot
        .math_tree_selection_geometry(&target, &anchor, &focus)
        .unwrap_or_else(|| panic!("align cell symbol should have selection geometry"));
    assert_eq!(rectangles.len(), 1);
    let projection = snapshot
        .math_page_projections()
        .iter()
        .find(|projection| projection.math_id == align_id)
        .unwrap_or_else(|| panic!("align should have a page projection"));
    let row_clip = projection
        .row_clips
        .iter()
        .find(|clip| clip.row_id == first_row_id)
        .unwrap_or_else(|| panic!("first align row should have a clip range"));
    assert!(rectangles[0].y0_pt >= row_clip.y0_pt - 1e-9);
    assert!(rectangles[0].y1_pt <= row_clip.y1_pt + 1e-9);
    let (start_caret, _) = snapshot
        .math_tree_caret(&target, &anchor)
        .unwrap_or_else(|| panic!("align row start should have caret geometry"));
    assert!((rectangles[0].x0_pt - start_caret.x_pt).abs() < 1e-9);
}

#[test]
fn math_tree_selection_geometry_keeps_nested_environment_atomic() {
    let equation_id = NodeId::generate();
    let environment_id = NodeId::generate();
    let symbol = |text: &str| {
        caret_doc::MathContent::Math(caret_doc::MathNode {
            id: NodeId::generate(),
            kind: caret_doc::MathNodeKind::Symbol,
            text: Some(text.to_owned()),
            attributes: BTreeMap::new(),
            children: Vec::new(),
        })
    };
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree: caret_doc::MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root: caret_doc::MathFlow {
                    id: NodeId::generate(),
                    content: vec![
                        caret_doc::MathContent::Environment(caret_doc::InlineEnvironment {
                            id: environment_id,
                            kind: caret_doc::InlineEnvironmentKind::Bold,
                            definition_id: None,
                            props: BTreeMap::new(),
                            children: vec![symbol("a"), symbol("b")],
                        }),
                        symbol("c"),
                    ],
                },
            },
        })
        .into(),
    );
    let snapshot = layout_document(&document);
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let anchor = MathTreePosition {
        host: MathPositionHost::Equation {
            owner_id: equation_id.clone(),
        },
        path: MathSequencePath::root(),
        offset: 0,
        affinity: MathPositionAffinity::Downstream,
    };
    let focus = MathTreePosition {
        offset: 1,
        ..anchor.clone()
    };
    let rectangles = snapshot
        .math_tree_selection_geometry(&target, &anchor, &focus)
        .unwrap_or_else(|| panic!("environment child should have selection geometry"));
    assert_eq!(rectangles.len(), 1, "嵌套环境必须作为一个原子矩形");
    let projection = snapshot
        .math_page_projections()
        .iter()
        .find(|projection| projection.math_id == equation_id)
        .unwrap_or_else(|| panic!("equation should have a page projection"));
    let environment = snapshot.math_blocks[&equation_id]
        .nodes
        .iter()
        .find(|node| node.path == [caret_doc::MathPathStep::Content(0)])
        .unwrap_or_else(|| panic!("environment should have a layout box"));
    assert!((rectangles[0].x0_pt - (projection.object_x_pt + environment.x)).abs() < 1e-9);
    assert!(
        (rectangles[0].x1_pt - (projection.object_x_pt + environment.x + environment.width)).abs()
            < 1e-9
    );
}

#[test]
fn math_structure_hit_enters_bold_environment_child_sequence() {
    let equation_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree: caret_doc::MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root: caret_doc::MathFlow {
                    id: NodeId::generate(),
                    content: vec![caret_doc::MathContent::Environment(
                        caret_doc::InlineEnvironment {
                            id: NodeId::generate(),
                            kind: caret_doc::InlineEnvironmentKind::Bold,
                            definition_id: None,
                            props: BTreeMap::new(),
                            children: vec![caret_doc::MathContent::Math(caret_doc::MathNode {
                                id: NodeId::generate(),
                                kind: caret_doc::MathNodeKind::Symbol,
                                text: Some("x".to_owned()),
                                attributes: BTreeMap::new(),
                                children: Vec::new(),
                            })],
                        },
                    )],
                },
            },
        })
        .into(),
    );
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 19, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("bold equation should layout: {error}"));
    let projection = snapshot
        .math_page_projections()
        .iter()
        .find(|projection| projection.math_id == equation_id)
        .unwrap_or_else(|| panic!("equation should have a page projection"));
    let environment = snapshot.math_blocks[&equation_id]
        .nodes
        .iter()
        .find(|node| node.is_container && node.width > 0.0 && node.height > 0.0)
        .unwrap_or_else(|| panic!("equation should have an environment box"));
    let x_pt = projection.object_x_pt + environment.x + environment.width / 2.0;
    let y_pt = projection.baseline_y_pt + environment.y + environment.height / 2.0;
    let hit = snapshot
        .hit_test_math_structure(0, x_pt, y_pt)
        .unwrap_or_else(|| panic!("Bold math child sequence should be hittable"));

    assert_eq!(
        hit.position.path.steps(),
        &[crate::MathSequenceStep::EnvironmentChildren { content_index: 0 }]
    );
    assert_eq!(
        hit.position.host,
        MathPositionHost::Equation {
            owner_id: equation_id
        }
    );
}

#[test]
fn math_structure_hit_falls_back_to_parent_sequence_in_operator_gaps() {
    let parsed = caret_math::parse(r"\frac{a}{b}", caret_math::MathInputKind::Equation)
        .unwrap_or_else(|error| panic!("fraction should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("equation source should produce a MathTree");
    };
    let equation_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree,
        })
        .into(),
    );
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 20, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("fraction should layout: {error}"));
    let layout = &snapshot.math_blocks[&equation_id];
    let fraction = layout
        .nodes
        .iter()
        .find(|node| node.path == [caret_doc::MathPathStep::Content(0)])
        .unwrap_or_else(|| panic!("fraction should have a layout box"));
    let projection = snapshot
        .math_page_projections()
        .iter()
        .find(|projection| projection.math_id == equation_id)
        .unwrap_or_else(|| panic!("equation should have a page projection"));
    let x_pt = projection.object_x_pt + fraction.x + fraction.width / 2.0;
    let y_pt = projection.baseline_y_pt + fraction.y + fraction.height / 2.0;
    let hit = snapshot
        .hit_test_math_structure(0, x_pt, y_pt)
        .unwrap_or_else(|| panic!("fraction operator gap should retain a parent hit"));

    assert_eq!(hit.position.path.steps(), &[]);
}

#[test]
fn session_accepts_only_current_structurally_valid_math_text_hits() -> Result<(), EditError> {
    let parsed = caret_math::parse(r"x^{\text{ab}}", caret_math::MathInputKind::Equation)
        .unwrap_or_else(|error| panic!("equation text should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("equation source should produce a MathTree");
    };
    let block_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: block_id.clone(),
            math_tree,
        })
        .into(),
    );
    let mut session = Session::new(document)?;
    let mut catalog = test_system_font_catalog();
    let mut service = DocumentLayoutService::new();
    let snapshot = service
        .layout_session(&session, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("equation should layout: {error}"));
    let page = &snapshot.pages[0];
    let fragment = &page.layout.math_fragments[0];
    let layout = &snapshot.math_blocks[&block_id];
    let sidecars = &snapshot
        .math_text_layouts_for_block(&block_id)
        .unwrap_or_else(|| panic!("block sidecars should exist"));
    let (x_pt, y_pt, _, _) = text_hit_point(
        page.margin_left_pt + f64::from(fragment.x_offset_pt),
        page.margin_top_pt + f64::from(fragment.y_offset_pt) + layout.ascent,
        &layout.items,
        sidecars,
    );
    let hit = snapshot
        .hit_test_math_text(0, x_pt, y_pt)
        .unwrap_or_else(|| panic!("equation text geometry should be hittable"));
    let original_selection = session.selection().clone();

    let mut stale_hit = hit.clone();
    stale_hit.document_generation = stale_hit.document_generation.saturating_add(1);
    assert!(
        session
            .focus_math_text_hit(&stale_hit, catalog.generation())
            .is_err()
    );
    assert_eq!(session.selection(), &original_selection);
    assert!(session.math_edit().is_none());

    let mut foreign_hit = hit.clone();
    foreign_hit.session_id = Some(NodeId::generate());
    assert!(
        session
            .focus_math_text_hit(&foreign_hit, catalog.generation())
            .is_err()
    );
    let mut stale_font_hit = hit.clone();
    stale_font_hit.font_generation = stale_font_hit.font_generation.saturating_add(1);
    assert!(
        session
            .focus_math_text_hit(&stale_font_hit, catalog.generation())
            .is_err()
    );
    let mut invalid_host_hit = hit.clone();
    invalid_host_hit.host = MathPositionHost::Equation {
        owner_id: NodeId::generate(),
    };
    assert!(
        session
            .focus_math_text_hit(&invalid_host_hit, catalog.generation())
            .is_err()
    );
    assert_eq!(session.selection(), &original_selection);
    assert!(session.math_edit().is_none());

    let mut invalid_path_hit = hit.clone();
    invalid_path_hit.position.path = super::super::editing::MathTextFlowPath::from_layout_path(
        vec![caret_doc::MathPathStep::Content(usize::MAX)],
        None,
    );
    assert!(
        session
            .focus_math_text_hit(&invalid_path_hit, catalog.generation())
            .is_err()
    );
    assert_eq!(session.selection(), &original_selection);
    assert!(session.math_edit().is_none());

    session.run(Command::BeginCommandLine)?;
    assert_eq!(
        session.focus_math_text_hit(&hit, catalog.generation()),
        Err(EditError::UnknownCommand)
    );
    assert!(session.command_line().is_some());
    assert_eq!(session.selection(), &original_selection);
    assert!(session.math_edit().is_none());
    session.run(Command::CancelCommandLine)?;

    let mut candidate = Session::new(session.document().clone())?;
    let candidate_snapshot = service
        .layout_session(&candidate, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("equation candidate should layout: {error}"));
    let candidate_hit = candidate_snapshot
        .hit_test_math_text(0, x_pt, y_pt)
        .unwrap_or_else(|| panic!("candidate equation text should be hittable"));
    let original_session_id = candidate.session_id().clone();
    let original_generation = candidate.document_generation();
    let mut wrong_island = candidate_hit.clone();
    wrong_island.token = wrong_island.token.wrapping_add(1);
    assert_eq!(
        candidate.set_math_text_selection_from_hits(
            &candidate_hit,
            &wrong_island,
            catalog.generation()
        ),
        Err(EditError::InvalidPosition)
    );
    assert!(candidate.math_edit().is_none());
    let zero_length_effect = candidate.set_math_text_selection_from_hits(
        &candidate_hit,
        &candidate_hit,
        catalog.generation(),
    )?;
    assert!(zero_length_effect.selection_changed);
    assert_eq!(candidate.session_id(), &original_session_id);
    assert_eq!(candidate.document_generation(), original_generation);
    assert!(session.math_edit().is_none());

    let effect = session.focus_math_text_hit(&hit, catalog.generation())?;
    assert!(effect.selection_changed);
    let edit = session
        .math_edit()
        .unwrap_or_else(|| panic!("valid math text hit should install math focus"));
    assert_eq!(edit.target, hit.target);
    assert!(matches!(
        edit.branch,
        crate::MathEditBranch::Text {
            visual_affinity,
            ..
        } if visual_affinity == hit.visual_affinity
    ));
    let context = session
        .math_text_input_context()
        .unwrap_or_else(|| panic!("math text focus should expose its input context"));
    assert_eq!(context.focus, hit.position);
    assert_eq!(context.visual_affinity, hit.visual_affinity);
    assert_eq!(
        snapshot.math_text_caret_geometry(&hit.target, &context.focus, context.visual_affinity),
        Some(hit.caret)
    );

    session.run(Command::ToggleRunUnderline)?;
    let repeated = session.focus_math_text_hit(&hit, catalog.generation())?;
    assert_eq!(repeated, crate::Effect::default());
    session.run(Command::InsertText("X".to_owned()))?;
    let equation = session
        .document()
        .body
        .iter()
        .find_map(|block| match &**block {
            Block::Equation(equation) if equation.id == block_id => Some(equation),
            _ => None,
        })
        .unwrap_or_else(|| panic!("equation should remain in the session document"));
    assert!(math_flow_contains_underlined_x(&equation.math_tree.root));
    Ok(())
}

#[test]
fn align_cell_text_hit_keeps_stable_row_and_cell_identity() {
    let parsed = caret_math::parse(
        r"\begin{aligned}x&=y^{\text{ab}}\end{aligned}",
        caret_math::MathInputKind::Align,
    )
    .unwrap_or_else(|error| panic!("Align text should parse: {error}"));
    let caret_math::ParsedMath::Align(align) = parsed else {
        panic!("Align source should produce an Align model");
    };
    let block_id = align.id.clone();
    let row_id = align.rows[0].id.clone();
    let cell_id = align.rows[0].cells[1].root.id.clone();
    let mut document = Document::blank();
    document.body.push(Block::Align(align).into());
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 9, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("Align text should layout: {error}"));
    let page = &snapshot.pages[0];
    let fragment = &page.layout.math_fragments[0];
    let layout = &snapshot.math_blocks[&block_id];
    let sidecars = &snapshot
        .math_text_layouts_for_block(&block_id)
        .unwrap_or_else(|| panic!("block sidecars should exist"));
    let (x_pt, y_pt, expected_position, expected_visual_affinity) = text_hit_point(
        page.margin_left_pt + f64::from(fragment.x_offset_pt),
        page.margin_top_pt + f64::from(fragment.y_offset_pt) + layout.ascent,
        &layout.items,
        sidecars,
    );
    let hit = snapshot
        .hit_test_math_text(0, x_pt, y_pt)
        .unwrap_or_else(|| panic!("Align cell text geometry should be hittable"));

    assert_eq!(
        hit.target,
        MathEditTarget::Block {
            block_id,
            align: true
        }
    );
    assert_eq!(hit.host, MathPositionHost::AlignCell { row_id, cell_id });
    assert_eq!(hit.position, expected_position);
    assert_eq!(hit.position.path.align_cell(), Some((0, 1)));
    assert_eq!(hit.visual_affinity, expected_visual_affinity);
}

#[test]
fn vertical_math_text_navigation_enters_the_adjacent_align_row() {
    let parsed = caret_math::parse(
        r"\begin{aligned}\text{ab}&=x\\\text{cd}&=y\end{aligned}",
        caret_math::MathInputKind::Align,
    )
    .unwrap_or_else(|error| panic!("multirow Align text should parse: {error}"));
    let caret_math::ParsedMath::Align(align) = parsed else {
        panic!("Align source should produce an Align model");
    };
    let expected_next_row_id = align.rows[1].id.clone();
    let mut document = Document::blank();
    document.body.push(Block::Align(align.clone()).into());
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 17, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("multirow Align should layout: {error}"));
    let page = &snapshot.pages[0];
    let fragment = &page.layout.math_fragments[0];
    let layout = &snapshot.math_blocks[&align.id];
    let sidecars = &snapshot
        .math_text_layouts_for_block(&align.id)
        .unwrap_or_else(|| panic!("align sidecars should exist"));
    let (x_pt, y_pt, _, _) = text_hit_point(
        page.margin_left_pt + f64::from(fragment.x_offset_pt),
        page.margin_top_pt + f64::from(fragment.y_offset_pt) + layout.ascent,
        &layout.items,
        sidecars,
    );
    let current = snapshot
        .hit_test_math_text(0, x_pt, y_pt)
        .unwrap_or_else(|| panic!("first Align row should contain hittable text"));
    let next = snapshot
        .move_math_text_vertical_target(
            &current.target,
            &current.position,
            current.visual_affinity,
            1,
            Some(f32::NAN),
        )
        .unwrap_or_else(|| panic!("non-finite preferred_x should fall back to current x"));
    let crate::MathTextVerticalTarget::DifferentTextIsland(nan_next) = next else {
        panic!("non-finite preferred_x should enter adjacent Align row: {next:?}");
    };
    assert!(matches!(
        nan_next.host,
        MathPositionHost::AlignCell { row_id, .. } if row_id == expected_next_row_id
    ));
    assert_eq!(nan_next.position.path.align_cell(), Some((1, 0)));
    let next = snapshot
        .move_math_text_vertical_target(
            &current.target,
            &current.position,
            current.visual_affinity,
            1,
            None,
        )
        .unwrap_or_else(|| panic!("vertical movement should find the next Align row"));
    let crate::MathTextVerticalTarget::DifferentTextIsland(next) = next else {
        panic!("separate Align rows should use a new text island focus: {next:?}");
    };
    assert!(matches!(
        next.host,
        MathPositionHost::AlignCell { row_id, .. } if row_id == expected_next_row_id
    ));
    assert_eq!(next.position.path.align_cell(), Some((1, 0)));
}

#[test]
fn vertical_math_text_navigation_enters_an_empty_align_text_island() {
    let parsed = caret_math::parse(
        r"\begin{aligned}\text{ab}&=x\\\text{}&=y\end{aligned}",
        caret_math::MathInputKind::Align,
    )
    .unwrap_or_else(|error| panic!("Align with an empty text island should parse: {error}"));
    let caret_math::ParsedMath::Align(align) = parsed else {
        panic!("Align source should produce an Align model");
    };
    let expected_next_row_id = align.rows[1].id.clone();
    let mut document = Document::blank();
    document.body.push(Block::Align(align.clone()).into());
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 18, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("empty-text Align should layout: {error}"));
    let page = &snapshot.pages[0];
    let fragment = &page.layout.math_fragments[0];
    let layout = &snapshot.math_blocks[&align.id];
    let sidecars = &snapshot
        .math_text_layouts_for_block(&align.id)
        .unwrap_or_else(|| panic!("align sidecars should exist"));
    let (x_pt, y_pt, _, _) = text_hit_point(
        page.margin_left_pt + f64::from(fragment.x_offset_pt),
        page.margin_top_pt + f64::from(fragment.y_offset_pt) + layout.ascent,
        &layout.items,
        sidecars,
    );
    let current = snapshot
        .hit_test_math_text(0, x_pt, y_pt)
        .unwrap_or_else(|| panic!("first Align row should contain hittable text"));
    let next = snapshot
        .move_math_text_vertical_target(
            &current.target,
            &current.position,
            current.visual_affinity,
            1,
            Some(f32::NAN),
        )
        .unwrap_or_else(|| panic!("non-finite preferred_x should fall back to current x"));
    let crate::MathTextVerticalTarget::DifferentTextIsland(nan_next) = next else {
        panic!("non-finite preferred_x should enter adjacent Align row: {next:?}");
    };
    assert!(matches!(
        nan_next.host,
        MathPositionHost::AlignCell { row_id, .. } if row_id == expected_next_row_id
    ));
    assert_eq!(nan_next.position.path.align_cell(), Some((1, 0)));
    let next = snapshot
        .move_math_text_vertical_target(
            &current.target,
            &current.position,
            current.visual_affinity,
            1,
            None,
        )
        .unwrap_or_else(|| panic!("vertical movement should enter empty Align text"));
    let crate::MathTextVerticalTarget::DifferentTextIsland(next) = next else {
        panic!("separate Align rows should enter a new text island: {next:?}");
    };
    assert!(matches!(
        next.host,
        MathPositionHost::AlignCell { row_id, .. } if row_id == expected_next_row_id
    ));
    assert_eq!(next.position.path.align_cell(), Some((1, 0)));
}

#[test]
fn vertical_math_text_navigation_filters_non_finite_preferred_x_in_multiline_island() {
    let equation = caret_doc::Equation {
        id: NodeId::generate(),
        math_tree: caret_doc::MathTree {
            schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
            root: caret_doc::MathFlow {
                id: NodeId::generate(),
                content: vec![
                    caret_doc::MathContent::Text(caret_doc::TextFlow {
                        runs: vec![caret_doc::Run {
                            text: "line1".to_owned(),
                            language: None,
                            props: BTreeMap::new(),
                        }],
                    }),
                    caret_doc::MathContent::SoftBreak(caret_doc::SoftBreak {}),
                    caret_doc::MathContent::Text(caret_doc::TextFlow {
                        runs: vec![caret_doc::Run {
                            text: "line2".to_owned(),
                            language: None,
                            props: BTreeMap::new(),
                        }],
                    }),
                ],
            },
        },
    };
    let mut document = Document::blank();
    document.body.push(Block::Equation(equation.clone()).into());
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 18, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("multiline math text should layout: {error}"));
    let page = &snapshot.pages[0];
    let fragment = &page.layout.math_fragments[0];
    let layout = &snapshot.math_blocks[&equation.id];
    let sidecars = snapshot
        .math_text_layouts_for_block(&equation.id)
        .unwrap_or_else(|| panic!("equation sidecars should exist"));
    let (x_pt, y_pt, _, _) = text_hit_point(
        page.margin_left_pt + f64::from(fragment.x_offset_pt),
        page.margin_top_pt + f64::from(fragment.y_offset_pt) + layout.ascent,
        &layout.items,
        sidecars,
    );
    let current = snapshot
        .hit_test_math_text(0, x_pt, y_pt)
        .unwrap_or_else(|| panic!("first line should be hittable"));
    for bad_x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let next = snapshot.move_math_text_vertical_target(
            &current.target,
            &current.position,
            current.visual_affinity,
            1,
            Some(bad_x),
        );
        assert!(
            matches!(
                next,
                Some(crate::MathTextVerticalTarget::SameTextIsland { .. })
            ),
            "non-finite preferred_x ({bad_x}) must still move within the same multiline island: {next:?}"
        );
    }
}

#[test]
fn minimum_document_font_size_keeps_scaled_math_text_layout_valid() {
    let parsed = caret_math::parse("x^{\\text{a}}", caret_math::MathInputKind::Inline)
        .unwrap_or_else(|error| panic!("scripted math text should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("scripted math text should produce a MathTree");
    };
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: NodeId::generate(),
            math_tree,
        })
        .into(),
    );
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 0, &mut catalog, &ShapingStyle::new(1))
        .unwrap_or_else(|error| panic!("positive sub-centipoint script must layout: {error}"));
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("script glyphs must be available: {error}"));
    let font_sizes: Vec<_> = page.runs.iter().map(|run| run.font_size_pt).collect();
    assert!(
        font_sizes.iter().any(|size| *size < 0.009),
        "text inside the script must keep its scaled size: {font_sizes:?}"
    );
    assert!(
        font_sizes.iter().any(|size| (*size - 0.01).abs() < 0.0001),
        "base math glyph must retain the document size: {font_sizes:?}"
    );
}

#[test]
fn equal_line_heights_reuse_pages_and_match_a_full_layout() -> Result<(), Box<dyn std::error::Error>>
{
    let first = paragraph("A pencil on a desk");
    let changed_id = first.id.clone();
    let unchanged = paragraph("The second paragraph");
    let unchanged_id = unchanged.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(first).into(),
        Block::Paragraph(unchanged).into(),
    ];
    let mut session = crate::Session::new(document)?;
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let style = ShapingStyle::new(1200);
    let previous = service.layout_session(&session, &mut catalog, &style)?;

    session.run(crate::Command::InsertText("X".to_owned()))?;
    let reused =
        service.layout_session_reusing(&session, &previous, &changed_id, &mut catalog, &style)?;
    let fresh = service.layout_session(&session, &mut catalog, &style)?;
    assert!(std::sync::Arc::ptr_eq(&previous.pages, &reused.pages));
    assert!(std::sync::Arc::ptr_eq(
        &previous
            .paragraph_by_id(&unchanged_id)
            .ok_or(crate::EditError::InvalidPosition)?
            .layout,
        &reused
            .paragraph_by_id(&unchanged_id)
            .ok_or(crate::EditError::InvalidPosition)?
            .layout,
    ));
    assert_eq!(
        crate::DocumentLayoutView::from(&reused),
        crate::DocumentLayoutView::from(&fresh)
    );
    let focus = &session.selection().focus;
    assert_eq!(
        reused.caret_geometry(focus, session.selection_visual_affinity()),
        fresh.caret_geometry(focus, session.selection_visual_affinity()),
    );
    Ok(())
}

#[test]
fn incremental_reuse_updates_diagnostics_in_a_mixed_document()
-> Result<(), Box<dyn std::error::Error>> {
    let changed = paragraph("before \u{10ffff}");
    let changed_id = changed.id.clone();
    let unchanged = paragraph("unaffected \u{10ffff}");
    let equation_id = NodeId::generate();
    let mut math_tree = empty_math_tree();
    math_tree.root.content = vec![caret_doc::MathContent::Text(TextFlow {
        runs: vec![Run {
            text: "formula \u{10ffff}".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }],
    })];
    let equation = Block::Equation(Equation {
        id: equation_id.clone(),
        math_tree,
    });
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(changed).into(),
        Block::Paragraph(unchanged).into(),
        equation.into(),
    ];
    let mut session = Session::new(document)?;
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let base_style = ShapingStyle::new(1200);
    let previous = service.layout_session(&session, &mut catalog, &base_style)?;
    assert!(
        previous
            .text_diagnostics
            .iter()
            .any(|diagnostic| diagnostic.node_id == changed_id)
    );
    assert!(
        previous
            .text_diagnostics
            .iter()
            .any(|diagnostic| diagnostic.node_id == equation_id)
    );
    let anchor = Pos {
        story: StoryId::Body,
        paragraph_id: changed_id.clone(),
        offset: "before ".len(),
        affinity: Affinity::Downstream,
    };
    let focus = Pos {
        offset: anchor.offset + '\u{10ffff}'.len_utf8(),
        ..anchor.clone()
    };
    session.run(Command::SetSelection(Some(Selection { anchor, focus })))?;
    session.run(Command::InsertText("x".to_owned()))?;

    let incremental = service.layout_session_reusing(
        &session,
        &previous,
        &changed_id,
        &mut catalog,
        &base_style,
    )?;
    let fresh = service.layout_session(&session, &mut catalog, &base_style)?;
    assert!(std::sync::Arc::ptr_eq(&previous.pages, &incremental.pages));
    assert_eq!(incremental.text_diagnostics, fresh.text_diagnostics);
    assert!(
        !incremental
            .text_diagnostics
            .iter()
            .any(|diagnostic| diagnostic.node_id == changed_id)
    );
    assert!(
        incremental
            .text_diagnostics
            .iter()
            .any(|diagnostic| diagnostic.node_id == equation_id)
    );
    assert_eq!(
        crate::DocumentLayoutView::from(&incremental),
        crate::DocumentLayoutView::from(&fresh)
    );
    Ok(())
}

#[test]
fn mixed_document_reflow_falls_back_and_preserves_formula_diagnostics()
-> Result<(), Box<dyn std::error::Error>> {
    let changed = paragraph(&"long paragraph ".repeat(80));
    let changed_id = changed.id.clone();
    let equation_id = NodeId::generate();
    let mut math_tree = empty_math_tree();
    math_tree.root.content = vec![caret_doc::MathContent::Text(TextFlow {
        runs: vec![Run {
            text: "formula \u{10ffff}".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }],
    })];
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(changed).into(),
        Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree,
        })
        .into(),
        Block::Paragraph(paragraph("trailing text")).into(),
    ];
    let mut session = Session::new(document)?;
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let style = ShapingStyle::new(1200);
    let previous = service.layout_session(&session, &mut catalog, &style)?;
    let position = Pos {
        story: StoryId::Body,
        paragraph_id: changed_id.clone(),
        offset: 20,
        affinity: Affinity::Downstream,
    };
    session.run(Command::SetSelection(Some(Selection {
        anchor: position.clone(),
        focus: position,
    })))?;
    session.run(Command::InsertSoftBreak)?;

    assert!(
        service
            .reuse_single_paragraph_layout(&session, &previous, &changed_id, &mut catalog, &style)?
            .is_none()
    );
    let incremental =
        service.layout_session_reusing(&session, &previous, &changed_id, &mut catalog, &style)?;
    let fresh = service.layout_session(&session, &mut catalog, &style)?;
    assert_eq!(
        crate::DocumentLayoutView::from(&incremental),
        crate::DocumentLayoutView::from(&fresh)
    );
    assert_ne!(
        laid_out_paragraph(&previous, &changed_id)
            .layout
            .paragraph
            .lines
            .len(),
        laid_out_paragraph(&incremental, &changed_id)
            .layout
            .paragraph
            .lines
            .len()
    );
    assert!(incremental.math_blocks.contains_key(&equation_id));
    assert_eq!(incremental.text_diagnostics, fresh.text_diagnostics);
    Ok(())
}

#[test]
fn text_suffix_reflow_preserves_a_formula_prefix_and_matches_cold_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let equation_id = NodeId::generate();
    let table_id = NodeId::generate();
    let table_math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.clear();
    let mut changed_id = None;
    for index in 0..256 {
        if index == 0 {
            document.body.push(
                Block::Table(Table {
                    alignment_ranges: Vec::new(),
                    id: table_id.clone(),
                    rows: vec![TableRow {
                        id: NodeId::generate(),
                        cells: vec![TableCell {
                            id: NodeId::generate(),
                            alignment: None,
                            blocks: vec![
                                Block::Paragraph(paragraph("table lead")).into(),
                                Block::Equation(Equation {
                                    id: table_math_id.clone(),
                                    math_tree: empty_math_tree(),
                                })
                                .into(),
                            ],
                        }],
                    }],
                })
                .into(),
            );
        }
        if index == 8 {
            document.body.push(
                Block::Equation(Equation {
                    id: equation_id.clone(),
                    math_tree: empty_math_tree(),
                })
                .into(),
            );
        }
        let item = if index == 208 {
            let item = paragraph(&"long paragraph ".repeat(80));
            changed_id = Some(item.id.clone());
            item
        } else {
            paragraph(&format!(
                "Paragraph {index} provides a stable page prefix with enough words to paginate."
            ))
        };
        document.body.push(Block::Paragraph(item).into());
    }
    let changed_id = changed_id.ok_or("changed paragraph fixture is missing")?;
    let mut session = Session::new(document)?;
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let style = ShapingStyle::new(1200);
    let previous = service.layout_session(&session, &mut catalog, &style)?;
    assert!(!previous.pages[0].table_cell_hit_regions.is_empty());
    assert!(!previous.pages[0].table_math_placements.is_empty());
    let formula_page = previous
        .pages
        .iter()
        .position(|page| {
            page.layout
                .math_fragments
                .iter()
                .any(|fragment| fragment.math_id == equation_id)
        })
        .ok_or("equation page is missing")?;
    let position = Pos {
        story: StoryId::Body,
        paragraph_id: changed_id.clone(),
        offset: 20,
        affinity: Affinity::Downstream,
    };
    session.run(Command::SetSelection(Some(Selection {
        anchor: position.clone(),
        focus: position,
    })))?;
    session.run(Command::InsertSoftBreak)?;

    let fast_path = service
        .reuse_single_paragraph_layout(&session, &previous, &changed_id, &mut catalog, &style)?
        .ok_or("safe formula-prefix suffix should use bounded repagination")?;
    let fresh = service.layout_session(&session, &mut catalog, &style)?;
    assert_eq!(
        crate::DocumentLayoutView::from(&fast_path),
        crate::DocumentLayoutView::from(&fresh)
    );
    let incremental =
        service.layout_session_reusing(&session, &previous, &changed_id, &mut catalog, &style)?;
    assert_eq!(
        crate::DocumentLayoutView::from(&incremental),
        crate::DocumentLayoutView::from(&fresh)
    );
    let projection_summary = |snapshot: &super::DocumentLayoutSnapshot| {
        snapshot
            .math_page_projections()
            .iter()
            .map(|projection| {
                (
                    projection.math_id.clone(),
                    projection.page_index,
                    projection.object_x_pt,
                    projection.baseline_y_pt,
                    projection.caret_line_top_pt,
                    projection.caret_baseline_y_pt,
                    projection.caret_height_pt,
                    projection.clip_y_pt,
                    projection.clip_x_pt,
                    projection
                        .row_clips
                        .iter()
                        .map(|clip| (clip.row_id.clone(), clip.y0_pt, clip.y1_pt))
                        .collect::<Vec<_>>(),
                    projection
                        .row_baselines
                        .iter()
                        .map(|baseline| baseline.baseline_y_pt)
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(projection_summary(&incremental), projection_summary(&fresh));
    assert!(incremental.pages.len() >= previous.pages.len());
    assert_eq!(
        incremental.pages[formula_page],
        previous.pages[formula_page]
    );
    assert!(incremental.pages.iter().skip(formula_page + 1).all(|page| {
        page.table_cell_hit_regions.is_empty() && page.table_math_placements.is_empty()
    }));
    assert!(std::sync::Arc::ptr_eq(
        previous
            .math_blocks
            .get(&equation_id)
            .ok_or("equation layout is missing")?,
        incremental
            .math_blocks
            .get(&equation_id)
            .ok_or("incremental equation layout is missing")?
    ));

    session.run(Command::Undo)?;
    let shrunk = service
        .reuse_single_paragraph_layout(&session, &incremental, &changed_id, &mut catalog, &style)?
        .ok_or("safe formula-prefix shrink should use bounded repagination")?;
    let fresh_shrunk = service.layout_session(&session, &mut catalog, &style)?;
    assert_eq!(
        crate::DocumentLayoutView::from(&shrunk),
        crate::DocumentLayoutView::from(&fresh_shrunk)
    );
    assert!(shrunk.pages.len() <= incremental.pages.len());
    assert!(!std::sync::Arc::ptr_eq(
        &laid_out_paragraph(&incremental, &changed_id).layout,
        &laid_out_paragraph(&shrunk, &changed_id).layout
    ));
    assert_eq!(
        projection_summary(&shrunk),
        projection_summary(&fresh_shrunk)
    );
    Ok(())
}

#[test]
fn changed_line_count_restarts_pagination_and_preserves_the_aligned_suffix()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    let mut ids = Vec::new();
    document.body = (0..64)
        .map(|index| {
            let mut item = paragraph("A paragraph in the fixed-length test document.");
            if index % 8 == 0 {
                item.layout = Some(ParagraphLayoutOverrides {
                    page_break_before: Some(true),
                    ..Default::default()
                });
            }
            ids.push(item.id.clone());
            Block::Paragraph(item).into()
        })
        .collect();
    let mut session = crate::Session::new(document)?;
    let mut layout = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let style = ShapingStyle::new(1200);
    let before = layout.layout_session(&session, &mut catalog, &style)?;
    let last = before
        .paragraph_by_id(&ids[63])
        .ok_or(crate::EditError::InvalidPosition)?;
    let focus = crate::Pos {
        story: crate::StoryId::Body,
        paragraph_id: ids[25].clone(),
        offset: 1,
        affinity: crate::Affinity::Downstream,
    };
    session.run(crate::Command::SetSelection(Some(crate::Selection {
        anchor: focus.clone(),
        focus,
    })))?;
    session.run(crate::Command::InsertSoftBreak)?;
    let incremental =
        layout.layout_session_reusing(&session, &before, &ids[25], &mut catalog, &style)?;
    let fresh = layout.layout_session(&session, &mut catalog, &style)?;
    assert_eq!(
        crate::DocumentLayoutView::from(&incremental),
        crate::DocumentLayoutView::from(&fresh)
    );
    assert!(!std::sync::Arc::ptr_eq(&before.pages, &incremental.pages));
    let last_after = incremental
        .paragraph_by_id(&ids[63])
        .ok_or(crate::EditError::InvalidPosition)?;
    assert!(std::sync::Arc::ptr_eq(
        &last.line_locations,
        &last_after.line_locations
    ));
    let focus = &session.selection().focus;
    assert_eq!(
        incremental.caret_geometry(focus, session.selection_visual_affinity()),
        fresh.caret_geometry(focus, session.selection_visual_affinity()),
    );
    Ok(())
}

#[test]
fn stale_snapshot_after_multiple_edits_is_not_reused_for_a_single_changed_paragraph() {
    let first = paragraph("first");
    let first_id = first.id.clone();
    let second = paragraph("second");
    let second_id = second.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(first).into(),
        Block::Paragraph(second).into(),
    ];
    let mut session = Session::new(document)
        .unwrap_or_else(|error| panic!("valid multi-paragraph session should build: {error}"));
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let base_style = ShapingStyle::new(1200);
    let previous = service
        .layout_session(&session, &mut catalog, &base_style)
        .unwrap_or_else(|error| panic!("initial session layout should succeed: {error}"));

    for (paragraph_id, offset, text) in [(&first_id, 5, " updated"), (&second_id, 6, " updated")] {
        let position = Pos {
            story: StoryId::Body,
            paragraph_id: paragraph_id.clone(),
            offset,
            affinity: Affinity::Downstream,
        };
        session
            .run(Command::SetSelection(Some(Selection {
                anchor: position.clone(),
                focus: position,
            })))
            .unwrap_or_else(|error| panic!("selection should be valid: {error}"));
        session
            .run(Command::InsertText(text.to_owned()))
            .unwrap_or_else(|error| panic!("paragraph edit should succeed: {error}"));
    }

    let snapshot = service
        .layout_session_reusing(&session, &previous, &second_id, &mut catalog, &base_style)
        .unwrap_or_else(|error| {
            panic!("stale snapshot should fall back to a full layout: {error}")
        });
    assert_eq!(snapshot.document_generation, session.document_generation());
    assert_eq!(
        snapshot
            .paragraph_by_id(&first_id)
            .map(|paragraph| paragraph.text.as_ref()),
        Some("first updated")
    );
    assert_eq!(
        snapshot
            .paragraph_by_id(&second_id)
            .map(|paragraph| paragraph.text.as_ref()),
        Some("second updated")
    );
    assert!(!std::sync::Arc::ptr_eq(
        &laid_out_paragraph(&previous, &first_id).layout,
        &laid_out_paragraph(&snapshot, &first_id).layout,
    ));
    assert!(!std::sync::Arc::ptr_eq(
        &laid_out_paragraph(&previous, &second_id).layout,
        &laid_out_paragraph(&snapshot, &second_id).layout,
    ));
}

#[test]
fn all_paragraph_reuse_invalidates_rolled_back_same_id_content()
-> Result<(), Box<dyn std::error::Error>> {
    let changed = paragraph("paragraph before history edit");
    let changed_id = changed.id.clone();
    let unchanged = paragraph("unaffected paragraph");
    let unchanged_id = unchanged.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(changed).into(),
        Block::Paragraph(unchanged).into(),
    ];
    let mut session = Session::new(document)?;
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let style = ShapingStyle::new(1200);
    let before = service.layout_session(&session, &mut catalog, &style)?;
    let offset = "paragraph before history edit".len();
    let position = Pos {
        story: StoryId::Body,
        paragraph_id: changed_id.clone(),
        offset,
        affinity: Affinity::Downstream,
    };
    session.run(Command::SetSelection(Some(Selection {
        anchor: position.clone(),
        focus: position,
    })))?;
    session.run(Command::InsertText(" changed".to_owned()))?;
    let edited =
        service.layout_session_reusing_all_paragraphs(&session, &before, &mut catalog, &style)?;

    session.run(Command::Undo)?;
    let restored =
        service.layout_session_reusing_all_paragraphs(&session, &edited, &mut catalog, &style)?;
    let fresh = service.layout_session(&session, &mut catalog, &style)?;
    assert_eq!(
        crate::DocumentLayoutView::from(&restored),
        crate::DocumentLayoutView::from(&fresh)
    );
    assert!(!std::sync::Arc::ptr_eq(
        &laid_out_paragraph(&edited, &changed_id).layout,
        &laid_out_paragraph(&restored, &changed_id).layout
    ));
    assert!(std::sync::Arc::ptr_eq(
        &laid_out_paragraph(&before, &unchanged_id).layout,
        &laid_out_paragraph(&restored, &unchanged_id).layout
    ));
    Ok(())
}

#[test]
fn unchanged_paragraph_can_be_reused_across_multiple_document_generations() {
    let first = paragraph("first");
    let first_id = first.id.clone();
    let second = paragraph("second");
    let second_id = second.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(first).into(),
        Block::Paragraph(second).into(),
    ];
    let mut session = Session::new(document)
        .unwrap_or_else(|error| panic!("valid multi-paragraph session should build: {error}"));
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let base_style = ShapingStyle::new(1200);
    let previous = service
        .layout_session(&session, &mut catalog, &base_style)
        .unwrap_or_else(|error| panic!("initial session layout should succeed: {error}"));

    for text in [" one", " two"] {
        let position = Pos {
            story: StoryId::Body,
            paragraph_id: first_id.clone(),
            offset: session.selection().focus.offset,
            affinity: Affinity::Downstream,
        };
        session
            .run(Command::SetSelection(Some(Selection {
                anchor: position.clone(),
                focus: position,
            })))
            .unwrap_or_else(|error| panic!("selection should be valid: {error}"));
        session
            .run(Command::InsertText(text.to_owned()))
            .unwrap_or_else(|error| panic!("paragraph edit should succeed: {error}"));
    }

    let snapshot = service
        .layout_session_reusing(&session, &previous, &first_id, &mut catalog, &base_style)
        .unwrap_or_else(|error| panic!("unchanged paragraph reuse should succeed: {error}"));
    assert!(std::sync::Arc::ptr_eq(
        &laid_out_paragraph(&previous, &second_id).layout,
        &laid_out_paragraph(&snapshot, &second_id).layout,
    ));
    assert!(!std::sync::Arc::ptr_eq(
        &laid_out_paragraph(&previous, &first_id).layout,
        &laid_out_paragraph(&snapshot, &first_id).layout,
    ));
}

#[test]
fn unchanged_display_math_reuses_layout_and_text_sidecars() {
    let paragraph = paragraph("first");
    let paragraph_id = paragraph.id.clone();
    let equation_id = NodeId::generate();
    let equation = Equation {
        id: equation_id.clone(),
        math_tree: caret_doc::MathTree {
            schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
            root: caret_doc::MathFlow {
                id: NodeId::generate(),
                content: vec![caret_doc::MathContent::Text(TextFlow {
                    runs: vec![Run {
                        text: "display text".to_owned(),
                        language: None,
                        props: BTreeMap::new(),
                    }],
                })],
            },
        },
    };
    let second_equation_id = NodeId::generate();
    let mut second_equation = equation.clone();
    second_equation.id = second_equation_id.clone();
    second_equation.math_tree.root.id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph).into(),
        Block::Equation(equation).into(),
        Block::Equation(second_equation).into(),
    ];
    let mut session = Session::new(document)
        .unwrap_or_else(|error| panic!("valid session should build: {error}"));
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let base_style = ShapingStyle::new(1200);
    let previous = service
        .layout_session(&session, &mut catalog, &base_style)
        .unwrap_or_else(|error| panic!("initial session layout should succeed: {error}"));
    let previous_math_and_text = [equation_id.clone(), second_equation_id.clone()].map(|id| {
        let math = previous
            .math_blocks
            .get(&id)
            .unwrap_or_else(|| panic!("display math {id} should be laid out"));
        let text = previous
            .math_text_layouts_for_block(&id)
            .and_then(|sidecars| sidecars.values().next())
            .unwrap_or_else(|| panic!("display text sidecar {id} should exist"))
            .layout
            .clone();
        (id, std::sync::Arc::clone(math), text)
    });

    let position = Pos {
        story: StoryId::Body,
        paragraph_id: paragraph_id.clone(),
        offset: 5,
        affinity: Affinity::Downstream,
    };
    session
        .run(Command::SetSelection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        })))
        .unwrap_or_else(|error| panic!("selection should be valid: {error}"));
    session
        .run(Command::InsertText(" changed".to_owned()))
        .unwrap_or_else(|error| panic!("paragraph edit should succeed: {error}"));
    let updated = service
        .layout_session_reusing(
            &session,
            &previous,
            &paragraph_id,
            &mut catalog,
            &base_style,
        )
        .unwrap_or_else(|error| panic!("layout reuse should succeed: {error}"));

    for (id, previous_math, previous_text_layout) in previous_math_and_text {
        assert!(std::sync::Arc::ptr_eq(
            &previous_math,
            updated
                .math_blocks
                .get(&id)
                .unwrap_or_else(|| panic!("display math {id} should remain laid out")),
        ));
        let updated_text_layout = updated
            .math_text_layouts_for_block(&id)
            .and_then(|sidecars| sidecars.values().next())
            .unwrap_or_else(|| panic!("display text sidecar {id} should remain available"));
        assert!(std::sync::Arc::ptr_eq(
            &previous_text_layout,
            &updated_text_layout.layout,
        ));
    }
    let full = service
        .layout_session(&session, &mut catalog, &base_style)
        .unwrap_or_else(|error| panic!("full layout should succeed: {error}"));
    assert_eq!(
        crate::DocumentLayoutView::from(&updated).pages,
        crate::DocumentLayoutView::from(&full).pages,
    );
}

#[test]
fn unchanged_inline_math_reuses_layout_and_text_sidecars_after_body_reflow() {
    let mut paragraph = paragraph("body");
    let first_math =
        match caret_math::parse(r"\frac{}{\text{first}}", caret_math::MathInputKind::Inline)
            .unwrap_or_else(|error| panic!("first inline math should parse: {error}"))
        {
            caret_math::ParsedMath::Tree(math_tree) => caret_doc::InlineMath {
                id: NodeId::generate(),
                math_tree,
            },
            caret_math::ParsedMath::Align(_) => panic!("inline math should not parse as Align"),
        };
    let second_math =
        match caret_math::parse(r"\frac{}{\text{second}}", caret_math::MathInputKind::Inline)
            .unwrap_or_else(|error| panic!("second inline math should parse: {error}"))
        {
            caret_math::ParsedMath::Tree(math_tree) => caret_doc::InlineMath {
                id: NodeId::generate(),
                math_tree,
            },
            caret_math::ParsedMath::Align(_) => panic!("inline math should not parse as Align"),
        };
    let first_id = first_math.id.clone();
    let second_id = second_math.id.clone();
    paragraph.inlines = vec![
        text_flow(Run {
            text: "body".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }),
        ParagraphContent::Math(first_math),
        ParagraphContent::Math(second_math),
    ];
    let paragraph_id = paragraph.id.clone();
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];
    let mut session = Session::new(document)
        .unwrap_or_else(|error| panic!("valid session should build: {error}"));
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let base_style = ShapingStyle::new(1200);
    let previous = service
        .layout_session(&session, &mut catalog, &base_style)
        .unwrap_or_else(|error| panic!("initial session layout should succeed: {error}"));
    let previous_paragraph = laid_out_paragraph(&previous, &paragraph_id);
    let previous_math = [&first_id, &second_id].map(|id| {
        let index = previous_paragraph
            .inline_math_ids
            .iter()
            .position(|inline_id| inline_id == id)
            .unwrap_or_else(|| panic!("inline math {id} should be projected"));
        (
            std::sync::Arc::clone(&previous_paragraph.inline_math_layouts[index]),
            previous_paragraph.inline_math_text_layouts[index]
                .values()
                .next()
                .unwrap_or_else(|| panic!("inline math {id} should have a TextFlow sidecar"))
                .layout
                .clone(),
        )
    });

    session
        .run(Command::InsertText("prefix ".to_owned()))
        .unwrap_or_else(|error| panic!("body insertion should succeed: {error}"));
    let updated = service
        .layout_session_reusing(
            &session,
            &previous,
            &paragraph_id,
            &mut catalog,
            &base_style,
        )
        .unwrap_or_else(|error| {
            panic!("inline math should be reusable after body reflow: {error}")
        });
    let updated_paragraph = laid_out_paragraph(&updated, &paragraph_id);
    for (index, (previous_layout, previous_text)) in previous_math.into_iter().enumerate() {
        assert!(std::sync::Arc::ptr_eq(
            &previous_layout,
            &updated_paragraph.inline_math_layouts[index],
        ));
        let updated_text = updated_paragraph.inline_math_text_layouts[index]
            .values()
            .next()
            .unwrap_or_else(|| panic!("inline math sidecar {index} should be reused"));
        assert!(std::sync::Arc::ptr_eq(&previous_text, &updated_text.layout));
    }
    assert_eq!(
        updated_paragraph.inline_math_source_ranges[0].start,
        "prefix body".len()
    );
    assert_eq!(
        updated_paragraph.inline_math_source_ranges[1].start,
        "prefix body".len() + '\u{fffc}'.len_utf8()
    );
}

#[test]
fn page_content_width_change_rejects_paragraph_layout_reuse() {
    let mut document = Document::blank();
    let Block::Paragraph(paragraph) = std::sync::Arc::make_mut(&mut document.body[0]) else {
        panic!("blank document should start with a paragraph");
    };
    paragraph.inlines = vec![text_flow(Run {
        text: "A long paragraph whose line breaks depend on page width. ".repeat(24),
        language: None,
        props: BTreeMap::new(),
    })];
    let paragraph_id = paragraph.id.clone();
    let mut session = Session::new(document)
        .unwrap_or_else(|error| panic!("valid session should build: {error}"));
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let base_style = ShapingStyle::new(1200);
    let previous = service
        .layout_session(&session, &mut catalog, &base_style)
        .unwrap_or_else(|error| panic!("initial session layout should succeed: {error}"));

    session
        .run(Command::SetPageGeometry(PageGeometry {
            paper_size: PaperSize::A4,
            orientation: Orientation::Landscape,
            margins: PageMargins::default(),
        }))
        .unwrap_or_else(|error| panic!("page geometry change should succeed: {error}"));
    let updated = service
        .layout_session_reusing(
            &session,
            &previous,
            &paragraph_id,
            &mut catalog,
            &base_style,
        )
        .unwrap_or_else(|error| panic!("layout after width change should succeed: {error}"));

    assert_ne!(previous.content_width_pt, updated.content_width_pt);
    assert!(!std::sync::Arc::ptr_eq(
        &laid_out_paragraph(&previous, &paragraph_id).layout,
        &laid_out_paragraph(&updated, &paragraph_id).layout,
    ));
    assert_ne!(
        laid_out_paragraph(&previous, &paragraph_id)
            .layout
            .paragraph
            .lines
            .len(),
        laid_out_paragraph(&updated, &paragraph_id)
            .layout
            .paragraph
            .lines
            .len(),
    );
}

#[test]
fn negative_inline_math_whitespace_does_not_fail_document_layout() {
    let mut paragraph = paragraph("");
    let paragraph_id = paragraph.id.clone();
    paragraph.inlines = vec![inline_math(r"\!")];
    let mut document = Document::blank();
    document.body.push(Block::Paragraph(paragraph).into());
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| {
            panic!("negative width or signed extents must not fail paragraph layout: {error}")
        });
    let layout = snapshot
        .paragraph_by_id(&paragraph_id)
        .unwrap_or_else(|| panic!("paragraph {paragraph_id} should be laid out"));
    assert_eq!(layout.inline_math_layouts.len(), 1);
    assert!(
        layout.inline_math_layouts[0].width < 0.0,
        "the formula retains its negative MathBox advance"
    );
    assert!(
        layout
            .layout
            .paragraph
            .lines
            .iter()
            .all(|line| line.advance_pt.is_finite())
    );
}

#[test]
fn cjk_text_keeps_paragraph_spacing_fixed_and_environment_tracks_line_boxes() {
    fn layout_section(title_text: &str, body_text: &str) -> super::DocumentLayoutSnapshot {
        let before = paragraph("Before");
        let before_id = before.id.clone();
        let title = paragraph(title_text);
        let title_id = title.id.clone();
        let body = paragraph(body_text);
        let body_id = body.id.clone();
        let after = paragraph("After");
        let after_id = after.id.clone();
        let environment_id = NodeId::generate();

        let mut document = Document::blank();
        document.body = vec![
            Block::Paragraph(before).into(),
            Block::Environment(BlockEnvironment {
                id: environment_id.clone(),
                kind: BlockEnvironmentKind::Section,
                definition_id: None,
                props: BTreeMap::new(),
                alignment: None,
                title: Some(title),
                children: vec![Block::Paragraph(body).into()],
            })
            .into(),
            Block::Paragraph(after).into(),
        ];
        let mut service = DocumentLayoutService::new();
        let mut catalog = test_system_font_catalog();
        let snapshot = service
            .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
            .unwrap_or_else(|error| panic!("document layout failed: {error}"));

        let before_height = snapshot
            .paragraph_by_id(&before_id)
            .unwrap_or_else(|| panic!("preceding paragraph is missing"))
            .layout
            .paragraph
            .lines[0]
            .metrics
            .height_pt;
        let title_height = snapshot
            .paragraph_by_id(&title_id)
            .unwrap_or_else(|| panic!("Section title paragraph is missing"))
            .layout
            .paragraph
            .lines[0]
            .metrics
            .height_pt;
        let body_height = snapshot
            .paragraph_by_id(&body_id)
            .unwrap_or_else(|| panic!("Section body paragraph is missing"))
            .layout
            .paragraph
            .lines[0]
            .metrics
            .height_pt;
        let after_y = single_line_y_offset(&snapshot, &after_id);
        let title_y = single_line_y_offset(&snapshot, &title_id);
        let body_y = single_line_y_offset(&snapshot, &body_id);
        assert!((title_y - before_height - 8.0).abs() < 0.01);
        assert!((body_y - title_y - title_height - 8.0).abs() < 0.01);
        assert!((after_y - body_y - body_height - 8.0).abs() < 0.01);

        let environment_range = snapshot
            .environment_ranges
            .iter()
            .find(|range| range.environment_id == environment_id)
            .unwrap_or_else(|| panic!("Section highlight range is missing"));
        assert!(
            (environment_range.y1_pt
                - environment_range.y0_pt
                - f64::from(title_height + 8.0 + body_height))
            .abs()
                < 0.01
        );

        snapshot
    }

    let latin = layout_section("Section title", "Section body");
    let cjk = layout_section("章节标题", "正文内容");
    let mixed = layout_section("Section 标题", "正文 content");
    let latin_line_height = latin.paragraphs[1].layout.paragraph.lines[0]
        .metrics
        .height_pt;
    let cjk_line_height = cjk.paragraphs[1].layout.paragraph.lines[0]
        .metrics
        .height_pt;

    let mixed_line_height = mixed.paragraphs[1].layout.paragraph.lines[0]
        .metrics
        .height_pt;
    assert!(
        latin_line_height.is_finite()
            && cjk_line_height.is_finite()
            && mixed_line_height.is_finite()
    );
    assert!((latin_line_height - cjk_line_height).abs() < 0.01);
    assert!((latin_line_height - mixed_line_height).abs() < 0.01);

    for (latin_paragraph, cjk_paragraph) in latin.paragraphs.iter().zip(&cjk.paragraphs) {
        let latin_y = single_line_y_offset(&latin, &latin_paragraph.id);
        let cjk_y = single_line_y_offset(&cjk, &cjk_paragraph.id);
        assert!((latin_y - cjk_y).abs() < 0.01);
    }
}

#[test]
fn same_size_latin_cjk_and_mixed_text_use_equal_selection_line_boxes() {
    let mut document = Document::blank();
    let texts = ["Latin text", "中文正文", "Latin 中文"];
    let paragraphs = texts.iter().map(|text| paragraph(text)).collect::<Vec<_>>();
    let paragraph_ids = paragraphs
        .iter()
        .map(|paragraph| paragraph.id.clone())
        .collect::<Vec<_>>();
    document.body = paragraphs
        .into_iter()
        .map(Block::Paragraph)
        .map(std::sync::Arc::new)
        .collect();

    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"));

    let mut line_heights = Vec::new();
    let mut selection_heights = Vec::new();
    let mut selection_top_offsets = Vec::new();
    let mut paragraph_starts = Vec::new();
    for (text, paragraph_id) in texts.iter().zip(&paragraph_ids) {
        let laid_out = snapshot
            .paragraph_by_id(paragraph_id)
            .unwrap_or_else(|| panic!("paragraph {paragraph_id} is missing"));
        line_heights.push(laid_out.layout.paragraph.lines[0].metrics.height_pt);
        let selection = Selection {
            anchor: Pos {
                story: laid_out.story.clone(),
                paragraph_id: paragraph_id.clone(),
                offset: 0,
                affinity: Affinity::Downstream,
            },
            focus: Pos {
                story: laid_out.story.clone(),
                paragraph_id: paragraph_id.clone(),
                offset: text.len(),
                affinity: Affinity::Upstream,
            },
        };
        let rectangles = snapshot
            .selection_geometry(&selection)
            .unwrap_or_else(|| panic!("selection geometry failed for {text}"));
        assert_eq!(rectangles.len(), 1);
        selection_heights.push(rectangles[0].y1_pt - rectangles[0].y0_pt);
        let paragraph_start = single_line_y_offset(&snapshot, paragraph_id);
        selection_top_offsets.push(
            rectangles[0].y0_pt - snapshot.pages[0].margin_top_pt - f64::from(paragraph_start),
        );
        paragraph_starts.push(paragraph_start);
    }

    for index in 1..texts.len() {
        assert!((line_heights[0] - line_heights[index]).abs() < 0.01);
        assert!((selection_heights[0] - selection_heights[index]).abs() < 0.01);
        let previous_gap = paragraph_starts[index - 1] + line_heights[index - 1];
        let actual_gap = paragraph_starts[index] - previous_gap;
        assert!((actual_gap - 8.0).abs() < 0.01);
    }
    assert!(
        selection_top_offsets
            .iter()
            .all(|offset| offset.abs() < 0.01)
    );
}

#[test]
fn blank_page_click_uses_nearest_line_for_caret_placement() {
    let document = Document::blank();
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 0, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"));
    let page = &snapshot.pages[0];

    let hit = snapshot
        .hit_test(0, page.width_pt / 2.0, page.height_pt / 2.0)
        .unwrap_or_else(|| panic!("blank page click did not find a caret stop"));

    assert_eq!(hit.position.offset, 0);
    assert_eq!(hit.position.paragraph_id, snapshot.paragraphs[0].id);
    assert_eq!(hit.caret.page_index, 0);
    assert_eq!(hit.caret.y0_pt, page.margin_top_pt);
}

#[test]
fn cloning_laid_out_paragraph_shares_immutable_shaping_data() {
    let document = Document::blank();
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 0, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"));
    let paragraph = &snapshot.paragraphs[0];
    let reused = paragraph.reused_for_layout(
        StoryId::Body,
        &caret_structure::BlockContainerPath::default(),
    );

    assert!(std::sync::Arc::ptr_eq(&paragraph.text, &reused.text));
    assert!(std::sync::Arc::ptr_eq(&paragraph.layout, &reused.layout));
    assert!(std::sync::Arc::ptr_eq(
        &paragraph.utf16_checkpoints,
        &reused.utf16_checkpoints
    ));
    assert_eq!(paragraph.line_locations.len(), reused.line_locations.len());
    assert!(reused.line_locations.iter().all(Option::is_none));
}

#[test]
fn document_layout_snapshot_uses_parley_lines_and_pagination() {
    let mut document = Document::blank();
    let text = "A mixed run sequence: e\u{301}, family 👩‍👩‍👧‍👦, and text that wraps. ".repeat(128);
    let Block::Paragraph(paragraph) = std::sync::Arc::make_mut(&mut document.body[0]) else {
        panic!("blank document should start with a paragraph");
    };
    paragraph.language = Some("en".to_owned());
    paragraph.inlines = vec![text_flow(Run {
        text: text.clone(),
        language: None,
        props: BTreeMap::new(),
    })];

    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 7, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"));

    assert_eq!(snapshot.document_generation, 7);
    assert_eq!(snapshot.font_generation, catalog.generation());
    assert_eq!(snapshot.paragraphs.len(), 1);
    assert_eq!(snapshot.paragraphs[0].text.as_ref(), text);
    assert!(snapshot.paragraphs[0].layout.paragraph.lines.len() > 1);
    assert!(!snapshot.pages.is_empty());
    assert_eq!(
        snapshot.pages[0].layout.fragments[0].paragraph_id,
        snapshot.paragraphs[0].id
    );
    assert!(snapshot.pages.len() > 1);

    let first_line = &snapshot.paragraphs[0].layout.paragraph.lines[0];
    let first_cursor = snapshot.paragraphs[0]
        .layout
        .cursor_at(first_line.source_bytes.start, VisualAffinity::Downstream)
        .unwrap_or_else(|| panic!("first line start is not a cursor stop"));
    let cursor_rect = snapshot.paragraphs[0]
        .layout
        .cursor_geometry(first_cursor, 451.0);
    let hit = snapshot
        .hit_test(
            0,
            snapshot.pages[0].margin_left_pt + cursor_rect.x0 + 0.1,
            snapshot.pages[0].margin_top_pt + cursor_rect.y0 + 1.0,
        )
        .unwrap_or_else(|| panic!("first-page hit did not resolve"));
    assert_eq!(hit.position.paragraph_id, snapshot.paragraphs[0].id);
    assert_eq!(hit.position.offset, first_line.source_bytes.start);
    assert_eq!(hit.position.affinity, Affinity::Downstream);
    assert_eq!(hit.caret.page_index, 0);
    assert!((hit.caret.x_pt - (snapshot.pages[0].margin_left_pt + cursor_rect.x0)).abs() < 0.01);
    assert!((hit.caret.y0_pt - snapshot.pages[0].margin_top_pt).abs() < 0.01);
    assert!(
        (hit.caret.y1_pt - hit.caret.y0_pt - f64::from(first_line.metrics.height_pt)).abs() < 0.01
    );
    let hit_view = snapshot.view_for_hit(&hit);
    assert_eq!(hit_view.caret.page_index, 0);
    assert!((hit_view.caret.x_pt - hit.caret.x_pt).abs() < f64::EPSILON);

    let first_fragment = &snapshot.pages[0].layout.fragments[0];
    let fragment_line_index =
        first_fragment.line_range.start + (first_fragment.line_range.len().saturating_sub(1) / 2);
    let fragment_line = &snapshot.paragraphs[0].layout.paragraph.lines[fragment_line_index];
    let line_offset = snapshot.paragraphs[0].layout.paragraph.lines
        [first_fragment.line_range.start..fragment_line_index]
        .iter()
        .map(|line| f64::from(line.metrics.height_pt))
        .sum::<f64>();
    let fragment_line_cursor = snapshot.paragraphs[0]
        .layout
        .cursor_at(fragment_line.source_bytes.start, VisualAffinity::Downstream)
        .unwrap_or_else(|| panic!("fragment line start is not a cursor stop"));
    let fragment_line_cursor_rect = snapshot.paragraphs[0]
        .layout
        .cursor_geometry(fragment_line_cursor, 0.0);
    let fragment_line_hit = snapshot
        .hit_test(
            0,
            snapshot.pages[0].margin_left_pt + fragment_line_cursor_rect.x0,
            snapshot.pages[0].margin_top_pt
                + f64::from(first_fragment.y_offset_pt)
                + line_offset
                + f64::from(fragment_line.metrics.height_pt) / 2.0,
        )
        .unwrap_or_else(|| panic!("fragment line hit did not resolve"));
    assert_eq!(fragment_line_hit.caret.page_index, 0);
    assert!(
        (fragment_line_hit.caret.y0_pt
            - (snapshot.pages[0].margin_top_pt
                + f64::from(first_fragment.y_offset_pt)
                + line_offset))
            .abs()
            < 0.01
    );

    let last_page_index = snapshot.pages.len() - 1;
    let last_page = &snapshot.pages[last_page_index];
    let last_fragment = &last_page.layout.fragments[0];
    let last_line_index = last_fragment.line_range.start;
    let last_line = &snapshot.paragraphs[0].layout.paragraph.lines[last_line_index];
    let last_line_cursor = snapshot.paragraphs[0]
        .layout
        .cursor_at(last_line.source_bytes.start, VisualAffinity::Downstream)
        .unwrap_or_else(|| panic!("last page line start is not a cursor stop"));
    let last_line_cursor_rect = snapshot.paragraphs[0]
        .layout
        .cursor_geometry(last_line_cursor, 0.0);
    let last_page_hit = snapshot
        .hit_test(
            last_page_index,
            last_page.margin_left_pt + last_line_cursor_rect.x0,
            last_page.margin_top_pt
                + f64::from(last_fragment.y_offset_pt + last_line.metrics.height_pt / 2.0),
        )
        .unwrap_or_else(|| panic!("last page hit did not resolve"));
    assert_eq!(last_page_hit.caret.page_index, last_page_index);
    assert!(last_page_hit.caret.y0_pt >= last_page.margin_top_pt);
    assert!(last_page_hit.caret.y1_pt <= last_page.height_pt - last_page.margin_bottom_pt);

    let boundary_cursor = snapshot.paragraphs[0]
        .layout
        .cursor_at(1, VisualAffinity::Downstream)
        .unwrap_or_else(|| panic!("LTR boundary is not a cursor stop"));
    let boundary_rect = snapshot.paragraphs[0]
        .layout
        .cursor_geometry(boundary_cursor, 0.0);
    let boundary_y =
        snapshot.pages[0].margin_top_pt + f64::from(first_line.metrics.height_pt) / 2.0;
    let left_hit = snapshot
        .hit_test(
            0,
            snapshot.pages[0].margin_left_pt + boundary_rect.x0 - 0.01,
            boundary_y,
        )
        .unwrap_or_else(|| panic!("left boundary hit did not resolve"));
    let right_hit = snapshot
        .hit_test(
            0,
            snapshot.pages[0].margin_left_pt + boundary_rect.x0 + 0.01,
            boundary_y,
        )
        .unwrap_or_else(|| panic!("right boundary hit did not resolve"));
    assert_eq!(left_hit.position.offset, 1);
    assert_eq!(left_hit.position.affinity, Affinity::Upstream);
    assert_eq!(right_hit.position.offset, 1);
    assert_eq!(right_hit.position.affinity, Affinity::Downstream);

    let last_fragment = &snapshot.pages[0].layout.fragments[0];
    let last_page_line_index = last_fragment.line_range.end - 1;
    let last_page_line = &snapshot.paragraphs[0].layout.paragraph.lines[last_page_line_index];
    let fragment_preceding_height = snapshot.paragraphs[0].layout.paragraph.lines
        [last_fragment.line_range.start..last_page_line_index]
        .iter()
        .map(|line| line.metrics.height_pt)
        .sum::<f32>();
    let last_line_bottom = snapshot.pages[0].margin_top_pt
        + f64::from(last_fragment.y_offset_pt + fragment_preceding_height)
        + f64::from(last_page_line.metrics.height_pt);
    let bottom_hit = snapshot
        .hit_test(
            0,
            snapshot.pages[0].margin_left_pt + f64::from(last_page_line.advance_pt / 2.0),
            last_line_bottom - 1.0,
        )
        .unwrap_or_else(|| panic!("page-end line hit did not resolve"));
    assert_eq!(bottom_hit.position.paragraph_id, snapshot.paragraphs[0].id);
    assert!(
        (last_page_line.source_bytes.start..=last_page_line.consumed_bytes.end)
            .contains(&bottom_hit.position.offset)
    );

    let selection = Selection {
        anchor: Pos {
            story: StoryId::Body,
            paragraph_id: snapshot.paragraphs[0].id.clone(),
            offset: 0,
            affinity: Affinity::Downstream,
        },
        focus: Pos {
            story: StoryId::Body,
            paragraph_id: snapshot.paragraphs[0].id.clone(),
            offset: text.len(),
            affinity: Affinity::Upstream,
        },
    };
    let selected = snapshot
        .selection_geometry(&selection)
        .unwrap_or_else(|| panic!("cross-page selection geometry failed"));
    assert!(selected.iter().any(|rect| rect.page_index == 0));
    assert!(
        selected
            .iter()
            .any(|rect| rect.page_index + 1 == snapshot.pages.len())
    );
    assert!(selected.iter().all(|rect| rect.x1_pt > rect.x0_pt));
    let first_page_rects = selected
        .iter()
        .filter(|rect| rect.page_index == 0)
        .collect::<Vec<_>>();
    let min_first_page_y = first_page_rects
        .iter()
        .map(|rect| rect.y0_pt)
        .fold(f64::INFINITY, f64::min);
    let max_first_page_y = first_page_rects
        .iter()
        .map(|rect| rect.y0_pt)
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(max_first_page_y > min_first_page_y);
}

#[test]
fn long_paragraph_selection_uses_page_local_line_positions() {
    let mut document = Document::blank();
    let text = "a\n".repeat(20_000);
    let Block::Paragraph(paragraph) = std::sync::Arc::make_mut(&mut document.body[0]) else {
        panic!("blank document should start with a paragraph");
    };
    paragraph.inlines = vec![text_flow(Run {
        text: text.clone(),
        language: None,
        props: BTreeMap::new(),
    })];

    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 0, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"));
    let paragraph = &snapshot.paragraphs[0];
    let line_index = paragraph.layout.paragraph.lines.len() - 20;
    let line = &paragraph.layout.paragraph.lines[line_index];
    let page_index = snapshot
        .pages
        .iter()
        .position(|page| {
            page.layout.fragments.iter().any(|fragment| {
                fragment.paragraph_id == paragraph.id && fragment.line_range.contains(&line_index)
            })
        })
        .unwrap_or_else(|| panic!("late paragraph line has no page"));
    let position = Pos {
        story: StoryId::Body,
        paragraph_id: paragraph.id.clone(),
        offset: line.source_bytes.start,
        affinity: Affinity::Downstream,
    };
    let caret = snapshot
        .caret_geometry(&position, VisualAffinity::Downstream)
        .unwrap_or_else(|| panic!("late paragraph caret geometry failed"));
    assert_eq!(caret.page_index, page_index);
    let selection = Selection {
        anchor: position.clone(),
        focus: Pos {
            offset: line.consumed_bytes.end,
            affinity: Affinity::Upstream,
            ..position
        },
    };
    let selected = snapshot
        .selection_geometry(&selection)
        .unwrap_or_else(|| panic!("late paragraph selection geometry failed"));
    let rect = selected
        .iter()
        .find(|rect| rect.page_index == page_index)
        .unwrap_or_else(|| panic!("late paragraph selection has no page-local rect"));

    assert!((rect.y0_pt - caret.y0_pt).abs() < 0.000_001);
    assert!((rect.y1_pt - caret.y1_pt).abs() < 0.000_001);
}

#[test]
fn stale_document_or_font_layout_snapshot_is_rejected() {
    let session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("session creation failed: {error}"));
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout_session(&session, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"));

    assert!(snapshot.is_current_for(&session, catalog.generation()));
    assert!(!snapshot.is_current_for(&session, catalog.generation().saturating_add(1)));

    let mut edited = session;
    edited
        .run(Command::InsertText("changed".to_owned()))
        .unwrap_or_else(|error| panic!("document edit failed: {error}"));
    assert!(!snapshot.is_current_for(&edited, catalog.generation()));
}

#[test]
fn layout_errors_reject_the_entire_document_and_leave_the_service_reusable() {
    let mut invalid_model = Document::blank();
    invalid_model.page_sections.clear();
    let mut unknown_break = Document::blank();
    unknown_break.body.push(
        Block::ExplicitBreak(ExplicitBreak {
            kind: "column".to_owned(),
        })
        .into(),
    );
    let mut opaque_block = Document::blank();
    opaque_block.body.push(
        Block::Opaque(OpaqueNode {
            raw: serde_json::json!({"type": "future_block", "content": "preserved"}),
        })
        .into(),
    );
    let mut unknown_empty_mark = Document::blank();
    let Block::Paragraph(empty) = std::sync::Arc::make_mut(&mut unknown_empty_mark.body[0]) else {
        unreachable!();
    };
    empty
        .mark_style
        .insert("futureMetric".to_owned(), serde_json::json!(true));
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();

    for (document, expected_prefix) in [
        (invalid_model, "layout.invalid_document:"),
        (unknown_break, "layout.invalid_document:"),
        (opaque_block, "layout.unsupported_content"),
        (unknown_empty_mark, "layout.invalid_document:"),
    ] {
        let Err(error) = service.layout(&document, 7, &mut catalog, &ShapingStyle::new(1200))
        else {
            panic!("unsupported input must not publish a partial snapshot");
        };
        assert!(error.to_string().starts_with(expected_prefix));
        let valid = service
            .layout(
                &Document::blank(),
                8,
                &mut catalog,
                &ShapingStyle::new(1200),
            )
            .unwrap_or_else(|error| panic!("service failed after rejected input: {error}"));
        assert_eq!(valid.document_generation, 8);
        assert_eq!(valid.paragraphs.len(), 1);
        assert_eq!(valid.pages.len(), 1);
    }
}

#[test]
fn block_environment_titles_and_children_share_document_layout_and_hit_testing() {
    let mut document = Document::blank();
    let title = paragraph("Section title");
    let title_id = title.id.clone();
    let environment_id = NodeId::generate();
    let child = paragraph("nested body");
    let child_id = child.id.clone();
    document.body = vec![
        Block::Environment(BlockEnvironment {
            id: environment_id.clone(),
            kind: BlockEnvironmentKind::Section,
            definition_id: None,
            props: BTreeMap::new(),
            alignment: None,
            title: Some(title),
            children: vec![Block::Paragraph(child).into()],
        })
        .into(),
    ];
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("environment layout failed: {error}"));

    assert_eq!(snapshot.paragraphs.len(), 2);
    assert_eq!(
        snapshot.paragraph_by_id(&title_id).map(|p| &p.story),
        Some(&StoryId::EnvironmentTitle(environment_id.clone()))
    );
    assert_eq!(
        snapshot
            .paragraph_by_id(&child_id)
            .map(|p| p.container.environment_ids()),
        Some(vec![environment_id.clone()])
    );
    assert_eq!(snapshot.environment_ranges.len(), 1);
    assert_eq!(
        snapshot.environment_ranges[0].environment_id,
        environment_id
    );
    assert_eq!(snapshot.environment_ranges[0].page_index, 0);
    assert!(snapshot.environment_ranges[0].y1_pt > snapshot.environment_ranges[0].y0_pt);
    let title_y = f64::from(snapshot.pages[0].layout.fragments[0].y_offset_pt);
    let Some(title_hit) = snapshot.hit_test(
        0,
        snapshot.pages[0].margin_left_pt + 1.0,
        snapshot.pages[0].margin_top_pt + title_y + 1.0,
    ) else {
        panic!("laid-out environment title should be hittable");
    };
    assert_eq!(
        title_hit.position.story,
        StoryId::EnvironmentTitle(environment_id)
    );
}

#[test]
fn section_and_cell_alignment_inherit_to_paragraphs_but_explicit_style_wins() {
    let title = paragraph("section title");
    let title_id = title.id.clone();
    let mut body = paragraph("body override");
    body.layout = Some(ParagraphLayoutOverrides {
        alignment: Some(BlockAlignment::Left),
        ..ParagraphLayoutOverrides::default()
    });
    let body_id = body.id.clone();
    let section = BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        alignment: Some(BlockAlignment::Right),
        title: Some(title),
        children: vec![Block::Paragraph(body).into()],
    };
    let mut document = Document::blank();
    document.body = vec![Block::Environment(section).into()];
    let snapshot = layout_document(&document);
    let title_x = first_paragraph_glyph_x(
        snapshot
            .paragraph_by_id(&title_id)
            .unwrap_or_else(|| panic!("missing title paragraph layout")),
    );
    let body_x = first_paragraph_glyph_x(
        snapshot
            .paragraph_by_id(&body_id)
            .unwrap_or_else(|| panic!("missing body paragraph layout")),
    );
    assert!(
        title_x > body_x + 20.0,
        "Section alignment applies to its title and explicit paragraph alignment wins: title={title_x}, body={body_x}"
    );

    let inherited_cell = TableCell {
        id: NodeId::generate(),
        alignment: Some(BlockAlignment::Right),
        blocks: vec![Block::Paragraph(paragraph("cell right")).into()],
    };
    let explicit_cell = TableCell {
        id: NodeId::generate(),
        alignment: Some(BlockAlignment::Right),
        blocks: vec![
            Block::Paragraph({
                let mut paragraph = paragraph("cell left");
                paragraph.layout = Some(ParagraphLayoutOverrides {
                    alignment: Some(BlockAlignment::Left),
                    ..ParagraphLayoutOverrides::default()
                });
                paragraph
            })
            .into(),
        ],
    };
    let inherited_id = match &*inherited_cell.blocks[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let explicit_id = match &*explicit_cell.blocks[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![
        Block::Table(Table {
            alignment_ranges: Vec::new(),
            id: NodeId::generate(),
            rows: vec![TableRow {
                id: NodeId::generate(),
                cells: vec![inherited_cell, explicit_cell],
            }],
        })
        .into(),
    ];
    let snapshot = layout_document(&document);
    let inherited_x = first_paragraph_glyph_x(
        snapshot
            .paragraph_by_id(&inherited_id)
            .unwrap_or_else(|| panic!("missing inherited paragraph layout")),
    );
    let explicit_x = first_paragraph_glyph_x(
        snapshot
            .paragraph_by_id(&explicit_id)
            .unwrap_or_else(|| panic!("missing explicit paragraph layout")),
    );
    assert!(
        inherited_x > explicit_x + 20.0,
        "cell alignment applies unless paragraph has an explicit override: inherited={inherited_x}, explicit={explicit_x}"
    );
}

#[test]
fn centered_overwide_table_keeps_its_historic_left_edge() {
    assert_eq!(super::produce::table_horizontal_offset_pt(80.0, 100.0), 0.0);
    assert_eq!(
        caret_layout::block_alignment_offset_pt(80.0, 100.0, BlockAlignment::AlignmentPoints),
        -10.0,
        "display math retains signed centered overflow placement"
    );
}

#[test]
fn cached_paragraph_shaping_is_invalidated_when_section_alignment_changes() {
    let first = paragraph("first section line");
    let first_id = first.id.clone();
    let second = paragraph("second section line");
    let second_id = second.id.clone();
    let environment = BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        alignment: Some(BlockAlignment::Right),
        title: None,
        children: vec![
            Block::Paragraph(first).into(),
            Block::Paragraph(second).into(),
        ],
    };
    let mut document = Document::blank();
    document.body = vec![Block::Environment(environment).into()];
    let mut session = Session::new(document)
        .unwrap_or_else(|error| panic!("valid section session should build: {error}"));
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let base_style = ShapingStyle::new(1200);
    let previous = service
        .layout_session(&session, &mut catalog, &base_style)
        .unwrap_or_else(|error| panic!("initial section layout should succeed: {error}"));
    let position = Pos {
        story: StoryId::Body,
        paragraph_id: first_id.clone(),
        offset: 0,
        affinity: Affinity::Downstream,
    };
    session
        .run(Command::SetSelection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        })))
        .unwrap_or_else(|error| panic!("paragraph selection should succeed: {error}"));
    session
        .run(Command::SetAlignment(BlockAlignment::Left))
        .unwrap_or_else(|error| panic!("Section alignment change should succeed: {error}"));
    let snapshot = service
        .layout_session_reusing(&session, &previous, &first_id, &mut catalog, &base_style)
        .unwrap_or_else(|error| panic!("section relayout should succeed: {error}"));

    assert!(
        !std::sync::Arc::ptr_eq(
            &laid_out_paragraph(&previous, &second_id).layout,
            &laid_out_paragraph(&snapshot, &second_id).layout,
        ),
        "unchanged child paragraph must be reshaped when inherited alignment changes"
    );
    assert!(
        first_paragraph_glyph_x(laid_out_paragraph(&previous, &second_id))
            > first_paragraph_glyph_x(laid_out_paragraph(&snapshot, &second_id)) + 20.0,
        "inherited alignment should move the reused child's first glyph"
    );
}

fn first_paragraph_glyph_x(paragraph: &super::LaidOutParagraph) -> f32 {
    paragraph
        .layout
        .layout
        .lines()
        .next()
        .and_then(|line| {
            line.items().find_map(|item| match item {
                caret_layout::PositionedGlyphLayoutItem::GlyphRun(run) => {
                    run.positioned_glyphs().next().map(|glyph| glyph.x)
                }
                caret_layout::PositionedGlyphLayoutItem::InlineBox(_) => None,
            })
        })
        .unwrap_or_else(|| panic!("paragraph has no positioned glyph"))
}

#[test]
fn body_selection_geometry_skips_environment_title_stories() {
    let mut document = Document::blank();
    let before = paragraph("before");
    let before_id = before.id.clone();
    let title = paragraph("title");
    let environment_id = NodeId::generate();
    let child = paragraph("inside");
    let after = paragraph("after");
    let after_id = after.id.clone();
    document.body = vec![
        Block::Paragraph(before).into(),
        Block::Environment(BlockEnvironment {
            id: environment_id.clone(),
            kind: BlockEnvironmentKind::Section,
            definition_id: None,
            props: BTreeMap::new(),
            alignment: None,
            title: Some(title),
            children: vec![Block::Paragraph(child).into()],
        })
        .into(),
        Block::Paragraph(after).into(),
    ];
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("environment layout failed: {error}"));

    let rectangles = snapshot
        .selection_geometry(&Selection {
            anchor: Pos {
                story: StoryId::Body,
                paragraph_id: before_id,
                offset: 0,
                affinity: Affinity::Downstream,
            },
            focus: Pos {
                story: StoryId::Body,
                paragraph_id: after_id,
                offset: "after".len(),
                affinity: Affinity::Downstream,
            },
        })
        .unwrap_or_else(|| panic!("body selection across the environment was rejected"));

    assert_eq!(rectangles.len(), 3);
    let title_paragraph = snapshot
        .paragraph_by_id(
            snapshot
                .paragraphs
                .iter()
                .find(|paragraph| {
                    paragraph.story == StoryId::EnvironmentTitle(environment_id.clone())
                })
                .map(|paragraph| &paragraph.id)
                .unwrap_or_else(|| panic!("environment title layout is missing")),
        )
        .unwrap_or_else(|| panic!("environment title lookup failed"));
    let title_fragment = snapshot.pages[0]
        .layout
        .fragments
        .iter()
        .find(|fragment| fragment.paragraph_id == title_paragraph.id)
        .unwrap_or_else(|| panic!("environment title fragment is missing"));
    let title_y = snapshot.pages[0].margin_top_pt + f64::from(title_fragment.y_offset_pt);
    assert!(
        !rectangles
            .iter()
            .any(|rectangle| { rectangle.y0_pt <= title_y && title_y < rectangle.y1_pt })
    );
}

#[test]
fn structural_selection_geometry_combines_text_environment_and_math_hosts() {
    let before = paragraph("before");
    let before_id = before.id.clone();
    let after = paragraph("after");
    let after_id = after.id.clone();
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        Block::Equation(Equation {
            id: math_id.clone(),
            math_tree: empty_math_tree(),
        })
        .into(),
        Block::Paragraph(after).into(),
    ];
    let snapshot = layout_document(&document);

    // 跨 Paragraph -> Equation -> Paragraph 的结构范围：两侧文字加公式对象整栏矩形。
    let rectangles = snapshot
        .structure_selection_rectangles(
            &Pos {
                story: StoryId::Body,
                paragraph_id: before_id.clone(),
                offset: 0,
                affinity: Affinity::Downstream,
            },
            &Pos {
                story: StoryId::Body,
                paragraph_id: after_id.clone(),
                offset: "after".len(),
                affinity: Affinity::Upstream,
            },
            &[],
            std::slice::from_ref(&math_id),
        )
        .unwrap_or_else(|| panic!("cross-host structural selection geometry failed"));
    let math_fragment = snapshot
        .pages
        .iter()
        .enumerate()
        .find_map(|(page_index, page)| {
            page.layout
                .math_fragments
                .iter()
                .find(|fragment| fragment.math_id == math_id)
                .map(|fragment| (page_index, page, fragment))
        })
        .unwrap_or_else(|| panic!("equation fragment is missing"));
    let (math_page_index, math_page, math_fragment) = math_fragment;
    // 两侧端点段落各一个文字矩形，公式宿主自身不产生文字矩形。
    assert_eq!(rectangles.len(), 3);
    let math_rectangles = rectangles
        .iter()
        .filter(|rectangle| {
            rectangle.page_index == math_page_index
                && (rectangle.x0_pt - math_page.margin_left_pt).abs() < 1e-9
                && (rectangle.x1_pt - (math_page.width_pt - math_page.margin_right_pt)).abs() < 1e-9
        })
        .collect::<Vec<_>>();
    assert_eq!(math_rectangles.len(), 1);
    let math_rect = math_rectangles[0];
    let expected_y0 = math_page.margin_top_pt + f64::from(math_fragment.y_offset_pt);
    assert!((math_rect.y0_pt - expected_y0).abs() < 1e-9);

    // 选中整个块环境时正文文字被排除，只保留环境范围。
    let section_id = NodeId::generate();
    let title = paragraph("title");
    let title_id = title.id.clone();
    let child = paragraph("inside");
    let child_id = child.id.clone();
    let mut environment_document = Document::blank();
    environment_document.body = vec![
        Block::Environment(BlockEnvironment {
            id: section_id.clone(),
            kind: BlockEnvironmentKind::Section,
            definition_id: None,
            props: BTreeMap::new(),
            alignment: None,
            title: Some(title),
            children: vec![Block::Paragraph(child).into()],
        })
        .into(),
    ];
    let environment_snapshot = layout_document(&environment_document);
    let rectangles = environment_snapshot
        .structure_selection_rectangles(
            &Pos {
                story: StoryId::EnvironmentTitle(section_id.clone()),
                paragraph_id: title_id,
                offset: 0,
                affinity: Affinity::Downstream,
            },
            &Pos {
                story: StoryId::Body,
                paragraph_id: child_id,
                offset: "inside".len(),
                affinity: Affinity::Upstream,
            },
            std::slice::from_ref(&section_id),
            &[],
        )
        .unwrap_or_else(|| panic!("whole environment selection geometry failed"));
    assert_eq!(
        rectangles.len(),
        environment_snapshot.environment_ranges.len()
    );
    assert!(
        rectangles
            .iter()
            .all(|rectangle| rectangle.x1_pt > rectangle.x0_pt && rectangle.y1_pt > rectangle.y0_pt)
    );
}

#[test]
fn structural_selection_geometry_rejects_math_hosts_missing_from_the_snapshot() {
    let before = paragraph("before");
    let before_id = before.id.clone();
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(before).into()];
    let snapshot = layout_document(&document);

    // 旧快照不知道新选中的公式宿主：整体拒绝，而不是返回半截选区。
    assert!(
        snapshot
            .structure_selection_rectangles(
                &Pos {
                    story: StoryId::Body,
                    paragraph_id: before_id.clone(),
                    offset: 0,
                    affinity: Affinity::Downstream,
                },
                &Pos {
                    story: StoryId::Body,
                    paragraph_id: before_id,
                    offset: "before".len(),
                    affinity: Affinity::Upstream,
                },
                &[],
                &[NodeId::generate()],
            )
            .is_none()
    );
    // 端点越界同样拒绝。
    assert!(
        snapshot
            .structure_selection_rectangles(
                &Pos {
                    story: StoryId::Body,
                    paragraph_id: snapshot.paragraphs[0].id.clone(),
                    offset: "before".len() + 1,
                    affinity: Affinity::Downstream,
                },
                &Pos {
                    story: StoryId::Body,
                    paragraph_id: snapshot.paragraphs[0].id.clone(),
                    offset: "before".len(),
                    affinity: Affinity::Upstream,
                },
                &[],
                &[],
            )
            .is_none()
    );
}

#[test]
fn math_block_geometry_uses_the_same_full_width_page_rect_for_selection_and_highlight() {
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: math_id.clone(),
            math_tree: empty_math_tree(),
        })
        .into(),
    );
    let snapshot = layout_document(&document);
    let (page_index, page, fragment) = snapshot
        .pages
        .iter()
        .enumerate()
        .find_map(|(page_index, page)| {
            page.layout
                .math_fragments
                .iter()
                .find(|fragment| fragment.math_id == math_id)
                .map(|fragment| (page_index, page, fragment))
        })
        .unwrap_or_else(|| panic!("equation fragment is missing"));

    let rectangles = snapshot
        .atomic_block_geometry(std::slice::from_ref(&math_id))
        .unwrap_or_else(|| panic!("selected equation geometry is missing"));
    assert_eq!(rectangles.len(), 1);
    let rectangle = rectangles[0];
    assert_eq!(rectangle.page_index, page_index);
    assert_eq!(rectangle.x0_pt, page.margin_left_pt);
    assert_eq!(rectangle.x1_pt, page.width_pt - page.margin_right_pt);
    assert_eq!(
        rectangle.y0_pt,
        (page.margin_top_pt + f64::from(fragment.y_offset_pt)).clamp(0.0, page.height_pt)
    );
    assert!(rectangle.y1_pt <= page.height_pt);
    assert!(rectangle.y1_pt > rectangle.y0_pt);

    assert_eq!(snapshot.atomic_block_geometry(&[]), Some(Vec::new()));
    assert!(
        snapshot
            .atomic_block_geometry(&[NodeId::generate()])
            .is_none()
    );
}

#[test]
fn empty_equation_and_align_keep_positive_math_block_geometry() {
    let equation_id = NodeId::generate();
    let align_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree: empty_math_tree(),
        })
        .into(),
        Block::Align(Align {
            id: align_id.clone(),
            rows: vec![MathAlignRow {
                id: NodeId::generate(),
                cells: vec![empty_math_tree()],
            }],
        })
        .into(),
    ];
    let snapshot = layout_document(&document);

    for block_id in [&equation_id, &align_id] {
        let (page_index, page, fragment) = snapshot
            .pages
            .iter()
            .enumerate()
            .find_map(|(page_index, page)| {
                page.layout
                    .math_fragments
                    .iter()
                    .find(|fragment| &fragment.math_id == block_id)
                    .map(|fragment| (page_index, page, fragment))
            })
            .unwrap_or_else(|| panic!("empty math host should still produce a page fragment"));
        // 空公式内容的 MathLayout ascent/descent 可能为零，但宿主行框由正文行网格或
        // Align 的宿主行网格撑开，因此不产生零高度片段。
        assert!(
            fragment.height_pt > 0.0,
            "empty math host must not collapse into a zero-height fragment"
        );
        let rectangles = snapshot
            .atomic_block_geometry(std::slice::from_ref(block_id))
            .unwrap_or_else(|| panic!("empty math host geometry must not look stale"));
        assert_eq!(rectangles.len(), 1);
        let rectangle = rectangles[0];
        assert_eq!(rectangle.page_index, page_index);
        assert_eq!(rectangle.x0_pt, page.margin_left_pt);
        assert_eq!(rectangle.x1_pt, page.width_pt - page.margin_right_pt);
        assert!(rectangle.y1_pt > rectangle.y0_pt);
    }
}

#[test]
fn unavailable_font_catalog_keeps_its_layout_error_category() {
    let error = DocumentLayoutError::from(FontCatalogError::Empty);
    assert!(
        matches!(&error, DocumentLayoutError::FontCatalog(detail) if detail == "layout.font_catalog_empty")
    );
    assert_eq!(
        error.to_string(),
        "layout.font_catalog: layout.font_catalog_empty"
    );
}

#[test]
fn empty_and_nonempty_paragraphs_share_the_same_line_grid() {
    let empty = Paragraph::empty(NodeId::generate());
    let text = paragraph("中文正文");
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(empty.clone()).into(),
        Block::Paragraph(text.clone()).into(),
    ];

    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"));
    let empty_layout = snapshot
        .paragraph_by_id(&empty.id)
        .unwrap_or_else(|| panic!("empty paragraph is missing"));
    let text_layout = snapshot
        .paragraph_by_id(&text.id)
        .unwrap_or_else(|| panic!("text paragraph is missing"));
    let empty_line = &empty_layout.layout.paragraph.lines[0];
    let text_line = &text_layout.layout.paragraph.lines[0];

    assert!((empty_line.metrics.height_pt - text_line.metrics.height_pt).abs() < 0.01);
    assert!((empty_line.metrics.baseline_pt - text_line.metrics.baseline_pt).abs() < 0.01);
    let empty_y = single_line_y_offset(&snapshot, &empty.id);
    let text_y = single_line_y_offset(&snapshot, &text.id);
    assert!((text_y - empty_y - empty_line.metrics.height_pt - 8.0).abs() < 0.01);
}

#[test]
fn line_grid_stays_stable_across_language_and_soft_wrapped_lines() {
    let mut wrapped = paragraph("Latin first 中文 second line");
    wrapped.language = Some("zh-Hans".to_owned());
    wrapped.inlines = vec![
        text_flow(Run {
            text: "Latin first".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }),
        ParagraphContent::SoftBreak(SoftBreak::default()),
        text_flow(Run {
            text: "中文 second line".to_owned(),
            language: Some("zh-Hans".to_owned()),
            props: BTreeMap::new(),
        }),
    ];
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(wrapped.clone()).into()];

    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"));
    let laid_out = snapshot
        .paragraph_by_id(&wrapped.id)
        .unwrap_or_else(|| panic!("paragraph is missing"));
    let lines = &laid_out.layout.paragraph.lines;
    assert!(lines.len() >= 2);
    let first = &lines[0].metrics;
    assert!(lines.iter().all(|line| {
        (line.metrics.height_pt - first.height_pt).abs() < 0.01
            && (line.metrics.baseline_pt - first.baseline_pt).abs() < 0.01
    }));
}

#[test]
fn page_hit_testing_rejects_nonfinite_and_outside_coordinates() {
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph("a")).into()];
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 0, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"));
    let page = &snapshot.pages[0];
    for (x, y) in [
        (f64::NAN, 0.0),
        (0.0, f64::INFINITY),
        (-1.0, 0.0),
        (0.0, -1.0),
        (page.width_pt + 1.0, 0.0),
        (0.0, page.height_pt + 1.0),
    ] {
        assert!(snapshot.hit_test(0, x, y).is_none());
    }
    assert!(snapshot.hit_test(1, 0.0, 0.0).is_none());
    for (x, y, offset) in [
        (0.0, 0.0, 0),
        (0.0, page.height_pt, 0),
        (page.width_pt, 0.0, 1),
        (page.width_pt, page.height_pt, 1),
    ] {
        let hit = snapshot
            .hit_test(0, x, y)
            .unwrap_or_else(|| panic!("page edge should select nearest text"));
        assert_eq!(hit.position.offset, offset);
        assert_eq!(hit.caret.y0_pt, page.margin_top_pt);
    }
}

#[test]
fn reversed_cross_paragraph_selection_and_invalid_utf8_positions_are_handled() {
    let mut document = Document::blank();
    document.body = ["outside-before", "e\u{301}", "中", "outside-after"]
        .into_iter()
        .map(|text| std::sync::Arc::new(Block::Paragraph(paragraph(text))))
        .collect();
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 0, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"));
    let start = Pos {
        story: StoryId::Body,
        paragraph_id: snapshot.paragraphs[1].id.clone(),
        offset: 0,
        affinity: Affinity::Downstream,
    };
    let end = Pos {
        paragraph_id: snapshot.paragraphs[2].id.clone(),
        offset: "中".len(),
        affinity: Affinity::Upstream,
        ..start.clone()
    };
    let forward = snapshot
        .selection_geometry(&Selection {
            anchor: start.clone(),
            focus: end.clone(),
        })
        .unwrap_or_else(|| panic!("cross-paragraph selection rejected"));
    let reversed = snapshot
        .selection_geometry(&Selection {
            anchor: end.clone(),
            focus: start.clone(),
        })
        .unwrap_or_else(|| panic!("reversed selection rejected"));
    assert_eq!(forward, reversed);
    assert_eq!(forward.len(), 2);
    assert!(forward[0].y0_pt < forward[1].y0_pt);
    assert!(forward.iter().all(|rect| rect.x1_pt > rect.x0_pt));

    for invalid in [
        Pos {
            offset: 2,
            ..start.clone()
        },
        Pos {
            offset: 4,
            ..start.clone()
        },
        Pos {
            paragraph_id: NodeId::generate(),
            ..start.clone()
        },
        Pos {
            story: StoryId::EnvironmentTitle(NodeId::generate()),
            ..start.clone()
        },
    ] {
        assert!(
            snapshot
                .caret_geometry(&invalid, VisualAffinity::Downstream)
                .is_none()
        );
        assert!(
            snapshot
                .selection_geometry(&Selection {
                    anchor: invalid,
                    focus: end.clone(),
                })
                .is_none()
        );
    }
    assert!(
        snapshot
            .caret_geometry(
                &Pos {
                    offset: 1,
                    ..start.clone()
                },
                VisualAffinity::Downstream
            )
            .is_none()
    );
    assert_eq!(
        snapshot.selection_geometry(&Selection {
            anchor: start.clone(),
            focus: start
        }),
        Some(Vec::new())
    );
}

#[test]
fn soft_break_is_selected_logically_without_a_trailing_highlight_block() {
    let mut document = Document::blank();
    let Block::Paragraph(paragraph) = std::sync::Arc::make_mut(&mut document.body[0]) else {
        unreachable!();
    };
    paragraph.inlines = vec![
        text_flow(Run {
            text: "你好".to_owned(),
            language: Some("zh".to_owned()),
            props: BTreeMap::new(),
        }),
        ParagraphContent::SoftBreak(SoftBreak::default()),
        text_flow(Run {
            text: "你好".to_owned(),
            language: Some("zh".to_owned()),
            props: BTreeMap::new(),
        }),
    ];
    let paragraph_id = paragraph.id.clone();
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 0, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"));
    let start = Pos {
        story: StoryId::Body,
        paragraph_id,
        offset: 0,
        affinity: Affinity::Downstream,
    };
    let text_end = Pos {
        offset: "你好".len(),
        affinity: Affinity::Upstream,
        ..start.clone()
    };
    let break_end = Pos {
        offset: "你好\n".len(),
        ..text_end.clone()
    };
    let text_rectangles = snapshot
        .selection_geometry(&Selection {
            anchor: start.clone(),
            focus: text_end,
        })
        .unwrap_or_else(|| panic!("text selection geometry failed"));
    let break_rectangles = snapshot
        .selection_geometry(&Selection {
            anchor: start,
            focus: break_end,
        })
        .unwrap_or_else(|| panic!("soft-break selection geometry failed"));
    assert_eq!(break_rectangles, text_rectangles);
}

#[test]
fn explicit_breaks_keep_empty_pages_without_inventing_text_hit_targets() {
    let first = paragraph("a");
    let last = paragraph("b");
    let first_id = first.id.clone();
    let last_id = last.id.clone();
    let page_break = || Block::ExplicitBreak(ExplicitBreak::default());
    let mut document = Document::blank();
    document.body = vec![
        page_break().into(),
        Block::Paragraph(first).into(),
        page_break().into(),
        page_break().into(),
        Block::Paragraph(last).into(),
        page_break().into(),
    ];
    let mut service = DocumentLayoutService::new();
    let mut catalog = test_system_font_catalog();
    let snapshot = service
        .layout(&document, 0, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"));
    assert_eq!(snapshot.pages.len(), 5);
    for page in [0, 2, 4] {
        assert!(snapshot.pages[page].layout.fragments.is_empty());
        assert!(snapshot.hit_test(page, 100.0, 100.0).is_none());
    }
    for (id, expected_page) in [(first_id, 1), (last_id, 3)] {
        let caret = snapshot
            .caret_geometry(
                &Pos {
                    story: StoryId::Body,
                    paragraph_id: id.clone(),
                    offset: 0,
                    affinity: Affinity::Downstream,
                },
                VisualAffinity::Downstream,
            )
            .unwrap_or_else(|| panic!("text after page break has no caret"));
        assert_eq!(caret.page_index, expected_page);
        let hit = snapshot
            .hit_test(expected_page, caret.x_pt, caret.y0_pt)
            .unwrap_or_else(|| panic!("text page has no hit target"));
        assert_eq!(hit.position.paragraph_id, id);
        assert_eq!(hit.position.offset, 0);
    }
}

#[test]
fn empty_formula_projections_keep_host_geometry_without_placeholder_rectangles() {
    let mut inline = inline_math("x");
    let ParagraphContent::Math(inline_math) = &mut inline else {
        panic!("expected inline math")
    };
    inline_math.math_tree.root.content.clear();
    let inline_id = inline_math.id.clone();
    let inline_scope = inline_math.math_tree.root.id.clone();
    let mut paragraph = paragraph("");
    paragraph.inlines = vec![inline];
    let paragraph_id = paragraph.id.clone();

    let caret_math::ParsedMath::Tree(mut tree) =
        caret_math::parse("x", caret_math::MathInputKind::Equation)
            .unwrap_or_else(|error| panic!("equation should parse: {error}"))
    else {
        panic!("expected tree")
    };
    tree.root.content.clear();
    let equation_scope = tree.root.id.clone();
    let equation_id = NodeId::generate();
    let caret_math::ParsedMath::Align(mut align) = caret_math::parse(
        r"\begin{aligned}x&y\\z&w\end{aligned}",
        caret_math::MathInputKind::Align,
    )
    .unwrap_or_else(|error| panic!("align should parse: {error}")) else {
        panic!("expected align")
    };
    let align_id = align.id.clone();
    for row in &mut align.rows {
        for cell in &mut row.cells {
            cell.root.content.clear();
        }
    }
    let placeholder_id = NodeId::generate();
    align.rows[0].cells[0].root.content = vec![caret_doc::MathContent::Math(caret_doc::MathNode {
        id: placeholder_id,
        kind: caret_doc::MathNodeKind::Placeholder,
        text: None,
        attributes: BTreeMap::new(),
        children: Vec::new(),
    })];
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph).into(),
        Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree: tree,
        })
        .into(),
        Block::Align(align.clone()).into(),
    ];
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("layout: {error}"));
    let inline_host = snapshot
        .math_host(&inline_id)
        .unwrap_or_else(|| panic!("missing inline host"));
    assert_eq!(
        inline_host.target,
        MathEditTarget::Inline {
            paragraph_id: paragraph_id.clone(),
            math_id: inline_id.clone()
        }
    );
    assert_eq!(
        inline_host.scopes[&inline_scope].host,
        MathPositionHost::InlineMath {
            owner_id: inline_id.clone()
        }
    );
    let equation_host = snapshot
        .math_host(&equation_id)
        .unwrap_or_else(|| panic!("missing equation host"));
    assert_eq!(
        equation_host.target,
        MathEditTarget::Block {
            block_id: equation_id.clone(),
            align: false
        }
    );
    assert_eq!(
        equation_host.scopes[&equation_scope].host,
        MathPositionHost::Equation {
            owner_id: equation_id.clone()
        }
    );
    let align_host = snapshot
        .math_host(&align_id)
        .unwrap_or_else(|| panic!("missing align host"));
    assert_eq!(
        align_host.target,
        MathEditTarget::Block {
            block_id: align_id.clone(),
            align: true
        }
    );
    for (row_index, row) in align.rows.iter().enumerate() {
        for (cell_index, cell) in row.cells.iter().enumerate() {
            let host = &align_host.scopes[&cell.root.id];
            assert_eq!(
                host.host,
                MathPositionHost::AlignCell {
                    row_id: row.id.clone(),
                    cell_id: cell.root.id.clone()
                }
            );
            assert_eq!(host.align_cell, Some((row_index, cell_index)));
        }
    }
    for id in [&inline_id, &equation_id, &align_id] {
        let projection = snapshot
            .math_page_projections()
            .iter()
            .find(|projection| &projection.math_id == id)
            .unwrap_or_else(|| panic!("missing page projection"));
        let (layout, sidecars) = snapshot
            .math_projection_items(projection)
            .unwrap_or_else(|| panic!("missing formula"));
        assert!(sidecars.is_empty());
        let shapes = snapshot
            .page_glyphs(projection.page_index)
            .unwrap_or_else(|error| panic!("glyphs: {error}"));
        let slots: Vec<_> = layout
            .nodes
            .iter()
            .filter(|node| node.is_flow && node.width > 0.0 && node.height > 0.0)
            .collect();
        assert_eq!(slots.len(), if id == &align_id { 4 } else { 1 });
        for slot in slots {
            assert!(
                !shapes
                    .shapes
                    .iter()
                    .any(|shape| shape.kind == crate::PageMathShapeKind::Rectangle)
            );
            // 空 InlineMath 的命中区是公式 caret 居中的插入槽；显示公式仍以节点盒为准。
            let hit_x_pt = if id == &inline_id {
                projection.object_x_pt + slot.x
            } else {
                projection.object_x_pt + slot.x + slot.width / 2.0
            };
            let hit = snapshot
                .hit_test_math_structure(
                    projection.page_index,
                    hit_x_pt,
                    projection.baseline_y_pt + slot.y + slot.height / 2.0,
                )
                .unwrap_or_else(|| panic!("empty host slot should remain hittable: {id}"));
            assert_eq!(hit.position.offset, 0);
            assert!(hit.caret.y1_pt > hit.caret.y0_pt);
            let host = snapshot
                .math_host(id)
                .unwrap_or_else(|| panic!("missing math host: {id}"));
            assert_eq!(hit.position.host, host.scopes[&slot.scope_id].host);
        }
    }
}

#[test]
fn clipped_multiline_inline_math_publishes_only_visible_geometry() {
    let mut first = inline_math(r"\sqrt{x}");
    let ParagraphContent::Math(math) = &mut first else {
        panic!("expected inline math")
    };
    let caret_doc::MathContent::Math(radical) = &mut math.math_tree.root.content[0] else {
        panic!("expected radical")
    };
    radical.children[1].content = vec![caret_doc::MathContent::Text(TextFlow {
        runs: vec![Run {
            text: "first\nsecond".into(),
            language: None,
            props: BTreeMap::new(),
        }],
    })];
    let math_id = math.id.clone();
    let second = inline_math(r"\frac{}{x}");
    let third = inline_math(r"\frac{x}{}");
    let other_ids: Vec<_> = [&second, &third]
        .into_iter()
        .map(|item| match item {
            ParagraphContent::Math(math) => math.id.clone(),
            _ => panic!("expected math"),
        })
        .collect();
    let mut paragraph = paragraph("");
    paragraph.inlines = vec![first, second, third];
    let paragraph_id = paragraph.id.clone();
    let mut document = Document::blank();
    document.global_settings.paragraph_layout.line_spacing =
        caret_doc::ParagraphLineSpacing::Exactly { centipoints: 600 };
    document.body = vec![Block::Paragraph(paragraph).into()];
    let mut catalog = test_system_font_catalog();
    let snapshot = DocumentLayoutService::new()
        .layout(&document, 1, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("layout: {error}"));
    let projection = snapshot
        .math_projection(0, &math_id)
        .unwrap_or_else(|| panic!("missing projection"));
    let [top, bottom] = projection
        .drawing_clip()
        .unwrap_or_else(|| panic!("Exactly must clip"));
    let (layout, sidecars) = snapshot
        .math_projection_items(projection)
        .unwrap_or_else(|| panic!("missing math"));
    let sidecar = sidecars
        .values()
        .next()
        .unwrap_or_else(|| panic!("missing text"));
    assert_eq!(sidecar.layout.layout.lines().count(), 2);
    let anchor = sidecar
        .position_at_offset(0, MathPositionAffinity::Downstream)
        .unwrap_or_else(|| panic!("missing anchor"));
    let focus = sidecar
        .position_at_offset("first\nsecond".len(), MathPositionAffinity::Upstream)
        .unwrap_or_else(|| panic!("missing focus"));
    let target = MathEditTarget::Inline {
        paragraph_id,
        math_id: math_id.clone(),
    };
    let raw = super::items::MathTextItemGeometry {
        object_x_pt: projection.object_x_pt,
        object_baseline_y_pt: projection.baseline_y_pt,
        projection,
        items: &layout.items,
        sidecars,
    };
    let mut outside = false;
    let mut visible = false;
    let mut clipped = 0;
    let mut raw_ranges = Vec::new();
    for offset in [0, 3, 6, 9, 12] {
        let position = sidecar
            .position_at_offset(offset, MathPositionAffinity::Downstream)
            .unwrap_or_else(|| panic!("missing position"));
        if let Some((caret, _)) = super::items::math_text_caret_in_items(
            &raw,
            &target,
            &position,
            VisualAffinity::Downstream,
        ) {
            raw_ranges.push((caret.y0_pt, caret.y1_pt));
            outside |= caret.y0_pt < top || caret.y1_pt > bottom;
            if caret.y1_pt <= top || caret.y0_pt >= bottom {
                clipped += 1;
            }
        }
        let caret = snapshot
            .math_text_caret_geometry(&target, &position, VisualAffinity::Downstream)
            .unwrap_or_else(|| panic!("logical caret must remain publishable at offset {offset}"));
        visible = true;
        assert!(caret.y0_pt >= top && caret.y1_pt <= bottom && caret.y1_pt > caret.y0_pt);
    }
    assert!(
        outside && visible && clipped > 0,
        "fixture must exercise fully clipped carets: clip={top}..{bottom}, raw={raw_ranges:?}"
    );
    let selection = snapshot
        .math_text_selection_geometry(&target, &anchor, &focus)
        .unwrap_or_else(|| panic!("missing selection"));
    let composition = snapshot
        .math_text_composition_geometry(&target, &anchor, &focus)
        .unwrap_or_else(|| panic!("missing composition"));
    assert!(!selection.is_empty());
    assert!(!composition.is_empty());
    for rect in selection.iter().chain(&composition) {
        assert!(rect.y0_pt >= top && rect.y1_pt <= bottom && rect.y1_pt > rect.y0_pt);
    }
    let glyphs = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("glyphs: {error}"));
    assert!(
        glyphs
            .runs
            .iter()
            .any(|run| run.line_clip_y_pt == Some([top, bottom]))
    );
    let text_x = layout
        .items
        .iter()
        .find_map(|item| match item {
            caret_math::layout::MathItem::TextIsland { x, .. } => Some(projection.object_x_pt + x),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing text island"));
    let hit = snapshot
        .hit_test_math_text(0, text_x + 1.0, (top + bottom) / 2.0)
        .unwrap_or_else(|| panic!("visible island should be hittable"));
    assert!(hit.caret.y0_pt >= top && hit.caret.y1_pt <= bottom);
    assert!(
        snapshot
            .hit_test_math_text(0, text_x + 1.0, top - 0.1)
            .is_none()
    );
    for id in other_ids {
        let other = snapshot
            .math_projection(0, &id)
            .unwrap_or_else(|| panic!("missing other formula"));
        let (other_layout, _) = snapshot
            .math_projection_items(other)
            .unwrap_or_else(|| panic!("missing other layout"));
        let paragraph = snapshot
            .paragraph_by_id(&target_paragraph_id(&target))
            .unwrap_or_else(|| panic!("paragraph missing"));
        let index = paragraph
            .inline_math_ids
            .iter()
            .position(|candidate| candidate == &id)
            .unwrap_or_else(|| panic!("missing id"));
        assert!(std::ptr::eq(
            other_layout,
            paragraph.inline_math_layouts[index].as_ref()
        ));
        assert_ne!(other.inline_index, projection.inline_index);
    }
}

fn target_paragraph_id(target: &MathEditTarget) -> NodeId {
    match target {
        MathEditTarget::Inline { paragraph_id, .. } => paragraph_id.clone(),
        _ => panic!("expected inline"),
    }
}

fn empty_inline_math_host() -> InlineMath {
    InlineMath {
        id: NodeId::generate(),
        math_tree: empty_math_tree(),
    }
}

fn parsed_inline_math(source: &str) -> InlineMath {
    let projection = caret_math::parse_projection(source, caret_math::MathInputKind::Inline)
        .unwrap_or_else(|error| panic!("inline source should parse: {error}"));
    let caret_math::ProjectedMath::Tree(tree) = projection.content().clone() else {
        panic!("inline source should parse as a tree");
    };
    InlineMath {
        id: NodeId::generate(),
        math_tree: tree,
    }
}

fn inline_math_document(math: InlineMath) -> Document {
    let mut paragraph = paragraph("");
    paragraph.inlines = vec![
        text_flow(Run {
            text: "A".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }),
        ParagraphContent::Math(math),
        text_flow(Run {
            text: "B".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }),
    ];
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];
    document
}

fn empty_bold_environment_document() -> Document {
    let mut paragraph = paragraph("");
    paragraph.inlines = vec![
        text_flow(Run {
            text: "A".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }),
        ParagraphContent::Environment(InlineEnvironment {
            id: NodeId::generate(),
            kind: InlineEnvironmentKind::Bold,
            definition_id: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        }),
        text_flow(Run {
            text: "B".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }),
    ];
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];
    document
}

fn document_caret_x(
    snapshot: &super::DocumentLayoutSnapshot,
    paragraph_id: &NodeId,
    offset: usize,
) -> f64 {
    snapshot
        .caret_geometry(
            &Pos {
                story: StoryId::Body,
                paragraph_id: paragraph_id.clone(),
                offset,
                affinity: Affinity::Downstream,
            },
            VisualAffinity::Upstream,
        )
        .unwrap_or_else(|| panic!("caret geometry should exist at offset {offset}"))
        .x_pt
}

#[test]
fn empty_inline_math_has_zero_advance_and_keeps_its_math_node_box() {
    let document = inline_math_document(empty_inline_math_host());
    let paragraph_id = match &*document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let snapshot = layout_document(&document);
    let paragraph = &snapshot.paragraphs[0];
    assert_eq!(paragraph.text.as_ref(), "A\u{fffc}B");
    let math_layout = paragraph
        .inline_math_layouts
        .first()
        .unwrap_or_else(|| panic!("empty inline math layout is missing"));
    assert_eq!(math_layout.inline_advance, 0.0);
    assert!(math_layout.width > 0.0);
    let root_box = math_layout
        .nodes
        .first()
        .unwrap_or_else(|| panic!("empty inline math should keep its root node box"));
    assert!(root_box.width > 0.0 && root_box.height > 0.0);

    let x_before = document_caret_x(&snapshot, &paragraph_id, 1);
    let x_after = document_caret_x(&snapshot, &paragraph_id, 4);
    assert!(
        (x_before - x_after).abs() < 1e-6,
        "empty inline math must not advance text: {x_before} vs {x_after}"
    );

    // 与空 Bold InlineEnvironment 的相邻字符位置一致。
    let bold_document = empty_bold_environment_document();
    let bold_paragraph_id = match &*bold_document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let bold_snapshot = layout_document(&bold_document);
    assert_eq!(
        document_caret_x(&bold_snapshot, &bold_paragraph_id, 1),
        x_before
    );
}

#[test]
fn selecting_only_an_empty_inline_math_does_not_publish_zero_width_rectangles() {
    let document = inline_math_document(empty_inline_math_host());
    let paragraph_id = match &*document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let snapshot = layout_document(&document);
    for (start, end) in [(1, 4), (0, 3)] {
        let selection = Selection {
            anchor: Pos {
                story: StoryId::Body,
                paragraph_id: paragraph_id.clone(),
                offset: start,
                affinity: Affinity::Downstream,
            },
            focus: Pos {
                story: StoryId::Body,
                paragraph_id: paragraph_id.clone(),
                offset: end,
                affinity: Affinity::Upstream,
            },
        };
        // 没有可见字素时引擎可以返回 None；调用方按空投影处理，同样不能产生零宽矩形。
        let rectangles = snapshot.selection_geometry(&selection).unwrap_or_default();
        assert!(
            rectangles
                .iter()
                .all(|rectangle| rectangle.x1_pt > rectangle.x0_pt
                    && rectangle.y1_pt > rectangle.y0_pt),
            "empty inline math selection {start}..{end} produced a degenerate rectangle: {rectangles:?}"
        );
    }
}

#[test]
fn inline_insertion_slot_stays_visible_at_page_edges_and_centers_on_the_caret() {
    let snapshot = layout_document(&Document::blank());
    let page_width = snapshot.pages[0].width_pt;
    let page_height = snapshot.pages[0].height_pt;
    for (x_pt, expected_x0, expected_x1) in [
        (0.0, 0.0, 6.0),
        (page_width, page_width - 6.0, page_width),
        (120.0, 117.0, 123.0),
    ] {
        let slot = snapshot
            .inline_insertion_slot(
                super::PageCaretGeometry {
                    page_index: 0,
                    x_pt,
                    y0_pt: page_height - 4.0,
                    y1_pt: page_height + 2.0,
                },
                1200,
                None,
            )
            .unwrap_or_else(|| {
                panic!("the insertion slot must have positive area inside the page")
            });
        assert_eq!((slot.x0_pt, slot.x1_pt), (expected_x0, expected_x1));
        assert_eq!((slot.y0_pt, slot.y1_pt), (page_height - 4.0, page_height));
    }
}

#[test]
fn empty_inline_math_hit_uses_insertion_slot_and_leaves_neighbour_text_to_body() {
    let document = inline_math_document(empty_inline_math_host());
    let paragraph_id = match &*document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let snapshot = layout_document(&document);
    let caret = snapshot
        .caret_geometry(
            &Pos {
                story: StoryId::Body,
                paragraph_id: paragraph_id.clone(),
                offset: 1,
                affinity: Affinity::Downstream,
            },
            VisualAffinity::Upstream,
        )
        .unwrap_or_else(|| panic!("empty inline math caret is missing"));
    let y_pt = caret.y0_pt + 2.0;
    // 插入槽中心（公式 caret 处）仍可命中并进入公式。
    let hit = snapshot
        .hit_test_math_structure(0, caret.x_pt, y_pt)
        .unwrap_or_else(|| panic!("empty inline math slot must stay hittable"));
    assert!(matches!(hit.target, MathEditTarget::Inline { .. }));
    assert_eq!(hit.position.offset, 0);

    let following_text_x = document_caret_x(&snapshot, &paragraph_id, 4);
    // 右侧邻字内部：正文优先，不吞掉 B 的点击。
    assert!(
        snapshot
            .hit_test_math_structure(0, following_text_x + 2.5, y_pt)
            .is_none()
    );
    let body_hit = snapshot
        .hit_test(0, following_text_x + 2.5, y_pt)
        .unwrap_or_else(|| panic!("following text should keep its body hit"));
    assert_eq!(body_hit.position.paragraph_id, paragraph_id);
    // 左侧邻字内部同理。
    assert!(
        snapshot
            .hit_test_math_structure(0, caret.x_pt - 2.5, y_pt)
            .is_none()
    );
}

#[test]
fn nonempty_inline_math_keeps_content_advance_and_structure_hit() {
    let document = inline_math_document(parsed_inline_math("x"));
    let paragraph_id = match &*document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let snapshot = layout_document(&document);
    let paragraph = &snapshot.paragraphs[0];
    let math_layout = &paragraph.inline_math_layouts[0];
    assert!(math_layout.width > 0.0);
    assert_eq!(math_layout.inline_advance, math_layout.width);
    let x_before = document_caret_x(&snapshot, &paragraph_id, 1);
    let x_after = document_caret_x(&snapshot, &paragraph_id, 4);
    assert!((x_after - x_before - math_layout.width as f32 as f64).abs() < 1e-6);
    let caret = snapshot
        .caret_geometry(
            &Pos {
                story: StoryId::Body,
                paragraph_id,
                offset: 1,
                affinity: Affinity::Downstream,
            },
            VisualAffinity::Upstream,
        )
        .unwrap_or_else(|| panic!("nonempty inline math caret is missing"));
    assert!(
        snapshot
            .hit_test_math_structure(0, caret.x_pt + 1.0, caret.y0_pt + 2.0)
            .is_some()
    );
}

#[test]
fn empty_inline_math_zero_advance_across_font_sizes() {
    for font_size_centipoints in [900u16, 1200, 2000] {
        let mut document = inline_math_document(empty_inline_math_host());
        document.global_settings.default_font_size_centipoints = font_size_centipoints;
        let mut service = DocumentLayoutService::new();
        let mut catalog = test_system_font_catalog();
        let snapshot = service
            .layout(
                &document,
                1,
                &mut catalog,
                &ShapingStyle::new(font_size_centipoints),
            )
            .unwrap_or_else(|error| panic!("document layout failed: {error}"));
        let paragraph = &snapshot.paragraphs[0];
        let math_layout = &paragraph.inline_math_layouts[0];
        assert_eq!(math_layout.inline_advance, 0.0);
        let paragraph_id = paragraph.id.clone();
        assert!(
            (document_caret_x(&snapshot, &paragraph_id, 1)
                - document_caret_x(&snapshot, &paragraph_id, 4))
            .abs()
                < 1e-6
        );
    }
}

#[test]
fn empty_inline_math_zero_advance_keeps_delete_undo_and_redo_text_model()
-> Result<(), Box<dyn std::error::Error>> {
    let document = inline_math_document(empty_inline_math_host());
    let paragraph_id = match &*document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let mut session = Session::new(document)?;
    session.run(Command::SetSelection(Some(Selection {
        anchor: Pos {
            story: StoryId::Body,
            paragraph_id: paragraph_id.clone(),
            offset: 4,
            affinity: Affinity::Upstream,
        },
        focus: Pos {
            story: StoryId::Body,
            paragraph_id: paragraph_id.clone(),
            offset: 4,
            affinity: Affinity::Upstream,
        },
    })))?;
    session.run(Command::Delete(crate::Direction::Backward))?;
    let Block::Paragraph(paragraph) = &*session.document().body[0] else {
        panic!("paragraph should stay");
    };
    assert_eq!(paragraph_plain_text(paragraph), "AB");
    session.run(Command::Undo)?;
    let Block::Paragraph(paragraph) = &*session.document().body[0] else {
        panic!("paragraph should stay after undo");
    };
    assert_eq!(paragraph_plain_text(paragraph), "A\u{fffc}B");
    assert!(paragraph.inlines.iter().any(|inline| {
        matches!(inline, ParagraphContent::Math(math) if math.math_tree.root.content.is_empty())
    }));
    session.run(Command::Redo)?;
    let Block::Paragraph(paragraph) = &*session.document().body[0] else {
        panic!("paragraph should stay after redo");
    };
    assert_eq!(paragraph_plain_text(paragraph), "AB");
    Ok(())
}

fn paragraph_plain_text(paragraph: &Paragraph) -> String {
    fn collect(contents: &[ParagraphContent], out: &mut String) {
        for content in contents {
            match content {
                ParagraphContent::Text(flow) => {
                    for run in &flow.runs {
                        out.push_str(&run.text);
                    }
                }
                ParagraphContent::Math(_) => out.push('\u{fffc}'),
                ParagraphContent::Environment(environment) => {
                    collect(&environment.children, out);
                }
                ParagraphContent::SoftBreak(_) => out.push('\n'),
                ParagraphContent::Opaque(_) => out.push('\u{fffc}'),
            }
        }
    }
    let mut text = String::new();
    collect(&paragraph.inlines, &mut text);
    text
}

fn equation_layout(source: &str) -> (super::DocumentLayoutSnapshot, NodeId) {
    let caret_math::ParsedMath::Tree(math_tree) =
        caret_math::parse(source, caret_math::MathInputKind::Equation)
            .unwrap_or_else(|error| panic!("valid equation should parse: {error}"))
    else {
        panic!("equation source should produce a math tree");
    };
    let equation_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree,
        })
        .into(),
    );
    (layout_document(&document), equation_id)
}

fn math_box<'a>(
    layout: &'a caret_math::layout::MathLayout,
    path: &[caret_doc::MathPathStep],
) -> &'a caret_math::layout::MathNodeBox {
    layout
        .nodes
        .iter()
        .find(|node| node.path == path)
        .unwrap_or_else(|| panic!("math layout node {path:?} should exist"))
}

fn math_text_box<'a>(
    layout: &'a caret_math::layout::MathLayout,
    path: &[caret_doc::MathPathStep],
) -> &'a caret_math::layout::MathNodeBox {
    layout
        .nodes
        .iter()
        .find(|node| node.path == path && node.is_text_flow)
        .unwrap_or_else(|| panic!("math text layout node {path:?} should exist"))
}

fn slot_caret(
    snapshot: &super::DocumentLayoutSnapshot,
    target: &MathEditTarget,
    host: &MathPositionHost,
    steps: Vec<MathSequenceStep>,
) -> super::PageCaretGeometry {
    snapshot
        .math_tree_caret(
            target,
            &MathTreePosition {
                host: host.clone(),
                path: MathSequencePath::new(steps),
                offset: 0,
                affinity: MathPositionAffinity::Downstream,
            },
        )
        .unwrap_or_else(|| panic!("slot insertion point should have caret geometry"))
        .0
}

fn caret_height(caret: super::PageCaretGeometry) -> f64 {
    caret.y1_pt - caret.y0_pt
}

fn caret_center(caret: super::PageCaretGeometry) -> f64 {
    (caret.y0_pt + caret.y1_pt) / 2.0
}

/// 与实现独立的结构槽 caret 期望：正文行高按深度减半、收进槽位盒并保留 1pt。
fn expected_structural_caret_height(base_height: f64, depth: u32, slot_height: f64) -> f64 {
    let scale = 0.5_f64.powi(depth.min(5) as i32);
    (base_height * scale).min(slot_height).max(1.0)
}

fn equation_projection<'a>(
    snapshot: &'a super::DocumentLayoutSnapshot,
    math_id: &NodeId,
) -> &'a super::MathPageProjection {
    snapshot
        .math_page_projections()
        .iter()
        .find(|projection| &projection.math_id == math_id)
        .unwrap_or_else(|| panic!("math host should have a page projection"))
}

/// 结构槽光标每深入一层结构高度减半，并收进槽位布局盒。
#[test]
fn math_slot_caret_height_halves_per_structural_depth() {
    let (snapshot, equation_id) = equation_layout("x^{2^{3^{4}}}");
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let host = MathPositionHost::Equation {
        owner_id: equation_id.clone(),
    };
    let projection = equation_projection(&snapshot, &equation_id);
    let base_height = projection.caret_height_pt;
    let layout = &snapshot.math_blocks[&equation_id];

    let root = slot_caret(&snapshot, &target, &host, Vec::new());
    assert!(
        (caret_height(root) - base_height).abs() < 1e-9,
        "root caret keeps the body line height"
    );

    let nested_steps = |depth: usize| {
        vec![
            MathSequenceStep::Operand {
                content_index: 0,
                operand_index: 1,
            };
            depth
        ]
    };
    let script_path = [
        caret_doc::MathPathStep::Content(0),
        caret_doc::MathPathStep::Operand(1),
    ];
    let script = slot_caret(&snapshot, &target, &host, nested_steps(1));
    let script_box = math_box(layout, &script_path);
    assert_eq!(script_box.structural_depth, 1);
    assert!(
        (caret_height(script)
            - expected_structural_caret_height(base_height, 1, script_box.height,))
        .abs()
            < 1e-9,
        "first-level structure caret follows the clamped half-height rule"
    );
    assert!(
        caret_height(script) < base_height * 0.99,
        "first-level structure caret is shorter than the body caret"
    );

    let inner_path = [
        caret_doc::MathPathStep::Content(0),
        caret_doc::MathPathStep::Operand(1),
        caret_doc::MathPathStep::Content(0),
        caret_doc::MathPathStep::Operand(1),
    ];
    let inner = slot_caret(&snapshot, &target, &host, nested_steps(2));
    let inner_box = math_box(layout, &inner_path);
    assert_eq!(inner_box.structural_depth, 2);
    assert!(
        (caret_height(inner) - expected_structural_caret_height(base_height, 2, inner_box.height))
            .abs()
            < 1e-9
    );
    assert!(caret_height(inner) < caret_height(script));
}

/// 透明/格式化包装不增加结构深度：重音、定界、分组内的根层光标保持正文行高。
#[test]
fn transparent_math_wrappers_do_not_shrink_the_caret() {
    for (source, content_path) in [
        (r"\hat{x}", vec![caret_doc::MathPathStep::Content(0)]),
        (r"\overline{x}", vec![caret_doc::MathPathStep::Content(0)]),
        (r"\left(x\right)", vec![caret_doc::MathPathStep::Content(0)]),
        ("{x}", vec![caret_doc::MathPathStep::Content(0)]),
    ] {
        let (snapshot, equation_id) = equation_layout(source);
        let target = MathEditTarget::Block {
            block_id: equation_id.clone(),
            align: false,
        };
        let host = MathPositionHost::Equation {
            owner_id: equation_id.clone(),
        };
        let projection = equation_projection(&snapshot, &equation_id);
        let operand_path = {
            let mut path = content_path;
            path.push(caret_doc::MathPathStep::Operand(0));
            path
        };
        let operand_box = math_box(&snapshot.math_blocks[&equation_id], &operand_path);
        assert_eq!(
            operand_box.structural_depth, 0,
            "transparent wrapper content should not add structural depth: {source}"
        );
        let caret = slot_caret(
            &snapshot,
            &target,
            &host,
            vec![MathSequenceStep::Operand {
                content_index: 0,
                operand_index: 0,
            }],
        );
        assert!(
            (caret_height(caret) - projection.caret_height_pt).abs() < 1e-9,
            "transparent wrapper caret should keep the body height: {source}"
        );
    }

    // 透明包装内的真结构仍按结构深度计一次，而不是两次。
    let (snapshot, equation_id) = equation_layout(r"\left(x^{2}\right)");
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let host = MathPositionHost::Equation {
        owner_id: equation_id.clone(),
    };
    let projection = equation_projection(&snapshot, &equation_id);
    let superscript_path = [
        caret_doc::MathPathStep::Content(0),
        caret_doc::MathPathStep::Operand(0),
        caret_doc::MathPathStep::Content(0),
        caret_doc::MathPathStep::Operand(1),
    ];
    let superscript_box = math_box(&snapshot.math_blocks[&equation_id], &superscript_path);
    assert_eq!(superscript_box.structural_depth, 1);
    let caret = slot_caret(
        &snapshot,
        &target,
        &host,
        vec![
            MathSequenceStep::Operand {
                content_index: 0,
                operand_index: 0,
            },
            MathSequenceStep::Operand {
                content_index: 0,
                operand_index: 1,
            },
        ],
    );
    assert!(
        (caret_height(caret)
            - expected_structural_caret_height(
                projection.caret_height_pt,
                1,
                superscript_box.height,
            ))
        .abs()
            < 1e-9,
        "structure inside a transparent wrapper should be one depth level"
    );
}

/// 结构槽 caret 以槽位布局盒中心定位：上标在基线上方、下标在下方，
/// 空分式槽不再伸出宿主行框。
#[test]
fn math_slot_caret_is_centered_in_the_slot_box() {
    let (snapshot, equation_id) = equation_layout(r"\frac{}{1}");
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let host = MathPositionHost::Equation {
        owner_id: equation_id.clone(),
    };
    let projection = equation_projection(&snapshot, &equation_id);
    let layout = &snapshot.math_blocks[&equation_id];
    let numerator = slot_caret(
        &snapshot,
        &target,
        &host,
        vec![MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 0,
        }],
    );
    let numerator_box = math_box(
        layout,
        &[
            caret_doc::MathPathStep::Content(0),
            caret_doc::MathPathStep::Operand(0),
        ],
    );
    assert!(
        (caret_height(numerator)
            - expected_structural_caret_height(
                projection.caret_height_pt,
                1,
                numerator_box.height,
            ))
        .abs()
            < 1e-9
    );
    let expected_center = projection.baseline_y_pt + numerator_box.y + numerator_box.height / 2.0;
    assert!(
        (caret_center(numerator) - expected_center).abs() < 1e-9,
        "slot caret should be centered in the slot layout box"
    );
    let box_top = projection.baseline_y_pt + numerator_box.y;
    let box_bottom = box_top + numerator_box.height;
    assert!(
        numerator.y0_pt >= box_top - 1e-9 && numerator.y1_pt <= box_bottom + 1e-9,
        "empty fraction caret should stay inside its slot box"
    );
    // 宿主行顶/基线来自正文回退字体度量，跨平台会有差异；这里只断言与槽位盒
    // 的包含关系，跨平台稳定的是结构槽几何本身。

    let (superscript_snapshot, superscript_id) = equation_layout("x^{2}");
    let superscript_target = MathEditTarget::Block {
        block_id: superscript_id.clone(),
        align: false,
    };
    let superscript_host = MathPositionHost::Equation {
        owner_id: superscript_id,
    };
    let superscript = slot_caret(
        &superscript_snapshot,
        &superscript_target,
        &superscript_host,
        vec![MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 1,
        }],
    );
    let root = slot_caret(
        &superscript_snapshot,
        &superscript_target,
        &superscript_host,
        Vec::new(),
    );
    assert!(
        caret_center(superscript) < caret_center(root),
        "superscript caret sits above the formula baseline"
    );

    let (subscript_snapshot, subscript_id) = equation_layout("x_{2}");
    let subscript_target = MathEditTarget::Block {
        block_id: subscript_id.clone(),
        align: false,
    };
    let subscript_host = MathPositionHost::Equation {
        owner_id: subscript_id,
    };
    let subscript = slot_caret(
        &subscript_snapshot,
        &subscript_target,
        &subscript_host,
        vec![MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 1,
        }],
    );
    let subscript_root = slot_caret(
        &subscript_snapshot,
        &subscript_target,
        &subscript_host,
        Vec::new(),
    );
    assert!(
        caret_center(subscript) > caret_center(subscript_root),
        "subscript caret sits below the formula baseline"
    );
}

/// 显示公式与行内公式的分式槽使用同一结构深度规则，并收进各自操作数盒。
#[test]
fn fraction_slot_caret_uses_half_height_in_display_and_inline_math() {
    let (display_snapshot, display_id) = equation_layout(r"\frac{x}{y}");
    let display_target = MathEditTarget::Block {
        block_id: display_id.clone(),
        align: false,
    };
    let display_host = MathPositionHost::Equation {
        owner_id: display_id.clone(),
    };
    let display_projection = equation_projection(&display_snapshot, &display_id);
    let display_layout = &display_snapshot.math_blocks[&display_id];
    for operand_index in 0..2 {
        let caret = slot_caret(
            &display_snapshot,
            &display_target,
            &display_host,
            vec![MathSequenceStep::Operand {
                content_index: 0,
                operand_index,
            }],
        );
        let operand_box = math_box(
            display_layout,
            &[
                caret_doc::MathPathStep::Content(0),
                caret_doc::MathPathStep::Operand(operand_index),
            ],
        );
        assert!(
            (caret_height(caret)
                - expected_structural_caret_height(
                    display_projection.caret_height_pt,
                    1,
                    operand_box.height,
                ))
            .abs()
                < 1e-9,
            "display fraction operand caret follows the slot rule"
        );
    }

    let paragraph_id = NodeId::generate();
    let mut paragraph = Paragraph::empty(paragraph_id.clone());
    paragraph.inlines = vec![inline_math(r"\frac{x}{y}")];
    let math_id = paragraph
        .inlines
        .iter()
        .find_map(|content| match content {
            ParagraphContent::Math(math) => Some(math.id.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("inline math should be present"));
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];
    let snapshot = layout_document(&document);
    let target = MathEditTarget::Inline {
        paragraph_id,
        math_id: math_id.clone(),
    };
    let host = MathPositionHost::InlineMath {
        owner_id: math_id.clone(),
    };
    let projection = equation_projection(&snapshot, &math_id);
    let layout = &snapshot.paragraphs[0].inline_math_layouts[0];
    let numerator = slot_caret(
        &snapshot,
        &target,
        &host,
        vec![MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 0,
        }],
    );
    let numerator_box = math_box(
        layout,
        &[
            caret_doc::MathPathStep::Content(0),
            caret_doc::MathPathStep::Operand(0),
        ],
    );
    assert!(
        (caret_height(numerator)
            - expected_structural_caret_height(
                projection.caret_height_pt,
                1,
                numerator_box.height,
            ))
        .abs()
            < 1e-9,
        "inline fraction operand caret follows the slot rule"
    );
}

/// 根式指数槽等窄槽按槽位盒高度截断，caret 不越出槽位。
#[test]
fn radical_index_slot_caret_fits_its_slot_box() {
    let (snapshot, equation_id) = equation_layout(r"\sqrt[3]{x}");
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let host = MathPositionHost::Equation {
        owner_id: equation_id.clone(),
    };
    let projection = equation_projection(&snapshot, &equation_id);
    let index_path = [
        caret_doc::MathPathStep::Content(0),
        caret_doc::MathPathStep::Operand(0),
    ];
    let index_box = math_box(&snapshot.math_blocks[&equation_id], &index_path);
    assert_eq!(index_box.structural_depth, 1);
    let caret = slot_caret(
        &snapshot,
        &target,
        &host,
        vec![MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 0,
        }],
    );
    assert!(
        (caret_height(caret)
            - expected_structural_caret_height(projection.caret_height_pt, 1, index_box.height,))
        .abs()
            < 1e-9
    );
    let box_top = projection.baseline_y_pt + index_box.y;
    assert!(caret.y0_pt >= box_top - 1e-9 && caret.y1_pt <= box_top + index_box.height + 1e-9);
}

/// 结构深度减半保留 1pt 最小可见高度，更深的结构不再无限缩小。
#[test]
fn structure_caret_depth_keeps_a_minimum_visible_height() {
    let (snapshot, equation_id) = equation_layout("x^{2^{3^{4^{5^{6}}}}}");
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let host = MathPositionHost::Equation {
        owner_id: equation_id.clone(),
    };
    let steps = vec![
        MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 1,
        };
        5
    ];
    let caret = slot_caret(&snapshot, &target, &host, steps);
    assert!(
        (caret_height(caret) - 1.0).abs() < 1e-9,
        "caret height should stop at the 1pt minimum"
    );
}

/// 根层 `\text` 与透明包装内的文本岛保持正文行高；脚本槽文本岛按结构深度减半。
#[test]
fn math_text_caret_depth_follows_the_enclosing_math_structure() {
    let (snapshot, equation_id) = equation_layout(r"\left(\text{ab}\right)");
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let projection = equation_projection(&snapshot, &equation_id);
    let text_path = crate::MathTextFlowPath::from_layout_path(
        vec![
            caret_doc::MathPathStep::Content(0),
            caret_doc::MathPathStep::Operand(0),
            caret_doc::MathPathStep::Content(0),
        ],
        None,
    );
    let (caret, _) = snapshot
        .math_text_caret(
            &target,
            &MathTextPosition::new(text_path, 0, MathPositionAffinity::Downstream),
            VisualAffinity::Downstream,
        )
        .unwrap_or_else(|| panic!("root text island should have caret geometry"));
    assert!(
        (caret_height(caret) - projection.caret_height_pt).abs() < 1e-9,
        "text island in a transparent wrapper keeps the body caret height"
    );

    let (snapshot, equation_id) = equation_layout(r"x^{\text{ab}}");
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let projection = equation_projection(&snapshot, &equation_id);
    let text_path = crate::MathTextFlowPath::from_layout_path(
        vec![
            caret_doc::MathPathStep::Content(0),
            caret_doc::MathPathStep::Operand(1),
            caret_doc::MathPathStep::Content(0),
        ],
        None,
    );
    let (caret, _) = snapshot
        .math_text_caret(
            &target,
            &MathTextPosition::new(text_path, 0, MathPositionAffinity::Downstream),
            VisualAffinity::Downstream,
        )
        .unwrap_or_else(|| panic!("script text island should have caret geometry"));
    let text_box_path = [
        caret_doc::MathPathStep::Content(0),
        caret_doc::MathPathStep::Operand(1),
        caret_doc::MathPathStep::Content(0),
    ];
    let text_box = math_text_box(&snapshot.math_blocks[&equation_id], &text_box_path);
    assert_eq!(text_box.structural_depth, 1);
    assert!(
        (caret_height(caret)
            - expected_structural_caret_height(projection.caret_height_pt, 1, text_box.height,))
        .abs()
            < 1e-6,
        "script text island caret follows the slot rule"
    );
}

/// 格式化环境（粗体/斜体/字体）不增加结构深度，根层环境内光标保持正文行高。
#[test]
fn formatting_environment_caret_keeps_the_host_height() {
    let equation_id = NodeId::generate();
    let environment_id = NodeId::generate();
    let root_id = NodeId::generate();
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree: caret_doc::MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root: caret_doc::MathFlow {
                    id: root_id,
                    content: vec![caret_doc::MathContent::Environment(
                        caret_doc::InlineEnvironment {
                            id: environment_id,
                            kind: caret_doc::InlineEnvironmentKind::Bold,
                            definition_id: None,
                            props: BTreeMap::new(),
                            children: vec![caret_doc::MathContent::Math(caret_doc::MathNode {
                                id: NodeId::generate(),
                                kind: caret_doc::MathNodeKind::Symbol,
                                text: Some("x".to_owned()),
                                attributes: BTreeMap::new(),
                                children: Vec::new(),
                            })],
                        },
                    )],
                },
            },
        })
        .into(),
    );
    let snapshot = layout_document(&document);
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let host = MathPositionHost::Equation {
        owner_id: equation_id.clone(),
    };
    let projection = equation_projection(&snapshot, &equation_id);
    let environment_caret = slot_caret(
        &snapshot,
        &target,
        &host,
        vec![MathSequenceStep::EnvironmentChildren { content_index: 0 }],
    );
    assert!(
        (caret_height(environment_caret) - projection.caret_height_pt).abs() < 1e-9,
        "formatting environment should not shrink the caret"
    );
}

/// 结构槽内的选区矩形与同槽 caret 使用相同的高度规则与槽位盒。
#[test]
fn math_slot_selection_band_uses_the_slot_caret_height() {
    let (snapshot, equation_id) = equation_layout("x^{23}");
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let host = MathPositionHost::Equation {
        owner_id: equation_id.clone(),
    };
    let projection = equation_projection(&snapshot, &equation_id);
    let layout = &snapshot.math_blocks[&equation_id];
    let steps = vec![MathSequenceStep::Operand {
        content_index: 0,
        operand_index: 1,
    }];
    let anchor = MathTreePosition {
        host,
        path: MathSequencePath::new(steps),
        offset: 0,
        affinity: MathPositionAffinity::Downstream,
    };
    let focus = MathTreePosition {
        offset: 1,
        ..anchor.clone()
    };
    let rectangles = snapshot
        .math_tree_selection_geometry(&target, &anchor, &focus)
        .unwrap_or_else(|| panic!("superscript selection should have geometry"));
    assert_eq!(rectangles.len(), 1);
    let digit_box = math_box(
        layout,
        &[
            caret_doc::MathPathStep::Content(0),
            caret_doc::MathPathStep::Operand(1),
            caret_doc::MathPathStep::Content(0),
        ],
    );
    assert!(
        (rectangles[0].y1_pt
            - rectangles[0].y0_pt
            - expected_structural_caret_height(projection.caret_height_pt, 1, digit_box.height,))
        .abs()
            < 1e-6,
        "superscript selection band follows the slot rule"
    );
    assert!(
        caret_height(slot_caret(
            &snapshot,
            &target,
            &anchor.host,
            anchor.path.steps().to_vec(),
        )) < projection.caret_height_pt * 0.99,
        "superscript caret is shorter than the body caret"
    );
}

/// Align 单元格内的结构槽沿用同一深度规则。
#[test]
fn align_cell_slot_caret_halves_per_structural_depth() {
    let caret_math::ParsedMath::Align(align) = caret_math::parse(
        r"\begin{aligned}x^{2}\\y\end{aligned}",
        caret_math::MathInputKind::Align,
    )
    .unwrap_or_else(|error| panic!("valid Align source should parse: {error}")) else {
        panic!("Align source should produce an Align model")
    };
    let align_id = align.id.clone();
    let row = align
        .rows
        .first()
        .unwrap_or_else(|| panic!("Align should have a first row"));
    let row_id = row.id.clone();
    let cell = row
        .cells
        .first()
        .unwrap_or_else(|| panic!("Align row should have a first cell"));
    let cell_id = cell.root.id.clone();
    let mut document = Document::blank();
    document.body.push(Block::Align(align).into());
    let snapshot = layout_document(&document);
    let target = MathEditTarget::Block {
        block_id: align_id.clone(),
        align: true,
    };
    let host = MathPositionHost::AlignCell { row_id, cell_id };
    let projection = equation_projection(&snapshot, &align_id);
    let script_path = [
        caret_doc::MathPathStep::Content(0),
        caret_doc::MathPathStep::Operand(1),
    ];
    let script_box = math_box(&snapshot.math_blocks[&align_id], &script_path);
    let superscript = slot_caret(
        &snapshot,
        &target,
        &host,
        vec![MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 1,
        }],
    );
    assert!(
        (caret_height(superscript)
            - expected_structural_caret_height(projection.caret_height_pt, 1, script_box.height,))
        .abs()
            < 1e-9,
        "Align cell script caret follows the slot rule"
    );
}

/// 大运算符上下限是视觉结构槽：光标按结构深度减半并收进各自槽位盒。
#[test]
fn big_operator_limits_use_structural_slot_caret() {
    let (snapshot, equation_id) = equation_layout(r"\sum_{i}^{n}");
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let host = MathPositionHost::Equation {
        owner_id: equation_id.clone(),
    };
    let projection = equation_projection(&snapshot, &equation_id);
    let layout = &snapshot.math_blocks[&equation_id];
    for operand_index in 0..2 {
        let path = [
            caret_doc::MathPathStep::Content(0),
            caret_doc::MathPathStep::Operand(operand_index),
        ];
        let slot_box = math_box(layout, &path);
        assert_eq!(
            slot_box.structural_depth, 1,
            "sum limit slot should carry structural depth"
        );
        let caret = slot_caret(
            &snapshot,
            &target,
            &host,
            vec![MathSequenceStep::Operand {
                content_index: 0,
                operand_index,
            }],
        );
        assert!(
            (caret_height(caret)
                - expected_structural_caret_height(projection.caret_height_pt, 1, slot_box.height,))
            .abs()
                < 1e-9,
            "sum limit caret should use the slot rule"
        );
        assert!(caret_height(caret) < projection.caret_height_pt * 0.99);
    }
}

/// 空上下限与空根指数占位槽也按结构深度记录，空槽光标保留最小可见高度。
#[test]
fn empty_optional_slots_keep_structural_depth() {
    let (snapshot, equation_id) = equation_layout(r"\sum_{}^{}");
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let host = MathPositionHost::Equation {
        owner_id: equation_id.clone(),
    };
    let layout = &snapshot.math_blocks[&equation_id];
    for operand_index in 0..2 {
        let path = [
            caret_doc::MathPathStep::Content(0),
            caret_doc::MathPathStep::Operand(operand_index),
        ];
        let slot_box = math_box(layout, &path);
        assert_eq!(
            slot_box.structural_depth, 1,
            "empty sum limit slot should keep structural depth"
        );
        let caret = slot_caret(
            &snapshot,
            &target,
            &host,
            vec![MathSequenceStep::Operand {
                content_index: 0,
                operand_index,
            }],
        );
        assert!(
            caret_height(caret) >= 1.0,
            "empty sum limit caret keeps a visible height"
        );
    }

    let (snapshot, equation_id) = equation_layout(r"\sqrt{x}");
    let target = MathEditTarget::Block {
        block_id: equation_id.clone(),
        align: false,
    };
    let host = MathPositionHost::Equation {
        owner_id: equation_id.clone(),
    };
    let index_path = [
        caret_doc::MathPathStep::Content(0),
        caret_doc::MathPathStep::Operand(0),
    ];
    let index_box = math_box(&snapshot.math_blocks[&equation_id], &index_path);
    assert_eq!(
        index_box.structural_depth, 1,
        "empty root index slot should keep structural depth"
    );
    let index_caret = slot_caret(
        &snapshot,
        &target,
        &host,
        vec![MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 0,
        }],
    );
    assert!(
        (caret_height(index_caret) - 1.0).abs() < 1e-9,
        "empty root index caret keeps the minimum visible height"
    );
}

#[test]
fn basic_table_layout_places_cells_and_shared_caret_geometry() {
    let make_cell = |text: &str| TableCell {
        id: NodeId::generate(),
        alignment: None,
        blocks: vec![Block::Paragraph(paragraph(text)).into()],
    };
    let first = make_cell("a");
    let second = make_cell("b");
    let third = make_cell("c");
    let fourth = make_cell("d");
    let first_paragraph = match &*first.blocks[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => panic!("cell must hold a paragraph"),
    };
    let first_cell_id = first.id.clone();
    let row0 = TableRow {
        id: NodeId::generate(),
        cells: vec![first, second],
    };
    let row1 = TableRow {
        id: NodeId::generate(),
        cells: vec![third, fourth],
    };
    let row0_id = row0.id.clone();
    let table = Table {
        alignment_ranges: Vec::new(),
        id: NodeId::generate(),
        rows: vec![row0, row1],
    };
    let table_id = table.id.clone();
    let mut document = Document::blank();
    document.body = vec![Block::Table(table).into()];

    let snapshot = layout_document(&document);
    assert_eq!(snapshot.pages.len(), 1);
    let page = &snapshot.pages[0];
    assert_eq!(page.layout.table_fragments.len(), 1);
    assert_eq!(page.layout.fragments.len(), 4);
    assert!(
        page.layout
            .fragments
            .iter()
            .all(|fragment| matches!(fragment.host, caret_layout::FragmentHost::TableCell { .. }))
    );
    let glyphs = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("table glyphs must resolve: {error}"));
    let first_glyph_x = glyphs
        .runs
        .iter()
        .find(|run| run.paragraph_id == first_paragraph)
        .and_then(|run| run.glyphs.first())
        .map(|glyph| glyph.x_pt)
        .unwrap_or_else(|| panic!("first cell must render a glyph"));
    let laid_out = snapshot
        .paragraph_by_id(&first_paragraph)
        .unwrap_or_else(|| panic!("cell paragraph must be laid out"));
    let cell = laid_out
        .container
        .innermost_cell()
        .unwrap_or_else(|| panic!("cell paragraph container must record the table cell"));
    assert_eq!(cell.table_id, table_id);
    assert!(page.layout.table_fragments[0].row_range == (0..2));

    let first_pos = Pos {
        story: StoryId::TableCell {
            table_id: table_id.clone(),
            row_id: row0_id,
            cell_id: first_cell_id,
        },
        paragraph_id: first_paragraph,
        offset: 0,
        affinity: Affinity::Downstream,
    };
    let first_caret = snapshot
        .caret_geometry(&first_pos, VisualAffinity::Downstream)
        .unwrap_or_else(|| panic!("cell caret geometry must resolve"));
    assert!(first_caret.x_pt >= page.margin_left_pt);
    assert!(first_caret.y0_pt >= page.margin_top_pt);
    assert!(first_caret.y1_pt > first_caret.y0_pt);
    let guidelines = snapshot.table_guidelines(
        snapshot
            .paragraph_by_id(&first_pos.paragraph_id)
            .unwrap_or_else(|| panic!("缺少单元格段落"))
            .container
            .innermost_cell()
            .unwrap_or_else(|| panic!("缺少单元格路径")),
    );
    assert_eq!(
        guidelines.len(),
        1,
        "focused cell must publish one guideline rect"
    );
    assert_eq!(guidelines[0].page_index, first_caret.page_index);
    assert!(guidelines[0].x1_pt > guidelines[0].x0_pt);
    assert!(guidelines[0].y1_pt > guidelines[0].y0_pt);
    assert!(
        (first_glyph_x - first_caret.x_pt).abs() < 0.01,
        "cell glyph and caret must share the same x origin: {first_glyph_x} vs {}",
        first_caret.x_pt
    );
    let hit = snapshot
        .hit_test(
            first_caret.page_index,
            (first_caret.x_pt + 1.0).min(page.width_pt - 1.0),
            (first_caret.y0_pt + first_caret.y1_pt) / 2.0,
        )
        .unwrap_or_else(|| panic!("cell hit must resolve"));
    assert_eq!(hit.position.paragraph_id, first_pos.paragraph_id);
    assert_eq!(hit.position.story, first_pos.story);
}

#[test]
fn table_cell_inline_math_is_measured_and_projected() {
    let inline_math = caret_doc::InlineMath {
        id: NodeId::generate(),
        math_tree: empty_math_tree(),
    };
    let inline_id = inline_math.id.clone();
    let mut paragraph = Paragraph::empty(NodeId::generate());
    paragraph.inlines = vec![ParagraphContent::Math(inline_math)];
    let cell = TableCell {
        id: NodeId::generate(),
        alignment: None,
        blocks: vec![Block::Paragraph(paragraph).into()],
    };
    let table = Table {
        alignment_ranges: Vec::new(),
        id: NodeId::generate(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![cell],
        }],
    };
    let mut document = Document::blank();
    document.body = vec![Block::Table(table).into()];
    let snapshot = layout_document(&document);
    let page = &snapshot.pages[0];
    let projection = snapshot
        .math_projection(0, &inline_id)
        .unwrap_or_else(|| panic!("cell inline math must have a page projection"));
    assert!(projection.object_x_pt >= page.margin_left_pt);
    assert!(projection.object_x_pt > page.margin_left_pt);
    snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("cell inline math glyphs must extract: {error}"));
}

#[test]
fn table_cell_block_measurements_place_multiple_paragraphs() {
    let cell = TableCell {
        id: NodeId::generate(),
        alignment: None,
        blocks: vec![
            Block::Paragraph(paragraph("first")).into(),
            Block::Paragraph(paragraph("second")).into(),
        ],
    };
    let table = Table {
        alignment_ranges: Vec::new(),
        id: NodeId::generate(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![cell],
        }],
    };
    let mut document = Document::blank();
    document.body = vec![Block::Table(table).into()];
    let snapshot = layout_document(&document);
    let grid = snapshot
        .table_layouts
        .values()
        .next()
        .unwrap_or_else(|| panic!("table grid must be registered"));
    let cell_geometry = &grid.rows[0].cells[0];
    assert_eq!(cell_geometry.blocks.len(), 2);
    assert!(cell_geometry.blocks[1].top_pt > cell_geometry.blocks[0].top_pt);
    assert!(
        cell_geometry.blocks[1].first_baseline_y_pt > cell_geometry.blocks[0].first_baseline_y_pt
    );
    let page = &snapshot.pages[0];
    let cell_fragments = page
        .layout
        .fragments
        .iter()
        .filter(|fragment| matches!(fragment.host, caret_layout::FragmentHost::TableCell { .. }))
        .collect::<Vec<_>>();
    assert_eq!(cell_fragments.len(), 2);
}

#[test]
fn table_cell_guidelines_use_symmetric_mesh_rects() {
    let table = Table {
        alignment_ranges: Vec::new(),
        id: NodeId::generate(),
        rows: (0..2)
            .map(|_| TableRow {
                id: NodeId::generate(),
                cells: (0..3)
                    .map(|_| TableCell {
                        id: NodeId::generate(),
                        alignment: None,
                        blocks: vec![Block::Paragraph(paragraph("")).into()],
                    })
                    .collect(),
            })
            .collect(),
    };
    let table_id = table.id.clone();
    let row0 = table.rows[0].clone();
    let row1 = table.rows[1].clone();
    let mut document = Document::blank();
    document.body = vec![Block::Table(table).into()];
    let snapshot = layout_document(&document);
    let rect_for = |row: &TableRow, cell: &TableCell| {
        let paragraph = cell
            .blocks
            .iter()
            .find_map(|block| match &**block {
                Block::Paragraph(paragraph) => Some(paragraph),
                _ => None,
            })
            .unwrap_or_else(|| panic!("cell paragraph"));
        let pos = Pos {
            story: StoryId::TableCell {
                table_id: table_id.clone(),
                row_id: row.id.clone(),
                cell_id: cell.id.clone(),
            },
            paragraph_id: paragraph.id.clone(),
            offset: 0,
            affinity: Affinity::Upstream,
        };
        snapshot
            .table_guidelines(
                snapshot
                    .paragraph_by_id(&pos.paragraph_id)
                    .unwrap_or_else(|| panic!("缺少单元格段落"))
                    .container
                    .innermost_cell()
                    .unwrap_or_else(|| panic!("缺少单元格路径")),
            )
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("cell guideline"))
    };
    let grid = snapshot
        .table_layouts
        .get(&table_id)
        .unwrap_or_else(|| panic!("table grid"));
    let page = &snapshot.pages[0];
    let fragment = page
        .layout
        .table_fragments
        .first()
        .unwrap_or_else(|| panic!("table fragment"));
    let table_origin_x = page.margin_left_pt + f64::from(fragment.x_offset_pt);
    let left = rect_for(&row0, &row0.cells[0]);
    let middle = rect_for(&row0, &row0.cells[1]);
    let right = rect_for(&row0, &row0.cells[2]);
    let lower = rect_for(&row1, &row1.cells[0]);
    assert!((left.x0_pt - table_origin_x).abs() < 0.01);
    assert!((right.x1_pt - (table_origin_x + grid.width_pt)).abs() < 0.01);
    assert!((left.x1_pt - middle.x0_pt).abs() < 0.01);
    assert!((middle.x1_pt - right.x0_pt).abs() < 0.01);
    assert!((left.x1_pt - left.x0_pt - (right.x1_pt - right.x0_pt)).abs() < 0.01);
    for (index, guideline) in [&left, &middle, &right].into_iter().enumerate() {
        let origin = table_origin_x;
        assert!((guideline.x0_pt - (origin + grid.vertical_rule_positions[index])).abs() < 0.01);
        assert!(
            (guideline.x1_pt - (origin + grid.vertical_rule_positions[index + 1])).abs() < 0.01
        );
    }
    let middle_cell = &grid.rows[0].cells[1];
    let padding_hit = snapshot
        .hit_test(
            0,
            table_origin_x + middle_cell.content_x_pt - 2.0,
            page.margin_top_pt + f64::from(fragment.y_offset_pt) + middle_cell.content_y_pt + 2.0,
        )
        .unwrap_or_else(|| panic!("padding click must stay inside the middle cell hit clip"));
    let middle_paragraph = row0.cells[1]
        .blocks
        .iter()
        .find_map(|block| match &**block {
            Block::Paragraph(paragraph) => Some(paragraph),
            _ => None,
        })
        .unwrap_or_else(|| panic!("middle cell paragraph"));
    assert_eq!(padding_hit.position.paragraph_id, middle_paragraph.id);
    assert!(
        (lower.y0_pt
            - (page.margin_top_pt + f64::from(fragment.y_offset_pt) + grid.rows[1].top_pt))
            .abs()
            < 0.01
    );
    assert!((left.y1_pt - lower.y0_pt).abs() < 0.01);
    let highlight = snapshot
        .atomic_block_geometry(std::slice::from_ref(&table_id))
        .unwrap_or_else(|| panic!("缺少表格投影"));
    assert_eq!(highlight.len(), 1);
    let expected_y0 = page.margin_top_pt + f64::from(fragment.y_offset_pt);
    let expected_y1 = expected_y0 + grid.height_pt;
    assert!((highlight[0].x0_pt - table_origin_x).abs() < 0.01);
    assert!((highlight[0].x1_pt - (table_origin_x + grid.width_pt)).abs() < 0.01);
    assert!((highlight[0].y0_pt - expected_y0).abs() < 0.01);
    assert!((highlight[0].y1_pt - expected_y1).abs() < 0.01);
}

#[test]
fn table_cell_display_equation_is_measured_projected_and_drawn() {
    let equation = Equation {
        id: NodeId::generate(),
        math_tree: empty_math_tree(),
    };
    let equation_id = equation.id.clone();
    let table = Table {
        alignment_ranges: Vec::new(),
        id: NodeId::generate(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![TableCell {
                id: NodeId::generate(),
                alignment: None,
                blocks: vec![Block::Equation(equation).into()],
            }],
        }],
    };
    let mut document = Document::blank();
    document.body = vec![Block::Table(table).into()];
    let snapshot = layout_document(&document);
    assert!(snapshot.math_blocks.contains_key(&equation_id));
    let page = &snapshot.pages[0];
    assert_eq!(page.table_math_placements.len(), 1);
    let placement = &page.table_math_placements[0];
    assert_eq!(placement.math_id, equation_id);
    assert!(placement.object_x_pt >= page.margin_left_pt);
    assert!(placement.baseline_y_pt > page.margin_top_pt);
    let geometry = snapshot
        .atomic_block_geometry(std::slice::from_ref(&equation_id))
        .unwrap_or_else(|| panic!("cell equation must publish block geometry"));
    assert_eq!(geometry.len(), 1);
    assert!(geometry[0].x1_pt > geometry[0].x0_pt);
    assert!(geometry[0].y1_pt > geometry[0].y0_pt);
    assert!(geometry[0].x1_pt <= page.width_pt);
    let glyphs = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("cell equation glyphs must extract: {error}"));
    assert!(glyphs.shapes.len() >= 4, "table borders must still render");
}

#[test]
fn table_cell_align_is_measured_and_projected() {
    let align = Align {
        id: NodeId::generate(),
        rows: vec![MathAlignRow {
            id: NodeId::generate(),
            cells: vec![empty_math_tree()],
        }],
    };
    let align_id = align.id.clone();
    let table = Table {
        alignment_ranges: Vec::new(),
        id: NodeId::generate(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![TableCell {
                id: NodeId::generate(),
                alignment: None,
                blocks: vec![Block::Align(align).into()],
            }],
        }],
    };
    let mut document = Document::blank();
    document.body = vec![Block::Table(table).into()];
    let snapshot = layout_document(&document);
    assert!(snapshot.math_blocks.contains_key(&align_id));
    let page = &snapshot.pages[0];
    assert_eq!(page.table_math_placements.len(), 1);
    assert_eq!(page.table_math_placements[0].math_id, align_id);
    let projection = snapshot
        .math_projection(0, &align_id)
        .unwrap_or_else(|| panic!("cell align must publish a page projection"));
    let math_layout = snapshot
        .math_blocks
        .get(&align_id)
        .unwrap_or_else(|| panic!("cell align must retain its math layout"));
    assert_eq!(projection.row_clips.len(), math_layout.row_clips.len());
    for (projected, source) in projection.row_clips.iter().zip(&math_layout.row_clips) {
        assert_eq!(Some(&projected.row_id), source.row_id.as_ref());
        assert!((projected.y0_pt - (projection.baseline_y_pt + source.y0)).abs() < 1e-6);
        assert!((projected.y1_pt - (projection.baseline_y_pt + source.y1)).abs() < 1e-6);
    }
    assert_eq!(
        projection.row_baselines.len(),
        math_layout.row_baselines.len()
    );
    for (projected, source) in projection
        .row_baselines
        .iter()
        .zip(&math_layout.row_baselines)
    {
        assert!(
            (projected.baseline_y_pt - (projection.baseline_y_pt + source.baseline)).abs() < 1e-6
        );
    }
    assert!(
        snapshot
            .atomic_block_geometry(std::slice::from_ref(&align_id))
            .is_some(),
        "cell align must publish block geometry"
    );
    snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("cell align glyphs must extract: {error}"));
}

#[test]
fn table_cell_environment_title_and_body_are_laid_out() {
    let environment = BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        alignment: None,
        title: Some(paragraph("title")),
        children: vec![Block::Paragraph(paragraph("body")).into()],
    };
    let environment_id = environment.id.clone();
    let title_id = environment
        .title
        .as_ref()
        .map(|title| title.id.clone())
        .unwrap_or_else(|| panic!("environment must have a title"));
    let table = Table {
        alignment_ranges: Vec::new(),
        id: NodeId::generate(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![TableCell {
                id: NodeId::generate(),
                alignment: None,
                blocks: vec![Block::Environment(environment).into()],
            }],
        }],
    };
    let mut document = Document::blank();
    document.body = vec![Block::Table(table).into()];
    let snapshot = layout_document(&document);
    let title = snapshot
        .paragraph_by_id(&title_id)
        .unwrap_or_else(|| panic!("cell environment title must be laid out"));
    assert_eq!(
        title.story,
        StoryId::EnvironmentTitle(environment_id.clone())
    );
    let page = &snapshot.pages[0];
    assert!(
        page.layout
            .fragments
            .iter()
            .filter(|fragment| matches!(
                fragment.host,
                caret_layout::FragmentHost::TableCell { .. }
            ))
            .count()
            >= 2
    );
    assert!(snapshot.page_glyphs(0).is_ok());
}

#[test]
fn hidden_tall_cell_math_degrades_to_empty_highlight_instead_of_stale_error() {
    let equation = Equation {
        id: NodeId::generate(),
        math_tree: empty_math_tree(),
    };
    let equation_id = equation.id.clone();
    let mut blocks: Vec<std::sync::Arc<Block>> = (0..40)
        .map(|index| std::sync::Arc::new(Block::Paragraph(paragraph(&format!("line {index}")))))
        .collect();
    blocks.push(Block::Equation(equation).into());
    let table = Table {
        alignment_ranges: Vec::new(),
        id: NodeId::generate(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![TableCell {
                id: NodeId::generate(),
                alignment: None,
                blocks,
            }],
        }],
    };
    let mut document = Document::blank();
    document.body = vec![Block::Table(table).into()];
    let snapshot = layout_document(&document);
    assert!(snapshot.is_hidden_table_math(&equation_id));
    assert_eq!(
        snapshot.atomic_block_geometry(std::slice::from_ref(&equation_id)),
        Some(Vec::new()),
        "hidden table math must degrade to empty highlight, not stale error"
    );
}

#[test]
fn tall_cell_only_publishes_fragments_inside_the_page_content_box() {
    let table = Table {
        alignment_ranges: Vec::new(),
        id: NodeId::generate(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![TableCell {
                id: NodeId::generate(),
                alignment: None,
                blocks: (0..60)
                    .map(|index| {
                        std::sync::Arc::new(Block::Paragraph(paragraph(&format!("line {index}"))))
                    })
                    .collect(),
            }],
        }],
    };
    let mut document = Document::blank();
    document.body = vec![Block::Table(table).into()];
    let snapshot = layout_document(&document);
    assert_eq!(snapshot.pages.len(), 1);
    let page = &snapshot.pages[0];
    let content_height_pt = page.height_pt - page.margin_top_pt - page.margin_bottom_pt;
    assert!(!page.layout.fragments.is_empty());
    assert!(page.layout.fragments.len() < 60);
    for fragment in &page.layout.fragments {
        assert!(
            f64::from(fragment.y_offset_pt) <= content_height_pt,
            "cell paragraph fragment must stay inside page content"
        );
    }
    snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("clipped tall cell glyphs must extract: {error}"));
}

#[test]
fn body_before_table_keeps_cell_paragraph_indices_and_hit_geometry_consistent() {
    let body_paragraph = paragraph("BODYTEXT");
    let body_id = body_paragraph.id.clone();
    let cell_paragraph = paragraph("CELLTEXT");
    let cell_id = cell_paragraph.id.clone();
    let table = Table {
        alignment_ranges: Vec::new(),
        id: NodeId::generate(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![TableCell {
                id: NodeId::generate(),
                alignment: None,
                blocks: vec![Block::Paragraph(cell_paragraph).into()],
            }],
        }],
    };
    let table_id = table.id.clone();
    let table_row_id = table.rows[0].id.clone();
    let table_cell_id = table.rows[0].cells[0].id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(body_paragraph).into(),
        Block::Table(table).into(),
    ];
    let snapshot = layout_document(&document);
    assert_eq!(snapshot.paragraphs.len(), 2);

    let body = snapshot
        .paragraph_by_id(&body_id)
        .unwrap_or_else(|| panic!("body paragraph must be laid out"));
    let cell = snapshot
        .paragraph_by_id(&cell_id)
        .unwrap_or_else(|| panic!("cell paragraph must be laid out"));
    assert_eq!(body.story, StoryId::Body);
    assert_eq!(
        cell.story,
        StoryId::TableCell {
            table_id: table_id.clone(),
            row_id: table_row_id.clone(),
            cell_id: table_cell_id.clone(),
        }
    );

    let page = &snapshot.pages[0];
    let body_fragments = page
        .layout
        .fragments
        .iter()
        .filter(|fragment| fragment.paragraph_id == body_id)
        .count();
    let cell_fragments = page
        .layout
        .fragments
        .iter()
        .filter(|fragment| fragment.paragraph_id == cell_id)
        .count();
    assert_eq!(body_fragments, 1, "body paragraph must have one fragment");
    assert_eq!(cell_fragments, 1, "cell paragraph must have one fragment");

    let cell_position = Pos {
        story: cell.story.clone(),
        paragraph_id: cell_id.clone(),
        offset: 0,
        affinity: Affinity::Upstream,
    };
    let caret = snapshot
        .caret_geometry(&cell_position, VisualAffinity::Upstream)
        .unwrap_or_else(|| panic!("cell caret geometry must exist"));
    let grid = snapshot
        .table_layouts
        .get(&table_id)
        .unwrap_or_else(|| panic!("table grid must be laid out"));
    let grid_cell = &grid.rows[0].cells[0];
    assert!(caret.x_pt >= page.margin_left_pt + grid_cell.content_x_pt - 0.01);
    assert!(
        caret.x_pt
            <= page.margin_left_pt + grid_cell.content_x_pt + grid_cell.content_width_pt + 0.01
    );

    let body_hit = snapshot
        .hit_test(
            0,
            page.margin_left_pt + 5.0,
            page.margin_top_pt + f64::from(body.layout.paragraph.lines[0].metrics.height_pt),
        )
        .unwrap_or_else(|| panic!("body hit must resolve"));
    assert_eq!(body_hit.position.paragraph_id, body_id);
    let cell_clip = cell.line_locations[0]
        .as_ref()
        .and_then(|location| location.clip)
        .unwrap_or_else(|| panic!("cell line must publish its clip"));
    let cell_hit = snapshot
        .hit_test(0, cell_clip.x0_pt + 2.0, cell_clip.y0_pt + 2.0)
        .unwrap_or_else(|| panic!("cell hit must resolve"));
    assert_eq!(cell_hit.position.paragraph_id, cell_id);
    assert_eq!(cell_hit.position.story, cell.story);

    // 点在单元格边框/内边距区域也必须命中该单元格，而不是落到表前正文。
    let cell_location = cell.line_locations[0]
        .as_ref()
        .unwrap_or_else(|| panic!("cell line location must exist"));
    let hit_clip = cell_location
        .hit_clip
        .unwrap_or_else(|| panic!("cell line must publish hit clip"));
    assert!(
        hit_clip.x0_pt < cell_clip.x0_pt,
        "hit clip must include horizontal inset"
    );
    for x_pt in [
        hit_clip.x0_pt + 0.5,
        cell_clip.x0_pt - 1.5,
        cell_clip.x1_pt + 1.5,
    ] {
        let padding_hit = snapshot
            .hit_test(0, x_pt, hit_clip.y0_pt + 0.5)
            .unwrap_or_else(|| panic!("cell padding hit must resolve at {x_pt}"));
        assert_eq!(padding_hit.position.paragraph_id, cell_id);
    }

    let glyphs = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("glyphs must extract: {error}"));
    assert!(!glyphs.runs.is_empty());
}

#[test]
fn paragraph_after_table_keeps_its_page_fragment_and_caret() {
    let body_paragraph = paragraph("BODYTEXT");
    let body_id = body_paragraph.id.clone();
    let cell_paragraph = paragraph("CELLTEXT");
    let cell_id = cell_paragraph.id.clone();
    let after_paragraph = paragraph("AFTERTEXT");
    let after_id = after_paragraph.id.clone();
    let table = Table {
        alignment_ranges: Vec::new(),
        id: NodeId::generate(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![TableCell {
                id: NodeId::generate(),
                alignment: None,
                blocks: vec![Block::Paragraph(cell_paragraph).into()],
            }],
        }],
    };
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(body_paragraph).into(),
        Block::Table(table).into(),
        Block::Paragraph(after_paragraph).into(),
    ];
    let snapshot = layout_document(&document);
    assert_eq!(snapshot.paragraphs.len(), 3);
    let page = &snapshot.pages[0];
    assert_eq!(
        page.layout
            .fragments
            .iter()
            .filter(|fragment| fragment.paragraph_id == body_id)
            .count(),
        1,
        "body paragraph must have exactly one fragment"
    );
    assert_eq!(
        page.layout
            .fragments
            .iter()
            .filter(|fragment| fragment.paragraph_id == cell_id)
            .count(),
        1,
        "cell paragraph must have exactly one fragment"
    );
    assert_eq!(
        page.layout
            .fragments
            .iter()
            .filter(|fragment| fragment.paragraph_id == after_id)
            .count(),
        1,
        "paragraph after the table must keep its own fragment"
    );
    let after = snapshot
        .paragraph_by_id(&after_id)
        .unwrap_or_else(|| panic!("paragraph after table must be laid out"));
    assert_eq!(after.story, StoryId::Body);
    let caret = snapshot
        .caret_geometry(
            &Pos {
                story: StoryId::Body,
                paragraph_id: after_id.clone(),
                offset: 0,
                affinity: Affinity::Upstream,
            },
            VisualAffinity::Upstream,
        )
        .unwrap_or_else(|| panic!("caret after table must exist"));
    assert!((caret.x_pt - page.margin_left_pt).abs() < 0.01);
    let after_fragment = page
        .layout
        .fragments
        .iter()
        .find(|fragment| fragment.paragraph_id == after_id)
        .unwrap_or_else(|| panic!("fragment after table must exist"));
    let hit = snapshot
        .hit_test(
            0,
            page.margin_left_pt + 5.0,
            page.margin_top_pt + f64::from(after_fragment.y_offset_pt) + 5.0,
        )
        .unwrap_or_else(|| panic!("hit after table must resolve"));
    assert_eq!(hit.position.paragraph_id, after_id);
}

#[test]
fn parallel_paragraph_shaping_matches_serial_output_for_multilingual_math_and_tables()
-> Result<(), Box<dyn std::error::Error>> {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    let samples = [
        ("zh-Hans", "中文排版段落测试，包含标点与混排 English 123。"),
        (
            "en-US",
            "English paragraph shaping with punctuation and 👩‍🔬 emoji.",
        ),
        ("ja-JP", "日本語の段落レイアウトと改行の検証テキスト。"),
        ("ar", "العربية اختبار تشكيل الفقرات وتقسيم الأسطر."),
        (
            "ru-RU",
            "Кириллица проверка многопоточного формирования абзацев.",
        ),
        ("el-GR", "Ελληνικά δοκιμή παράλληλης διάταξης παραγράφων."),
    ];
    let mut document = Document::blank();
    document.body.clear();
    for index in 0..120 {
        if index == 25 || index == 85 {
            let cell_a = paragraph(&format!("Table cell A-{index} 中文"));
            let cell_b = paragraph(&format!("Table cell B-{index} English"));
            document.body.push(Arc::new(Block::Table(Table {
                id: NodeId::generate(),
                alignment_ranges: Vec::new(),
                rows: vec![TableRow {
                    id: NodeId::generate(),
                    cells: vec![
                        TableCell {
                            id: NodeId::generate(),
                            alignment: None,
                            blocks: vec![Arc::new(Block::Paragraph(cell_a))],
                        },
                        TableCell {
                            id: NodeId::generate(),
                            alignment: None,
                            blocks: vec![Arc::new(Block::Paragraph(cell_b))],
                        },
                    ],
                }],
            })));
            continue;
        }
        if index == 50 {
            document.body.push(Arc::new(Block::Equation(Equation {
                id: NodeId::generate(),
                math_tree: empty_math_tree(),
            })));
            continue;
        }
        let (lang, text) = samples[index % samples.len()];
        let mut p = paragraph(&format!("{index}: {text}"));
        p.language = Some(lang.to_owned());
        if index == 40 || index == 95 {
            p.inlines.push(ParagraphContent::Math(InlineMath {
                id: NodeId::generate(),
                math_tree: empty_math_tree(),
            }));
        }
        document.body.push(Arc::new(Block::Paragraph(p)));
    }

    let base_catalog = test_system_font_catalog();
    let style = ShapingStyle::new(1200);
    let mut serial_service = DocumentLayoutService::new();
    let mut serial_catalog = base_catalog.clone();
    let serial =
        serial_service.layout_with_workers(&document, 1, &mut serial_catalog, &style, 1, None)?;
    let serial_json = serde_json::to_string(&crate::DocumentLayoutView::from(&serial))?;

    for workers in [2usize, 4] {
        let mut parallel_service = DocumentLayoutService::new();
        let mut parallel_catalog = base_catalog.clone();
        let parallel = parallel_service.layout_with_workers(
            &document,
            1,
            &mut parallel_catalog,
            &style,
            workers,
            None,
        )?;
        let parallel_json = serde_json::to_string(&crate::DocumentLayoutView::from(&parallel))?;
        assert_eq!(
            parallel_json, serial_json,
            "parallel layout with {workers} workers must match serial output byte-for-byte"
        );
    }

    // 预取消标志应使并行路径立即返回 Cancelled，不遗留后台线程。
    let cancelled = AtomicBool::new(true);
    let mut cancel_service = DocumentLayoutService::new();
    let mut cancel_catalog = base_catalog;
    assert!(matches!(
        cancel_service.layout_with_workers(
            &document,
            1,
            &mut cancel_catalog,
            &style,
            4,
            Some(&cancelled),
        ),
        Err(DocumentLayoutError::Cancelled)
    ));
    Ok(())
}
