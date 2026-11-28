//! 验证页面字形快照、裁剪与栅格缓存。

use caret_doc::{
    Block, BlockEnvironment, BlockEnvironmentKind, Document, Equation, InlineEnvironment,
    InlineEnvironmentKind, InlineMath, NodeId, Paragraph, ParagraphContent, ParagraphLineSpacing,
    Run, Table, TableCell, TableRow, TextFlow,
};
use caret_layout::{FontCatalog, PositionedGlyphLayoutItem, ShapingStyle};

use crate::{DocumentLayoutService, DocumentLayoutSnapshot};

use super::{PageGlyphError, PageGlyphRasterizer};

fn text_run(text: &str, language: Option<&str>) -> ParagraphContent {
    text_flow(Run {
        text: text.to_owned(),
        language: language.map(str::to_owned),
        props: Default::default(),
        extra: Default::default(),
    })
}

fn document_with_text(text: &str) -> Document {
    let mut document = Document::blank();
    let Block::Paragraph(paragraph) = &mut document.body[0] else {
        panic!("blank document should contain a paragraph");
    };
    paragraph.inlines = vec![text_run(text, Some("en"))];
    document
}

fn document_with_multilingual_paragraphs() -> Document {
    let mut document = Document::blank();
    let Block::Paragraph(english) = document.body.remove(0) else {
        panic!("blank document should contain a paragraph");
    };
    let mut arabic = Paragraph::empty(NodeId::generate());
    arabic.language = Some("ar".to_owned());
    arabic.inlines = vec![text_run("العربية", None)];
    document.body = vec![Block::Paragraph(english), Block::Paragraph(arabic)];
    document
}

fn layout(document: &Document) -> DocumentLayoutSnapshot {
    let mut catalog =
        FontCatalog::system().unwrap_or_else(|error| panic!("font catalog failed: {error}"));
    DocumentLayoutService::new()
        .layout(document, 17, &mut catalog, &ShapingStyle::new(1200))
        .unwrap_or_else(|error| panic!("document layout failed: {error}"))
}

fn text_flow(run: Run) -> ParagraphContent {
    ParagraphContent::Text(TextFlow {
        runs: vec![run],
        extra: Default::default(),
    })
}

#[test]
fn paragraph_glyphs_keep_one_anchor_across_mixed_scripts() {
    for text in [
        "English！",
        "！English",
        "English中文",
        "中文English",
        "العربية",
    ] {
        let snapshot = layout(&document_with_text(text));
        let page = snapshot
            .page_glyphs(0)
            .unwrap_or_else(|error| panic!("glyph extraction failed for {text:?}: {error}"));
        let first_baseline = page
            .runs
            .iter()
            .flat_map(|run| &run.glyphs)
            .next()
            .unwrap_or_else(|| panic!("paragraph has no glyphs: {text:?}"))
            .baseline_y_pt;
        assert!(
            page.runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .all(|glyph| glyph.baseline_y_pt == first_baseline),
            "mixed scripts changed the paragraph baseline for {text:?}"
        );
    }

    let multilingual = layout(&document_with_multilingual_paragraphs());
    assert_eq!(multilingual.paragraphs.len(), 2);
}

#[test]
fn inline_alignment_preserves_glyphs_in_both_regions_and_the_rest_of_the_page() {
    for alignment in ["center", "right"] {
        let mut document = document_with_text("A");
        let Block::Paragraph(paragraph) = &mut document.body[0] else {
            panic!("blank document should contain a paragraph");
        };
        let aligned_id = paragraph.id.clone();
        paragraph
            .inlines
            .push(ParagraphContent::Environment(InlineEnvironment {
                id: NodeId::generate(),
                kind: InlineEnvironmentKind::Alignment,
                definition_id: None,
                props: [("alignment".to_owned(), alignment.into())].into(),
                children: vec![text_run("B", Some("en"))],
                extra: Default::default(),
            }));
        let other_id = NodeId::generate();
        let mut other = Paragraph::empty(other_id.clone());
        other.inlines.push(text_run("C", Some("en")));
        document.body.push(Block::Paragraph(other));

        let snapshot = layout(&document);
        let page = snapshot
            .page_glyphs(0)
            .unwrap_or_else(|error| panic!("{alignment} page glyphs failed: {error}"));
        let aligned_glyphs = page
            .runs
            .iter()
            .filter(|run| run.paragraph_id == aligned_id)
            .flat_map(|run| &run.glyphs)
            .collect::<Vec<_>>();
        assert_eq!(aligned_glyphs.len(), 2);
        assert!(aligned_glyphs[1].x_pt > aligned_glyphs[0].x_pt + 100.0);
        assert_eq!(
            aligned_glyphs[0].baseline_y_pt,
            aligned_glyphs[1].baseline_y_pt
        );
        assert_eq!(
            page.runs
                .iter()
                .filter(|run| run.paragraph_id == other_id)
                .map(|run| run.glyphs.len())
                .sum::<usize>(),
            1
        );
    }
}

#[test]
fn blank_page_has_no_glyphs_and_invalid_page_is_rejected() {
    let snapshot = layout(&Document::blank());
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("blank page glyphs failed: {error}"));
    assert!(page.runs.is_empty());
    assert_eq!(page.page_index, 0);
    assert_eq!(page.document_generation, 17);
    assert_eq!(page.font_generation, snapshot.font_generation);
    assert_eq!(page.session_id, snapshot.session_id);
    assert_eq!(
        snapshot.page_glyphs(snapshot.pages.len()),
        Err(PageGlyphError::InvalidPageIndex)
    );
}

#[test]
fn natural_line_spacing_does_not_add_a_line_clip() {
    let snapshot = layout(&document_with_text("A tall line"));
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("natural line glyphs failed: {error}"));
    assert!(!page.runs.is_empty());
    assert!(page.runs.iter().all(|run| run.line_clip_y_pt.is_none()));
}

#[test]
fn inline_math_uses_math_metrics_and_the_shared_page_glyph_path() {
    let parsed = caret_math::parse(r"\frac{1}{2}", caret_math::MathInputKind::Inline)
        .unwrap_or_else(|error| panic!("valid inline formula should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("inline formula should produce a MathTree");
    };
    let mut document = document_with_text("a");
    let Block::Paragraph(paragraph) = &mut document.body[0] else {
        panic!("blank document should contain a paragraph");
    };
    let paragraph_id = paragraph.id.clone();
    paragraph.inlines.push(ParagraphContent::Math(InlineMath {
        id: NodeId::generate(),
        math_tree,
        extra: Default::default(),
    }));
    paragraph.inlines.push(text_run("b", Some("en")));

    let snapshot = layout(&document);
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("math glyph extraction failed: {error}"));
    let laid_out = match snapshot.paragraph_by_id(&paragraph_id) {
        Some(paragraph) => paragraph,
        None => panic!("paragraph layout should exist"),
    };
    assert_eq!(laid_out.inline_math_layouts.len(), 1);
    assert!(laid_out.layout.layout.lines().next().is_some_and(|line| {
        line.items().any(|item| matches!(item, PositionedGlyphLayoutItem::InlineBox(box_item) if box_item.id == 0))
    }));
    assert!(
        page.runs
            .iter()
            .any(|run| { run.font.data.as_ref() == caret_font_roles::default_math_font() })
    );
    assert!(
        !page.decorations.is_empty(),
        "the fraction bar should share the page snapshot"
    );
}

#[test]
fn display_math_text_uses_body_parley_fonts_and_keeps_the_sidecar_in_the_page_snapshot() {
    let parsed = caret_math::parse(
        r"\textbf{ordinary text} + x",
        caret_math::MathInputKind::Inline,
    )
    .unwrap_or_else(|error| panic!("valid inline text should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("inline text should produce a MathTree");
    };
    let mut document = document_with_text("");
    let equation_id = NodeId::generate();
    document.body.push(Block::Equation(Equation {
        id: equation_id.clone(),
        math_tree,
        extra: Default::default(),
    }));

    let snapshot = layout(&document);
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("text-island glyph extraction failed: {error}"));
    assert!(
        !page.runs.is_empty(),
        "ordinary math text must resolve its engine-owned Parley sidecar"
    );
    assert!(
        page.runs
            .iter()
            .any(|run| { run.font.data.as_ref() != caret_font_roles::default_math_font() }),
        "ordinary text in a display formula must use the body font role"
    );
    let math_layout = &snapshot.math_blocks[&equation_id];
    let text_flow_box = math_layout
        .nodes
        .iter()
        .find(|node| node.is_text_flow && node.text_run_index.is_some())
        .unwrap_or_else(|| panic!("text flow should retain its layout box"));
    assert!(text_flow_box.y < 0.0);
    assert!(text_flow_box.baseline.abs() < 0.01);
    assert!((text_flow_box.y + math_layout.ascent).abs() < 0.01);
    let math_fragment = &snapshot.pages[0].layout.math_fragments[0];
    let expected_baseline = snapshot.pages[0].margin_top_pt
        + f64::from(math_fragment.y_offset_pt)
        + f64::from(math_fragment.baseline_pt);
    assert!(
        page.runs
            .iter()
            .flat_map(|run| &run.glyphs)
            .all(|glyph| { (glyph.baseline_y_pt - expected_baseline).abs() < 0.05 })
    );
}

#[test]
fn mandatory_breaks_in_math_textflow_keep_multiline_metrics_and_page_glyphs() {
    let mut document = document_with_text("");
    let equation_id = NodeId::generate();
    let math_tree = caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![caret_doc::MathContent::Text(TextFlow {
                runs: ["first\u{0085}", "second"]
                    .into_iter()
                    .map(|text| Run {
                        text: text.to_owned(),
                        language: None,
                        props: Default::default(),
                        extra: Default::default(),
                    })
                    .collect(),
                extra: Default::default(),
            })],
            extra: Default::default(),
        },
        extra: Default::default(),
    };
    document.body.push(Block::Equation(Equation {
        id: equation_id.clone(),
        math_tree,
        extra: Default::default(),
    }));

    let snapshot = layout(&document);
    let text_layout = snapshot
        .math_text_layouts_for_block(&equation_id)
        .unwrap_or_else(|| panic!("equation sidecars should exist"))
        .values()
        .next()
        .unwrap_or_else(|| panic!("the equation should retain its text layout"));
    assert_eq!(text_layout.layout.layout.lines().count(), 2);
    assert!(text_layout.layout.metrics.ascent_pt > 0.0);
    assert!(text_layout.layout.metrics.descent_pt > 0.0);
    let nodes = &snapshot.math_blocks[&equation_id].nodes;
    let first_run = nodes
        .iter()
        .find(|node| node.text_run_index == Some(0))
        .unwrap_or_else(|| panic!("first Run geometry missing"));
    let second_run = nodes
        .iter()
        .find(|node| node.text_run_index == Some(1))
        .unwrap_or_else(|| panic!("second Run geometry missing"));
    assert!(second_run.y > first_run.y);
    assert!(second_run.y + second_run.height > first_run.y + first_run.height);

    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("multiline text glyph extraction failed: {error}"));
    let baselines = page
        .runs
        .iter()
        .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.baseline_y_pt))
        .collect::<Vec<_>>();
    let min_baseline = baselines
        .iter()
        .copied()
        .reduce(f64::min)
        .unwrap_or_else(|| panic!("the text island should produce glyphs"));
    let max_baseline = baselines
        .iter()
        .copied()
        .reduce(f64::max)
        .unwrap_or_else(|| panic!("the text island should produce glyphs"));
    assert!(max_baseline - min_baseline > 5.0);
    let second_glyph = page
        .runs
        .iter()
        .flat_map(|run| &run.glyphs)
        .find(|glyph| (glyph.baseline_y_pt - max_baseline).abs() < 0.01)
        .unwrap_or_else(|| panic!("second-line glyph missing"));
    let hit = snapshot
        .hit_test_math_text(0, second_glyph.x_pt, second_glyph.baseline_y_pt)
        .unwrap_or_else(|| panic!("second-line glyph should be hittable"));
    assert_eq!(
        Some(hit.caret),
        snapshot.math_text_caret_geometry(&hit.target, &hit.position, hit.visual_affinity)
    );
}

#[test]
fn multiline_math_text_environment_box_only_covers_its_line() {
    let text = |value: &str| {
        caret_doc::MathContent::Text(TextFlow {
            runs: vec![Run {
                text: value.to_owned(),
                language: None,
                props: Default::default(),
                extra: Default::default(),
            }],
            extra: Default::default(),
        })
    };
    let environment_id = NodeId::generate();
    let equation_id = NodeId::generate();
    let mut document = document_with_text("");
    document.body.push(Block::Equation(Equation {
        id: equation_id.clone(),
        math_tree: caret_doc::MathTree {
            schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
            root: caret_doc::MathFlow {
                id: NodeId::generate(),
                content: vec![
                    text("first\n"),
                    caret_doc::MathContent::Environment(caret_doc::InlineEnvironment {
                        id: environment_id.clone(),
                        kind: caret_doc::InlineEnvironmentKind::Bold,
                        definition_id: None,
                        props: Default::default(),
                        children: vec![text("second")],
                        extra: Default::default(),
                    }),
                ],
                extra: Default::default(),
            },
            extra: Default::default(),
        },
        extra: Default::default(),
    }));
    let snapshot = layout(&document);
    let nodes = &snapshot.math_blocks[&equation_id].nodes;
    let first = nodes
        .iter()
        .find(|node| {
            node.text_run_index == Some(0) && node.path == [caret_doc::MathPathStep::Content(0)]
        })
        .unwrap_or_else(|| panic!("first line Run box missing"));
    let environment = nodes
        .iter()
        .find(|node| node.id.as_ref() == Some(&environment_id))
        .unwrap_or_else(|| panic!("environment box missing"));
    let second = nodes
        .iter()
        .find(|node| {
            node.text_run_index == Some(0)
                && node.path
                    == [
                        caret_doc::MathPathStep::Content(1),
                        caret_doc::MathPathStep::EnvironmentChild(0),
                    ]
        })
        .unwrap_or_else(|| panic!("second line Run box missing"));
    assert!(environment.y > first.y);
    assert!((environment.y - second.y).abs() < 0.01);
    assert!((environment.height - second.height).abs() < 0.01);
}

#[test]
fn math_text_run_and_environment_cover_the_trailing_empty_line_caret() {
    for text in ["a\n", "\n", "a\n\n", "a\u{0085}"] {
        let environment_id = NodeId::generate();
        let equation_id = NodeId::generate();
        let mut document = document_with_text("");
        document.body.push(Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree: caret_doc::MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root: caret_doc::MathFlow {
                    id: NodeId::generate(),
                    content: vec![caret_doc::MathContent::Environment(
                        caret_doc::InlineEnvironment {
                            id: environment_id.clone(),
                            kind: caret_doc::InlineEnvironmentKind::Bold,
                            definition_id: None,
                            props: Default::default(),
                            children: vec![caret_doc::MathContent::Text(TextFlow {
                                runs: vec![Run {
                                    text: text.to_owned(),
                                    language: None,
                                    props: Default::default(),
                                    extra: Default::default(),
                                }],
                                extra: Default::default(),
                            })],
                            extra: Default::default(),
                        },
                    )],
                    extra: Default::default(),
                },
                extra: Default::default(),
            },
            extra: Default::default(),
        }));
        let snapshot = layout(&document);
        let math = &snapshot.math_blocks[&equation_id];
        let (token, baseline) = math
            .items
            .iter()
            .find_map(|item| match item {
                caret_math::layout::MathItem::TextIsland {
                    token, baseline_y, ..
                } => Some((*token, *baseline_y)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("text island missing: {text:?}"));
        let sidecar = &snapshot
            .math_text_layouts_for_block(&equation_id)
            .unwrap_or_else(|| panic!("equation sidecars should exist"))[&token];
        let first_baseline = sidecar
            .layout
            .layout
            .lines()
            .next()
            .unwrap_or_else(|| panic!("first line missing: {text:?}"))
            .metrics()
            .baseline;
        let caret = sidecar
            .layout
            .cursor_geometry_at(text.len(), caret_layout::VisualAffinity::Downstream, 0.0)
            .unwrap_or_else(|| panic!("trailing caret missing: {text:?}"));
        let caret_y0 = baseline + caret.y0 - f64::from(first_baseline);
        let caret_y1 = baseline + caret.y1 - f64::from(first_baseline);
        for node in [
            math.nodes
                .iter()
                .find(|node| node.id.as_ref() == Some(&environment_id))
                .unwrap_or_else(|| panic!("environment box missing: {text:?}")),
            math.nodes
                .iter()
                .find(|node| node.text_run_index == Some(0))
                .unwrap_or_else(|| panic!("run box missing: {text:?}")),
        ] {
            assert!(node.y <= caret_y0 + 0.01, "{text:?}: {node:?}");
            assert!(
                node.y + node.height >= caret_y1 - 0.01,
                "{text:?}: {node:?}; caret bottom: {caret_y1}"
            );
        }
    }
}

#[test]
fn zero_advance_underlined_math_text_does_not_fail_page_glyph_extraction() {
    let parsed = caret_math::parse("\\text{\u{200b}}", caret_math::MathInputKind::Inline)
        .unwrap_or_else(|error| panic!("zero-width underlined text should parse: {error}"));
    let caret_math::ParsedMath::Tree(mut math_tree) = parsed else {
        panic!("underlined inline text should produce a MathTree");
    };
    let Some(caret_doc::MathContent::Text(flow)) = math_tree.root.content.first_mut() else {
        panic!("formula should contain a TextFlow");
    };
    let Some(run) = flow.runs.first_mut() else {
        panic!("TextFlow should contain its zero-width Run");
    };
    run.props
        .insert("underline".to_owned(), serde_json::Value::Bool(true));
    let mut document = document_with_text("");
    document.body.push(Block::Equation(Equation {
        id: NodeId::generate(),
        math_tree,
        extra: Default::default(),
    }));

    let snapshot = layout(&document);
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("zero-width text must not fail page extraction: {error}"));
    assert!(page.decorations.is_empty());
    let rasterized = PageGlyphRasterizer::default()
        .rasterize(&page, 1.0, [0.0, 0.0], [0, 0, 0, 255])
        .unwrap_or_else(|error| panic!("zero-width text must rasterize: {error}"));
    assert_eq!(rasterized.images.len(), 1);
}

#[test]
fn inline_math_operand_text_uses_body_parley_shaping() {
    let parsed = caret_math::parse(
        r"\frac{\text{ordinary text}}{x}",
        caret_math::MathInputKind::Inline,
    )
    .unwrap_or_else(|error| panic!("valid mixed formula should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("mixed inline formula should produce a MathTree");
    };
    let mut document = document_with_text("");
    let Block::Paragraph(paragraph) = &mut document.body[0] else {
        panic!("blank document should contain a paragraph");
    };
    paragraph.inlines = vec![ParagraphContent::Math(InlineMath {
        id: NodeId::generate(),
        math_tree,
        extra: Default::default(),
    })];

    let snapshot = layout(&document);
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("inline text-island extraction failed: {error}"));
    assert!(
        page.runs
            .iter()
            .any(|run| { run.font.data.as_ref() != caret_font_roles::default_math_font() })
    );
    assert!(
        page.runs
            .iter()
            .any(|run| { run.font.data.as_ref() == caret_font_roles::default_math_font() })
    );
}

#[test]
fn math_text_font_and_reset_commands_reach_parley_and_page_glyphs() {
    let parsed = caret_math::parse(
        r"\textsf{iiii}\texttt{iiii}\textbf{b\textmd{m}}\textit{i\textup{u}}",
        caret_math::MathInputKind::Equation,
    )
    .unwrap_or_else(|error| panic!("valid text font commands should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("text commands should produce an equation tree");
    };
    let equation_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![Block::Equation(Equation {
        id: equation_id.clone(),
        math_tree,
        extra: Default::default(),
    })];

    let snapshot = layout(&document);
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("math text glyph extraction failed: {error}"));
    let sidecars = snapshot
        .math_text_layouts_for_block(&equation_id)
        .unwrap_or_else(|| panic!("equation text should publish Parley sidecars"));
    let mut signatures = Vec::new();
    for sidecar in sidecars.values() {
        for line in sidecar.layout.layout.lines() {
            for item in line.items() {
                let PositionedGlyphLayoutItem::GlyphRun(run) = item else {
                    continue;
                };
                let range = run.run().text_range();
                let text = sidecar
                    .layout
                    .text
                    .get(range.clone())
                    .unwrap_or_else(|| panic!("Parley run range must be in the text island"));
                signatures.push((
                    text.to_owned(),
                    run.run().font().data.id(),
                    run.run().font().index,
                    run.run().synthesis(),
                ));
            }
        }
    }
    let signature_for = |text: &str| {
        signatures
            .iter()
            .find(|(run_text, _, _, _)| run_text == text)
            .unwrap_or_else(|| panic!("expected a Parley glyph run for {text:?}"))
    };
    let sans = signature_for("iiii");
    let mono = signatures
        .iter()
        .filter(|(text, _, _, _)| text == "iiii")
        .nth(1)
        .unwrap_or_else(|| panic!("textsf and texttt should create separate glyph runs"));
    assert_ne!((sans.1, sans.2), (mono.1, mono.2));
    let bold = signature_for("b");
    let medium = signature_for("m");
    assert_ne!((bold.1, bold.2, bold.3), (medium.1, medium.2, medium.3));
    let italic = signatures
        .iter()
        .find(|(text, _, _, _)| text == "i")
        .unwrap_or_else(|| panic!("italic text run should be shaped"));
    let upright = signature_for("u");
    assert_ne!(
        (italic.1, italic.2, italic.3),
        (upright.1, upright.2, upright.3)
    );
    assert!(!page.runs.is_empty());
    assert!(
        page.runs
            .iter()
            .all(|run| { run.font.data.as_ref() != caret_font_roles::default_math_font() })
    );
}

#[test]
fn math_font_requests_report_fallback_and_keep_stix_glyphs() {
    for requested in [
        Some("Caret Missing Test Math Family"),
        Some(caret_font_roles::DEFAULT_CODE_FONT_FAMILY),
    ] {
        let parsed = caret_math::parse("x+\\frac{1}{2}", caret_math::MathInputKind::Equation)
            .unwrap_or_else(|error| panic!("valid equation should parse: {error}"));
        let caret_math::ParsedMath::Tree(math_tree) = parsed else {
            panic!("equation input should produce a tree");
        };
        let equation_id = NodeId::generate();
        let mut document = Document::blank();
        document.global_settings.default_math_font_family = requested.map(str::to_owned);
        document.body = vec![Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree,
            extra: Default::default(),
        })];

        let snapshot = layout(&document);
        let diagnostic = snapshot
            .math_font_diagnostic
            .as_ref()
            .unwrap_or_else(|| panic!("unsupported math font request should be reported"));
        assert_eq!(diagnostic.requested_family, requested.unwrap_or_default());
        assert_eq!(
            diagnostic.code,
            if requested == Some(caret_font_roles::DEFAULT_CODE_FONT_FAMILY) {
                "math.font.unsupported_family"
            } else {
                "math.font.family_missing"
            }
        );
        assert_eq!(
            document.global_settings.default_math_font_family.as_deref(),
            requested,
            "fallback must not rewrite the user's document preference"
        );
        let page = snapshot
            .page_glyphs(0)
            .unwrap_or_else(|error| panic!("fallback equation glyphs failed: {error}"));
        assert!(
            page.runs
                .iter()
                .any(|run| { run.font.data.as_ref() == caret_font_roles::default_math_font() })
        );
        assert!(snapshot.math_blocks.contains_key(&equation_id));
    }

    for requested in [
        None,
        Some(caret_doc::DEFAULT_FONT_FAMILY),
        Some(caret_font_roles::DEFAULT_MATH_FONT_FAMILY),
    ] {
        let parsed = caret_math::parse("x", caret_math::MathInputKind::Equation)
            .unwrap_or_else(|error| panic!("valid equation should parse: {error}"));
        let caret_math::ParsedMath::Tree(math_tree) = parsed else {
            panic!("equation input should produce a tree");
        };
        let mut document = Document::blank();
        document.global_settings.default_math_font_family = requested.map(str::to_owned);
        document.body = vec![Block::Equation(Equation {
            id: NodeId::generate(),
            math_tree,
            extra: Default::default(),
        })];
        assert!(layout(&document).math_font_diagnostic.is_none());
    }
}

#[test]
fn missing_formula_text_font_family_is_reported_after_body_fallback() {
    let parsed = caret_math::parse(r"\textsf{ordinary text}", caret_math::MathInputKind::Inline)
        .unwrap_or_else(|error| panic!("valid display text should parse: {error}"));
    let caret_math::ParsedMath::Tree(mut math_tree) = parsed else {
        panic!("display text should produce a MathTree");
    };
    let [caret_doc::MathContent::Environment(font_environment)] =
        math_tree.root.content.as_mut_slice()
    else {
        panic!("text font command should produce a root font environment");
    };
    assert_eq!(font_environment.kind, InlineEnvironmentKind::Font);
    font_environment.props.insert(
        "fontFamily".to_owned(),
        serde_json::Value::String("Caret Missing Test Font Family".to_owned()),
    );
    let mut document = document_with_text("");
    let equation_id = NodeId::generate();
    document.body.push(Block::Equation(Equation {
        id: equation_id.clone(),
        math_tree,
        extra: Default::default(),
    }));

    let snapshot = layout(&document);
    let math_layout = &snapshot.math_blocks[&equation_id];
    assert!(math_layout.requested_text_family_missing);
    assert!(snapshot.text_diagnostics.iter().any(|diagnostic| {
        diagnostic.node_id == equation_id
            && diagnostic.node_kind == "math"
            && diagnostic.code == "math.text.font.family_missing"
            && diagnostic.detail == "Caret Missing Test Font Family"
    }));
    assert!(
        !snapshot
            .page_glyphs(0)
            .unwrap_or_else(|error| panic!("body fallback glyphs should extract: {error}"))
            .runs
            .is_empty()
    );
}

#[test]
fn inline_math_placeholder_does_not_report_missing_body_font() {
    let parsed = caret_math::parse(r"x+1", caret_math::MathInputKind::Inline)
        .unwrap_or_else(|error| panic!("valid inline formula should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("inline formula should produce a MathTree");
    };
    let mut document = document_with_text("");
    document.global_settings.default_font_family =
        Some("Caret Missing Body Test Font Family".to_owned());
    let paragraph_id = NodeId::generate();
    let mut paragraph = Paragraph::empty(paragraph_id.clone());
    paragraph.inlines = vec![ParagraphContent::Math(InlineMath {
        id: NodeId::generate(),
        math_tree,
        extra: Default::default(),
    })];
    document.body.push(Block::Paragraph(paragraph));

    let snapshot = layout(&document);
    assert!(!snapshot.text_diagnostics.iter().any(|diagnostic| {
        diagnostic.node_id == paragraph_id && diagnostic.node_kind == "paragraph"
    }));
}

#[test]
fn inline_math_and_literal_object_character_keep_body_font_diagnostics() {
    let parsed = caret_math::parse(r"x+1", caret_math::MathInputKind::Inline)
        .unwrap_or_else(|error| panic!("valid inline formula should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("inline formula should produce a MathTree");
    };
    let parsed_after = caret_math::parse(r"x+1", caret_math::MathInputKind::Inline)
        .unwrap_or_else(|error| panic!("valid inline formula should parse: {error}"));
    let caret_math::ParsedMath::Tree(after_math_tree) = parsed_after else {
        panic!("inline formula should produce a MathTree");
    };
    let mut document = document_with_text("");
    document.global_settings.default_font_family =
        Some("Caret Missing Body Test Font Family".to_owned());
    let before_formula_id = NodeId::generate();
    let after_formula_id = NodeId::generate();
    let literal_paragraph_id = NodeId::generate();
    let mut before_formula = Paragraph::empty(before_formula_id.clone());
    before_formula.inlines = vec![
        text_run("before", Some("en")),
        ParagraphContent::Math(InlineMath {
            id: NodeId::generate(),
            math_tree,
            extra: Default::default(),
        }),
    ];
    let mut after_formula = Paragraph::empty(after_formula_id.clone());
    after_formula.inlines = vec![
        ParagraphContent::Math(InlineMath {
            id: NodeId::generate(),
            math_tree: after_math_tree,
            extra: Default::default(),
        }),
        text_run("after", Some("en")),
    ];
    let mut literal_paragraph = Paragraph::empty(literal_paragraph_id.clone());
    literal_paragraph.inlines = vec![text_run("\u{fffc}", Some("en"))];
    document.body.extend([
        Block::Paragraph(before_formula),
        Block::Paragraph(after_formula),
        Block::Paragraph(literal_paragraph),
    ]);

    let snapshot = layout(&document);
    for paragraph_id in [before_formula_id, after_formula_id, literal_paragraph_id] {
        assert!(snapshot.text_diagnostics.iter().any(|diagnostic| {
            diagnostic.node_id == paragraph_id
                && diagnostic.node_kind == "paragraph"
                && diagnostic.code == "text.font.family_missing"
        }));
    }
}

#[test]
fn formula_text_without_a_supported_glyph_reports_missing_glyph() {
    let parsed = caret_math::parse(
        "\\frac{\\text{\u{10ffff}}}{x}",
        caret_math::MathInputKind::Inline,
    )
    .unwrap_or_else(|error| panic!("formula text with a noncharacter should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("inline input should produce a MathTree");
    };
    let math_id = NodeId::generate();
    let mut document = document_with_text("");
    let mut paragraph = Paragraph::empty(NodeId::generate());
    paragraph.inlines = vec![ParagraphContent::Math(InlineMath {
        id: math_id.clone(),
        math_tree,
        extra: Default::default(),
    })];
    document.body.push(Block::Paragraph(paragraph));

    let snapshot = layout(&document);
    assert!(snapshot.paragraphs.iter().any(|paragraph| {
        paragraph.inline_math_layouts.iter().any(|math| {
            math.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "math.glyph.missing")
        })
    }));
    assert!(snapshot.text_diagnostics.iter().any(|diagnostic| {
        diagnostic.node_id == math_id
            && diagnostic.node_kind == "math"
            && diagnostic.code == "math.glyph.missing"
    }));
    assert!(snapshot.page_glyphs(0).is_ok());
}

#[test]
fn paragraph_text_diagnostics_use_the_shared_shaping_results() {
    let mut document = document_with_text("");
    let paragraph_id = NodeId::generate();
    let mut paragraph = Paragraph::empty(paragraph_id.clone());
    paragraph.inlines = vec![ParagraphContent::Text(TextFlow {
        runs: vec![Run {
            text: "body \u{10ffff} text".to_owned(),
            language: Some("en".to_owned()),
            props: Default::default(),
            extra: Default::default(),
        }],
        extra: Default::default(),
    })];
    document.body.push(Block::Paragraph(paragraph));

    let snapshot = layout(&document);
    assert!(snapshot.text_diagnostics.iter().any(|diagnostic| {
        diagnostic.node_id == paragraph_id
            && diagnostic.node_kind == "paragraph"
            && diagnostic.code == "text.glyph.missing"
    }));
}

#[test]
fn empty_formula_text_environment_keeps_its_source_container_kind() {
    let parsed = caret_math::parse(r"\textbf{}", caret_math::MathInputKind::Inline)
        .unwrap_or_else(|error| panic!("valid empty text environment should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("empty formula text should produce a MathTree");
    };
    let mut document = document_with_text("");
    let equation_id = NodeId::generate();
    document.body.push(Block::Equation(Equation {
        id: equation_id.clone(),
        math_tree,
        extra: Default::default(),
    }));

    let snapshot = layout(&document);
    assert!(snapshot.math_blocks.contains_key(&equation_id));
}

#[test]
fn unsupported_math_shapes_do_not_invalidate_the_page_snapshot() {
    let parsed = caret_math::parse(r"\xcancel{x}", caret_math::MathInputKind::Inline)
        .unwrap_or_else(|error| panic!("valid inline formula should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("inline formula should produce a MathTree");
    };
    let mut document = document_with_text("");
    let Block::Paragraph(paragraph) = &mut document.body[0] else {
        panic!("blank document should contain a paragraph");
    };
    paragraph.inlines = vec![ParagraphContent::Math(InlineMath {
        id: NodeId::generate(),
        math_tree,
        extra: Default::default(),
    })];
    let snapshot = layout(&document);
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("unsupported shape must not invalidate the page: {error}"));
    assert!(!page.runs.is_empty());
}

#[test]
fn inline_math_lines_and_rectangles_are_extracted_with_page_coordinates_and_style() {
    let parsed = caret_math::parse(r"\boxed{\xcancel{x}}", caret_math::MathInputKind::Inline)
        .unwrap_or_else(|error| panic!("valid inline formula should parse: {error}"));
    let caret_math::ParsedMath::Tree(math_tree) = parsed else {
        panic!("inline formula should produce a MathTree");
    };
    let mut document = document_with_text("");
    let Block::Paragraph(paragraph) = &mut document.body[0] else {
        panic!("blank document should contain a paragraph");
    };
    paragraph.inlines = vec![ParagraphContent::Math(InlineMath {
        id: NodeId::generate(),
        math_tree,
        extra: Default::default(),
    })];
    let snapshot = layout(&document);
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("inline shapes failed: {error}"));
    assert!(
        page.shapes
            .iter()
            .any(|shape| shape.kind == super::PageMathShapeKind::Line)
    );
    assert!(
        page.shapes
            .iter()
            .any(|shape| shape.kind == super::PageMathShapeKind::Rectangle)
    );
    assert!(
        page.shapes
            .iter()
            .all(|shape| shape.x_pt.is_finite() && shape.y_pt.is_finite())
    );
    let default_color = [17, 23, 31, 255];
    let rasterized = PageGlyphRasterizer::default()
        .rasterize(&page, 1.0, [0.0, 0.0], default_color)
        .unwrap_or_else(|error| panic!("inline shape raster snapshot failed: {error}"));
    let line = rasterized
        .shapes
        .iter()
        .find(|shape| shape.kind == super::PageMathShapeKind::Line)
        .unwrap_or_else(|| panic!("inline line should reach the raster snapshot"));
    assert_eq!(line.stroke, Some(default_color));
    let boxed = rasterized
        .shapes
        .iter()
        .find(|shape| shape.kind == super::PageMathShapeKind::Rectangle)
        .unwrap_or_else(|| panic!("boxed rectangle should reach the raster snapshot"));
    assert_eq!(boxed.stroke, Some(default_color));
}

#[test]
fn display_math_lines_and_rectangles_are_extracted() {
    let equation =
        match caret_math::parse(r"\boxed{\xcancel{x}}", caret_math::MathInputKind::Equation) {
            Ok(caret_math::ParsedMath::Tree(math_tree)) => Equation {
                id: NodeId::generate(),
                math_tree,
                extra: Default::default(),
            },
            other => panic!("valid equation should parse to a tree: {other:?}"),
        };
    let document = Document {
        body: vec![Block::Equation(equation)],
        ..Document::blank()
    };
    let snapshot = layout(&document);
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("display shapes failed: {error}"));
    assert!(
        page.shapes
            .iter()
            .any(|shape| shape.kind == super::PageMathShapeKind::Line)
    );
    assert!(
        page.shapes
            .iter()
            .any(|shape| shape.kind == super::PageMathShapeKind::Rectangle)
    );
}

#[test]
fn empty_fraction_shapes_do_not_invalidate_the_display_page_snapshot() {
    let equation = match caret_math::parse(r"\frac{}{}", caret_math::MathInputKind::Equation) {
        Ok(caret_math::ParsedMath::Tree(math_tree)) => Equation {
            id: NodeId::generate(),
            math_tree,
            extra: Default::default(),
        },
        other => panic!("valid equation should parse to a tree: {other:?}"),
    };
    let document = Document {
        body: vec![Block::Equation(equation)],
        ..Document::blank()
    };
    let snapshot = layout(&document);
    assert!(snapshot.page_glyphs(0).is_ok());
}

#[test]
fn environment_range_includes_its_display_math_child() {
    let equation = match caret_math::parse("x+1", caret_math::MathInputKind::Equation) {
        Ok(caret_math::ParsedMath::Tree(math_tree)) => Equation {
            id: NodeId::generate(),
            math_tree,
            extra: Default::default(),
        },
        other => panic!("valid equation should parse to a tree: {other:?}"),
    };
    let environment_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![Block::Environment(BlockEnvironment {
        id: environment_id.clone(),
        kind: BlockEnvironmentKind::Custom,
        definition_id: None,
        props: Default::default(),
        title: None,
        children: vec![Block::Equation(equation)],
        alignment: None,
        extra: Default::default(),
    })];
    let snapshot = layout(&document);
    let range = snapshot
        .environment_ranges
        .iter()
        .find(|range| range.environment_id == environment_id)
        .unwrap_or_else(|| panic!("formula-only environment should have a page range"));
    assert!(range.y1_pt > range.y0_pt);
}

#[test]
fn equation_and_align_blocks_paginate_and_use_the_shared_page_glyph_path() {
    let equation = match caret_math::parse(r"\frac{x^2}{1}", caret_math::MathInputKind::Equation) {
        Ok(caret_math::ParsedMath::Tree(math_tree)) => Equation {
            id: NodeId::generate(),
            math_tree,
            extra: Default::default(),
        },
        other => panic!("valid equation should parse to a tree: {other:?}"),
    };
    let align = match caret_math::parse(
        r"\begin{aligned}x&=\text{one}\\y&=2\end{aligned}",
        caret_math::MathInputKind::Align,
    ) {
        Ok(caret_math::ParsedMath::Align(align)) => align,
        other => panic!("valid Align should parse: {other:?}"),
    };
    let align_id = align.id.clone();
    let mut document = Document::blank();
    document.global_settings.paragraph_layout.line_spacing =
        caret_doc::ParagraphLineSpacing::Exactly {
            centipoints: 1200,
            extra: Default::default(),
        };
    document.body.clear();
    document.body.push(Block::Equation(equation));
    document.body.push(Block::Align(align));

    let snapshot = layout(&document);
    assert_eq!(snapshot.pages[0].layout.math_fragments.len(), 2);
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("display math glyph extraction failed: {error}"));
    assert!(
        page.runs
            .iter()
            .any(|run| { run.font.data.as_ref() == caret_font_roles::default_math_font() })
    );
    assert!(
        page.runs
            .iter()
            .any(|run| { run.font.data.as_ref() != caret_font_roles::default_math_font() }),
        "Align TextFlow should use body shaping and its page sidecar"
    );
    assert!(
        !page.decorations.is_empty(),
        "display formula rules should be present"
    );
    let align_layout = &snapshot.math_blocks[&align_id];
    assert_eq!(align_layout.row_clips.len(), 2);
    assert!(align_layout.row_clips.iter().all(|clip| {
        clip.row_id.is_some()
            && clip.item_range.start < clip.item_range.end
            && clip.y0.is_finite()
            && clip.y1.is_finite()
            && clip.y0 < clip.y1
    }));
    let align_projection = snapshot
        .math_page_projections()
        .iter()
        .find(|projection| projection.math_id == align_id)
        .unwrap_or_else(|| panic!("Align should have a page projection"));
    assert_eq!(
        align_projection.row_clips.len(),
        align_layout.row_clips.len()
    );
    assert!(
        align_projection
            .row_clips
            .iter()
            .zip(&align_layout.row_clips)
            .all(|(projected, source)| {
                projected.y0_pt.is_finite()
                    && projected.y1_pt.is_finite()
                    && projected.y0_pt < projected.y1_pt
                    && (projected.y0_pt - align_projection.baseline_y_pt - source.y0).abs() < 1e-6
                    && (projected.y1_pt - align_projection.baseline_y_pt - source.y1).abs() < 1e-6
            })
    );
}

#[test]
fn rasterized_page_deduplicates_images_and_preserves_device_phase() {
    let snapshot = layout(&document_with_text("A"));
    let mut page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("glyph extraction failed: {error}"));
    let repeated = page.runs[0].glyphs[0];
    page.runs[0].glyphs.push(repeated);
    let page_origin = [0.25, 0.75];
    let px_per_pt = 1.25;
    let mut rasterizer = PageGlyphRasterizer::default();
    let rasterized = rasterizer
        .rasterize(&page, px_per_pt, page_origin, [32, 32, 32, 255])
        .unwrap_or_else(|error| panic!("page glyph rasterization failed: {error}"));

    assert_eq!(rasterized.images.len(), 1);
    assert_eq!(rasterized.placements.len(), 2);
    assert_eq!(rasterized.placements[0].image_index, 0);
    assert_eq!(rasterized.placements[1].image_index, 0);
    assert_eq!(
        rasterized.placements[0].pixel_phase,
        rasterized.placements[1].pixel_phase
    );
    assert_eq!(
        rasterized.placements[0].pixel_phase[0],
        (page_origin[0] + repeated.x_pt * px_per_pt).rem_euclid(1.0) as f32
    );
    assert!(rasterized.images[0].pixels.len() > 4);
    assert!(rasterized.images[0].pixels.as_chunks::<4>().1.is_empty());
    assert_eq!(rasterized.document_generation, page.document_generation);
    assert_eq!(rasterized.font_generation, page.font_generation);
    assert_eq!(rasterized.page_index, page.page_index);

    assert_eq!(
        rasterizer.rasterize(&page, f64::NAN, page_origin, [0, 0, 0, 255]),
        Err(PageGlyphError::InvalidRasterGeometry)
    );
}

#[test]
fn near_integer_device_origins_keep_phases_inside_the_valid_interval() {
    let snapshot = layout(&document_with_text("A"));
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("glyph extraction failed: {error}"));
    let mut rasterizer = PageGlyphRasterizer::default();
    for origin_x in [-1.0e-9, 1.0e-9, -1.000_000_001, 1.000_000_001] {
        let rasterized = rasterizer
            .rasterize(&page, 1.0, [origin_x, 0.0], [32, 32, 32, 255])
            .unwrap_or_else(|error| panic!("near integer phase failed: {error}"));
        assert!(!rasterized.placements.is_empty());
        assert!(rasterized.placements.iter().all(|placement| {
            placement
                .pixel_phase
                .iter()
                .all(|phase| (0.0..1.0).contains(phase))
        }));
    }
}

#[test]
fn page_deduplication_survives_global_raster_cache_eviction() {
    let snapshot = layout(&document_with_text("A"));
    let mut page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("glyph extraction failed: {error}"));
    let first = page.runs[0].glyphs[0];
    let mut glyphs = Vec::with_capacity(8194);
    for phase_index in 0..8193 {
        let mut glyph = first;
        glyph.x_pt = f64::from(phase_index) / 8193.0;
        glyphs.push(glyph);
    }
    glyphs.push(first);
    page.runs[0].glyphs = glyphs;
    let mut rasterizer = PageGlyphRasterizer::default();
    let rasterized = rasterizer
        .rasterize(&page, 1.0, [0.0, 0.0], [32, 32, 32, 255])
        .unwrap_or_else(|error| panic!("page glyph rasterization failed: {error}"));

    assert_eq!(rasterized.placements.len(), 8194);
    assert_eq!(rasterized.images.len(), 8193);
    assert_eq!(
        rasterized
            .placements
            .first()
            .map(|placement| placement.image_index),
        rasterized
            .placements
            .last()
            .map(|placement| placement.image_index)
    );
}

#[test]
fn paged_glyphs_reset_baselines_and_visit_only_fragment_lines() {
    let mut document = document_with_text(&"A\n".repeat(150));
    document.global_settings.paragraph_layout.line_spacing = ParagraphLineSpacing::Exactly {
        centipoints: 1000,
        extra: Default::default(),
    };
    let snapshot = layout(&document);
    assert!(snapshot.pages.len() >= 3);
    let paragraph = &snapshot.paragraphs[0];
    let source_count: usize = paragraph
        .layout
        .layout
        .lines()
        .flat_map(|line| line.items())
        .filter_map(|item| match item {
            PositionedGlyphLayoutItem::GlyphRun(run) => Some(run.positioned_glyphs().count()),
            PositionedGlyphLayoutItem::InlineBox(_) => None,
        })
        .sum();
    let mut extracted_count = 0;
    for (page_index, page_layout) in snapshot.pages.iter().enumerate() {
        let page = snapshot
            .page_glyphs(page_index)
            .unwrap_or_else(|error| panic!("paged glyphs failed: {error}"));
        assert!(!page.runs.is_empty());
        assert!(page.runs.iter().all(|run| {
            run.line_clip_y_pt.is_some()
                && page_layout.layout.fragments.iter().any(|fragment| {
                    fragment.paragraph_id == run.paragraph_id
                        && fragment.line_range.contains(&run.line_index)
                })
        }));
        let first_run = &page.runs[0];
        let fragment = &page_layout.layout.fragments[0];
        let caret_line = &paragraph.layout.paragraph.lines[first_run.line_index];
        let expected_baseline = page_layout.margin_top_pt
            + f64::from(fragment.y_offset_pt)
            + f64::from(caret_line.metrics.baseline_pt);
        assert!(
            (first_run.glyphs[0].baseline_y_pt - expected_baseline).abs() < 0.0001,
            "page {page_index} baseline mismatch"
        );
        if page_index > 0 {
            assert!(first_run.line_index > 0);
        }
        extracted_count += page.runs.iter().map(|run| run.glyphs.len()).sum::<usize>();
    }
    assert_eq!(extracted_count, source_count);
}

#[test]
fn unicode_visual_runs_keep_exact_font_instances_and_glyph_order() {
    let mut document = Document::blank();
    let Block::Paragraph(paragraph) = &mut document.body[0] else {
        panic!("blank document should contain a paragraph");
    };
    paragraph.inlines = vec![
        text_run("Latin e\u{301} ", Some("en")),
        ParagraphContent::Environment(InlineEnvironment {
            id: NodeId::generate(),
            kind: InlineEnvironmentKind::Bold,
            definition_id: None,
            props: Default::default(),
            children: vec![text_run("אבג 中文 😀", Some("he"))],
            extra: Default::default(),
        }),
    ];
    let snapshot = layout(&document);
    let page = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("mixed glyphs failed: {error}"));
    assert!(page.runs.len() > 1);
    let source = &snapshot.paragraphs[0].layout.layout;
    let expected_runs = source
        .lines()
        .enumerate()
        .flat_map(|(line_index, line)| {
            line.items().filter_map(move |item| match item {
                PositionedGlyphLayoutItem::GlyphRun(run) => Some((line_index, run)),
                PositionedGlyphLayoutItem::InlineBox(_) => None,
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(page.runs.len(), expected_runs.len());
    for (actual, (line_index, expected)) in page.runs.iter().zip(expected_runs) {
        let source_run = expected.run();
        assert_eq!(actual.line_index, line_index);
        assert_eq!(actual.font.data.id(), source_run.font().data.id());
        assert_eq!(actual.font.index, source_run.font().index);
        assert_eq!(actual.font_size_pt, source_run.font_size());
        assert_eq!(actual.synthesis, source_run.synthesis());
        assert_eq!(actual.foreground, None);
        assert_eq!(
            actual.normalized_coords,
            source_run
                .normalized_coords()
                .iter()
                .map(|coordinate| coordinate.to_bits())
                .collect::<Vec<_>>()
        );
        let source_glyphs = expected.positioned_glyphs().collect::<Vec<_>>();
        assert_eq!(actual.glyphs.len(), source_glyphs.len());
        for (glyph, source_glyph) in actual.glyphs.iter().zip(source_glyphs) {
            assert_eq!(glyph.glyph_id, source_glyph.id);
            assert_eq!(
                glyph.x_pt,
                snapshot.pages[0].margin_left_pt + f64::from(source_glyph.x)
            );
        }
    }
}

#[test]
fn long_paragraph_keeps_local_combining_glyph_offsets() {
    let mut text = "A\n".repeat(10_000);
    text.push_str("x\u{301}\u{301}\u{301} شَ بِ שָׁ");
    let snapshot = layout(&document_with_text(&text));
    let page_index = snapshot.pages.len() - 1;
    let page = snapshot
        .page_glyphs(page_index)
        .unwrap_or_else(|error| panic!("last-page glyphs failed: {error}"));
    let page_layout = &snapshot.pages[page_index];
    let paragraph = &snapshot.paragraphs[0];
    let line_index = paragraph.layout.paragraph.lines.len() - 1;
    let line = paragraph
        .layout
        .layout
        .get(line_index)
        .unwrap_or_else(|| panic!("last Parley line is missing"));
    let fragment = page_layout
        .layout
        .fragments
        .iter()
        .find(|fragment| fragment.line_range.contains(&line_index))
        .unwrap_or_else(|| panic!("last-page fragment is missing"));
    let line_top_pt = page_layout.margin_top_pt
        + f64::from(fragment.y_offset_pt)
        + paragraph.layout.paragraph.lines[fragment.line_range.start..line_index]
            .iter()
            .map(|line| f64::from(line.metrics.height_pt))
            .sum::<f64>();
    let caret_baseline_pt = f64::from(
        paragraph.layout.paragraph.lines[line_index]
            .metrics
            .baseline_pt,
    );
    let actual_runs = page
        .runs
        .iter()
        .filter(|run| run.line_index == line_index)
        .collect::<Vec<_>>();
    let expected_runs = line
        .items()
        .filter_map(|item| match item {
            PositionedGlyphLayoutItem::GlyphRun(run) => Some(run),
            PositionedGlyphLayoutItem::InlineBox(_) => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(actual_runs.len(), expected_runs.len());
    let mut has_local_y_offset = false;
    for (actual_run, expected_run) in actual_runs.into_iter().zip(expected_runs) {
        let baseline_delta_pt =
            f64::from(expected_run.baseline()) - f64::from(line.metrics().baseline);
        for (actual, local) in actual_run.glyphs.iter().zip(expected_run.glyphs()) {
            has_local_y_offset |= local.y != 0.0;
            let expected_y =
                line_top_pt + caret_baseline_pt + baseline_delta_pt + f64::from(local.y);
            assert!(
                (actual.baseline_y_pt - expected_y).abs() < 0.0001,
                "local glyph offset changed at paragraph line {line_index}"
            );
        }
    }
    assert!(has_local_y_offset);
}

#[test]
fn invalid_fragment_or_glyph_source_rejects_the_page_atomically() {
    let mut snapshot = layout(&document_with_text("A valid source"));
    let original = snapshot.clone();
    snapshot.pages[0].layout.fragments[0].line_range = 0..usize::MAX;
    assert_eq!(
        snapshot.page_glyphs(0),
        Err(PageGlyphError::InvalidLineRange)
    );

    snapshot = original.clone();
    snapshot.pages[0].layout.fragments[0].paragraph_id = NodeId::generate();
    assert_eq!(
        snapshot.page_glyphs(0),
        Err(PageGlyphError::MissingParagraph)
    );

    snapshot = original.clone();
    std::sync::Arc::make_mut(&mut snapshot.paragraphs[0].layout).baseline_adjustments_pt[0] =
        f32::NAN;
    assert_eq!(
        snapshot.page_glyphs(0),
        Err(PageGlyphError::InvalidLineGeometry)
    );

    snapshot = original;
    std::sync::Arc::make_mut(&mut snapshot.paragraphs[0].layout).layout = Default::default();
    assert_eq!(
        snapshot.page_glyphs(0),
        Err(PageGlyphError::InvalidGlyphSource)
    );
}

#[test]
fn table_cell_glyphs_and_borders_use_cell_geometry() {
    let make_cell = |text: &str| TableCell {
        id: NodeId::generate(),
        alignment: None,
        blocks: vec![Block::Paragraph({
            let mut paragraph = Paragraph::empty(NodeId::generate());
            paragraph.inlines = vec![text_run(text, Some("en"))];
            paragraph
        })],
    };
    let left = make_cell("left");
    let right = make_cell("right");
    let left_id = match &left.blocks[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => panic!("cell must hold a paragraph"),
    };
    let right_id = match &right.blocks[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => panic!("cell must hold a paragraph"),
    };
    let table = Table {
        id: NodeId::generate(),
        alignment_ranges: Vec::new(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![left, right],
        }],
    };
    let mut document = Document::blank();
    document.body = vec![Block::Table(table)];
    let snapshot = layout(&document);
    let glyphs = snapshot
        .page_glyphs(0)
        .unwrap_or_else(|error| panic!("table glyph extraction must succeed: {error}"));
    // 1×2 表格：外框左右 + 中间列分隔 = 3 条竖线；外框上下 = 2 条横线。
    assert_eq!(
        glyphs.shapes.len(),
        5,
        "table borders must emit exact rule lines"
    );
    let page = &snapshot.pages[0];
    let mut vertical_xs = glyphs
        .shapes
        .iter()
        .filter(|shape| {
            matches!(shape.kind, super::PageMathShapeKind::Line) && shape.dy_pt.abs() > f64::EPSILON
        })
        .map(|shape| shape.x_pt)
        .collect::<Vec<_>>();
    vertical_xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    assert!((vertical_xs.first().copied().unwrap_or_default() - page.margin_left_pt).abs() < 1e-6);
    let grid = snapshot
        .table_layouts
        .values()
        .next()
        .unwrap_or_else(|| panic!("table grid must be registered"));
    let last_vertical = vertical_xs.last().copied().unwrap_or_default();
    assert!(
        (last_vertical - (page.margin_left_pt + grid.width_pt)).abs() < 1e-6,
        "last vertical {last_vertical} vs margin {} + grid {}; xs={vertical_xs:?}",
        page.margin_left_pt,
        grid.width_pt,
    );
    let first_x = |paragraph_id: &NodeId| {
        glyphs
            .runs
            .iter()
            .find(|run| &run.paragraph_id == paragraph_id)
            .and_then(|run| run.glyphs.first())
            .map(|glyph| glyph.x_pt)
            .unwrap_or_else(|| panic!("cell glyph run must exist"))
    };
    let left_x = first_x(&left_id);
    let right_x = first_x(&right_id);
    assert!(
        right_x > left_x + 50.0,
        "second column glyphs must start in the second cell: {left_x} vs {right_x}"
    );
}

#[test]
fn overflowing_cell_formula_uses_the_same_clip_for_ink_and_pointer_hits() {
    enum Host {
        Inline,
        Equation,
        Align,
    }

    for host in [Host::Inline, Host::Equation, Host::Align] {
        let text = "M".repeat(120);
        let source = format!(r"\boxed{{\frac{{\text{{{text}}}}}{{x}}}}");
        let parsed = caret_math::parse(&source, caret_math::MathInputKind::Inline)
            .unwrap_or_else(|error| panic!("formula fixture must parse: {error}"));
        let caret_math::ParsedMath::Tree(tree) = parsed else {
            panic!("fixture must produce a MathTree");
        };
        let math_id = NodeId::generate();
        let paragraph_id = NodeId::generate();
        let formula = match host {
            Host::Inline => {
                let mut paragraph = Paragraph::empty(paragraph_id.clone());
                paragraph.inlines.push(ParagraphContent::Math(InlineMath {
                    id: math_id.clone(),
                    math_tree: tree,
                    extra: Default::default(),
                }));
                Block::Paragraph(paragraph)
            }
            Host::Equation => Block::Equation(Equation {
                id: math_id.clone(),
                math_tree: tree,
                extra: Default::default(),
            }),
            Host::Align => Block::Align(caret_doc::Align {
                id: math_id.clone(),
                rows: vec![caret_doc::MathAlignRow {
                    id: NodeId::generate(),
                    cells: vec![tree],
                    extra: Default::default(),
                }],
                extra: Default::default(),
            }),
        };
        let neighbor_id = NodeId::generate();
        let mut document = Document::blank();
        document.body = vec![Block::Table(Table {
            id: NodeId::generate(),
            alignment_ranges: Vec::new(),
            rows: vec![TableRow {
                id: NodeId::generate(),
                cells: vec![
                    TableCell {
                        id: NodeId::generate(),
                        alignment: None,
                        blocks: vec![formula],
                    },
                    TableCell {
                        id: NodeId::generate(),
                        alignment: None,
                        blocks: vec![Block::Paragraph(Paragraph::empty(neighbor_id.clone()))],
                    },
                ],
            }],
        })];
        let snapshot = layout(&document);
        let projection = snapshot
            .math_projection(0, &math_id)
            .unwrap_or_else(|| panic!("formula projection missing"));
        let clip = projection
            .clip_x_pt
            .unwrap_or_else(|| panic!("formula must use cell content clip"));
        let math_layout = match host {
            Host::Inline => {
                &snapshot
                    .paragraph_by_id(&paragraph_id)
                    .unwrap_or_else(|| panic!("paragraph projection missing"))
                    .inline_math_layouts[0]
            }
            Host::Equation | Host::Align => &snapshot.math_blocks[&math_id],
        };
        let text_box = math_layout
            .nodes
            .iter()
            .find(|node| node.is_text_flow && node.width > clip[1] - clip[0])
            .unwrap_or_else(|| panic!("fixture must contain an overflowing text island"));
        let neighbor = &snapshot.table_cell_hit_regions(0)[1];
        let outer_x = neighbor.x0_pt + 6.0;
        let inner_x = (clip[0] + clip[1]) / 2.0;
        let text_x = projection.object_x_pt + text_box.x;
        let y = projection.baseline_y_pt + text_box.y + text_box.height / 2.0;
        assert!(text_x < inner_x && text_x + text_box.width > outer_x);
        assert!(snapshot.hit_test_math_text(0, inner_x, y).is_some());
        assert!(snapshot.hit_test_math_structure(0, inner_x, y).is_some());
        assert!(snapshot.hit_test_math_text(0, outer_x, y).is_none());
        assert!(snapshot.hit_test_math_structure(0, outer_x, y).is_none());
        assert_eq!(
            snapshot
                .hit_test(0, outer_x, y)
                .map(|hit| hit.position.paragraph_id),
            Some(neighbor_id)
        );

        let glyphs = snapshot
            .page_glyphs(0)
            .unwrap_or_else(|error| panic!("formula must produce a glyph frame: {error}"));
        assert!(
            glyphs
                .runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .any(|glyph| glyph.x_pt > outer_x)
        );
        assert!(
            glyphs
                .runs
                .iter()
                .all(|run| run.line_clip_x_pt == Some(clip))
        );
        assert!(!glyphs.decorations.is_empty());
        assert!(
            glyphs
                .decorations
                .iter()
                .all(|decoration| decoration.line_clip_x_pt == Some(clip))
        );
        let rectangle = glyphs
            .shapes
            .iter()
            .find(|shape| shape.kind == super::PageMathShapeKind::Rectangle);
        assert_eq!(rectangle.and_then(|shape| shape.line_clip_x_pt), Some(clip));
        assert!(
            glyphs
                .shapes
                .iter()
                .filter(|shape| shape.kind == super::PageMathShapeKind::Line)
                .all(|shape| shape.line_clip_x_pt.is_none())
        );
        let rasterized = PageGlyphRasterizer::default()
            .rasterize(&glyphs, 1.0, [0.0, 0.0], [0, 0, 0, 255])
            .unwrap_or_else(|error| panic!("formula must rasterize: {error}"));
        assert!(
            rasterized
                .placements
                .iter()
                .all(|placement| placement.line_clip_x_pt == Some(clip))
        );
    }
}
