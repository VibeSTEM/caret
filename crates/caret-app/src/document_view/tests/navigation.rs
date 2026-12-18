//! 验证指针选区、命中图与视觉光标导航。

use super::*;
use caret_doc::{
    BlockEnvironment, BlockEnvironmentKind, InlineEnvironment, InlineEnvironmentKind, NodeId,
    Paragraph, Run,
};
use std::collections::BTreeMap;

fn section(title: &str, body: &str) -> Block {
    Block::Environment(BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        title: Some(paragraph_with_text(title)),
        children: vec![Block::Paragraph(paragraph_with_text(body)).into()],
        alignment: None,
    })
}

fn section_title_id(environment: &BlockEnvironment) -> Result<NodeId, std::io::Error> {
    environment
        .title
        .as_ref()
        .map(|title| title.id.clone())
        .ok_or_else(|| std::io::Error::other("Section title should exist"))
}

fn block_text(block: &Block) -> Option<&str> {
    let Block::Paragraph(paragraph) = block else {
        return None;
    };
    paragraph.inlines.iter().find_map(|inline| match inline {
        ParagraphContent::Text(flow) => flow.runs.first().map(|run| run.text.as_str()),
        _ => None,
    })
}

fn align_text_tree(text: &str) -> caret_doc::MathTree {
    caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![caret_doc::MathContent::Text(caret_doc::TextFlow {
                runs: vec![Run {
                    text: text.to_owned(),
                    language: None,
                    props: BTreeMap::new(),
                }],
            })],
        },
    }
}

fn inline_math_tree() -> caret_doc::MathTree {
    caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![caret_doc::MathContent::Math(caret_doc::MathNode {
                id: NodeId::generate(),
                kind: caret_doc::MathNodeKind::Symbol,
                text: Some("x".to_owned()),
                attributes: BTreeMap::new(),
                children: Vec::new(),
            })],
        },
    }
}

fn symbol_flow(text: &str) -> caret_doc::MathFlow {
    caret_doc::MathFlow {
        id: NodeId::generate(),
        content: vec![caret_doc::MathContent::Math(caret_doc::MathNode {
            id: NodeId::generate(),
            kind: caret_doc::MathNodeKind::Symbol,
            text: Some(text.to_owned()),
            attributes: BTreeMap::new(),
            children: Vec::new(),
        })],
    }
}

fn symbol_content(text: &str) -> caret_doc::MathContent {
    symbol_flow_with_atom_class(text)
        .content
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("symbol flow should contain one symbol"))
}

fn symbol_flow_with_atom_class(text: &str) -> caret_doc::MathFlow {
    let mut flow = symbol_flow(text);
    if let Some(caret_doc::MathContent::Math(symbol)) = flow.content.first_mut() {
        symbol
            .attributes
            .insert("atomClass".to_owned(), "ord".to_owned());
    }
    flow
}

fn inline_subsup_document(superscript: Option<&str>) -> (Document, NodeId, NodeId) {
    let paragraph_id = NodeId::generate();
    let math_id = NodeId::generate();
    let mut root = caret_doc::MathFlow {
        id: NodeId::generate(),
        content: ["s", "a", "d"].into_iter().map(symbol_content).collect(),
    };
    root.content
        .push(caret_doc::MathContent::Math(caret_doc::MathNode {
            id: NodeId::generate(),
            kind: caret_doc::MathNodeKind::SubSup,
            text: None,
            attributes: BTreeMap::new(),
            children: vec![
                symbol_flow_with_atom_class("a"),
                symbol_flow_with_atom_class("a"),
                superscript.map_or_else(
                    || caret_doc::MathFlow {
                        id: NodeId::generate(),
                        content: Vec::new(),
                    },
                    symbol_flow_with_atom_class,
                ),
            ],
        }));
    root.content.push(symbol_content("a"));

    let mut paragraph = Paragraph::empty(paragraph_id.clone());
    paragraph
        .inlines
        .push(ParagraphContent::Math(caret_doc::InlineMath {
            id: math_id.clone(),
            math_tree: caret_doc::MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root,
            },
        }));
    let paragraph_id = paragraph.id.clone();
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];
    (document, paragraph_id, math_id)
}

fn inline_superscript_document() -> (Document, NodeId, NodeId) {
    let paragraph_id = NodeId::generate();
    let math_id = NodeId::generate();
    let root = caret_doc::MathFlow {
        id: NodeId::generate(),
        content: vec![caret_doc::MathContent::Math(caret_doc::MathNode {
            id: NodeId::generate(),
            kind: caret_doc::MathNodeKind::Superscript,
            text: None,
            attributes: BTreeMap::new(),
            children: vec![
                symbol_flow_with_atom_class("x"),
                symbol_flow_with_atom_class("a"),
            ],
        })],
    };
    let mut paragraph = Paragraph::empty(paragraph_id.clone());
    paragraph
        .inlines
        .push(ParagraphContent::Math(caret_doc::InlineMath {
            id: math_id.clone(),
            math_tree: caret_doc::MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root,
            },
        }));
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];
    (document, paragraph_id, math_id)
}

fn placeholder_flow() -> caret_doc::MathFlow {
    caret_doc::MathFlow {
        id: NodeId::generate(),
        content: vec![caret_doc::MathContent::Math(caret_doc::MathNode {
            id: NodeId::generate(),
            kind: caret_doc::MathNodeKind::Placeholder,
            text: None,
            attributes: BTreeMap::new(),
            children: Vec::new(),
        })],
    }
}

fn fraction_document() -> (Document, NodeId) {
    let block_id = NodeId::generate();
    let math_tree = caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![caret_doc::MathContent::Math(caret_doc::MathNode {
                id: NodeId::generate(),
                kind: caret_doc::MathNodeKind::Fraction,
                text: None,
                attributes: BTreeMap::from([("style".to_owned(), "frac".to_owned())]),
                children: vec![symbol_flow("a"), symbol_flow("b")],
            })],
        },
    };
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(caret_doc::Equation {
            id: block_id.clone(),
            math_tree,
        })
        .into(),
    );
    (document, block_id)
}

fn math_text_content(text: &str) -> caret_doc::MathContent {
    caret_doc::MathContent::Text(caret_doc::TextFlow {
        runs: vec![Run {
            text: text.to_owned(),
            language: None,
            props: BTreeMap::new(),
        }],
    })
}

fn align_document(cells: &[&str]) -> Document {
    let align = caret_doc::Align {
        id: NodeId::generate(),
        rows: cells
            .iter()
            .map(|text| caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![align_text_tree(text)],
            })
            .collect(),
    };
    let mut document = Document::blank();
    document.body.push(Block::Align(align).into());
    document
}

fn formula_block(align: bool) -> (Block, NodeId) {
    let id = NodeId::generate();
    let tree = align_text_tree("x");
    let block = if align {
        Block::Align(caret_doc::Align {
            id: id.clone(),
            rows: vec![caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![tree],
            }],
        })
    } else {
        Block::Equation(caret_doc::Equation {
            id: id.clone(),
            math_tree: tree,
        })
    };
    (block, id)
}

fn set_body_caret(
    runtime: &mut DocumentViewRuntime,
    paragraph_id: NodeId,
    offset: usize,
) -> Result<(), caret_engine::EditError> {
    let position = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id,
        offset,
        affinity: if offset == 0 {
            caret_engine::Affinity::Downstream
        } else {
            caret_engine::Affinity::Upstream
        },
    };
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            caret_engine::Selection {
                anchor: position.clone(),
                focus: position,
            },
        )))?;
    Ok(())
}

#[test]
fn horizontal_navigation_enters_adjacent_inline_and_display_math_from_both_sides()
-> Result<(), Box<dyn std::error::Error>> {
    for (formula_kind, align) in [("inline", false), ("equation", false), ("align", true)] {
        for forward in [false, true] {
            for affinity in [
                caret_engine::Affinity::Downstream,
                caret_engine::Affinity::Upstream,
            ] {
                let mut document = Document::blank();
                let mut before = paragraph_with_text("before");
                let before_id = before.id.clone();
                let after = paragraph_with_text("after");
                let after_id = after.id.clone();

                let target_id = if formula_kind == "inline" {
                    let math_id = NodeId::generate();
                    before
                        .inlines
                        .push(ParagraphContent::Math(caret_doc::InlineMath {
                            id: math_id.clone(),
                            math_tree: inline_math_tree(),
                        }));
                    document.body = vec![Block::Paragraph(before).into()];
                    math_id
                } else {
                    let (formula, formula_id) = formula_block(align);
                    document.body = vec![
                        Block::Paragraph(before).into(),
                        formula.into(),
                        Block::Paragraph(after).into(),
                    ];
                    formula_id
                };

                let mut runtime = DocumentViewRuntime::new(document)?;
                let (paragraph_id, offset) = if forward {
                    (before_id, "before".len())
                } else if formula_kind == "inline" {
                    (before_id, "before".len() + '\u{fffc}'.len_utf8())
                } else {
                    (after_id, 0)
                };
                set_body_caret(&mut runtime, paragraph_id, offset)?;
                let mut position = runtime.session.selection().focus.clone();
                position.affinity = affinity;
                runtime
                    .session
                    .run(caret_engine::Command::SetSelection(Some(
                        caret_engine::Selection {
                            anchor: position.clone(),
                            focus: position,
                        },
                    )))?;
                runtime.move_visual_caret_json(forward, false)?;

                if formula_kind != "inline" {
                    let exit_direction = if forward {
                        caret_engine::Direction::Backward
                    } else {
                        caret_engine::Direction::Forward
                    };
                    assert!(runtime.session.math_edit().is_none());
                    assert_eq!(
                        runtime.session.block_boundary_exit(),
                        Some((target_id.clone(), exit_direction))
                    );
                    let caret: Value = serde_json::from_str(&runtime.current_caret_json()?)?;
                    let page_index = caret["pageIndex"].as_u64().unwrap_or_default() as usize;
                    let expected_x = runtime
                        .current_snapshot()?
                        .block_boundary_x(&target_id, page_index, exit_direction)
                        .ok_or_else(|| std::io::Error::other("math block edge is missing"))?;
                    assert_eq!(caret["xPt"].as_f64(), Some(expected_x));
                    runtime.move_visual_caret_json(forward, false)?;
                }

                let edit = runtime
                    .session
                    .math_edit()
                    .ok_or_else(|| std::io::Error::other("arrow did not enter adjacent math"))?;
                match (&edit.target, formula_kind) {
                    (caret_engine::MathEditTarget::Inline { math_id, .. }, "inline") => {
                        assert_eq!(math_id, &target_id);
                    }
                    (
                        caret_engine::MathEditTarget::Block { block_id, align },
                        "equation" | "align",
                    ) => {
                        assert_eq!(block_id, &target_id);
                        assert_eq!(*align, formula_kind == "align");
                    }
                    _ => return Err("navigation entered the wrong math host".into()),
                }
            }
        }
    }
    Ok(())
}

#[test]
fn horizontal_navigation_crosses_the_page_break_after_a_table()
-> Result<(), Box<dyn std::error::Error>> {
    let table_id = NodeId::generate();
    let after = paragraph_with_text("after");
    let after_id = after.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Table(caret_doc::Table {
            id: table_id.clone(),
            alignment_ranges: Vec::new(),
            rows: vec![caret_doc::TableRow {
                id: NodeId::generate(),
                cells: vec![caret_doc::TableCell {
                    id: NodeId::generate(),
                    alignment: None,
                    blocks: vec![Block::Paragraph(Paragraph::empty(NodeId::generate())).into()],
                }],
            }],
        })
        .into(),
        Block::ExplicitBreak(caret_doc::ExplicitBreak {
            kind: "page".to_owned(),
        })
        .into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document.clone())?;
    set_body_caret(&mut runtime, after_id.clone(), 0)?;
    let edge = Some((table_id, caret_engine::Direction::Forward));
    let left: Value = serde_json::from_str(&runtime.move_visual_caret_json(false, false)?)?;
    assert_eq!(runtime.session.block_boundary_exit(), edge);
    assert_eq!(left["caretGeometry"]["pageIndex"], 0);

    runtime.move_visual_caret_json(false, false)?;
    assert!(runtime.session.focused_table_cell().is_some());
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.session.block_boundary_exit(), edge);

    let right: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, false)?)?;
    assert!(runtime.session.block_boundary_exit().is_none());
    assert_eq!(runtime.session.selection().focus.paragraph_id, after_id);
    assert_eq!(runtime.session.selection().focus.offset, 0);
    assert_eq!(right["caretGeometry"]["pageIndex"], 1);
    assert_eq!(runtime.session.document(), &document);
    Ok(())
}

#[test]
fn dragging_from_text_to_inline_math_in_another_cell_previews_the_whole_table()
-> Result<(), Box<dyn std::error::Error>> {
    let text = paragraph_with_text("cell text");
    let text_id = text.id.as_str().to_owned();
    let math_id = NodeId::generate();
    let mut math = Paragraph::empty(NodeId::generate());
    let mut math_tree = inline_math_tree();
    math_tree
        .root
        .content
        .push(caret_doc::MathContent::Math(caret_doc::MathNode {
            id: NodeId::generate(),
            kind: caret_doc::MathNodeKind::Group,
            text: None,
            attributes: BTreeMap::new(),
            children: vec![align_text_tree("abc").root],
        }));
    math.inlines
        .push(ParagraphContent::Math(caret_doc::InlineMath {
            id: math_id.clone(),
            math_tree,
        }));
    let table_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Table(caret_doc::Table {
            id: table_id.clone(),
            alignment_ranges: Vec::new(),
            rows: vec![caret_doc::TableRow {
                id: NodeId::generate(),
                cells: [text, math]
                    .into_iter()
                    .map(|paragraph| caret_doc::TableCell {
                        id: NodeId::generate(),
                        alignment: None,
                        blocks: vec![Block::Paragraph(paragraph).into()],
                    })
                    .collect(),
            }],
        })
        .into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document.clone())?;
    let initial: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"].as_array().ok_or("drag map has no stops")?;
    let text_stop = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "body"
                && stop["position"]["paragraphId"] == text_id
                && stop["position"]["offsetUtf8"] == "1"
        })
        .ok_or("first table cell has no text stop")?;
    let start: Value = serde_json::from_str(&runtime.drag_start_domain_json(
        0,
        text_stop["xPt"].as_f64().ok_or("text stop has no x")?,
        text_stop["y0Pt"].as_f64().ok_or("text stop has no y")?,
    )?)?;
    assert_eq!(start["domainId"], "body");
    let endpoint = |stop: &Value| {
        let mut position = stop["position"].clone();
        position["visualAffinity"] = stop["visualAffinity"].clone();
        position
    };
    for kind in ["mathTree", "math"] {
        let math_stop = stops
            .iter()
            .find(|stop| {
                stop["position"]["kind"] == kind
                    && stop["position"]["target"]["mathId"] == math_id.as_str()
            })
            .ok_or("second table cell has no inline math stop")?;
        let selection = serde_json::json!({
            "anchor": endpoint(text_stop),
            "focus": endpoint(math_stop),
        });
        let snapshot: Value =
            serde_json::from_str(&runtime.set_selection_json(&selection.to_string())?)?;
        assert_eq!(
            runtime.session.selected_atomic_blocks(),
            std::slice::from_ref(&table_id)
        );
        assert_eq!(
            snapshot["selectionRects"],
            initial["blockEnvironmentHighlightRects"]
        );
        assert_eq!(snapshot["tableGuidelines"], serde_json::json!([]));
        assert_eq!(runtime.document(), &document);
    }
    for (field, invalid) in [
        ("sessionId", serde_json::json!(NodeId::generate().as_str())),
        (
            "documentGeneration",
            serde_json::json!(u64::MAX.to_string()),
        ),
        ("fontGeneration", serde_json::json!(u64::MAX.to_string())),
        ("pageIndex", serde_json::json!(1)),
    ] {
        let mut stale = endpoint(text_stop);
        stale[field] = invalid;
        let selection = serde_json::json!({"anchor": stale, "focus": endpoint(text_stop)});
        assert_eq!(
            runtime.set_selection_json(&selection.to_string()),
            Err("selection.stale_body_hit".to_owned())
        );
        assert_eq!(
            runtime.session.selected_atomic_blocks(),
            std::slice::from_ref(&table_id)
        );
        assert_eq!(runtime.document(), &document);
    }
    Ok(())
}

#[test]
fn body_drag_from_preedit_only_offset_rehits_across_table_cells()
-> Result<(), Box<dyn std::error::Error>> {
    let table_id = NodeId::generate();
    let first_cell_id = NodeId::generate();
    let second_cell_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Table(caret_doc::Table {
            id: table_id.clone(),
            alignment_ranges: Vec::new(),
            rows: vec![caret_doc::TableRow {
                id: NodeId::generate(),
                cells: vec![
                    caret_doc::TableCell {
                        id: first_cell_id.clone(),
                        alignment: None,
                        blocks: vec![Block::Paragraph(Paragraph::empty(NodeId::generate())).into()],
                    },
                    caret_doc::TableCell {
                        id: second_cell_id.clone(),
                        alignment: None,
                        blocks: vec![Block::Paragraph(Paragraph::empty(NodeId::generate())).into()],
                    },
                ],
            }],
        })
        .into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document.clone())?;
    runtime.input_method_event_json("nihong".to_owned(), String::new(), 0, 0, 6)?;
    let preview: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let cell_regions = preview["cellHitRegions"]
        .as_array()
        .ok_or("preview omitted table cell hit regions")?;
    let first_region = cell_regions
        .iter()
        .find(|region| region["cellId"] == first_cell_id.as_str())
        .ok_or("first cell hit region is missing")?;
    let second_region = cell_regions
        .iter()
        .find(|region| region["cellId"] == second_cell_id.as_str())
        .ok_or("second cell hit region is missing")?;
    assert_eq!(first_region["pageIndex"], 0);
    assert_eq!(second_region["pageIndex"], 0);
    assert!(first_region["x1Pt"].as_f64() <= second_region["x0Pt"].as_f64());
    let stops = preview["stops"].as_array().ok_or("preview has no stops")?;
    let anchor = stops
        .iter()
        .find(|stop| {
            stop["position"]["paragraphId"]
                == runtime.session.selection().focus.paragraph_id.to_string()
                && stop["position"]["offsetUtf8"] == "6"
        })
        .ok_or("preedit-only body stop is missing")?;
    let focus = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "body" && stop["cellId"] == second_cell_id.as_str()
        })
        .ok_or("second cell body stop is missing")?;
    let endpoint = |stop: &Value| {
        let mut position = stop["position"].clone();
        position["visualAffinity"] = stop["visualAffinity"].clone();
        position
    };
    let mut stale_anchor = endpoint(anchor);
    stale_anchor["documentGeneration"] = serde_json::json!(u64::MAX.to_string());
    let composition_before = runtime.session.composition().cloned();
    let selection = serde_json::json!({
        "anchor": stale_anchor,
        "focus": endpoint(focus),
    });
    assert_eq!(
        runtime.set_selection_json(&selection.to_string()),
        Err("selection.stale_body_hit".to_owned())
    );
    assert_eq!(runtime.session.composition(), composition_before.as_ref());
    assert!(runtime.composition_id.is_some());
    let result: Value = serde_json::from_str(
        &runtime.set_selection_json(
            &serde_json::json!({
                "anchor": endpoint(anchor),
                "focus": endpoint(focus),
            })
            .to_string(),
        )?,
    )?;
    assert!(runtime.composition_id.is_none());
    assert!(runtime.session.composition().is_none());
    assert_eq!(runtime.session.selected_atomic_blocks(), &[table_id]);
    assert_eq!(runtime.document(), &document);
    assert!(
        result["selectionRects"]
            .as_array()
            .is_some_and(|rects| !rects.is_empty())
    );
    Ok(())
}

#[test]
fn stale_body_preedit_hits_cannot_cancel_a_newer_composition()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    let base_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let base_stop = &base_map["stops"][0];
    let mut base_position = base_stop["position"].clone();
    base_position["visualAffinity"] = base_stop["visualAffinity"].clone();
    assert_eq!(base_position["kind"], "body");
    assert!(base_position.get("compositionRevision").is_none());
    runtime.input_method_event_json("alpha".to_owned(), String::new(), 0, 0, 5)?;
    let base_drag = serde_json::json!({"anchor": base_position.clone(), "focus": base_position});
    assert_eq!(
        runtime.set_selection_json(&base_drag.to_string()),
        Err("selection.stale_body_hit".to_owned())
    );
    let first_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let first_stop = first_map["stops"]
        .as_array()
        .and_then(|stops| {
            stops.iter().find(|stop| {
                stop["position"]["kind"] == "body" && stop["position"]["offsetUtf8"] == "5"
            })
        })
        .ok_or("first composition body stop is missing")?;
    let first_revision = first_stop["position"]["compositionRevision"].clone();
    assert!(first_revision.is_string());

    runtime.input_method_event_json("bravo".to_owned(), String::new(), 0, 0, 5)?;
    let second_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let second_stop = second_map["stops"]
        .as_array()
        .and_then(|stops| {
            stops.iter().find(|stop| {
                stop["position"]["kind"] == "body" && stop["position"]["offsetUtf8"] == "5"
            })
        })
        .ok_or("updated composition body stop is missing")?;
    assert_ne!(
        first_revision,
        second_stop["position"]["compositionRevision"]
    );
    let mut stale_position = first_stop["position"].clone();
    stale_position["visualAffinity"] = first_stop["visualAffinity"].clone();
    let stale = serde_json::json!({
        "anchor": stale_position.clone(),
        "focus": stale_position,
    });
    assert_eq!(
        runtime.set_selection_json(&stale.to_string()),
        Err("selection.stale_body_hit".to_owned())
    );
    assert_eq!(
        runtime
            .session
            .composition()
            .map(|composition| composition.preedit.as_str()),
        Some("bravo")
    );

    runtime.input_method_event_json(String::new(), String::new(), 0, 0, 0)?;
    assert!(runtime.session.composition().is_none());
    assert_eq!(
        runtime.set_selection_json(&stale.to_string()),
        Err("selection.stale_body_hit".to_owned())
    );
    assert!(runtime.session.composition().is_none());
    Ok(())
}

#[test]
fn vertical_navigation_leaves_math_block_boundary_for_adjacent_visual_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    for align in [false, true] {
        let mut document = Document::blank();
        let before = paragraph_with_text("before");
        let before_id = before.id.clone();
        let after = paragraph_with_text("after");
        let after_id = after.id.clone();
        let (formula, block_id) = formula_block(align);
        document.body = vec![
            Block::Paragraph(before).into(),
            formula.into(),
            Block::Paragraph(after).into(),
        ];

        use caret_engine::{Direction, DocumentRangeEndpoint};
        for (approach, side, start, delta, goal, offset, crosses) in [
            (1, Direction::Backward, &before_id, -1, &before_id, 0, false),
            (1, Direction::Backward, &before_id, 1, &after_id, 0, true),
            (
                -1,
                Direction::Forward,
                &after_id,
                -1,
                &before_id,
                "before".len(),
                true,
            ),
            (
                -1,
                Direction::Forward,
                &after_id,
                1,
                &after_id,
                "after".len(),
                false,
            ),
        ] {
            for extend in [false, true] {
                let mut view = DocumentViewRuntime::new(document.clone())?;
                set_body_caret(&mut view, start.clone(), 2)?;
                view.move_vertical_caret_json(approach, false)?;
                let boundary = Some((block_id.clone(), side));
                assert_eq!(view.session.block_boundary_exit(), boundary);
                view.move_vertical_caret_json(delta, extend)?;
                let selection = view.session.selection();
                assert_eq!(
                    (&selection.focus.paragraph_id, selection.focus.offset),
                    (goal, offset)
                );
                assert!(view.session.math_edit().is_none());
                assert!(view.session.block_boundary_exit().is_none());
                if extend && crosses {
                    let anchor = DocumentRangeEndpoint::BlockEdge {
                        block_id: block_id.clone(),
                        side,
                    };
                    assert_eq!(
                        view.session.structure_selection_range(),
                        Some((
                            &anchor,
                            &DocumentRangeEndpoint::Text(selection.focus.clone())
                        ))
                    );
                    view.move_vertical_caret_json(-delta, true)?;
                    assert!(view.session.structure_selection_range().is_none());
                    assert_eq!(view.session.block_boundary_exit(), boundary);
                } else if extend {
                    // 向块外邻段扩展只覆盖正文，普通选区锚点取该段靠近块的一端。
                    let anchor_offset = if delta < 0 { "before".len() } else { 0 };
                    assert_eq!(
                        (&selection.anchor.paragraph_id, selection.anchor.offset),
                        (start, anchor_offset)
                    );
                    assert!(view.session.structure_selection_range().is_none());
                } else {
                    assert_eq!(selection.anchor, selection.focus);
                }
            }
        }
    }
    Ok(())
}

fn table_between_paragraphs() -> (Document, NodeId, NodeId, NodeId, [NodeId; 2]) {
    let before = paragraph_with_text("before");
    let after = paragraph_with_text("after");
    let before_id = before.id.clone();
    let after_id = after.id.clone();
    let table_id = NodeId::generate();
    let cell_ids = [NodeId::generate(), NodeId::generate()];
    let rows = cell_ids
        .iter()
        .enumerate()
        .map(|(row, cell_id)| caret_doc::TableRow {
            id: NodeId::generate(),
            cells: vec![caret_doc::TableCell {
                id: cell_id.clone(),
                alignment: None,
                blocks: (0..2 + row * 2)
                    .map(|_| Block::Paragraph(paragraph_with_text("cell line")))
                    .map(Into::into)
                    .collect(),
            }],
        })
        .collect();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        Block::Table(caret_doc::Table {
            id: table_id.clone(),
            alignment_ranges: Vec::new(),
            rows,
        })
        .into(),
        Block::Paragraph(after).into(),
    ];
    (document, before_id, after_id, table_id, cell_ids)
}

#[test]
fn table_boundary_caret_centers_on_the_visible_edge_row() -> Result<(), Box<dyn std::error::Error>>
{
    use caret_engine::Direction;

    let (document, before, after, table, cells) = table_between_paragraphs();
    for paginated in [false, true] {
        for (row, (paragraph, delta, side)) in [
            (&before, 1, Direction::Backward),
            (&after, -1, Direction::Forward),
        ]
        .into_iter()
        .enumerate()
        {
            let mut runtime = DocumentViewRuntime::new(document.clone())?;
            if paginated {
                let mut geometry = caret_doc::PageGeometry::default();
                geometry.margins.bottom = geometry.page_size_pt().1 - geometry.margins.top - 100.0;
                runtime
                    .session
                    .run(caret_engine::Command::SetPageGeometry(geometry))?;
            }
            set_body_caret(&mut runtime, paragraph.clone(), 2)?;
            let result: Value =
                serde_json::from_str(&runtime.move_vertical_caret_json(delta, false)?)?;
            assert_eq!(
                runtime.session.block_boundary_exit(),
                Some((table.clone(), side))
            );
            let caret = &result["caretGeometry"];
            let page = usize::from(paginated && row == 1);
            assert_eq!(caret["pageIndex"], page);
            let cell = runtime
                .current_snapshot()?
                .table_cell_hit_regions(page)
                .iter()
                .find(|cell| cell.cell_id == cells[row])
                .ok_or("missing grid row")?;
            assert_eq!(caret["xPt"], if row == 0 { cell.x0_pt } else { cell.x1_pt });
            let y0 = caret["y0Pt"].as_f64().ok_or("missing caret top")?;
            let y1 = caret["y1Pt"].as_f64().ok_or("missing caret bottom")?;
            assert!(y1 > y0);
            assert!((y0 + y1 - cell.y0_pt - cell.y1_pt).abs() < 0.01);
            runtime.move_vertical_caret_json(-delta, false)?;
            assert!(runtime.session.block_boundary_exit().is_none());
            assert_eq!(&runtime.session.selection().focus.paragraph_id, paragraph);
        }
    }
    Ok(())
}

#[test]
fn vertical_navigation_leaves_a_clipped_table_row_on_the_next_page()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut document, _, after, table_id, _) = table_between_paragraphs();
    let Block::Table(table) = std::sync::Arc::make_mut(&mut document.body[1]) else {
        unreachable!()
    };
    let Block::Paragraph(paragraph) =
        std::sync::Arc::make_mut(&mut table.rows[1].cells[0].blocks[0])
    else {
        unreachable!()
    };
    let line = paragraph_with_text("another line").inlines;
    for _ in 0..120 {
        paragraph
            .inlines
            .push(ParagraphContent::SoftBreak(caret_doc::SoftBreak::default()));
        paragraph.inlines.extend(line.clone());
    }
    let mut runtime = DocumentViewRuntime::new(document)?;
    set_body_caret(&mut runtime, after.clone(), 2)?;
    let above: Value = serde_json::from_str(&runtime.move_vertical_caret_json(-1, false)?)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((table_id, caret_engine::Direction::Forward))
    );
    let below: Value = serde_json::from_str(&runtime.move_vertical_caret_json(1, false)?)?;
    assert!(runtime.session.block_boundary_exit().is_none());
    assert_eq!(runtime.session.selection().focus.paragraph_id, after);
    assert!(
        below["caretGeometry"]["pageIndex"]
            .as_u64()
            .ok_or("missing paragraph page")?
            > above["caretGeometry"]["pageIndex"]
                .as_u64()
                .ok_or("missing table page")?
    );
    Ok(())
}

#[test]
fn shift_vertical_crosses_each_adjacent_atomic_block_in_one_key()
-> Result<(), Box<dyn std::error::Error>> {
    use caret_engine::{Direction, DocumentRangeEndpoint};

    let (document, before, after, table, _) = table_between_paragraphs();
    let mut blocks = vec![(document.body[1].clone(), table)];
    for align in [false, true] {
        let (block, id) = formula_block(align);
        blocks.push((block.into(), id));
    }
    for (block, block_id) in blocks {
        let mut document = document.clone();
        document.body[1] = block;
        for (delta, start, target, side, target_offset) in [
            (1, &before, &after, Direction::Forward, "after".len()),
            (-1, &after, &before, Direction::Backward, 0),
        ] {
            let mut runtime = DocumentViewRuntime::new(document.clone())?;
            set_body_caret(&mut runtime, start.clone(), 2)?;
            let anchor = DocumentRangeEndpoint::Text(runtime.session.selection().anchor.clone());
            let edge = DocumentRangeEndpoint::BlockEdge {
                block_id: block_id.clone(),
                side,
            };
            let result: Value =
                serde_json::from_str(&runtime.move_vertical_caret_json(delta, true)?)?;
            assert_eq!(
                runtime.session.structure_selection_range(),
                Some((&anchor, &edge))
            );
            assert_eq!(
                runtime.session.selected_atomic_blocks(),
                std::slice::from_ref(&block_id)
            );
            assert!(
                result["selectionRects"]
                    .as_array()
                    .is_some_and(|rects| rects.len() >= 2)
            );

            runtime.move_vertical_caret_json(delta, true)?;
            assert!(matches!(runtime.session.structure_selection_range(),
                Some((kept_anchor, DocumentRangeEndpoint::Text(focus)))
                    if kept_anchor == &anchor && &focus.paragraph_id == target && focus.offset == target_offset));
            assert_eq!(runtime.document(), &document);
        }
    }
    Ok(())
}

#[test]
fn shift_vertical_from_line_start_selects_text_before_the_atomic_block()
-> Result<(), Box<dyn std::error::Error>> {
    use caret_engine::{Direction, DocumentRangeEndpoint};

    let (document, before, after, table, _) = table_between_paragraphs();
    let mut blocks = vec![(document.body[1].clone(), table)];
    for align in [false, true] {
        let (block, id) = formula_block(align);
        blocks.push((block.into(), id));
    }
    for (block, block_id) in blocks {
        let mut document = document.clone();
        document.body[1] = block;
        let mut runtime = DocumentViewRuntime::new(document.clone())?;
        set_body_caret(&mut runtime, before.clone(), 0)?;
        let anchor = runtime.session.selection().anchor.clone();

        runtime.move_vertical_caret_json(1, true)?;
        assert_eq!(runtime.session.selection().anchor, anchor);
        assert_eq!(runtime.session.selection().focus.paragraph_id, before);
        assert_eq!(runtime.session.selection().focus.offset, "before".len());
        assert!(runtime.session.selected_atomic_blocks().is_empty());
        let copied: Value = serde_json::from_str(&runtime.selected_text_json()?)?;
        assert_eq!(copied["text"], "before");

        runtime.move_vertical_caret_json(1, true)?;
        assert_eq!(
            runtime.session.structure_selection_range(),
            Some((
                &DocumentRangeEndpoint::Text(anchor.clone()),
                &DocumentRangeEndpoint::BlockEdge {
                    block_id: block_id.clone(),
                    side: Direction::Forward,
                },
            ))
        );
        runtime.move_vertical_caret_json(-1, true)?;
        assert_eq!(runtime.session.selection().anchor, anchor);
        assert_eq!(runtime.session.selection().focus.offset, "before".len());
        assert!(runtime.session.selected_atomic_blocks().is_empty());

        set_body_caret(&mut runtime, after.clone(), 0)?;
        runtime.move_vertical_caret_json(-1, true)?;
        assert_eq!(
            runtime.session.block_boundary_exit(),
            Some((block_id.clone(), Direction::Forward))
        );
        assert!(runtime.session.selected_atomic_blocks().is_empty());
        runtime.move_vertical_caret_json(-1, true)?;
        assert_eq!(runtime.session.selected_atomic_blocks(), &[block_id]);
        assert_eq!(runtime.document(), &document);
    }
    Ok(())
}

#[test]
fn vertical_arrows_keep_adjacent_tables_atomic_in_both_directions()
-> Result<(), Box<dyn std::error::Error>> {
    use caret_engine::{Direction, DocumentRangeEndpoint};

    let (mut document, before, after, first, _) = table_between_paragraphs();
    let (second_document, _, _, second, _) = table_between_paragraphs();
    document.body.insert(2, second_document.body[1].clone());
    for (delta, paragraph, first_id, next_id, side, entry) in [
        (
            1,
            &before,
            &first,
            &second,
            Direction::Forward,
            Direction::Backward,
        ),
        (
            -1,
            &after,
            &second,
            &first,
            Direction::Backward,
            Direction::Forward,
        ),
    ] {
        for extend in [false, true] {
            let mut runtime = DocumentViewRuntime::new(document.clone())?;
            set_body_caret(&mut runtime, paragraph.clone(), 2)?;
            let anchor = DocumentRangeEndpoint::Text(runtime.session.selection().anchor.clone());
            runtime.move_vertical_caret_json(delta, true)?;
            assert_eq!(
                runtime.session.selected_atomic_blocks(),
                std::slice::from_ref(first_id)
            );
            if !extend {
                runtime.move_visual_caret_json(delta > 0, false)?;
                assert_eq!(
                    runtime.session.block_boundary_exit(),
                    Some((first_id.clone(), side))
                );
            }
            runtime.move_vertical_caret_json(delta, extend)?;
            if extend {
                let edge = DocumentRangeEndpoint::BlockEdge {
                    block_id: next_id.clone(),
                    side,
                };
                assert_eq!(
                    runtime.session.structure_selection_range(),
                    Some((&anchor, &edge))
                );
                assert_eq!(
                    runtime.session.selected_atomic_blocks(),
                    &[first.clone(), second.clone()]
                );
            } else {
                assert_eq!(
                    runtime.session.block_boundary_exit(),
                    Some((next_id.clone(), entry))
                );
            }
        }
    }
    Ok(())
}

#[test]
fn vertical_arrows_reach_the_table_entry_of_an_adjacent_environment()
-> Result<(), Box<dyn std::error::Error>> {
    use caret_engine::Direction;

    let (document, before, after, first, _) = table_between_paragraphs();
    let (second_document, _, _, second, _) = table_between_paragraphs();
    let mut document = document;
    document.body.insert(2, second_document.body[1].clone());
    for (delta, paragraph, start, target, index, near) in [
        (1, &before, &first, &second, 2, Direction::Backward),
        (-1, &after, &second, &first, 1, Direction::Forward),
    ] {
        let mut document = document.clone();
        let mut container = match section("", "") {
            Block::Environment(environment) => environment,
            _ => unreachable!(),
        };
        container.title = None;
        container.children = vec![document.body[index].clone()];
        let environment_id = container.id.clone();
        document.body[index] = Block::Environment(container).into();

        for extend in [false, true] {
            let mut runtime = DocumentViewRuntime::new(document.clone())?;
            set_body_caret(&mut runtime, paragraph.clone(), 2)?;
            runtime.move_vertical_caret_json(delta, true)?;
            assert_eq!(
                runtime.session.selected_atomic_blocks(),
                std::slice::from_ref(start)
            );
            let anchor = runtime
                .session
                .structure_selection_range()
                .ok_or("missing selected table range")?
                .0
                .clone();
            if !extend {
                runtime.move_visual_caret_json(delta > 0, false)?;
            }
            runtime.move_vertical_caret_json(delta, extend)?;
            if extend {
                assert_eq!(
                    runtime.session.selected_block_environments(),
                    std::slice::from_ref(&environment_id)
                );
                assert_eq!(
                    runtime.session.selected_atomic_blocks(),
                    std::slice::from_ref(start)
                );
                runtime.move_vertical_caret_json(-delta, true)?;
                assert!(runtime.session.selected_block_environments().is_empty());
                assert_eq!(
                    runtime.session.selected_atomic_blocks(),
                    std::slice::from_ref(start)
                );
                assert_eq!(
                    runtime.session.structure_selection_range(),
                    Some((
                        &anchor,
                        &caret_engine::DocumentRangeEndpoint::BlockEdge {
                            block_id: environment_id.clone(),
                            side: near,
                        }
                    ))
                );
            } else {
                assert_eq!(
                    runtime.session.block_boundary_exit(),
                    Some((target.clone(), near))
                );
            }
        }
    }
    Ok(())
}

#[test]
fn shift_vertical_reaches_the_table_after_the_last_visual_line()
-> Result<(), Box<dyn std::error::Error>> {
    use caret_engine::{Direction, DocumentRangeEndpoint};

    let (mut document, before, _, table, _) = table_between_paragraphs();
    let Block::Paragraph(paragraph) = std::sync::Arc::make_mut(&mut document.body[0]) else {
        unreachable!()
    };
    paragraph
        .inlines
        .push(ParagraphContent::SoftBreak(caret_doc::SoftBreak::default()));
    paragraph
        .inlines
        .extend(paragraph_with_text("second line").inlines);
    let mut runtime = DocumentViewRuntime::new(document)?;
    set_body_caret(&mut runtime, before.clone(), 2)?;
    let anchor = runtime.session.selection().anchor.clone();

    runtime.move_vertical_caret_json(1, true)?;
    assert_eq!(runtime.session.selection().anchor, anchor);
    assert_eq!(runtime.session.selection().focus.paragraph_id, before);
    assert!(runtime.session.selection().focus.offset > "before".len());
    assert!(runtime.session.selected_atomic_blocks().is_empty());

    runtime.move_vertical_caret_json(1, true)?;
    assert_eq!(
        runtime.session.structure_selection_range(),
        Some((
            &DocumentRangeEndpoint::Text(anchor),
            &DocumentRangeEndpoint::BlockEdge {
                block_id: table,
                side: Direction::Forward
            },
        ))
    );

    set_body_caret(&mut runtime, before, "before\nsecond".len())?;
    runtime.move_to_visual_line_edge_json(false, false)?;
    assert_eq!(runtime.session.selection().anchor.offset, "before\n".len());
    runtime.move_vertical_caret_json(1, true)?;
    assert_eq!(runtime.session.selection().anchor.offset, "before\n".len());
    assert_eq!(
        runtime.session.selection().focus.offset,
        "before\nsecond line".len()
    );
    assert!(runtime.session.selected_atomic_blocks().is_empty());
    Ok(())
}

#[test]
fn vertical_navigation_visits_each_neighboring_display_row_and_section_title()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("before");
    let before_id = before.id.clone();
    let (first, first_id) = formula_block(false);
    let (second, second_id) = formula_block(true);
    let environment = section("title", "body");
    let (environment_id, title, body_id) = section_environment_ids(&environment);
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        first.into(),
        second.into(),
        environment.into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    set_body_caret(&mut runtime, before_id, 0)?;
    for block_id in [&first_id, &second_id] {
        runtime.move_vertical_caret_json(1, false)?;
        assert_eq!(
            runtime.session.block_boundary_exit(),
            Some((block_id.clone(), caret_engine::Direction::Backward))
        );
    }
    runtime.move_vertical_caret_json(1, true)?;
    assert_eq!(
        runtime.session.selected_block_environments(),
        &[environment_id]
    );
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&second_id)
    );
    assert!(
        matches!(runtime.session.structure_selection_range(), Some((caret_engine::DocumentRangeEndpoint::BlockEdge {block_id, side: caret_engine::Direction::Backward}, _)) if block_id == &second_id)
    );
    assert_eq!(runtime.session.selection().focus.paragraph_id, title);
    assert_eq!(runtime.session.selection().focus.offset, 0);
    assert!(runtime.session.block_boundary_exit().is_none());
    runtime.move_vertical_caret_json(1, true)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, body_id);
    Ok(())
}

#[test]
fn vertical_navigation_does_not_enter_adjacent_inline_math()
-> Result<(), Box<dyn std::error::Error>> {
    let mut paragraph = paragraph_with_text("x");
    paragraph
        .inlines
        .push(ParagraphContent::Math(caret_doc::InlineMath {
            id: NodeId::generate(),
            math_tree: inline_math_tree(),
        }));
    let paragraph_id = paragraph.id.clone();
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];

    for (offset, line_delta) in [(1 + '\u{fffc}'.len_utf8(), -1), (1, 1)] {
        let mut runtime = DocumentViewRuntime::new(document.clone())?;
        set_body_caret(&mut runtime, paragraph_id.clone(), offset)?;
        runtime.move_vertical_caret_json(line_delta, false)?;
        assert!(runtime.session.math_edit().is_none());
    }
    Ok(())
}

#[test]
fn horizontal_navigation_enters_inline_math_in_section_title_from_both_sides()
-> Result<(), Box<dyn std::error::Error>> {
    for forward in [false, true] {
        let mut environment = match section("title", "body") {
            Block::Environment(environment) => environment,
            _ => unreachable!(),
        };
        let math_id = NodeId::generate();
        let title = environment
            .title
            .as_mut()
            .unwrap_or_else(|| panic!("section title should exist"));
        title
            .inlines
            .push(ParagraphContent::Math(caret_doc::InlineMath {
                id: math_id.clone(),
                math_tree: inline_math_tree(),
            }));
        let mut document = Document::blank();
        let environment_id = environment.id.clone();
        let title_id = environment
            .title
            .as_ref()
            .unwrap_or_else(|| panic!("section title should exist"))
            .id
            .clone();
        document.body.push(Block::Environment(environment).into());
        let mut runtime = DocumentViewRuntime::new(document)?;
        let offset = if forward {
            "title".len()
        } else {
            "title".len() + '\u{fffc}'.len_utf8()
        };
        let position = caret_engine::Pos {
            story: caret_engine::StoryId::EnvironmentTitle(environment_id),
            paragraph_id: title_id,
            offset,
            affinity: if forward {
                caret_engine::Affinity::Upstream
            } else {
                caret_engine::Affinity::Downstream
            },
        };
        runtime
            .session
            .run(caret_engine::Command::SetSelection(Some(
                caret_engine::Selection {
                    anchor: position.clone(),
                    focus: position,
                },
            )))?;
        runtime.move_visual_caret_json(forward, false)?;
        assert!(matches!(
            runtime.session.math_edit().map(|edit| &edit.target),
            Some(caret_engine::MathEditTarget::Inline { math_id: active, .. }) if active == &math_id
        ));
    }
    Ok(())
}

#[test]
fn visual_line_edge_navigation_does_not_enter_inline_math_it_skips()
-> Result<(), Box<dyn std::error::Error>> {
    let mut paragraph = Paragraph::empty(NodeId::generate());
    paragraph
        .inlines
        .push(ParagraphContent::Math(caret_doc::InlineMath {
            id: NodeId::generate(),
            math_tree: inline_math_tree(),
        }));
    let mut document = Document::blank();
    document
        .body
        .push(Block::Paragraph(paragraph.clone()).into());
    let mut runtime = DocumentViewRuntime::new(document)?;
    set_body_caret(&mut runtime, paragraph.id, 0)?;

    runtime.move_to_visual_line_edge_json(true, false)?;

    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        runtime.session.selection().focus.offset,
        '\u{fffc}'.len_utf8()
    );
    Ok(())
}

#[test]
fn invalid_horizontal_candidate_does_not_enter_adjacent_display_math()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("before");
    let before_id = before.id.clone();
    let after = paragraph_with_text("after");
    let after_id = after.id.clone();
    let (formula, _) = formula_block(false);
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        formula.into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    set_body_caret(&mut runtime, before_id, "before".len())?;
    let document_before = runtime.session.document().clone();
    let selection_before = runtime.session.selection().clone();
    let can_undo_before = runtime.session.can_undo();
    let invalid = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id: after_id,
        offset: "after".len() + 1,
        affinity: caret_engine::Affinity::Downstream,
    };

    assert!(
        runtime
            .session
            .set_navigation_selection(
                caret_engine::Selection {
                    anchor: invalid.clone(),
                    focus: invalid,
                },
                caret_engine::VisualAffinity::Downstream,
                caret_engine::NavigationIntent::Horizontal,
            )
            .is_err()
    );

    assert_eq!(runtime.session.document(), &document_before);
    assert_eq!(runtime.session.selection(), &selection_before);
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(runtime.session.can_undo(), can_undo_before);
    Ok(())
}

#[test]
fn horizontal_navigation_rejects_interior_candidate_across_display_math()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("before");
    let before_id = before.id.clone();
    let after = paragraph_with_text("after");
    let after_id = after.id.clone();
    let (formula, _) = formula_block(false);
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        formula.into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    set_body_caret(&mut runtime, before_id, 2)?;
    let document_before = runtime.session.document().clone();
    let selection_before = runtime.session.selection().clone();
    let interior = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id: after_id,
        offset: 2,
        affinity: caret_engine::Affinity::Downstream,
    };

    assert!(
        runtime
            .session
            .set_navigation_selection(
                caret_engine::Selection {
                    anchor: interior.clone(),
                    focus: interior,
                },
                caret_engine::VisualAffinity::Downstream,
                caret_engine::NavigationIntent::Horizontal,
            )
            .is_err()
    );

    assert_eq!(runtime.session.document(), &document_before);
    assert_eq!(runtime.session.selection(), &selection_before);
    assert!(runtime.session.math_edit().is_none());
    Ok(())
}

#[test]
fn horizontal_navigation_enters_display_math_at_document_edges()
-> Result<(), Box<dyn std::error::Error>> {
    for align in [false, true] {
        for forward in [false, true] {
            let expected_align = align;
            let mut document = Document::blank();
            let before = paragraph_with_text("before");
            let before_id = before.id.clone();
            let after = paragraph_with_text("after");
            let after_id = after.id.clone();
            let (formula, formula_id) = formula_block(align);
            let (paragraph, offset) = if forward {
                document.body = vec![Block::Paragraph(before).into(), formula.into()];
                (before_id, "before".len())
            } else {
                document.body = vec![formula.into(), Block::Paragraph(after).into()];
                (after_id, 0)
            };
            let mut runtime = DocumentViewRuntime::new(document)?;
            set_body_caret(&mut runtime, paragraph, offset)?;
            runtime.move_visual_caret_json(forward, false)?;
            assert!(runtime.session.math_edit().is_none());
            assert_eq!(
                runtime.session.block_boundary_exit(),
                Some((
                    formula_id.clone(),
                    if forward {
                        caret_engine::Direction::Backward
                    } else {
                        caret_engine::Direction::Forward
                    }
                ))
            );
            runtime.move_visual_caret_json(forward, false)?;

            let Some(caret_engine::MathEditTarget::Block {
                block_id,
                align: actual_align,
            }) = runtime.session.math_edit().map(|edit| &edit.target)
            else {
                return Err("arrow at document edge did not enter adjacent display math".into());
            };
            assert_eq!(block_id, &formula_id);
            assert_eq!(*actual_align, expected_align);
        }
    }
    Ok(())
}

#[test]
fn display_math_has_a_shared_outer_stop_for_reentry_and_text_materialization()
-> Result<(), Box<dyn std::error::Error>> {
    for align in [false, true] {
        let mut document = Document::blank();
        let before = paragraph_with_text("before");
        let before_id = before.id.clone();
        let after = paragraph_with_text("after");
        let (formula, formula_id) = formula_block(align);
        document.body = vec![
            Block::Paragraph(before).into(),
            formula.into(),
            Block::Paragraph(after).into(),
        ];

        let mut runtime = DocumentViewRuntime::new(document)?;
        set_body_caret(&mut runtime, before_id, "before".len())?;
        runtime.move_visual_caret_json(true, false)?;
        runtime.move_visual_caret_json(true, false)?;
        runtime.move_visual_caret_json(true, false)?;
        runtime.move_visual_caret_json(true, false)?;

        assert!(runtime.session.math_edit().is_none());
        assert_eq!(
            runtime.session.block_boundary_exit(),
            Some((formula_id.clone(), caret_engine::Direction::Forward))
        );

        runtime.move_visual_caret_json(false, false)?;
        assert!(matches!(
            runtime.session.math_edit().map(|edit| &edit.target),
            Some(caret_engine::MathEditTarget::Block { block_id, align: actual_align })
                if block_id == &formula_id && *actual_align == align
        ));

        let mut pass_document = Document::blank();
        let before = paragraph_with_text("before");
        let before_id = before.id.clone();
        let after = paragraph_with_text("after");
        let after_id = after.id.clone();
        let (formula, pass_formula_id) = formula_block(align);
        pass_document.body = vec![
            Block::Paragraph(before).into(),
            formula.into(),
            Block::Paragraph(after).into(),
        ];
        let mut pass_runtime = DocumentViewRuntime::new(pass_document)?;
        set_body_caret(&mut pass_runtime, before_id, "before".len())?;
        pass_runtime.move_visual_caret_json(true, false)?;
        pass_runtime.move_visual_caret_json(true, false)?;
        pass_runtime.move_visual_caret_json(true, false)?;
        pass_runtime.move_visual_caret_json(true, false)?;
        pass_runtime.move_visual_caret_json(true, false)?;
        assert!(pass_runtime.session.block_boundary_exit().is_none());
        assert!(pass_runtime.session.math_edit().is_none());
        assert_eq!(
            pass_runtime.session.selection().focus.paragraph_id,
            after_id
        );
        assert_eq!(pass_runtime.session.selection().focus.offset, 0);
        assert_ne!(pass_formula_id, formula_id);

        let mut typing_document = Document::blank();
        let before = paragraph_with_text("before");
        let before_id = before.id.clone();
        let after = paragraph_with_text("after");
        let (formula, typing_formula_id) = formula_block(align);
        typing_document.body = vec![
            Block::Paragraph(before).into(),
            formula.into(),
            Block::Paragraph(after).into(),
        ];
        let mut typing_runtime = DocumentViewRuntime::new(typing_document)?;
        set_body_caret(&mut typing_runtime, before_id, "before".len())?;
        typing_runtime.move_visual_caret_json(true, false)?;
        typing_runtime.move_visual_caret_json(true, false)?;
        typing_runtime.move_visual_caret_json(true, false)?;
        typing_runtime.move_visual_caret_json(true, false)?;
        assert!(typing_runtime.session.block_boundary_exit().is_some());
        typing_runtime.insert_text_delta_json("X".to_owned())?;
        assert_eq!(typing_runtime.document().body.len(), 4);
        assert_eq!(block_text(&typing_runtime.document().body[2]), Some("X"));
        typing_runtime.undo_json()?;
        assert_eq!(typing_runtime.document().body.len(), 3);
        assert_eq!(
            typing_runtime.session.block_boundary_exit(),
            Some((typing_formula_id, caret_engine::Direction::Forward))
        );
        typing_runtime.redo_json()?;
        assert_eq!(typing_runtime.document().body.len(), 4);
        assert!(typing_runtime.session.block_boundary_exit().is_none());
    }
    Ok(())
}

#[test]
fn backspace_at_empty_line_after_equation_removes_line_and_enters_formula()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("before");
    let (formula, _) = formula_block(false);
    let empty_line = Paragraph::empty(NodeId::generate());
    let empty_line_id = empty_line.id.clone();
    let after = paragraph_with_text("after");
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        formula.into(),
        Block::Paragraph(empty_line).into(),
        Block::Paragraph(after).into(),
    ];
    let before = document.clone();
    let mut runtime = DocumentViewRuntime::new(document)?;
    set_body_caret(&mut runtime, empty_line_id.clone(), 0)?;

    runtime.delete_backward_json()?;

    assert_eq!(runtime.document().body.len(), 3);
    assert_ne!(runtime.document(), &before);
    assert!(runtime.session.block_boundary_exit().is_none());
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { align: false, .. })
    ));
    runtime.undo_json()?;
    assert_eq!(runtime.document().body.len(), 4);
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        empty_line_id
    );
    runtime.redo_json()?;
    assert_eq!(runtime.document().body.len(), 3);
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { align: false, .. })
    ));
    Ok(())
}

#[test]
fn backspace_after_consecutive_math_blocks_enters_the_last_block()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("before");
    let (equation, _) = formula_block(false);
    let (align, align_id) = formula_block(true);
    let empty_line = Paragraph::empty(NodeId::generate());
    let empty_line_id = empty_line.id.clone();
    let after = paragraph_with_text("after");
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        equation.into(),
        align.into(),
        Block::Paragraph(empty_line).into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    set_body_caret(&mut runtime, empty_line_id, 0)?;

    runtime.delete_backward_json()?;

    assert_eq!(runtime.document().body.len(), 4);
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block {
            block_id,
            align: true,
        }) if block_id == &align_id
    ));
    runtime.undo_json()?;
    assert_eq!(runtime.document().body.len(), 5);
    assert!(runtime.session.math_edit().is_none());
    runtime.redo_json()?;
    assert_eq!(runtime.document().body.len(), 4);
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { align: true, .. })
    ));
    Ok(())
}

#[test]
fn backspace_after_nested_math_uses_a_surviving_body_anchor()
-> Result<(), Box<dyn std::error::Error>> {
    let outside = paragraph_with_text("outside");
    let (formula, formula_id) = formula_block(false);
    let empty_line = Paragraph::empty(NodeId::generate());
    let empty_line_id = empty_line.id.clone();
    let section = BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        title: Some(paragraph_with_text("title")),
        children: vec![formula.into(), Block::Paragraph(empty_line).into()],
        alignment: None,
    };
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(outside).into(),
        Block::Environment(section).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    set_body_caret(&mut runtime, empty_line_id.clone(), 0)?;

    runtime.delete_backward_json()?;

    let Block::Environment(section) = &*runtime.document().body[1] else {
        panic!("document should retain the Section")
    };
    assert_eq!(section.children.len(), 1);
    assert!(matches!(
        section.children.first().map(std::sync::Arc::as_ref),
        Some(Block::Equation(_))
    ));
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { block_id, .. }) if block_id == &formula_id
    ));

    runtime.undo_json()?;
    let Block::Environment(section) = &*runtime.document().body[1] else {
        panic!("undo should restore the Section")
    };
    assert_eq!(section.children.len(), 2);
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        empty_line_id
    );
    runtime.redo_json()?;
    let Block::Environment(section) = &*runtime.document().body[1] else {
        panic!("redo should retain the Section")
    };
    assert_eq!(section.children.len(), 1);
    assert!(runtime.session.math_edit().is_some());
    Ok(())
}

#[test]
fn backspace_at_a_virtual_math_boundary_does_not_delete_the_adjacent_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("before");
    let before_id = before.id.clone();
    let (formula, formula_id) = formula_block(false);
    let empty_line = Paragraph::empty(NodeId::generate());
    let after = paragraph_with_text("after");
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        formula.into(),
        Block::Paragraph(empty_line).into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    set_body_caret(&mut runtime, before_id.clone(), "before".len())?;
    runtime.session.run(caret_engine::Command::EnterMath(
        caret_engine::Direction::Forward,
    ))?;
    runtime.session.run(caret_engine::Command::MoveCaret(
        caret_engine::Direction::Forward,
    ))?;
    runtime.session.run(caret_engine::Command::MoveCaret(
        caret_engine::Direction::Forward,
    ))?;
    let stop = runtime
        .session
        .block_boundary_exit()
        .ok_or_else(|| std::io::Error::other("navigation should stop outside the formula"))?;
    assert_eq!(stop.0, formula_id);
    assert_eq!(stop.1, caret_engine::Direction::Forward);

    runtime.delete_backward_json()?;

    assert_eq!(runtime.document().body.len(), 4);
    assert_eq!(runtime.session.block_boundary_exit(), Some(stop));
    assert!(runtime.session.math_edit().is_none());
    Ok(())
}

#[test]
fn math_tree_vertical_navigation_moves_between_fraction_operands()
-> Result<(), Box<dyn std::error::Error>> {
    let (document, block_id) = fraction_document();
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Block {
        block_id,
        align: false,
    };
    let position = caret_engine::MathTreePosition {
        host: caret_engine::MathPositionHost::Equation {
            owner_id: match &target {
                caret_engine::MathEditTarget::Block { block_id, .. } => block_id.clone(),
                _ => unreachable!(),
            },
        },
        path: caret_engine::MathSequencePath::new(vec![caret_engine::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 0,
        }]),
        offset: 1,
        affinity: caret_engine::MathPositionAffinity::Upstream,
    };
    let snapshot = runtime.current_snapshot()?;
    let caret = snapshot
        .math_tree_caret_geometry(&target, &position)
        .ok_or_else(|| std::io::Error::other("fraction numerator caret is missing"))?;
    let hit = caret_engine::PageMathStructureHit {
        session_id: snapshot.session_id.clone(),
        document_generation: snapshot.document_generation,
        font_generation: snapshot.font_generation,
        target,
        position,
        caret,
    };
    runtime
        .session
        .focus_math_structure_hit(&hit, runtime.layout.font_generation())?;

    let original_document = runtime.session.document().clone();
    let original_history = runtime.session.history_state_id();
    let mut stale_hit = hit.clone();
    stale_hit.document_generation = stale_hit.document_generation.saturating_add(1);
    let stale_generation = caret_engine::NavigationGeneration {
        session_id: runtime.session.session_id().clone(),
        document_generation: stale_hit.document_generation,
        font_generation: stale_hit.font_generation,
    };
    assert!(
        runtime
            .session
            .run(caret_engine::Command::EditorKey(
                caret_engine::EditorKey::DownArrow {
                    candidate: Some(caret_engine::NavigationCandidate::MathTreeHit {
                        hit: stale_hit,
                        generation: stale_generation,
                    }),
                    extend: false,
                    structure: false,
                },
            ))
            .is_err()
    );
    assert_eq!(runtime.session.document(), &original_document);
    assert_eq!(
        runtime
            .session
            .math_tree_input_context()
            .map(|(_, pos)| pos),
        Some(hit.position.clone())
    );
    assert_eq!(runtime.session.history_state_id(), original_history);

    runtime.move_vertical_caret_json(1, true)?;
    assert_eq!(
        runtime
            .session
            .math_tree_input_context()
            .map(|(_, pos)| pos),
        Some(hit.position.clone())
    );

    runtime.move_vertical_caret_json(1, false)?;
    let (_, focus) = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("Down left MathTree focus"))?;
    assert_eq!(
        focus.path.steps().last(),
        Some(&caret_engine::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 1,
        })
    );

    runtime.move_vertical_caret_json(-1, false)?;
    let (_, focus) = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("Up left MathTree focus"))?;
    assert_eq!(focus, hit.position);
    Ok(())
}

#[test]
fn subsup_pointer_focus_routes_backspace_and_mod_backspace_by_operand_path()
-> Result<(), Box<dyn std::error::Error>> {
    let (document, paragraph_id, math_id) = inline_subsup_document(Some("a"));
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Inline {
        paragraph_id: paragraph_id.clone(),
        math_id,
    };
    let superscript_path =
        caret_engine::MathSequencePath::new(vec![caret_engine::MathSequenceStep::Operand {
            content_index: 3,
            operand_index: 2,
        }]);
    let superscript_position = caret_engine::MathTreePosition {
        host: caret_engine::MathPositionHost::InlineMath {
            owner_id: match &target {
                caret_engine::MathEditTarget::Inline { math_id, .. } => math_id.clone(),
                _ => unreachable!(),
            },
        },
        path: superscript_path.clone(),
        offset: 1,
        affinity: caret_engine::MathPositionAffinity::Upstream,
    };
    let superscript_hit = {
        let snapshot = runtime.current_snapshot()?;
        let caret = snapshot
            .math_tree_caret_geometry(&target, &superscript_position)
            .ok_or_else(|| std::io::Error::other("superscript caret geometry is missing"))?;
        snapshot
            .hit_test_math_structure(
                caret.page_index,
                caret.x_pt,
                (caret.y0_pt + caret.y1_pt) / 2.0,
            )
            .ok_or_else(|| std::io::Error::other("superscript hit is missing"))?
    };
    assert_eq!(superscript_hit.position.path, superscript_path);
    assert_eq!(superscript_hit.position.offset, 1);
    runtime
        .session
        .focus_math_structure_hit(&superscript_hit, runtime.layout.font_generation())?;
    assert_eq!(
        runtime
            .session
            .math_tree_input_context()
            .map(|(_, position)| position),
        Some(superscript_hit.position.clone())
    );

    runtime.handle_editor_key_json("backspace")?;
    let (_, after_script_backspace) = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("Backspace left MathTree focus"))?;
    assert_eq!(after_script_backspace.path, superscript_path);
    assert_eq!(after_script_backspace.offset, 0);
    let Block::Paragraph(paragraph) = &*runtime.session.document().body[0] else {
        return Err("inline math paragraph disappeared after script Backspace".into());
    };
    let ParagraphContent::Math(math) = &paragraph.inlines[0] else {
        return Err("SubSup inline math disappeared after script Backspace".into());
    };
    let caret_doc::MathContent::Math(subsup) = &math.math_tree.root.content[3] else {
        return Err("SubSup node disappeared after script Backspace".into());
    };
    assert!(subsup.children[2].content.is_empty());

    let before_empty_slot_backspace = runtime.session.document().clone();
    runtime.handle_editor_key_json("backspace")?;
    assert_eq!(runtime.session.document(), &before_empty_slot_backspace);
    assert!(
        runtime
            .session
            .math_tree_input_context()
            .is_some_and(|(_, position)| {
                position.path.steps().is_empty() && position.offset == 3
            })
    );
    runtime.handle_editor_key_json("backspace")?;
    let Block::Paragraph(paragraph) = &*runtime.session.document().body[0] else {
        return Err("inline math paragraph disappeared after Backspace".into());
    };
    let ParagraphContent::Math(math) = &paragraph.inlines[0] else {
        return Err("SubSup inline math disappeared after Backspace".into());
    };
    assert_eq!(math.math_tree.root.content.len(), 4);
    assert!(matches!(
        &math.math_tree.root.content[2],
        caret_doc::MathContent::Math(node)
            if node.kind == caret_doc::MathNodeKind::SubSup
    ));

    let (document, paragraph_id, math_id) = inline_subsup_document(Some("a"));
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Inline {
        paragraph_id,
        math_id: math_id.clone(),
    };
    let host = caret_engine::MathPositionHost::InlineMath { owner_id: math_id };
    let position = caret_engine::MathTreePosition {
        host: host.clone(),
        path: superscript_path.clone(),
        offset: 1,
        affinity: caret_engine::MathPositionAffinity::Upstream,
    };
    let hit = {
        let snapshot = runtime.current_snapshot()?;
        let caret = snapshot
            .math_tree_caret_geometry(&target, &position)
            .ok_or_else(|| std::io::Error::other("superscript caret geometry is missing"))?;
        snapshot
            .hit_test_math_structure(
                caret.page_index,
                caret.x_pt,
                (caret.y0_pt + caret.y1_pt) / 2.0,
            )
            .ok_or_else(|| std::io::Error::other("superscript hit is missing"))?
    };
    assert_eq!(hit.position.path, superscript_path);
    assert_eq!(hit.position.offset, 1);
    runtime
        .session
        .focus_math_structure_hit(&hit, runtime.layout.font_generation())?;
    runtime.handle_editor_key_json("mod-backspace")?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        block_text(&runtime.session.document().body[0]),
        Some("sada_{a}^{a}a")
    );
    assert_eq!(
        runtime.session.selection().focus.offset,
        "sada_{a}^{a}a".find("^{a}").ok_or_else(|| {
            std::io::Error::other("serialized superscript operand is missing")
        })? + 3
    );
    runtime.handle_editor_key_json("mod-z")?;
    assert!(
        runtime
            .session
            .math_tree_input_context()
            .is_some_and(|(_, position)| {
                position.path == superscript_path && position.offset == 1
            })
    );
    runtime.handle_editor_key_json("mod-shift-z")?;
    assert!(runtime.session.math_edit().is_none());

    let (document, paragraph_id, math_id) = inline_subsup_document(Some("a"));
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Inline {
        paragraph_id,
        math_id: math_id.clone(),
    };
    let host = caret_engine::MathPositionHost::InlineMath { owner_id: math_id };
    let root_position = caret_engine::MathTreePosition {
        host,
        path: caret_engine::MathSequencePath::root(),
        offset: 5,
        affinity: caret_engine::MathPositionAffinity::Upstream,
    };
    let root_hit = {
        let snapshot = runtime.current_snapshot()?;
        let caret = snapshot
            .math_tree_caret_geometry(&target, &root_position)
            .ok_or_else(|| std::io::Error::other("root-end caret geometry is missing"))?;
        snapshot
            .hit_test_math_structure(
                caret.page_index,
                caret.x_pt,
                (caret.y0_pt + caret.y1_pt) / 2.0,
            )
            .ok_or_else(|| std::io::Error::other("root-end structure hit is missing"))?
    };
    assert!(root_hit.position.path.steps().is_empty());
    assert_eq!(root_hit.position.offset, 5);
    runtime
        .session
        .focus_math_structure_hit(&root_hit, runtime.layout.font_generation())?;
    runtime.handle_editor_key_json("backspace")?;
    let Block::Paragraph(paragraph) = &*runtime.session.document().body[0] else {
        return Err("inline math paragraph disappeared after root-end Backspace".into());
    };
    let ParagraphContent::Math(math) = &paragraph.inlines[0] else {
        return Err("SubSup inline math disappeared after root-end Backspace".into());
    };
    assert_eq!(math.math_tree.root.content.len(), 4);
    assert!(matches!(
        &math.math_tree.root.content[3],
        caret_doc::MathContent::Math(node)
            if node.kind == caret_doc::MathNodeKind::SubSup
    ));
    Ok(())
}

#[test]
fn subsup_base_start_pointer_focus_supports_mod_backspace() -> Result<(), Box<dyn std::error::Error>>
{
    let (document, paragraph_id, math_id) = inline_subsup_document(Some("a"));
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Inline {
        paragraph_id,
        math_id: math_id.clone(),
    };
    let internal_position = caret_engine::MathTreePosition {
        host: caret_engine::MathPositionHost::InlineMath { owner_id: math_id },
        path: caret_engine::MathSequencePath::new(vec![caret_engine::MathSequenceStep::Operand {
            content_index: 3,
            operand_index: 0,
        }]),
        offset: 0,
        affinity: caret_engine::MathPositionAffinity::Downstream,
    };
    let caret = runtime
        .current_snapshot()?
        .math_tree_caret_geometry(&target, &internal_position)
        .ok_or_else(|| std::io::Error::other("base-start caret geometry is missing"))?;
    let placed: serde_json::Value = serde_json::from_str(&runtime.place_caret_at_page_json(
        caret.page_index as i32,
        caret.x_pt,
        (caret.y0_pt + caret.y1_pt) / 2.0,
    )?)?;
    assert_eq!(placed["mathTree"], true);
    assert!(
        runtime
            .session
            .math_tree_input_context()
            .is_some_and(|(_, position)| {
                position.path.steps()
                    == [caret_engine::MathSequenceStep::Operand {
                        content_index: 3,
                        operand_index: 0,
                    }]
                    && position.offset == 0
            })
    );
    runtime.handle_editor_key_json("mod-backspace")?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        block_text(&runtime.session.document().body[0]),
        Some("sada_{a}^{a}a")
    );
    assert_eq!(runtime.session.selection().focus.offset, 3);
    Ok(())
}

#[test]
fn inserting_before_superscript_base_then_mod_backspace_succeeds()
-> Result<(), Box<dyn std::error::Error>> {
    let (document, paragraph_id, math_id) = inline_superscript_document();
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Inline {
        paragraph_id,
        math_id: math_id.clone(),
    };
    let position = caret_engine::MathTreePosition {
        host: caret_engine::MathPositionHost::InlineMath { owner_id: math_id },
        path: caret_engine::MathSequencePath::new(vec![caret_engine::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 0,
        }]),
        offset: 0,
        affinity: caret_engine::MathPositionAffinity::Downstream,
    };
    let caret = runtime
        .current_snapshot()?
        .math_tree_caret_geometry(&target, &position)
        .ok_or_else(|| std::io::Error::other("superscript base-start geometry is missing"))?;
    let placed: serde_json::Value = serde_json::from_str(&runtime.place_caret_at_page_json(
        caret.page_index as i32,
        caret.x_pt,
        (caret.y0_pt + caret.y1_pt) / 2.0,
    )?)?;
    assert_eq!(placed["mathTree"], true);
    let (_, before_insert) = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("pointer did not enter MathTree"))?;
    assert_eq!(before_insert.path, position.path);
    assert_eq!(before_insert.offset, 0);
    runtime.insert_text_json("v".to_owned())?;
    let (_, after_insert) = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("insert left MathTree focus"))?;
    assert!(after_insert.path.steps().is_empty());
    assert_eq!(after_insert.offset, 1);
    let result = runtime.handle_editor_key_json("mod-backspace");
    assert!(
        result.is_ok(),
        "Mod+Backspace failed after insertion: {result:?}"
    );
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        block_text(&runtime.session.document().body[0]),
        Some("vx^{a}")
    );
    assert_eq!(runtime.session.selection().focus.offset, 1);
    Ok(())
}

#[test]
fn typing_at_empty_superscript_base_fills_its_placeholder() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut document, paragraph_id, math_id) = inline_superscript_document();
    let Block::Paragraph(paragraph) = std::sync::Arc::make_mut(&mut document.body[0]) else {
        return Err("expected paragraph".into());
    };
    let ParagraphContent::Math(math) = &mut paragraph.inlines[0] else {
        return Err("expected inline math".into());
    };
    let Some(caret_doc::MathContent::Math(script)) = math.math_tree.root.content.first_mut() else {
        return Err("expected superscript".into());
    };
    script.children[0] = placeholder_flow();

    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Inline {
        paragraph_id,
        math_id: math_id.clone(),
    };
    let position = caret_engine::MathTreePosition {
        host: caret_engine::MathPositionHost::InlineMath { owner_id: math_id },
        path: caret_engine::MathSequencePath::new(vec![caret_engine::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 0,
        }]),
        offset: 0,
        affinity: caret_engine::MathPositionAffinity::Downstream,
    };
    let caret = runtime
        .current_snapshot()?
        .math_tree_caret_geometry(&target, &position)
        .ok_or_else(|| std::io::Error::other("empty-base caret geometry is missing"))?;
    let placed: serde_json::Value = serde_json::from_str(&runtime.place_caret_at_page_json(
        caret.page_index as i32,
        caret.x_pt,
        (caret.y0_pt + caret.y1_pt) / 2.0,
    )?)?;
    assert_eq!(placed["mathTree"], true);
    let (_, before_insert) = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("pointer did not enter the empty MathTree slot"))?;
    assert_eq!(before_insert.path, position.path);
    assert_eq!(before_insert.offset, 0);
    runtime.insert_text_json("v".to_owned())?;
    let (_, after_insert) = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("placeholder replacement left MathTree focus"))?;
    assert_eq!(after_insert.path, position.path);
    assert_eq!(after_insert.offset, 1);
    let Block::Paragraph(paragraph) = &*runtime.session.document().body[0] else {
        return Err("paragraph disappeared after placeholder replacement".into());
    };
    let ParagraphContent::Math(math) = &paragraph.inlines[0] else {
        return Err("inline math disappeared after placeholder replacement".into());
    };
    let Some(caret_doc::MathContent::Math(script)) = math.math_tree.root.content.first() else {
        return Err("superscript disappeared after placeholder replacement".into());
    };
    assert!(matches!(
        script.children[0].content.first(),
        Some(caret_doc::MathContent::Math(node))
            if node.kind == caret_doc::MathNodeKind::Symbol && node.text.as_deref() == Some("v")
    ));
    Ok(())
}

#[test]
fn math_tree_vertical_navigation_enters_textflow_in_an_operand()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut document, block_id) = fraction_document();
    let Some(Block::Equation(equation)) = document
        .body
        .iter_mut()
        .find(|block| matches!(&***block, Block::Equation(_)))
        .map(std::sync::Arc::make_mut)
    else {
        return Err("fraction fixture is not an equation".into());
    };
    let caret_doc::MathContent::Math(fraction) = &mut equation.math_tree.root.content[0] else {
        return Err("fraction fixture root has no fraction".into());
    };
    fraction.children[1].content = vec![math_text_content("denominator")];

    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Block {
        block_id: block_id.clone(),
        align: false,
    };
    let position = caret_engine::MathTreePosition {
        host: caret_engine::MathPositionHost::Equation { owner_id: block_id },
        path: caret_engine::MathSequencePath::new(vec![caret_engine::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 0,
        }]),
        offset: 1,
        affinity: caret_engine::MathPositionAffinity::Upstream,
    };
    let snapshot = runtime.current_snapshot()?;
    let caret = snapshot
        .math_tree_caret_geometry(&target, &position)
        .ok_or_else(|| std::io::Error::other("fraction numerator caret is missing"))?;
    let hit = caret_engine::PageMathStructureHit {
        session_id: snapshot.session_id.clone(),
        document_generation: snapshot.document_generation,
        font_generation: snapshot.font_generation,
        target,
        position,
        caret,
    };
    runtime
        .session
        .focus_math_structure_hit(&hit, runtime.layout.font_generation())?;

    runtime.move_vertical_caret_json(1, false)?;
    let context = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("Down did not enter denominator TextFlow"))?;
    assert_eq!(context.surrounding_text, "denominator");
    Ok(())
}

#[test]
fn math_tree_vertical_navigation_keeps_empty_fraction_operand_insertable()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut document, block_id) = fraction_document();
    let Some(Block::Equation(equation)) = document
        .body
        .iter_mut()
        .find(|block| matches!(&***block, Block::Equation(_)))
        .map(std::sync::Arc::make_mut)
    else {
        return Err("fraction fixture is not an equation".into());
    };
    let caret_doc::MathContent::Math(fraction) = &mut equation.math_tree.root.content[0] else {
        return Err("fraction fixture root has no fraction".into());
    };
    let mut denominator = symbol_flow("d");
    let mut empty_slot = placeholder_flow();
    denominator.content.push(empty_slot.content.remove(0));
    fraction.children = vec![placeholder_flow(), denominator];

    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Block {
        block_id: block_id.clone(),
        align: false,
    };
    let after_placeholder = caret_engine::MathTreePosition {
        host: caret_engine::MathPositionHost::Equation {
            owner_id: block_id.clone(),
        },
        path: caret_engine::MathSequencePath::new(vec![caret_engine::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 1,
        }]),
        offset: 2,
        affinity: caret_engine::MathPositionAffinity::Upstream,
    };
    let hit = {
        let snapshot = runtime.current_snapshot()?;
        let caret = snapshot
            .math_tree_caret_geometry(&target, &after_placeholder)
            .ok_or_else(|| std::io::Error::other("post-placeholder caret geometry is missing"))?;
        snapshot
            .hit_test_math_structure(
                caret.page_index,
                caret.x_pt,
                (caret.y0_pt + caret.y1_pt) / 2.0,
            )
            .ok_or_else(|| std::io::Error::other("post-placeholder mouse hit is missing"))?
    };
    assert_eq!(hit.position.offset, 1);
    let position = caret_engine::MathTreePosition {
        host: caret_engine::MathPositionHost::Equation { owner_id: block_id },
        path: caret_engine::MathSequencePath::new(vec![caret_engine::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 0,
        }]),
        offset: 0,
        affinity: caret_engine::MathPositionAffinity::Downstream,
    };
    let snapshot = runtime.current_snapshot()?;
    let caret = snapshot
        .math_tree_caret_geometry(&target, &position)
        .ok_or_else(|| std::io::Error::other("empty numerator caret is missing"))?;
    let initial_hit = caret_engine::PageMathStructureHit {
        session_id: snapshot.session_id.clone(),
        document_generation: snapshot.document_generation,
        font_generation: snapshot.font_generation,
        target: target.clone(),
        position,
        caret,
    };
    runtime
        .session
        .focus_math_structure_hit(&initial_hit, runtime.layout.font_generation())?;

    let next = runtime
        .current_snapshot()?
        .move_math_tree_vertical_target(&target, &initial_hit.position, 1, Some(10_000.0))
        .ok_or_else(|| std::io::Error::other("Down found no denominator slot"))?;
    let caret_engine::MathTreeVerticalTarget::Structure(next) = next else {
        return Err("empty fraction operand should remain a tree slot".into());
    };
    assert_eq!(
        next.position.path.steps().last(),
        Some(&caret_engine::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 1,
        })
    );
    assert_eq!(next.position.offset, 1);
    runtime
        .session
        .focus_math_structure_hit(&next, runtime.layout.font_generation())?;
    runtime.insert_text_json("x".to_owned())?;

    let Some(Block::Equation(equation)) = runtime
        .session
        .document()
        .body
        .iter()
        .find(|block| matches!(&***block, Block::Equation(_)))
        .map(std::sync::Arc::as_ref)
    else {
        return Err("fraction disappeared after inserting into denominator".into());
    };
    let caret_doc::MathContent::Math(fraction) = &equation.math_tree.root.content[0] else {
        return Err("fraction disappeared after inserting into denominator".into());
    };
    assert!(matches!(
        fraction.children[1].content.as_slice(),
        [
            caret_doc::MathContent::Math(existing),
            caret_doc::MathContent::Math(inserted),
        ] if existing.kind == caret_doc::MathNodeKind::Symbol
            && existing.text.as_deref() == Some("d")
            && inserted.kind == caret_doc::MathNodeKind::Symbol
            && inserted.text.as_deref() == Some("x")
    ));
    Ok(())
}

#[test]
fn math_tree_focus_after_required_placeholder_is_normalized_before_typing()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut document, block_id) = fraction_document();
    let Some(Block::Equation(equation)) = document
        .body
        .iter_mut()
        .find(|block| matches!(&***block, Block::Equation(_)))
        .map(std::sync::Arc::make_mut)
    else {
        return Err("fraction fixture is not an equation".into());
    };
    let caret_doc::MathContent::Math(fraction) = &mut equation.math_tree.root.content[0] else {
        return Err("fraction fixture root has no fraction".into());
    };
    let mut denominator = placeholder_flow();
    denominator.content.push(symbol_flow("d").content.remove(0));
    fraction.children = vec![placeholder_flow(), denominator];

    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Block {
        block_id: block_id.clone(),
        align: false,
    };
    let invalid_position = caret_engine::MathTreePosition {
        host: caret_engine::MathPositionHost::Equation {
            owner_id: block_id.clone(),
        },
        path: caret_engine::MathSequencePath::new(vec![caret_engine::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 1,
        }]),
        offset: 1,
        affinity: caret_engine::MathPositionAffinity::Upstream,
    };
    let valid_after_content = caret_engine::MathTreePosition {
        offset: 2,
        ..invalid_position.clone()
    };
    let (page_index, x_pt, y0_pt, y1_pt) = {
        let snapshot = runtime.current_snapshot()?;
        let caret = snapshot
            .math_tree_caret_geometry(&target, &valid_after_content)
            .ok_or_else(|| std::io::Error::other("post-content caret geometry is missing"))?;
        (caret.page_index, caret.x_pt, caret.y0_pt, caret.y1_pt)
    };
    let placement: serde_json::Value = serde_json::from_str(&runtime.place_caret_at_page_json(
        page_index as i32,
        x_pt,
        (y0_pt + y1_pt) / 2.0,
    )?)?;
    assert_eq!(placement["mathTree"], true);
    assert_eq!(
        runtime
            .session
            .math_tree_input_context()
            .map(|(_, focus)| focus.offset),
        Some(2),
        "clicking after existing content must keep its legal boundary"
    );
    let (page_index, x_pt, y0_pt, y1_pt) = {
        let snapshot = runtime.current_snapshot()?;
        let caret = snapshot
            .math_tree_caret_geometry(&target, &invalid_position)
            .ok_or_else(|| std::io::Error::other("post-placeholder caret geometry is missing"))?;
        (caret.page_index, caret.x_pt, caret.y0_pt, caret.y1_pt)
    };
    let placement: serde_json::Value = serde_json::from_str(&runtime.place_caret_at_page_json(
        page_index as i32,
        x_pt,
        (y0_pt + y1_pt) / 2.0,
    )?)?;
    assert_eq!(
        placement["mathTree"], true,
        "click should stay in the math tree"
    );
    let (focused_target, focus) = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("click did not focus MathTree"))?;
    assert_eq!(focused_target, target);
    assert_eq!(focus.path, invalid_position.path);
    assert_eq!(focus.offset, 0, "click must land before the Placeholder");

    runtime.insert_text_json("asdasd".to_owned())?;
    let Some(Block::Equation(equation)) = runtime
        .session
        .document()
        .body
        .iter()
        .find(|block| matches!(&***block, Block::Equation(_)))
        .map(std::sync::Arc::as_ref)
    else {
        return Err("fraction disappeared after typing".into());
    };
    let caret_doc::MathContent::Math(fraction) = &equation.math_tree.root.content[0] else {
        return Err("fraction disappeared after typing".into());
    };
    assert!(fraction.children[1].content.iter().all(|content| {
        !matches!(content, caret_doc::MathContent::Math(node) if node.kind == caret_doc::MathNodeKind::Placeholder)
    }));
    let symbols = fraction.children[1]
        .content
        .iter()
        .filter_map(|content| match content {
            caret_doc::MathContent::Math(node) if node.kind == caret_doc::MathNodeKind::Symbol => {
                node.text.as_deref()
            }
            _ => None,
        })
        .collect::<String>();
    assert_eq!(
        symbols, "asdasdd",
        "typing must replace the slot and preserve following content"
    );
    Ok(())
}

#[test]
fn math_tree_focus_normalizes_a_stale_hit_after_required_placeholder()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut document, block_id) = fraction_document();
    let Some(Block::Equation(equation)) = document
        .body
        .iter_mut()
        .find(|block| matches!(&***block, Block::Equation(_)))
        .map(std::sync::Arc::make_mut)
    else {
        return Err("fraction fixture is not an equation".into());
    };
    let caret_doc::MathContent::Math(fraction) = &mut equation.math_tree.root.content[0] else {
        return Err("fraction fixture root has no fraction".into());
    };
    let mut denominator = placeholder_flow();
    denominator.content.push(symbol_flow("d").content.remove(0));
    fraction.children = vec![placeholder_flow(), denominator];

    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Block {
        block_id: block_id.clone(),
        align: false,
    };
    let make_position = |offset| caret_engine::MathTreePosition {
        host: caret_engine::MathPositionHost::Equation {
            owner_id: block_id.clone(),
        },
        path: caret_engine::MathSequencePath::new(vec![caret_engine::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 1,
        }]),
        offset,
        affinity: caret_engine::MathPositionAffinity::Upstream,
    };
    let make_hit = |runtime: &mut DocumentViewRuntime,
                    position|
     -> Result<_, Box<dyn std::error::Error>> {
        let snapshot = runtime.current_snapshot()?;
        let caret = snapshot
            .math_tree_caret_geometry(&target, &position)
            .ok_or_else(|| std::io::Error::other("post-placeholder caret geometry is missing"))?;
        Ok(caret_engine::PageMathStructureHit {
            session_id: snapshot.session_id.clone(),
            document_generation: snapshot.document_generation,
            font_generation: snapshot.font_generation,
            target: target.clone(),
            position,
            caret,
        })
    };
    let hit = make_hit(&mut runtime, make_position(2))?;
    runtime
        .session
        .focus_math_structure_hit(&hit, runtime.layout.font_generation())?;
    assert_eq!(
        runtime
            .session
            .math_tree_input_context()
            .map(|(_, focus)| focus.offset),
        Some(2),
        "content after a Placeholder must retain its caret positions"
    );

    runtime.insert_text_json("x".to_owned())?;
    let Block::Equation(equation) = &**runtime
        .session
        .document()
        .body
        .iter()
        .find(|block| matches!(&***block, Block::Equation(_)))
        .ok_or_else(|| std::io::Error::other("fraction disappeared after typing"))?
    else {
        return Err("fraction disappeared after typing".into());
    };
    let caret_doc::MathContent::Math(fraction) = &equation.math_tree.root.content[0] else {
        return Err("fraction disappeared after typing".into());
    };
    assert!(matches!(
        fraction.children[1].content.as_slice(),
        [
            caret_doc::MathContent::Math(placeholder),
            caret_doc::MathContent::Math(existing),
            caret_doc::MathContent::Math(inserted),
        ] if placeholder.kind == caret_doc::MathNodeKind::Placeholder
            && existing.text.as_deref() == Some("d")
            && inserted.text.as_deref() == Some("x")
    ));
    let hit = make_hit(&mut runtime, make_position(1))?;
    runtime
        .session
        .focus_math_structure_hit(&hit, runtime.layout.font_generation())?;
    assert_eq!(
        runtime
            .session
            .math_tree_input_context()
            .map(|(_, focus)| focus.offset),
        Some(0),
        "a required slot has no legal caret boundary after its Placeholder"
    );
    Ok(())
}

#[test]
fn math_tree_vertical_navigation_escapes_nested_fraction_to_outer_sibling()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut document, block_id) = fraction_document();
    let Some(Block::Equation(equation)) = document
        .body
        .iter_mut()
        .find(|block| matches!(&***block, Block::Equation(_)))
        .map(std::sync::Arc::make_mut)
    else {
        return Err("fraction fixture is not an equation".into());
    };
    let caret_doc::MathContent::Math(outer_fraction) = &mut equation.math_tree.root.content[0]
    else {
        return Err("fraction fixture root has no fraction".into());
    };
    let inner_fraction = caret_doc::MathNode {
        id: NodeId::generate(),
        kind: caret_doc::MathNodeKind::Fraction,
        text: None,
        attributes: BTreeMap::from([("style".to_owned(), "frac".to_owned())]),
        children: vec![symbol_flow("a"), symbol_flow("b")],
    };
    outer_fraction.children[0].content = vec![caret_doc::MathContent::Math(inner_fraction)];

    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Block {
        block_id: block_id.clone(),
        align: false,
    };
    let position = caret_engine::MathTreePosition {
        host: caret_engine::MathPositionHost::Equation { owner_id: block_id },
        path: caret_engine::MathSequencePath::new(vec![
            caret_engine::MathSequenceStep::Operand {
                content_index: 0,
                operand_index: 0,
            },
            caret_engine::MathSequenceStep::Operand {
                content_index: 0,
                operand_index: 1,
            },
        ]),
        offset: 1,
        affinity: caret_engine::MathPositionAffinity::Upstream,
    };
    let snapshot = runtime.current_snapshot()?;
    let caret = snapshot
        .math_tree_caret_geometry(&target, &position)
        .ok_or_else(|| std::io::Error::other("nested denominator caret is missing"))?;
    let hit = caret_engine::PageMathStructureHit {
        session_id: snapshot.session_id.clone(),
        document_generation: snapshot.document_generation,
        font_generation: snapshot.font_generation,
        target,
        position,
        caret,
    };
    runtime
        .session
        .focus_math_structure_hit(&hit, runtime.layout.font_generation())?;

    runtime.move_vertical_caret_json(1, false)?;
    let (_, focus) = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("Down left nested MathTree focus"))?;
    assert_eq!(
        focus.path.steps(),
        &[caret_engine::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 1,
        }]
    );
    Ok(())
}

#[test]
fn undo_restores_anchor_visual_side_at_a_soft_wrap_boundary()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    let mut geometry = document.page_sections[0].geometry()?;
    geometry.margins.right = geometry.page_size_pt().0 - geometry.margins.left - 105.0;
    document.page_sections[0].set_geometry(geometry)?;
    let mut runtime = DocumentViewRuntime::new(document)?;
    let original_text = "The quick brown fox jumps over the lazy dog. ".to_owned();
    runtime.insert_text_json(original_text.clone())?;
    let paragraph_id = runtime.session.selection().focus.paragraph_id.to_string();
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("paragraph has no visual caret stops"))?;
    let boundary = stops.iter().find_map(|upstream| {
        if upstream["position"]["paragraphId"] != paragraph_id
            || upstream["visualAffinity"] != "upstream"
        {
            return None;
        }
        let offset = upstream["position"]["offsetUtf8"].as_str()?;
        let downstream = stops.iter().find(|candidate| {
            candidate["position"]["paragraphId"] == paragraph_id
                && candidate["position"]["offsetUtf8"] == offset
                && candidate["position"]["affinity"] == upstream["position"]["affinity"]
                && candidate["visualAffinity"] == "downstream"
        })?;
        (upstream["y0Pt"] != downstream["y0Pt"]).then_some(upstream.clone())
    });
    let anchor_stop = boundary
        .ok_or_else(|| std::io::Error::other("paragraph has no distinct soft-wrap caret sides"))?;
    let boundary_offset = anchor_stop["position"]["offsetUtf8"]
        .as_str()
        .ok_or_else(|| std::io::Error::other("soft-wrap stop has no offset"))?
        .parse::<usize>()?;
    let next_offset = boundary_offset + 1;
    let focus_stop = stops
        .iter()
        .find(|stop| {
            stop["position"]["paragraphId"] == paragraph_id
                && stop["position"]["offsetUtf8"]
                    .as_str()
                    .and_then(|offset| offset.parse::<usize>().ok())
                    == Some(next_offset)
                && stop["visualAffinity"] == "downstream"
        })
        .ok_or_else(|| std::io::Error::other("caret after soft-wrap boundary is missing"))?;
    let anchor = serde_json::json!({
        "paragraphId": paragraph_id,
        "offsetUtf8": boundary_offset.to_string(),
        "affinity": anchor_stop["position"]["affinity"],
        "visualAffinity": "upstream"
    });
    let focus = serde_json::json!({
        "paragraphId": paragraph_id,
        "offsetUtf8": next_offset.to_string(),
        "affinity": focus_stop["position"]["affinity"],
        "visualAffinity": "downstream"
    });
    runtime
        .set_selection_json(&serde_json::json!({"anchor": anchor, "focus": focus}).to_string())?;

    runtime.insert_text_json("X".to_owned())?;
    let restored: Value = serde_json::from_str(&runtime.undo_json()?)?;
    assert_eq!(restored["paragraphs"][0]["text"], original_text);
    assert_ne!(
        runtime.session.selection().anchor,
        runtime.session.selection().focus
    );
    let collapsed: Value = serde_json::from_str(&runtime.move_visual_caret_json(false, false)?)?;

    assert_eq!(collapsed["caretGeometry"]["y0Pt"], anchor_stop["y0Pt"]);
    assert_eq!(collapsed["caretGeometry"]["xPt"], anchor_stop["xPt"]);
    Ok(())
}

#[test]
fn math_textflow_vertical_navigation_enters_a_math_tree_operand()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut document, block_id) = fraction_document();
    let Some(Block::Equation(equation)) = document
        .body
        .iter_mut()
        .find(|block| matches!(&***block, Block::Equation(_)))
        .map(std::sync::Arc::make_mut)
    else {
        return Err("fraction fixture is not an equation".into());
    };
    let caret_doc::MathContent::Math(fraction) = &mut equation.math_tree.root.content[0] else {
        return Err("fraction fixture root has no fraction".into());
    };
    fraction.children[0].content = vec![math_text_content("numerator")];

    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Block {
        block_id,
        align: false,
    };
    let (token, position, order_utf8, visual_affinity) = {
        let snapshot = runtime.current_snapshot()?;
        snapshot
            .math_text_drag_stops(0)
            .into_iter()
            .find(|stop| stop.target == target && stop.order_utf8 == "numerator".len())
            .map(|stop| {
                (
                    stop.token,
                    stop.position,
                    stop.order_utf8,
                    stop.visual_affinity,
                )
            })
            .ok_or_else(|| std::io::Error::other("fraction numerator TextFlow caret is missing"))?
    };
    let hit = runtime
        .current_snapshot()?
        .math_text_drag_hit(0, token, &target, &position, order_utf8, visual_affinity)
        .ok_or_else(|| std::io::Error::other("fraction numerator TextFlow hit is missing"))?;
    let preferred_x = hit.caret.x_pt;
    runtime
        .session
        .focus_math_text_hit(&hit, runtime.layout.font_generation())?;

    runtime.move_vertical_caret_json(1, false)?;
    let (_, focus) = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("Down did not enter denominator MathTree"))?;
    assert_eq!(
        focus.path.steps().last(),
        Some(&caret_engine::MathSequenceStep::Operand {
            content_index: 0,
            operand_index: 1,
        })
    );
    runtime.move_vertical_caret_json(-1, false)?;
    let context = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("Up did not return to numerator TextFlow"))?;
    assert_eq!(context.focus, position);
    let restored_caret = runtime
        .current_snapshot()?
        .math_text_caret_geometry(&target, &context.focus, context.visual_affinity)
        .ok_or_else(|| std::io::Error::other("restored numerator caret geometry is missing"))?;
    assert!((restored_caret.x_pt - preferred_x).abs() < 0.01);
    Ok(())
}

#[test]
fn math_textflow_vertical_navigation_enters_next_align_row_tree_slot()
-> Result<(), Box<dyn std::error::Error>> {
    let align = caret_doc::Align {
        id: NodeId::generate(),
        rows: vec![
            caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![align_text_tree("ab")],
            },
            caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![caret_doc::MathTree {
                    schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                    root: placeholder_flow(),
                }],
            },
        ],
    };
    let expected_row = align.rows[1].id.clone();
    let mut document = Document::blank();
    document.body.push(Block::Align(align.clone()).into());
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let target = caret_engine::MathEditTarget::Block {
        block_id: align.id,
        align: true,
    };
    let hit = runtime
        .current_snapshot()?
        .math_text_drag_stops(0)
        .into_iter()
        .filter(|stop| stop.target == target && stop.position.path.align_cell() == Some((0, 0)))
        .filter_map(|stop| {
            runtime.current_snapshot().ok()?.math_text_drag_hit(
                0,
                stop.token,
                &target,
                &stop.position,
                stop.order_utf8,
                stop.visual_affinity,
            )
        })
        .find(|hit| hit.position.offset == "ab".len())
        .ok_or_else(|| std::io::Error::other("first Align row text caret is missing"))?;
    runtime
        .session
        .focus_math_text_hit(&hit, runtime.layout.font_generation())?;

    runtime.move_vertical_caret_json(1, false)?;
    let (_, focus) = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("Down did not enter the next Align tree slot"))?;
    assert!(matches!(
        focus.host,
        caret_engine::MathPositionHost::AlignCell { row_id, .. } if row_id == expected_row
    ));
    assert_eq!(focus.offset, 0);
    Ok(())
}

#[test]
fn unsupported_line_edge_navigation_preserves_formula_focus()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime
        .session
        .run(caret_engine::Command::InsertInlineMath("x".to_owned()))?;
    runtime.session.run(caret_engine::Command::EnterMath(
        caret_engine::Direction::Backward,
    ))?;
    assert!(runtime.session.math_tree_input_context().is_some());
    let selection = runtime.session.selection().clone();

    runtime.move_to_visual_line_edge_json(true, false)?;
    assert!(runtime.session.math_tree_input_context().is_some());
    assert_eq!(runtime.session.selection(), &selection);
    Ok(())
}

fn place_caret_in_align_cell(
    runtime: &mut DocumentViewRuntime,
    row: usize,
    column: usize,
    offset: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let point = {
        let snapshot = runtime.current_snapshot()?;
        let mut point = None;
        'pages: for (page_index, page) in snapshot.pages.iter().enumerate() {
            for fragment in &page.layout.math_fragments {
                let left = page.margin_left_pt + f64::from(fragment.x_offset_pt);
                let top = page.margin_top_pt + f64::from(fragment.y_offset_pt);
                let right = left + f64::from(fragment.width_pt);
                let bottom = top + f64::from(fragment.height_pt);
                let mut y = top;
                while y <= bottom {
                    let mut x = left;
                    while x <= right {
                        if snapshot
                            .hit_test_math_text(page_index, x, y)
                            .is_some_and(|hit| {
                                hit.position.path.align_cell() == Some((row, column))
                                    && hit.position.offset == offset
                            })
                        {
                            point = Some((page_index, x, y));
                            break 'pages;
                        }
                        x += 0.5;
                    }
                    y += 0.5;
                }
            }
        }
        point.ok_or_else(|| {
            std::io::Error::other(format!(
                "Align cell ({row}, {column}) offset {offset} is not hittable"
            ))
        })?
    };
    runtime.place_caret_at_page_json(point.0 as i32, point.1, point.2)?;
    Ok(())
}

fn align_caret_x(runtime: &mut DocumentViewRuntime) -> Result<f64, Box<dyn std::error::Error>> {
    let context = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("Align text focus is unavailable"))?;
    let snapshot = runtime.current_snapshot()?;
    snapshot
        .math_text_caret_geometry(&context.target, &context.focus, context.visual_affinity)
        .map(|caret| caret.x_pt)
        .ok_or_else(|| std::io::Error::other("Align caret geometry is unavailable").into())
}

fn assert_align_caret_is_nearest_to_x(
    runtime: &mut DocumentViewRuntime,
    target_x: f64,
) -> Result<(), Box<dyn std::error::Error>> {
    let context = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("Align text focus is unavailable"))?;
    let snapshot = runtime.current_snapshot()?;
    let actual = snapshot
        .math_text_caret_geometry(&context.target, &context.focus, context.visual_affinity)
        .ok_or_else(|| std::io::Error::other("Align caret geometry is unavailable"))?;
    let mut candidate_x = context
        .surrounding_text
        .char_indices()
        .map(|(offset, _)| offset)
        .chain(std::iter::once(context.surrounding_text.len()))
        .map(|offset| {
            let mut position = context.focus.clone();
            position.offset = offset;
            snapshot
                .math_text_caret_geometry(&context.target, &position, context.visual_affinity)
                .map(|caret| caret.x_pt)
                .ok_or_else(|| {
                    std::io::Error::other("Align candidate caret geometry is unavailable")
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    candidate_x.sort_by(f64::total_cmp);
    candidate_x.dedup_by(|left, right| (*left - *right).abs() < 1e-6);
    assert!(
        candidate_x.len() > 1,
        "Align fixture must have distinct caret positions"
    );
    let actual_distance = (actual.x_pt - target_x).abs();
    let nearest_distance = candidate_x
        .iter()
        .map(|x| (x - target_x).abs())
        .fold(f64::INFINITY, f64::min);
    assert!((actual_distance - nearest_distance).abs() < 1e-6);
    let nearest_count = candidate_x
        .iter()
        .filter(|x| ((**x - target_x).abs() - nearest_distance).abs() < 1e-6)
        .count();
    assert_eq!(
        nearest_count, 1,
        "Align fixture must not have tied nearest carets"
    );
    Ok(())
}

#[test]
fn drag_hit_map_keeps_soft_break_carets_but_omits_its_highlight_geometry()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("你好".to_owned())?;
    runtime.insert_soft_break_json()?;
    runtime.insert_text_json("你好".to_owned())?;

    let snapshot: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    let text = snapshot["paragraphs"][0]["text"]
        .as_str()
        .ok_or_else(|| std::io::Error::other("paragraph text was omitted"))?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let segments = hit_map["segments"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("drag segments were omitted"))?;
    assert_eq!(segments.len(), 4);
    for segment in segments {
        let start = segment["startUtf8"]
            .as_str()
            .ok_or_else(|| std::io::Error::other("segment start was omitted"))?
            .parse::<usize>()?;
        let end = segment["endUtf8"]
            .as_str()
            .ok_or_else(|| std::io::Error::other("segment end was omitted"))?
            .parse::<usize>()?;
        assert_ne!(&text[start..end], "\n");
    }
    let stops = hit_map["stops"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("drag stops were omitted"))?;
    for offset in ["6", "7"] {
        assert!(
            stops
                .iter()
                .any(|stop| stop["position"]["offsetUtf8"] == offset)
        );
    }
    Ok(())
}

#[test]
fn visual_navigation_keeps_selection_and_vertical_line_target()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("alpha".to_owned())?;
    runtime.move_to_visual_line_edge_json(false, false)?;
    assert_eq!(runtime.session.selection().focus.offset, 0);

    let moved = runtime.move_visual_caret_json(true, false)?;
    let moved_snapshot: Value = serde_json::from_str(&moved)?;
    assert!(
        moved_snapshot["inputMethodContext"]
            .get("surroundingText")
            .is_none()
    );
    let selected = runtime.move_visual_caret_json(true, true)?;
    assert_eq!(runtime.session.selection().anchor.offset, 1);
    assert_eq!(runtime.session.selection().focus.offset, 2);
    let selected_snapshot: Value = serde_json::from_str(&selected)?;
    assert_eq!(
        selected_snapshot["selectionRects"].as_array().map(Vec::len),
        Some(1)
    );
    let replaced = runtime.insert_text_json("XY".to_owned())?;
    assert_eq!(
        serde_json::from_str::<Value>(&replaced)?["paragraphs"][0]["text"],
        "aXYpha"
    );

    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("ab".to_owned())?;
    runtime.insert_soft_break_json()?;
    runtime.insert_text_json("cd".to_owned())?;
    runtime.move_to_visual_line_edge_json(false, false)?;
    let before = serde_json::from_str::<Value>(&runtime.current_caret_json()?)?;
    runtime.move_vertical_caret_json(-1, false)?;
    let after = serde_json::from_str::<Value>(&runtime.current_caret_json()?)?;
    assert_eq!(runtime.session.selection().focus.offset, 0);
    let after_y = after["y0Pt"]
        .as_f64()
        .ok_or_else(|| std::io::Error::other("vertical navigation omitted caret y"))?;
    let before_y = before["y0Pt"]
        .as_f64()
        .ok_or_else(|| std::io::Error::other("caret geometry omitted y"))?;
    assert!(after_y < before_y);
    assert_eq!(runtime.session.document_generation(), 3);
    Ok(())
}

#[test]
fn visual_navigation_crosses_paragraph_boundaries() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("first".to_owned())?;
    runtime.split_paragraph_json()?;
    runtime.insert_text_json("second".to_owned())?;
    let paragraph_ids: Vec<_> = runtime
        .current_snapshot()?
        .paragraphs
        .iter()
        .map(|paragraph| paragraph.id.clone())
        .collect();
    assert_eq!(paragraph_ids.len(), 2);

    runtime.move_to_visual_line_edge_json(false, false)?;
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        paragraph_ids[1]
    );
    assert_eq!(runtime.session.selection().focus.offset, 0);
    let interaction: Value = serde_json::from_str(&runtime.move_visual_caret_json(false, false)?)?;
    assert!(interaction.get("paragraphs").is_none());
    assert!(interaction.get("selectionRects").is_some());
    assert_eq!(
        interaction["inputMethodContext"]["surroundingText"],
        "first"
    );
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        paragraph_ids[0]
    );
    assert_eq!(runtime.session.selection().focus.offset, "first".len());
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        paragraph_ids[1]
    );
    assert_eq!(runtime.session.selection().focus.offset, 0);
    let interaction: Value = serde_json::from_str(&runtime.move_visual_caret_json(false, false)?)?;
    assert_eq!(
        interaction["inputMethodContext"]["surroundingText"],
        "first"
    );

    runtime.move_to_visual_line_edge_json(false, false)?;
    runtime.move_vertical_caret_json(-1, false)?;
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        paragraph_ids[0]
    );
    Ok(())
}

#[test]
fn align_vertical_navigation_moves_between_row_and_neighboring_paragraph_edges()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = align_document(&["first", "second"]);
    document.body.remove(0);
    let align_id = match &*document.body[0] {
        Block::Align(align) => align.id.clone(),
        _ => unreachable!(),
    };
    let before = paragraph_with_text("before");
    let before_id = before.id.clone();
    document.body.insert(0, Block::Paragraph(before).into());
    let mut runtime = DocumentViewRuntime::new(document)?;
    place_caret_in_align_cell(&mut runtime, 1, 0, 3)?;
    let target_x = align_caret_x(&mut runtime)?;
    let generation = runtime.session.document_generation();

    runtime.move_vertical_caret_json(-1, false)?;
    let context = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("Up left Align text focus"))?;
    assert_eq!(context.focus.path.align_cell(), Some((0, 0)));
    assert_align_caret_is_nearest_to_x(&mut runtime, target_x)?;
    assert!(context.surrounding_text.contains("first"));

    runtime.move_vertical_caret_json(-1, false)?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(runtime.session.selection().focus.paragraph_id, before_id);
    assert_eq!(runtime.session.selection().focus.offset, "before".len());

    runtime.move_vertical_caret_json(1, false)?;
    let reentered = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("Down did not reenter Align"))?;
    // 外前在首行左侧，Down 进入下一视觉行，并从页面左端投影到该行起点。
    assert_eq!(reentered.focus.path.align_cell(), Some((1, 0)));
    assert_eq!(reentered.focus.offset, 0);

    runtime.move_vertical_caret_json(1, false)?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((align_id, caret_engine::Direction::Forward))
    );
    runtime.move_vertical_caret_json(-1, false)?;
    let reentered_bottom = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("Up did not reenter Align at its bottom edge"))?;
    assert_eq!(reentered_bottom.focus.path.align_cell(), Some((0, 0)));
    assert_eq!(reentered_bottom.focus.offset, "first".len());
    assert_eq!(runtime.session.document_generation(), generation);
    Ok(())
}

#[test]
fn align_vertical_navigation_preserves_target_x_across_short_rows()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new(align_document(&["abcdefghij", "x", "abcdefghij"]))?;
    place_caret_in_align_cell(&mut runtime, 0, 0, 8)?;
    let target_x = align_caret_x(&mut runtime)?;

    runtime.move_vertical_caret_json(1, false)?;
    let short_row = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("Down left Align text focus"))?;
    assert_eq!(short_row.focus.path.align_cell(), Some((1, 0)));
    assert_eq!(short_row.focus.offset, 0);
    assert_align_caret_is_nearest_to_x(&mut runtime, target_x)?;

    runtime.move_vertical_caret_json(1, false)?;
    let lower_row = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("second Down left Align text focus"))?;
    assert_eq!(lower_row.focus.path.align_cell(), Some((2, 0)));
    assert_eq!(lower_row.focus.offset, 8);
    assert_align_caret_is_nearest_to_x(&mut runtime, target_x)?;

    runtime.move_vertical_caret_json(-1, false)?;
    let short_row_again = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("Up left Align text focus"))?;
    assert_eq!(short_row_again.focus.path.align_cell(), Some((1, 0)));
    assert_eq!(short_row_again.focus.offset, 0);
    assert_align_caret_is_nearest_to_x(&mut runtime, target_x)?;
    runtime.move_vertical_caret_json(-1, false)?;
    let upper_row = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("second Up left Align text focus"))?;
    assert_eq!(upper_row.focus.path.align_cell(), Some((0, 0)));
    assert_eq!(upper_row.focus.offset, 8);
    assert_align_caret_is_nearest_to_x(&mut runtime, target_x)?;
    Ok(())
}

#[test]
fn align_vertical_navigation_enters_an_empty_cell_and_recovers_text_focus()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new(align_document(&["top", "", "bottom"]))?;
    place_caret_in_align_cell(&mut runtime, 0, 0, 2)?;

    runtime.move_vertical_caret_json(1, false)?;
    let empty_cell = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("empty Align cell did not receive text focus"))?;
    assert_eq!(empty_cell.focus.path.align_cell(), Some((1, 0)));
    assert_eq!(empty_cell.focus.offset, 0);
    assert_eq!(empty_cell.surrounding_text, "");

    runtime.insert_text_json("z".to_owned())?;
    let edited_cell = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("typing left the empty Align cell"))?;
    assert_eq!(edited_cell.focus.path.align_cell(), Some((1, 0)));
    assert!(edited_cell.surrounding_text.contains('z'));

    runtime.move_vertical_caret_json(1, false)?;
    let lower_text = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("Down from empty cell lost Align text focus"))?;
    assert_eq!(lower_text.focus.path.align_cell(), Some((2, 0)));
    assert!(lower_text.surrounding_text.contains("bottom"));
    Ok(())
}

#[test]
fn shift_down_at_an_align_text_island_boundary_keeps_selection_stable()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new(align_document(&["first", "second"]))?;
    place_caret_in_align_cell(&mut runtime, 0, 0, 2)?;

    runtime.move_vertical_caret_json(1, true)?;
    let first_attempt = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("Shift+Down lost Align text focus"))?;
    assert_eq!(first_attempt.anchor, first_attempt.focus);
    assert_eq!(first_attempt.focus.path.align_cell(), Some((0, 0)));
    assert_eq!(first_attempt.focus.offset, 2);

    runtime.move_vertical_caret_json(1, true)?;
    let repeated_attempt = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("repeated Shift+Down lost Align text focus"))?;
    assert_eq!(repeated_attempt.anchor, first_attempt.anchor);
    assert_eq!(repeated_attempt.focus, first_attempt.focus);

    runtime.move_vertical_caret_json(1, false)?;
    let resumed = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("Down after Shift+Down lost Align text focus"))?;
    assert_eq!(resumed.focus.path.align_cell(), Some((1, 0)));
    Ok(())
}

#[test]
fn shift_navigation_selects_an_environment_across_its_title_story_boundary()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Title", "body");
    let (environment_id, title_id) = match &section_block {
        Block::Environment(environment) => (
            environment.id.clone(),
            environment
                .title
                .as_ref()
                .ok_or_else(|| std::io::Error::other("Section title is missing"))?
                .id
                .clone(),
        ),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![section_block.into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let title_end = serde_json::json!({
        "paragraphId": title_id.to_string(),
        "offsetUtf8": "5",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": title_end.clone(), "focus": title_end}).to_string(),
    )?;

    let interaction: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, true)?)?;

    assert_eq!(
        runtime.session.selected_block_environment(),
        Some(&environment_id)
    );
    let selection_rects = interaction["selectionRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("environment selection geometry is missing"))?;
    let environment_ranges = &runtime.current_snapshot()?.environment_ranges;
    assert_eq!(selection_rects.len(), environment_ranges.len());
    assert!(!selection_rects.is_empty());
    assert_eq!(
        interaction["blockEnvironmentHighlightRects"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );

    let section_block = section("Title", "body");
    let (environment_id, body_id) = match &section_block {
        Block::Environment(environment) => (
            environment.id.clone(),
            match &*environment.children[0] {
                Block::Paragraph(paragraph) => paragraph.id.clone(),
                _ => return Err("Section body should begin with a paragraph".into()),
            },
        ),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![
        section_block.into(),
        Block::Paragraph(paragraph_with_text("after")).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let body_end = serde_json::json!({
        "paragraphId": body_id.to_string(),
        "offsetUtf8": "4",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": body_end.clone(), "focus": body_end}).to_string(),
    )?;
    let interaction: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, true)?)?;
    assert_eq!(
        runtime.session.selected_block_environment(),
        Some(&environment_id)
    );
    assert!(
        !interaction["selectionRects"]
            .as_array()
            .ok_or_else(|| std::io::Error::other("environment selection geometry is missing"))?
            .is_empty()
    );
    Ok(())
}

#[test]
fn pointer_selection_rejects_invalid_utf8_positions_before_selecting_environment()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("标题", "正文");
    let (environment_id, title_id, body_id) = match &section_block {
        Block::Environment(environment) => (
            environment.id.clone(),
            section_title_id(environment)?,
            match &*environment.children[0] {
                Block::Paragraph(paragraph) => paragraph.id.clone(),
                _ => return Err("Section body should be a paragraph".into()),
            },
        ),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![section_block.into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let anchor = serde_json::json!({
        "paragraphId": title_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    let invalid_focus = serde_json::json!({
        "paragraphId": body_id.to_string(),
        "offsetUtf8": "1",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });

    let result = runtime.set_selection_json(
        &serde_json::json!({"anchor": anchor, "focus": invalid_focus}).to_string(),
    );

    assert!(result.is_err());
    assert_eq!(runtime.session.selected_block_environment(), None);
    assert_ne!(
        runtime.session.selected_block_environment(),
        Some(&environment_id)
    );
    Ok(())
}

#[test]
fn pointer_selection_preserves_text_before_a_section_and_selects_the_section()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Section", "body");
    let (environment_id, title_id) = match &section_block {
        Block::Environment(environment) => (environment.id.clone(), section_title_id(environment)?),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_text("outside")).into(),
        section_block.into(),
    ];
    let outside_id = match &*document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let mut runtime = DocumentViewRuntime::new(document)?;
    let anchor = serde_json::json!({
        "paragraphId": outside_id.to_string(),
        "offsetUtf8": "2",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    let focus = serde_json::json!({
        "paragraphId": title_id.to_string(),
        "offsetUtf8": "7",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });

    let interaction: Value =
        serde_json::from_str(&runtime.set_selection_json(
            &serde_json::json!({"anchor": anchor, "focus": focus}).to_string(),
        )?)?;

    assert_eq!(
        runtime.session.selected_block_environments(),
        &[environment_id]
    );
    let environment_range_count = runtime.current_snapshot()?.environment_ranges.len();
    assert!(
        interaction["selectionRects"]
            .as_array()
            .is_some_and(|rectangles| rectangles.len() > environment_range_count)
    );
    assert_eq!(
        runtime
            .session
            .structure_selection_anchor()
            .ok_or_else(|| std::io::Error::other("structure selection anchor is missing"))?
            .paragraph_id,
        outside_id
    );
    Ok(())
}

#[test]
fn pointer_selection_can_cover_two_adjacent_block_environments()
-> Result<(), Box<dyn std::error::Error>> {
    let first = section("First", "one");
    let second = section("Second", "two");
    let (first_id, first_title_id) = match &first {
        Block::Environment(environment) => (environment.id.clone(), section_title_id(environment)?),
        _ => unreachable!(),
    };
    let (second_id, second_title_id) = match &second {
        Block::Environment(environment) => (environment.id.clone(), section_title_id(environment)?),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![
        first.into(),
        Block::Paragraph(paragraph_with_text("middle")).into(),
        second.into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let anchor = serde_json::json!({
        "paragraphId": first_title_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    let focus = serde_json::json!({
        "paragraphId": second_title_id.to_string(),
        "offsetUtf8": "6",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });

    let interaction: Value =
        serde_json::from_str(&runtime.set_selection_json(
            &serde_json::json!({"anchor": anchor, "focus": focus}).to_string(),
        )?)?;

    assert_eq!(
        runtime.session.selected_block_environments(),
        &[first_id, second_id.clone()]
    );
    let selection_rects = interaction["selectionRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("selection rectangles are missing"))?;
    assert!(selection_rects.len() > runtime.current_snapshot()?.environment_ranges.len());
    Ok(())
}

#[test]
fn pointer_selection_from_outside_to_outside_includes_the_intervening_environment()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Section", "body");
    let (environment_id, _) = match &section_block {
        Block::Environment(environment) => (environment.id.clone(), section_title_id(environment)?),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_text("before")).into(),
        section_block.into(),
        Block::Paragraph(paragraph_with_text("after")).into(),
    ];
    let before_id = match &*document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let after_id = match &*document.body[2] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let mut runtime = DocumentViewRuntime::new(document)?;
    let anchor = serde_json::json!({
        "paragraphId": before_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    let focus = serde_json::json!({
        "paragraphId": after_id.to_string(),
        "offsetUtf8": "5",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });

    let interaction: Value =
        serde_json::from_str(&runtime.set_selection_json(
            &serde_json::json!({"anchor": anchor, "focus": focus}).to_string(),
        )?)?;

    assert_eq!(
        runtime.session.selected_block_environments(),
        &[environment_id]
    );
    let environment_range_count = runtime.current_snapshot()?.environment_ranges.len();
    assert!(
        interaction["selectionRects"]
            .as_array()
            .is_some_and(|rectangles| { rectangles.len() >= environment_range_count + 2 })
    );
    Ok(())
}

#[test]
fn shift_right_keeps_a_contiguous_selection_across_paragraph_section_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Section", "inside");
    let (environment_id, _) = match &section_block {
        Block::Environment(environment) => (environment.id.clone(), section_title_id(environment)?),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_text("before")).into(),
        section_block.into(),
        Block::Paragraph(paragraph_with_text("after")).into(),
    ];
    let before_id = match &*document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let after_id = match &*document.body[2] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let mut runtime = DocumentViewRuntime::new(document)?;
    let start = serde_json::json!({
        "paragraphId": before_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": start.clone(), "focus": start}).to_string(),
    )?;

    for _ in 0..32 {
        runtime.move_visual_caret_json(true, true)?;
        if let Some((_, focus)) = runtime.session.structure_selection()
            && focus.paragraph_id == after_id
            && focus.offset == 5
        {
            break;
        }
    }

    assert_eq!(
        runtime.session.selected_block_environments(),
        &[environment_id]
    );
    assert_eq!(
        runtime
            .session
            .structure_selection()
            .ok_or_else(|| std::io::Error::other("structure selection was lost"))?
            .1
            .paragraph_id,
        after_id
    );
    let copied: Value = serde_json::from_str(&runtime.selected_text_json()?)?;
    assert_eq!(copied["text"], "before\nSection\ninside\nafter");
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let environment_range_count = runtime.current_snapshot()?.environment_ranges.len();
    assert!(
        interaction["selectionRects"]
            .as_array()
            .is_some_and(|rectangles| { rectangles.len() >= environment_range_count + 2 })
    );
    Ok(())
}

#[test]
fn shift_down_keeps_a_contiguous_selection_across_paragraph_section_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Section", "inside");
    let (environment_id, _) = match &section_block {
        Block::Environment(environment) => (environment.id.clone(), section_title_id(environment)?),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_text("before")).into(),
        section_block.into(),
        Block::Paragraph(paragraph_with_text("after")).into(),
    ];
    let before_id = match &*document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let after_id = match &*document.body[2] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let mut runtime = DocumentViewRuntime::new(document)?;
    let start = serde_json::json!({
        "paragraphId": before_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": start.clone(), "focus": start}).to_string(),
    )?;

    for _ in 0..8 {
        runtime.move_vertical_caret_json(1, true)?;
        if runtime
            .session
            .structure_selection()
            .is_some_and(|(_, focus)| focus.paragraph_id == after_id)
        {
            break;
        }
    }

    assert_eq!(
        runtime.session.selected_block_environments(),
        &[environment_id]
    );
    assert_eq!(
        runtime
            .session
            .structure_selection()
            .ok_or_else(|| std::io::Error::other("structure selection was lost"))?
            .1
            .paragraph_id,
        after_id
    );
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let environment_range_count = runtime.current_snapshot()?.environment_ranges.len();
    assert!(
        interaction["selectionRects"]
            .as_array()
            .is_some_and(|rectangles| { rectangles.len() > environment_range_count })
    );
    Ok(())
}

#[test]
fn shift_vertical_selects_section_across_its_title_story_boundary()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Title", "body");
    let (environment_id, title_id) = match &section_block {
        Block::Environment(environment) => (environment.id.clone(), section_title_id(environment)?),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![section_block.into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let title_start = serde_json::json!({
        "paragraphId": title_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": title_start.clone(), "focus": title_start}).to_string(),
    )?;

    runtime.move_vertical_caret_json(1, true)?;

    assert_eq!(
        runtime.session.selected_block_environments(),
        &[environment_id]
    );
    Ok(())
}

#[test]
fn shift_horizontal_keeps_the_original_paragraph_anchor_when_entering_a_section()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Section", "body");
    let (environment_id, title_id) = match &section_block {
        Block::Environment(environment) => (environment.id.clone(), section_title_id(environment)?),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_text("outside")).into(),
        section_block.into(),
    ];
    let outside_id = match &*document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let mut runtime = DocumentViewRuntime::new(document)?;
    let outside_end = serde_json::json!({
        "paragraphId": outside_id.to_string(),
        "offsetUtf8": "7",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": outside_end.clone(), "focus": outside_end}).to_string(),
    )?;

    for _ in 0..4 {
        runtime.move_visual_caret_json(true, true)?;
        if !runtime.session.selected_block_environments().is_empty() {
            break;
        }
    }

    assert_eq!(
        runtime.session.selected_block_environments(),
        std::slice::from_ref(&environment_id)
    );
    assert!(runtime.session.has_structure_selection());
    // 环境完整覆盖时，环境外的文本锚点保持原段落位置；焦点停到环境外后边界。
    let (anchor, focus) = runtime
        .session
        .structure_selection_range()
        .ok_or_else(|| std::io::Error::other("structure selection range is missing"))?;
    assert!(
        matches!(
            anchor,
            caret_engine::DocumentRangeEndpoint::Text(position)
                if position.paragraph_id == outside_id
                    && position.offset == 7
                    && position.affinity == caret_engine::Affinity::Upstream
        ),
        "the original paragraph anchor must survive environment promotion"
    );
    assert!(
        matches!(
            focus,
            caret_engine::DocumentRangeEndpoint::BlockEdge {
                block_id,
                side: caret_engine::Direction::Forward,
            } if block_id == &environment_id
        ),
        "the structure focus must be the environment forward edge"
    );
    // 停靠光标位于环境标题起点，不属于结构端点本身。
    let parked = runtime.session.selection();
    assert_eq!(parked.anchor, parked.focus);
    assert_eq!(parked.focus.paragraph_id, title_id);
    assert_eq!(parked.focus.offset, 0);
    Ok(())
}

#[test]
fn visual_navigation_stops_between_adjacent_environments_without_creating_a_line()
-> Result<(), Box<dyn std::error::Error>> {
    let first = section("first", "body");
    let second = section("second", "body");
    let first_body_id = match &first {
        Block::Environment(environment) => match &*environment.children[0] {
            Block::Paragraph(paragraph) => paragraph.id.clone(),
            _ => unreachable!(),
        },
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![first.into(), second.into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let endpoint = serde_json::json!({
        "paragraphId": first_body_id.to_string(),
        "offsetUtf8": "4",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": endpoint.clone(), "focus": endpoint}).to_string(),
    )?;

    let outside: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, false)?)?;
    assert_eq!(runtime.document().body.len(), 2);
    assert!(runtime.session.block_boundary_exit().is_some());
    assert_eq!(
        outside["currentStructure"].as_array().map(Vec::len),
        Some(0)
    );
    assert_eq!(
        outside["blockEnvironmentHighlightRects"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
    assert!(matches!(*runtime.document().body[0], Block::Environment(_)));
    assert!(matches!(*runtime.document().body[1], Block::Environment(_)));
    Ok(())
}

#[test]
fn horizontal_navigation_keeps_the_boundary_stop_for_an_empty_environment_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    let first = section("First", "");
    let second = section("Second", "");
    let (first_environment_id, first_body_id) = match &first {
        Block::Environment(environment) => (
            environment.id.clone(),
            match &*environment.children[0] {
                Block::Paragraph(paragraph) => paragraph.id.clone(),
                _ => unreachable!(),
            },
        ),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![first.into(), second.into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    set_body_caret(&mut runtime, first_body_id.clone(), 0)?;
    let generation = runtime.document_generation();

    runtime.move_visual_caret_json(true, false)?;

    assert_eq!(runtime.document_generation(), generation);
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        first_body_id
    );
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((first_environment_id, caret_engine::Direction::Forward))
    );
    Ok(())
}

#[test]
fn repeated_arrow_from_outer_stop_enters_the_adjacent_environment()
-> Result<(), Box<dyn std::error::Error>> {
    let first = section("First", "one");
    let second = section("Second", "two");
    let (first_environment_id, first_body_id) = match &first {
        Block::Environment(environment) => (
            environment.id.clone(),
            match &*environment.children[0] {
                Block::Paragraph(paragraph) => paragraph.id.clone(),
                _ => unreachable!(),
            },
        ),
        _ => unreachable!(),
    };
    let (second_environment_id, second_title_id) = match &second {
        Block::Environment(environment) => (environment.id.clone(), section_title_id(environment)?),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![first.into(), second.into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let first_body_end = serde_json::json!({
        "paragraphId": first_body_id.to_string(),
        "offsetUtf8": "3",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": first_body_end.clone(), "focus": first_body_end}).to_string(),
    )?;
    let generation = runtime.document_generation();

    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((first_environment_id, caret_engine::Direction::Forward))
    );
    runtime.move_visual_caret_json(true, false)?;

    assert_eq!(runtime.document_generation(), generation);
    assert!(runtime.session.block_boundary_exit().is_none());
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        second_title_id
    );
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    assert_eq!(
        interaction["currentStructure"][0]["id"],
        second_environment_id.to_string()
    );
    assert_eq!(interaction["currentStructure"][0]["kind"], "section");

    let first = section("First", "one");
    let second = section("Second", "two");
    let (first_body_id, second_environment_id, second_title_id) = match (&first, &second) {
        (Block::Environment(first), Block::Environment(second)) => (
            match &*first.children[0] {
                Block::Paragraph(paragraph) => paragraph.id.clone(),
                _ => unreachable!(),
            },
            second.id.clone(),
            section_title_id(second)?,
        ),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![first.into(), second.into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let second_title_start = serde_json::json!({
        "paragraphId": second_title_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": second_title_start.clone(), "focus": second_title_start})
            .to_string(),
    )?;
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((second_environment_id, caret_engine::Direction::Backward))
    );
    runtime.move_visual_caret_json(false, false)?;
    assert!(runtime.session.block_boundary_exit().is_none());
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        first_body_id
    );
    assert_eq!(runtime.session.selection().focus.offset, "one".len());
    Ok(())
}

#[test]
fn body_drag_from_block_boundary_composition_preview_uses_virtual_edge()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("before");
    let before_id = before.id.clone();
    let after = paragraph_with_text("after");
    let (formula, formula_id) = formula_block(false);
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        formula.into(),
        Block::Paragraph(after).into(),
    ];

    let mut runtime = DocumentViewRuntime::new(document)?;
    set_body_caret(&mut runtime, before_id.clone(), "before".len())?;
    for _ in 0..4 {
        runtime.move_visual_caret_json(true, false)?;
    }
    let boundary = (formula_id.clone(), caret_engine::Direction::Forward);
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some(boundary.clone())
    );

    runtime.input_method_event_json("甲\n乙".to_owned(), String::new(), 0, 0, 1)?;
    let composition_range = runtime
        .composition_range
        .as_ref()
        .ok_or_else(|| std::io::Error::other("boundary preedit range is missing"))?;
    let caret_engine::CompositionRange::Paragraph(range) = composition_range else {
        return Err("boundary preedit should produce a paragraph range".into());
    };
    let active_temporary_id = range.anchor.paragraph_id.to_string();
    assert_eq!(range.anchor.paragraph_id, range.focus.paragraph_id);
    assert!(
        runtime
            .session
            .story_for_paragraph(&range.anchor.paragraph_id)
            .is_none()
    );

    let map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = map["stops"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("drag map omitted stops"))?;
    let temporary = stops
        .iter()
        .find(|stop| {
            stop["position"]["paragraphId"] != active_temporary_id
                && stop["position"]["paragraphId"]
                    .as_str()
                    .and_then(|id| NodeId::parse(id).ok())
                    .is_some_and(|id| runtime.session.story_for_paragraph(&id).is_none())
        })
        .ok_or_else(|| std::io::Error::other("non-active temporary preedit stop is missing"))?;
    assert_eq!(temporary["position"]["kind"], "body");
    assert!(temporary["position"]["compositionRevision"].is_string());
    let committed = stops
        .iter()
        .find(|stop| {
            stop["position"]["paragraphId"] == before_id.to_string()
                && stop["position"]["offsetUtf8"] == "6"
        })
        .ok_or_else(|| std::io::Error::other("preceding body stop is missing"))?;
    let mut temporary_position = temporary["position"].clone();
    temporary_position["visualAffinity"] = temporary["visualAffinity"].clone();
    let mut committed_position = committed["position"].clone();
    committed_position["visualAffinity"] = committed["visualAffinity"].clone();
    let selection = serde_json::json!({
        "anchor": temporary_position,
        "focus": committed_position,
    });
    let result: Value = serde_json::from_str(&runtime.set_selection_json(&selection.to_string())?)?;

    assert!(runtime.composition_id.is_none());
    assert_eq!(runtime.document().body.len(), 3);
    assert!(result["compositionCancelled"].as_bool().unwrap_or(false));
    let drag_anchor = result["dragAnchor"]["position"].clone();
    assert_eq!(drag_anchor["kind"], "blockEdge");
    assert_eq!(drag_anchor["domainId"], "body");
    let range = runtime
        .session
        .structure_selection_range()
        .map(|(anchor, focus)| (anchor.clone(), focus.clone()))
        .ok_or_else(|| std::io::Error::other("virtual edge range was not installed"))?;
    assert!(
        matches!(&range.0, caret_engine::DocumentRangeEndpoint::BlockEdge { block_id, side }
        if block_id == &formula_id && side == &caret_engine::Direction::Forward)
    );
    assert!(
        matches!(&range.1, caret_engine::DocumentRangeEndpoint::Text(position)
        if position.paragraph_id == before_id)
    );

    let mut committed_anchor = drag_anchor;
    committed_anchor["visualAffinity"] = result["dragAnchor"]["visualAffinity"].clone();
    let committed_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let committed_focus_stop = committed_map["stops"]
        .as_array()
        .and_then(|stops| {
            stops.iter().find(|stop| {
                stop["position"]["paragraphId"] == before_id.to_string()
                    && stop["position"]["offsetUtf8"] == "6"
            })
        })
        .ok_or_else(|| std::io::Error::other("committed continuation stop is missing"))?;
    let mut committed_focus = committed_focus_stop["position"].clone();
    committed_focus["visualAffinity"] = committed_focus_stop["visualAffinity"].clone();
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": committed_anchor,
            "focus": committed_focus,
        })
        .to_string(),
    )?;
    assert_eq!(
        runtime
            .session
            .structure_selection_range()
            .map(|(anchor, focus)| (anchor.clone(), focus.clone())),
        Some(range)
    );
    assert_eq!(runtime.session.document().body.len(), 3);
    Ok(())
}

#[test]
fn block_boundary_preedit_drag_into_table_formula_keeps_tree_anchor_versioned()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("before");
    let before_id = before.id.clone();
    let table_id = NodeId::generate();
    let equation_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        Block::Table(caret_doc::Table {
            id: table_id.clone(),
            alignment_ranges: Vec::new(),
            rows: vec![caret_doc::TableRow {
                id: NodeId::generate(),
                cells: vec![caret_doc::TableCell {
                    id: NodeId::generate(),
                    alignment: None,
                    blocks: vec![
                        Block::Equation(caret_doc::Equation {
                            id: equation_id.clone(),
                            math_tree: align_text_tree("x"),
                        })
                        .into(),
                    ],
                }],
            }],
        })
        .into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let base_page_count = runtime.current_snapshot()?.pages.len();
    let mut base_tree = None;
    for page in 0..base_page_count {
        let map: Value = serde_json::from_str(&runtime.drag_hit_map_json(page as i32)?)?;
        base_tree = map["stops"].as_array().and_then(|stops| {
            stops
                .iter()
                .find(|stop| {
                    stop["position"]["kind"] == "mathTree"
                        && stop["position"]["target"]["blockId"] == equation_id.to_string()
                })
                .cloned()
        });
        if base_tree.is_some() {
            break;
        }
    }
    let base_tree =
        base_tree.ok_or_else(|| std::io::Error::other("base formula stop is missing"))?;
    let base_tree_page = base_tree["position"]["pageIndex"]
        .as_u64()
        .ok_or_else(|| std::io::Error::other("base formula stop has no page"))?;

    set_body_caret(&mut runtime, before_id.clone(), "before".len())?;
    for _ in 0..8 {
        if runtime.session.block_boundary_exit().is_some() {
            break;
        }
        runtime.move_visual_caret_json(true, false)?;
    }
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((table_id.clone(), caret_engine::Direction::Backward))
    );

    let preedit = format!("{}甲", "乙\n".repeat(120));
    runtime.input_method_event_json(preedit, String::new(), 0, 0, 1)?;
    let composition_range = runtime
        .composition_range
        .as_ref()
        .ok_or_else(|| std::io::Error::other("table boundary preedit range is missing"))?;
    let caret_engine::CompositionRange::Paragraph(range) = composition_range else {
        return Err("table boundary preedit should use a paragraph range".into());
    };
    let temporary_id = range.anchor.paragraph_id.to_string();
    let preview_page_count = runtime.current_snapshot()?.pages.len();
    let mut temporary = None;
    let mut tree = None;
    for page in 0..preview_page_count {
        let map: Value = serde_json::from_str(&runtime.drag_hit_map_json(page as i32)?)?;
        let Some(stops) = map["stops"].as_array() else {
            continue;
        };
        temporary = temporary.or_else(|| {
            stops
                .iter()
                .find(|stop| stop["position"]["paragraphId"] == temporary_id)
                .cloned()
        });
        tree = tree.or_else(|| {
            stops
                .iter()
                .find(|stop| {
                    stop["position"]["kind"] == "mathTree"
                        && stop["position"]["target"]["kind"] == "block"
                        && stop["position"]["target"]["blockId"] == equation_id.to_string()
                })
                .cloned()
        });
    }
    let temporary =
        temporary.ok_or_else(|| std::io::Error::other("table preedit stop is missing"))?;
    let tree = tree.ok_or_else(|| std::io::Error::other("table formula tree stop is missing"))?;
    assert!(tree["position"]["pageIndex"].as_u64().unwrap_or(0) > base_tree_page);
    assert!(tree["position"]["documentGeneration"].is_string());
    assert!(tree["position"]["fontGeneration"].is_string());
    assert!(tree["position"]["compositionRevision"].is_string());
    assert_eq!(tree["position"]["treeHost"]["kind"], "equation");

    let mut temporary_position = temporary["position"].clone();
    temporary_position["visualAffinity"] = temporary["visualAffinity"].clone();
    let mut tree_position = tree["position"].clone();
    tree_position["visualAffinity"] = tree["visualAffinity"].clone();
    let result: Value = serde_json::from_str(
        &runtime.set_selection_json(
            &serde_json::json!({
                "anchor": temporary_position,
                "focus": tree_position,
            })
            .to_string(),
        )?,
    )?;

    assert!(runtime.composition_id.is_none());
    assert!(runtime.session.has_structure_selection());
    assert_eq!(result["dragAnchor"]["position"]["kind"], "blockEdge");
    assert_eq!(
        result["dragAnchor"]["position"]["blockId"],
        table_id.to_string()
    );
    assert!(result["dragAnchor"]["position"]["documentGeneration"].is_string());
    assert!(result["dragAnchor"]["position"]["fontGeneration"].is_string());
    Ok(())
}

#[test]
fn typing_after_structural_navigation_uses_the_visible_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Title", "body");
    let (section_id, body_id) = match &section_block {
        Block::Environment(environment) => (
            environment.id.clone(),
            match &*environment.children[0] {
                Block::Paragraph(paragraph) => paragraph.id.clone(),
                _ => return Err("Section body should be a paragraph".into()),
            },
        ),
        _ => unreachable!(),
    };
    let after = paragraph_with_text("after");
    let after_paragraph_id = after.id.clone();
    let mut document = Document::blank();
    document.body = vec![section_block.into(), Block::Paragraph(after).into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let end_of_body = serde_json::json!({
        "paragraphId": body_id.to_string(),
        "offsetUtf8": "4",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": end_of_body.clone(), "focus": end_of_body}).to_string(),
    )?;

    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((section_id, caret_engine::Direction::Forward))
    );
    runtime.move_structure_json("next")?;

    let snapshot: Value = serde_json::from_str(&runtime.insert_text_delta_json("X".to_owned())?)?;
    assert_eq!(snapshot["partial"], true);
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        after_paragraph_id
    );
    assert_eq!(block_text(&runtime.document().body[1]), Some("Xafter"));
    Ok(())
}

#[test]
fn typing_at_environment_exit_uses_a_full_snapshot_for_the_new_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Title", "body");
    let (section_id, body_id) = match &section_block {
        Block::Environment(environment) => (
            environment.id.clone(),
            match &*environment.children[0] {
                Block::Paragraph(paragraph) => paragraph.id.clone(),
                _ => return Err("Section body should be a paragraph".into()),
            },
        ),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![
        section_block.into(),
        Block::Paragraph(paragraph_with_text("after")).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let end_of_body = serde_json::json!({
        "paragraphId": body_id.to_string(),
        "offsetUtf8": "4",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": end_of_body.clone(), "focus": end_of_body}).to_string(),
    )?;
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((section_id, caret_engine::Direction::Forward))
    );

    let snapshot: Value = serde_json::from_str(&runtime.insert_text_delta_json("X".to_owned())?)?;

    assert!(snapshot.get("partial").is_none());
    assert_eq!(runtime.document().body.len(), 3);
    assert_eq!(block_text(&runtime.document().body[1]), Some("X"));
    assert_eq!(runtime.session.block_boundary_exit(), None);
    Ok(())
}

#[test]
fn pointer_selection_across_section_title_and_body_selects_the_whole_environment()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Title", "body");
    let (environment_id, title_id, body_id) = match &section_block {
        Block::Environment(environment) => (
            environment.id.clone(),
            section_title_id(environment)?,
            match &*environment.children[0] {
                Block::Paragraph(paragraph) => paragraph.id.clone(),
                _ => return Err("Section body should be a paragraph".into()),
            },
        ),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![section_block.into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let title_start = serde_json::json!({
        "paragraphId": title_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    let body_end = serde_json::json!({
        "paragraphId": body_id.to_string(),
        "offsetUtf8": "4",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });

    let interaction: Value = serde_json::from_str(&runtime.set_selection_json(
        &serde_json::json!({"anchor": title_start, "focus": body_end}).to_string(),
    )?)?;

    assert_eq!(
        runtime.session.selected_block_environment(),
        Some(&environment_id)
    );
    assert_eq!(runtime.session.selection().focus.paragraph_id, body_id);
    assert_eq!(runtime.session.selection().focus.offset, 4);
    assert!(
        interaction["selectionRects"]
            .as_array()
            .is_some_and(|rectangles| !rectangles.is_empty())
    );
    let body_end = serde_json::json!({
        "paragraphId": body_id.to_string(),
        "offsetUtf8": "4",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    let title_start = serde_json::json!({
        "paragraphId": title_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": body_end, "focus": title_start}).to_string(),
    )?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, title_id);
    assert_eq!(runtime.session.selection().focus.offset, 0);
    Ok(())
}

#[test]
fn shift_left_from_section_start_selects_the_whole_environment()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Title", "body");
    let (environment_id, title_id) = match &section_block {
        Block::Environment(environment) => (environment.id.clone(), section_title_id(environment)?),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_text("before")).into(),
        section_block.into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let title_start = serde_json::json!({
        "paragraphId": title_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": title_start.clone(), "focus": title_start}).to_string(),
    )?;

    let interaction: Value = serde_json::from_str(&runtime.move_visual_caret_json(false, true)?)?;

    assert_eq!(
        runtime.session.selected_block_environment(),
        Some(&environment_id)
    );
    assert!(
        interaction["selectionRects"]
            .as_array()
            .is_some_and(|rectangles| !rectangles.is_empty())
    );
    Ok(())
}

#[test]
fn escape_cancels_environment_selection_before_leaving_it() -> Result<(), Box<dyn std::error::Error>>
{
    let section = section("Heading", "body");
    let (environment_id, title_id) = match &section {
        Block::Environment(environment) => (environment.id.clone(), section_title_id(environment)?),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![section.into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let title_end = serde_json::json!({
        "paragraphId": title_id.to_string(),
        "offsetUtf8": "7",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": title_end.clone(), "focus": title_end}).to_string(),
    )?;
    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_block_environment(),
        Some(&environment_id)
    );
    let generation = runtime.document_generation();

    let cancelled: Value = serde_json::from_str(&runtime.handle_editor_key_json("escape")?)?;

    assert!(runtime.session.selected_block_environment().is_none());
    assert_eq!(runtime.document_generation(), generation);
    assert_eq!(runtime.document().body.len(), 1);
    assert_eq!(
        cancelled["currentStructure"][0]["id"],
        environment_id.to_string()
    );
    Ok(())
}

#[test]
fn deleting_selected_environment_through_runtime_is_undoable()
-> Result<(), Box<dyn std::error::Error>> {
    let section = section("Heading", "body");
    let (environment_id, title_id) = match &section {
        Block::Environment(environment) => (environment.id.clone(), section_title_id(environment)?),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![section.into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let title_end = serde_json::json!({
        "paragraphId": title_id.to_string(),
        "offsetUtf8": "7",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": title_end.clone(), "focus": title_end}).to_string(),
    )?;
    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_block_environment(),
        Some(&environment_id)
    );
    let generation = runtime.document_generation();

    runtime.delete_backward_json()?;

    assert!(runtime.session.selected_block_environment().is_none());
    assert_eq!(runtime.document_generation(), generation + 1);
    assert!(
        runtime
            .document()
            .body
            .iter()
            .all(|block| !matches!(&**block, Block::Environment(_)))
    );
    runtime.undo_json()?;
    assert!(
        matches!(&*runtime.document().body[0], Block::Environment(environment) if environment.id == environment_id)
    );
    Ok(())
}

#[test]
fn environment_virtual_stops_use_outer_geometry_and_insert_outside_paragraphs()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Heading", "inside");
    let (environment_id, title_id, body_id) = match &section_block {
        Block::Environment(environment) => (
            environment.id.clone(),
            section_title_id(environment)?,
            match &*environment.children[0] {
                Block::Paragraph(paragraph) => paragraph.id.clone(),
                _ => unreachable!(),
            },
        ),
        _ => unreachable!(),
    };

    let mut document = Document::blank();
    document.body = vec![section_block.clone().into()];
    let mut before_runtime = DocumentViewRuntime::new(document)?;
    let title_start = serde_json::json!({
        "paragraphId": title_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    before_runtime.set_selection_json(
        &serde_json::json!({"anchor": title_start.clone(), "focus": title_start}).to_string(),
    )?;
    let outside_before: Value =
        serde_json::from_str(&before_runtime.move_visual_caret_json(false, false)?)?;
    assert_eq!(
        before_runtime.session.block_boundary_exit(),
        Some((environment_id.clone(), caret_engine::Direction::Backward))
    );
    assert_eq!(
        outside_before["blockEnvironmentHighlightRects"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
    let range_x0 = before_runtime.current_snapshot()?.environment_ranges[0].x0_pt;
    assert_eq!(
        outside_before["caretGeometry"]["pageIndex"],
        before_runtime.current_snapshot()?.environment_ranges[0].page_index
    );
    assert_eq!(
        outside_before["caretGeometry"]["xPt"].as_f64(),
        Some(range_x0)
    );
    let complete_caret: Value = serde_json::from_str(&before_runtime.current_caret_json()?)?;
    assert_eq!(complete_caret["xPt"].as_f64(), Some(range_x0));

    before_runtime.insert_text_json("before".to_owned())?;
    assert_eq!(before_runtime.document().body.len(), 2);
    assert_eq!(
        block_text(&before_runtime.document().body[0]),
        Some("before")
    );
    assert_eq!(
        before_runtime.session.selection().focus.offset,
        "before".len()
    );
    assert_ne!(
        before_runtime.session.selection().focus.paragraph_id,
        title_id
    );
    assert!(matches!(
        &*before_runtime.document().body[1],
        Block::Environment(environment) if environment.id == environment_id
    ));

    let mut document = Document::blank();
    document.body = vec![section_block.into()];
    let mut after_runtime = DocumentViewRuntime::new(document)?;
    let body_end = serde_json::json!({
        "paragraphId": body_id.to_string(),
        "offsetUtf8": "6",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    after_runtime.set_selection_json(
        &serde_json::json!({"anchor": body_end.clone(), "focus": body_end}).to_string(),
    )?;
    let outside_after: Value =
        serde_json::from_str(&after_runtime.move_visual_caret_json(true, false)?)?;
    assert_eq!(
        after_runtime.session.block_boundary_exit(),
        Some((environment_id.clone(), caret_engine::Direction::Forward))
    );
    let range = after_runtime
        .current_snapshot()?
        .environment_ranges
        .iter()
        .find(|range| range.environment_id == environment_id)
        .ok_or_else(|| std::io::Error::other("Section layout range is missing"))?;
    assert_eq!(
        outside_after["caretGeometry"]["pageIndex"],
        range.page_index
    );
    assert_eq!(
        outside_after["caretGeometry"]["xPt"].as_f64(),
        Some(range.x1_pt)
    );

    after_runtime.insert_text_json("after".to_owned())?;
    assert_eq!(after_runtime.document().body.len(), 2);
    assert!(matches!(
        &*after_runtime.document().body[0],
        Block::Environment(environment) if environment.id == environment_id
    ));
    assert_eq!(block_text(&after_runtime.document().body[1]), Some("after"));
    assert_eq!(
        after_runtime.session.selection().focus.offset,
        "after".len()
    );
    assert_ne!(
        after_runtime.session.selection().focus.paragraph_id,
        body_id
    );
    Ok(())
}

#[test]
fn existing_paragraphs_do_not_skip_environment_outer_stops()
-> Result<(), Box<dyn std::error::Error>> {
    let section_block = section("Heading", "inside");
    let (environment_id, title_id, body_id) = match &section_block {
        Block::Environment(environment) => (
            environment.id.clone(),
            section_title_id(environment)?,
            match &*environment.children[0] {
                Block::Paragraph(paragraph) => paragraph.id.clone(),
                _ => unreachable!(),
            },
        ),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_text("before")).into(),
        section_block.into(),
        Block::Paragraph(paragraph_with_text("after")).into(),
    ];

    let mut before_runtime = DocumentViewRuntime::new(document.clone())?;
    let start = serde_json::json!({
        "paragraphId": title_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    before_runtime.set_selection_json(
        &serde_json::json!({"anchor": start.clone(), "focus": start}).to_string(),
    )?;
    let outside: Value =
        serde_json::from_str(&before_runtime.move_visual_caret_json(false, false)?)?;
    assert_eq!(
        before_runtime.session.block_boundary_exit(),
        Some((environment_id.clone(), caret_engine::Direction::Backward))
    );
    assert_eq!(
        outside["blockEnvironmentHighlightRects"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
    before_runtime.insert_text_json("inserted before".to_owned())?;
    assert_eq!(before_runtime.document().body.len(), 4);
    assert_eq!(
        block_text(&before_runtime.document().body[1]),
        Some("inserted before")
    );
    assert!(matches!(
        *before_runtime.document().body[2],
        Block::Environment(_)
    ));

    let mut after_runtime = DocumentViewRuntime::new(document)?;
    let end = serde_json::json!({
        "paragraphId": body_id.to_string(),
        "offsetUtf8": "6",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    after_runtime.set_selection_json(
        &serde_json::json!({"anchor": end.clone(), "focus": end}).to_string(),
    )?;
    let outside: Value = serde_json::from_str(&after_runtime.move_visual_caret_json(true, false)?)?;
    assert_eq!(
        after_runtime.session.block_boundary_exit(),
        Some((environment_id.clone(), caret_engine::Direction::Forward))
    );
    assert_eq!(
        outside["blockEnvironmentHighlightRects"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
    let environment_range_x1 = after_runtime
        .current_snapshot()?
        .environment_ranges
        .iter()
        .find(|range| range.environment_id == environment_id)
        .ok_or_else(|| std::io::Error::other("Section outer geometry is missing"))?
        .x1_pt;
    let caret: Value = serde_json::from_str(&after_runtime.current_caret_json()?)?;
    assert_eq!(caret["xPt"].as_f64(), Some(environment_range_x1));
    after_runtime.insert_text_json("inserted after".to_owned())?;
    assert_eq!(after_runtime.document().body.len(), 4);
    assert!(matches!(
        *after_runtime.document().body[1],
        Block::Environment(_)
    ));
    assert_eq!(
        block_text(&after_runtime.document().body[2]),
        Some("inserted after")
    );
    Ok(())
}

#[test]
fn rtl_visual_right_exit_uses_logical_start_boundary() -> Result<(), Box<dyn std::error::Error>> {
    let before = section("before", "body");
    let rtl = section("مرحبا", "متن");
    let title_id = match &rtl {
        Block::Environment(environment) => environment
            .title
            .as_ref()
            .ok_or_else(|| std::io::Error::other("RTL title is missing"))?
            .id
            .clone(),
        _ => unreachable!(),
    };
    let mut document = Document::blank();
    document.body = vec![before.into(), rtl.into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let endpoint = serde_json::json!({
        "paragraphId": title_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": endpoint.clone(), "focus": endpoint}).to_string(),
    )?;

    let outside: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, false)?)?;
    assert_eq!(runtime.document().body.len(), 2);
    assert!(runtime.session.block_boundary_exit().is_some());
    assert_eq!(
        outside["currentStructure"].as_array().map(Vec::len),
        Some(0)
    );
    assert!(matches!(*runtime.document().body[0], Block::Environment(_)));
    assert!(matches!(*runtime.document().body[1], Block::Environment(_)));
    Ok(())
}

#[test]
fn exiting_nested_environment_reuses_existing_parent_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    let outer_title = paragraph_with_text("outer");
    let inner_paragraph = paragraph_with_text("inner");
    let inner_id = inner_paragraph.id.clone();
    let parent_paragraph = paragraph_with_text("parent");
    let parent_id = parent_paragraph.id.clone();
    let inner = Block::Environment(BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Custom,
        definition_id: None,
        props: BTreeMap::new(),
        title: None,
        children: vec![Block::Paragraph(inner_paragraph).into()],
        alignment: None,
    });
    let outer = Block::Environment(BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        title: Some(outer_title),
        children: vec![inner.into(), Block::Paragraph(parent_paragraph).into()],
        alignment: None,
    });
    let mut document = Document::blank();
    document.body = vec![outer.into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let endpoint = serde_json::json!({
        "paragraphId": inner_id.to_string(),
        "offsetUtf8": "5",
        "affinity": "upstream",
        "visualAffinity": "upstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": endpoint.clone(), "focus": endpoint}).to_string(),
    )?;
    let generation = runtime.document_generation();

    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.document_generation(), generation);
    assert!(runtime.session.block_boundary_exit().is_some());
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.document().body.len(), 1);
    assert_eq!(runtime.document_generation(), generation);
    assert!(runtime.session.block_boundary_exit().is_none());
    assert_eq!(runtime.session.selection().focus.paragraph_id, parent_id);
    Ok(())
}

#[test]
fn section_title_navigation_and_backspace_keep_story_and_layout_in_sync()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("Heading".to_owned())?;
    runtime.command_line_command_json("begin", String::new())?;
    runtime.command_line_command_json("type", "section".to_owned())?;
    runtime.command_line_command_json("accept", String::new())?;
    runtime.handle_editor_key_json("enter")?;
    runtime.insert_text_json("body".to_owned())?;

    let section_snapshot: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    assert_eq!(
        section_snapshot["currentStructure"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    assert_eq!(section_snapshot["currentStructure"][0]["kind"], "section");

    let generation = runtime.document_generation();
    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(runtime.document_generation(), generation);
    assert!(runtime.session.selected_block_environment().is_some());
    assert_eq!(runtime.document().body.len(), 2);

    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.document().body.len(), 2);
    assert!(matches!(*runtime.document().body[1], Block::Environment(_)));
    assert!(runtime.session.block_boundary_exit().is_some());

    let Block::Environment(section) = &*runtime.document().body[1] else {
        return Err("预期文档第二项为 Section".into());
    };
    let body_id = match &*section.children[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => return Err("预期 Section 正文为段落".into()),
    };
    assert_eq!(
        runtime.session.selection().focus.story,
        caret_engine::StoryId::Body
    );
    let body_start = serde_json::json!({
        "paragraphId": body_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream"
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": body_start.clone(), "focus": body_start}).to_string(),
    )?;
    let deleted: Value = serde_json::from_str(&runtime.delete_backward_json()?)?;
    assert_eq!(
        deleted["documentGeneration"],
        runtime.session.document_generation().to_string()
    );
    let Block::Environment(section) = &*runtime.document().body[1] else {
        return Err("退格后 Section 应保留".into());
    };
    assert!(section.children.is_empty());
    assert_eq!(
        section.title.as_ref().map(|title| {
            title
                .inlines
                .iter()
                .filter_map(|inline| match inline {
                    ParagraphContent::Text(flow) => flow.runs.first().map(|run| run.text.as_str()),
                    _ => None,
                })
                .collect::<String>()
        }),
        Some("body".to_owned())
    );

    let restored: Value = serde_json::from_str(&runtime.undo_json()?)?;
    assert_eq!(
        restored["documentGeneration"],
        runtime.session.document_generation().to_string()
    );
    let Block::Environment(section) = &*runtime.document().body[1] else {
        return Err("撤销后 Section 应保留".into());
    };
    assert_eq!(section.children.len(), 1);
    Ok(())
}

#[test]
fn section_title_drag_selection_uses_the_title_story() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("Heading".to_owned())?;
    runtime.command_line_command_json("begin", String::new())?;
    runtime.command_line_command_json("type", "section".to_owned())?;
    runtime.command_line_command_json("accept", String::new())?;

    let section_id = match &*runtime.document().body[1] {
        Block::Environment(section) => section.id.clone(),
        _ => return Err("预期文档首项为 Section".into()),
    };
    let title_id = match &*runtime.document().body[1] {
        Block::Environment(section) => section
            .title
            .as_ref()
            .ok_or_else(|| std::io::Error::other("Section 标题缺失"))?
            .id
            .clone(),
        _ => return Err("预期 Section 有标题".into()),
    };
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("标题没有拖选停靠点"))?;
    let first = stops
        .iter()
        .find(|stop| stop["position"]["paragraphId"] == title_id.to_string())
        .ok_or_else(|| std::io::Error::other("标题首停靠点不存在"))?;
    let last = stops
        .iter()
        .filter(|stop| stop["position"]["paragraphId"] == title_id.to_string())
        .max_by_key(|stop| {
            stop["position"]["offsetUtf8"]
                .as_str()
                .and_then(|offset| offset.parse::<usize>().ok())
                .unwrap_or(0)
        })
        .ok_or_else(|| std::io::Error::other("标题末停靠点不存在"))?;
    let endpoint = |stop: &Value| {
        serde_json::json!({
            "paragraphId": stop["position"]["paragraphId"],
            "offsetUtf8": stop["position"]["offsetUtf8"],
            "affinity": stop["position"]["affinity"],
            "visualAffinity": stop["visualAffinity"],
        })
    };
    runtime.set_selection_json(
        &serde_json::json!({"anchor": endpoint(first), "focus": endpoint(last)}).to_string(),
    )?;
    let selected_text: Value = serde_json::from_str(&runtime.selected_text_json()?)?;
    assert_eq!(selected_text["text"], "");
    assert_eq!(
        runtime.session.selection().focus.story,
        caret_engine::StoryId::EnvironmentTitle(section_id)
    );
    Ok(())
}

#[test]
fn structure_navigation_commands_update_interaction_snapshot_without_editing_document()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("first".to_owned())?;
    runtime.split_paragraph_json()?;
    runtime.insert_text_json("second".to_owned())?;
    let generation = runtime.session.document_generation();

    let previous: Value = serde_json::from_str(&runtime.move_structure_json("previous")?)?;
    assert_eq!(runtime.session.selection().focus.offset, "first".len());
    assert!(previous.get("caretGeometry").is_some());
    assert_eq!(runtime.session.document_generation(), generation);

    let next: Value = serde_json::from_str(&runtime.move_structure_json("next")?)?;
    assert_eq!(runtime.session.selection().focus.offset, 0);
    assert!(next.get("caretGeometry").is_some());
    assert_eq!(runtime.session.document_generation(), generation);
    Ok(())
}

#[test]
fn structure_selection_action_expands_through_the_public_runtime_entry_point()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("alpha".to_owned())?;
    runtime.split_paragraph_json()?;
    runtime.insert_text_json("beta".to_owned())?;
    runtime.move_to_visual_line_edge_json(false, false)?;

    let first: Value = serde_json::from_str(&runtime.move_structure_json("expand-selection")?)?;
    assert!(first["selectionRects"].is_array());
    assert_eq!(runtime.session.selection().anchor.offset, 0);
    assert_eq!(runtime.session.selection().focus.offset, "beta".len());
    Ok(())
}

#[test]
fn drag_hit_map_is_page_local_and_release_commits_one_selection()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("ab😀cd".to_owned())?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    assert_eq!(hit_map["pageIndex"], 0);
    assert_eq!(hit_map["documentGeneration"], "1");
    let stops = hit_map["stops"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("drag map omitted caret stops"))?;
    assert!(!stops.is_empty());
    let text = "ab😀cd";
    let mut grapheme_boundaries = text
        .grapheme_indices(true)
        .map(|(offset, _)| offset)
        .collect::<Vec<_>>();
    grapheme_boundaries.push(text.len());
    for stop in stops {
        assert_eq!(stop["pageIndex"], 0);
        let offset = stop["position"]["offsetUtf8"]
            .as_str()
            .and_then(|value| value.parse::<usize>().ok())
            .ok_or_else(|| std::io::Error::other("drag stop omitted a valid UTF-8 offset"))?;
        assert!(grapheme_boundaries.contains(&offset));
    }
    assert!(
        hit_map["segments"]
            .as_array()
            .is_some_and(|segments| !segments.is_empty())
    );
    let mut ordered = stops.to_vec();
    ordered.sort_by_key(|stop| {
        stop["position"]["offsetUtf8"]
            .as_str()
            .unwrap_or_default()
            .parse::<usize>()
            .unwrap_or(usize::MAX)
    });
    let to_endpoint = |stop: &Value| {
        serde_json::json!({
            "paragraphId": stop["position"]["paragraphId"],
            "offsetUtf8": stop["position"]["offsetUtf8"],
            "affinity": stop["position"]["affinity"],
            "visualAffinity": stop["visualAffinity"],
        })
    };
    let selection = serde_json::json!({
        "anchor": to_endpoint(&ordered[0]),
        "focus": to_endpoint(ordered.last().ok_or_else(|| std::io::Error::other("drag map has no stops"))?),
    });
    let response = runtime.set_selection_json(&selection.to_string())?;
    let snapshot: Value = serde_json::from_str(&response)?;
    assert_eq!(snapshot["documentGeneration"], "1");
    assert!(
        snapshot["selectionRects"]
            .as_array()
            .is_some_and(|rectangles| !rectangles.is_empty())
    );
    assert_eq!(runtime.session.selection().anchor.offset, 0);
    assert_eq!(runtime.session.selection().focus.offset, "ab😀cd".len());
    let selected_text: Value = serde_json::from_str(&runtime.selected_text_json()?)?;
    assert_eq!(selected_text["text"], "ab😀cd");
    Ok(())
}

#[test]
fn pointer_selection_preserves_inline_math_endpoint_order_and_supports_cross_paragraph_ranges()
-> Result<(), Box<dyn std::error::Error>> {
    let mut tree = inline_math_tree();
    tree.root.content = vec![
        symbol_content("x"),
        symbol_content("+"),
        symbol_content("y"),
    ];
    let (document, above_id, paragraph_id, _) = document_with_middle_inline_math(tree);
    let mut runtime = DocumentViewRuntime::new(document)?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"].as_array().ok_or("drag map has no stops")?;
    let tree_stops = stops
        .iter()
        .filter(|stop| stop["position"]["kind"] == "mathTree")
        .collect::<Vec<_>>();
    assert_eq!(tree_stops.len(), 4);
    assert!(tree_stops.iter().all(|stop| stop["domainId"] == "body"));
    let tree_start = tree_stops
        .iter()
        .find(|stop| stop["position"]["offsetUtf8"] == "1")
        .ok_or("first inline MathTree stop is missing")?;
    let tree_end = tree_stops
        .iter()
        .find(|stop| stop["position"]["offsetUtf8"] == "2")
        .ok_or("second inline MathTree stop is missing")?;
    let body_before = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "body"
                && stop["position"]["paragraphId"] == paragraph_id.to_string()
                && stop["position"]["offsetUtf8"] == "0"
        })
        .ok_or("body stop before the formula is missing")?;
    let body_after = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "body"
                && stop["position"]["paragraphId"] == paragraph_id.to_string()
                && stop["position"]["offsetUtf8"] == "5"
        })
        .ok_or("body stop after the formula is missing")?;
    let endpoint = |stop: &Value| {
        let mut position = stop["position"].clone();
        position["visualAffinity"] = stop["visualAffinity"].clone();
        position
    };

    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(body_before),
            "focus": endpoint(tree_start),
        })
        .to_string(),
    )?;
    let (anchor, focus) = runtime
        .session
        .structure_selection_range()
        .ok_or("body-to-math drag did not retain structure endpoints")?;
    assert!(matches!(
        anchor,
        caret_engine::DocumentRangeEndpoint::Text(_)
    ));
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::InlineMathTree { .. }
    ));
    assert_eq!(runtime.session.selected_text()?, "abx");
    let range_before_stale_hit = runtime
        .session
        .structure_selection_range()
        .map(|(anchor, focus)| (anchor.clone(), focus.clone()));
    let mut stale_body = endpoint(body_before);
    stale_body["documentGeneration"] = serde_json::json!("999999");
    let stale_result = runtime.set_selection_json(
        &serde_json::json!({
            "anchor": stale_body,
            "focus": endpoint(tree_start),
        })
        .to_string(),
    );
    assert!(stale_result.is_err());
    let range_after_stale_hit = runtime
        .session
        .structure_selection_range()
        .map(|(anchor, focus)| (anchor.clone(), focus.clone()));
    assert_eq!(range_after_stale_hit, range_before_stale_hit);

    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(tree_end),
            "focus": endpoint(body_after),
        })
        .to_string(),
    )?;
    let (anchor, focus) = runtime
        .session
        .structure_selection_range()
        .ok_or("math-to-body drag did not retain structure endpoints")?;
    assert!(matches!(
        anchor,
        caret_engine::DocumentRangeEndpoint::InlineMathTree { .. }
    ));
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::Text(_)
    ));
    assert_eq!(runtime.session.selected_text()?, "y");

    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(tree_start),
            "focus": endpoint(tree_end),
        })
        .to_string(),
    )?;
    assert_eq!(runtime.session.selected_text()?, "+");

    let body_in_previous_paragraph = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "body"
                && stop["position"]["paragraphId"] == above_id.to_string()
                && stop["position"]["offsetUtf8"] == "5"
        })
        .ok_or("body stop at the previous paragraph end is missing")?;
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(body_in_previous_paragraph),
            "focus": endpoint(tree_start),
        })
        .to_string(),
    )?;
    assert_eq!(runtime.session.selected_text()?, "\nabx");
    Ok(())
}

#[test]
fn pointer_selection_handles_nested_inline_math_sequences() -> Result<(), Box<dyn std::error::Error>>
{
    let (document, _, _) = inline_superscript_document();
    let mut runtime = DocumentViewRuntime::new(document)?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"].as_array().ok_or("drag map has no stops")?;
    let mut nested = stops
        .iter()
        .filter(|stop| {
            stop["position"]["kind"] == "mathTree"
                && !stop["position"]["treePath"]
                    .as_array()
                    .is_none_or(|path| path.is_empty())
        })
        .cloned()
        .collect::<Vec<_>>();
    nested.sort_by_key(|stop| {
        stop["position"]["offsetUtf8"]
            .as_str()
            .and_then(|offset| offset.parse::<usize>().ok())
            .unwrap_or(usize::MAX)
    });
    let start = nested
        .iter()
        .find(|stop| {
            stop["position"]["offsetUtf8"] == "0"
                && stop["position"]["treePath"][0]["operandIndex"] == 1
        })
        .ok_or("nested exponent start stop is missing")?;
    let end = nested
        .iter()
        .find(|stop| {
            stop["position"]["offsetUtf8"] == "1"
                && stop["position"]["treePath"][0]["operandIndex"] == 1
        })
        .ok_or("nested exponent end stop is missing")?;
    let endpoint = |stop: &Value| {
        let mut position = stop["position"].clone();
        position["visualAffinity"] = stop["visualAffinity"].clone();
        position
    };
    let body_before = stops
        .iter()
        .find(|stop| stop["position"]["kind"] == "body" && stop["position"]["offsetUtf8"] == "0")
        .ok_or("body stop before inline Math is missing")?;
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(body_before),
            "focus": endpoint(start),
        })
        .to_string(),
    )?;
    assert_eq!(runtime.session.selected_text()?, "x");
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(start),
            "focus": endpoint(start),
        })
        .to_string(),
    )?;
    assert!(runtime.session.math_edit().is_some());
    assert!(runtime.session.structure_selection_range().is_none());
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(start),
            "focus": endpoint(end),
        })
        .to_string(),
    )?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(runtime.session.selected_text()?, "a");
    runtime.handle_editor_key_json("backspace")?;
    assert_eq!(runtime.session.selected_text()?, "");
    runtime.undo_json()?;
    assert_eq!(runtime.session.selected_text()?, "a");
    Ok(())
}

#[test]
fn pointer_selection_crossing_inline_math_hosts_selects_their_document_range()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut document, _, paragraph_id, _) = document_with_middle_inline_math({
        let mut tree = inline_math_tree();
        tree.root.content = vec![
            symbol_content("x"),
            symbol_content("+"),
            symbol_content("y"),
        ];
        tree
    });
    let Block::Paragraph(paragraph) = std::sync::Arc::make_mut(&mut document.body[1]) else {
        return Err("middle document block should be a paragraph".into());
    };
    let second_math_id = NodeId::generate();
    let mut second_tree = inline_math_tree();
    second_tree.root.content = vec![symbol_content("z"), symbol_content("q")];
    paragraph
        .inlines
        .push(ParagraphContent::Math(caret_doc::InlineMath {
            id: second_math_id.clone(),
            math_tree: second_tree,
        }));
    let mut runtime = DocumentViewRuntime::new(document)?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"].as_array().ok_or("drag map has no stops")?;
    let math_trees = stops
        .iter()
        .filter(|stop| {
            stop["position"]["kind"] == "mathTree"
                && stop["position"]["target"]["mathId"] == second_math_id.to_string()
        })
        .collect::<Vec<_>>();
    let first_tree = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "mathTree"
                && stop["position"]["target"]["paragraphId"] == paragraph_id.to_string()
                && stop["position"]["offsetUtf8"] == "1"
        })
        .ok_or("first formula tree stop is missing")?;
    let second_tree = math_trees
        .iter()
        .find(|stop| stop["position"]["offsetUtf8"] == "1")
        .ok_or("second formula tree stop is missing")?;
    let endpoint = |stop: &Value| {
        let mut position = stop["position"].clone();
        position["visualAffinity"] = stop["visualAffinity"].clone();
        position
    };
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(first_tree),
            "focus": endpoint(second_tree),
        })
        .to_string(),
    )?;
    assert_eq!(runtime.session.selected_text()?, "+ycdz");
    Ok(())
}

#[test]
fn body_drag_into_inline_math_text_stays_in_the_shared_pointer_domain()
-> Result<(), Box<dyn std::error::Error>> {
    let mut tree = inline_math_tree();
    tree.root.content = vec![caret_doc::MathContent::Math(caret_doc::MathNode {
        id: NodeId::generate(),
        kind: caret_doc::MathNodeKind::Fraction,
        text: None,
        attributes: BTreeMap::from([("style".to_owned(), "frac".to_owned())]),
        children: vec![
            caret_doc::MathFlow {
                id: NodeId::generate(),
                content: vec![math_text_content("ab")],
            },
            caret_doc::MathFlow {
                id: NodeId::generate(),
                content: vec![math_text_content("cd")],
            },
        ],
    })];
    let (document, _, paragraph_id, _) = document_with_middle_inline_math(tree);
    let mut runtime = DocumentViewRuntime::new(document)?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"].as_array().ok_or("drag map has no stops")?;
    let body = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "body"
                && stop["position"]["paragraphId"] == paragraph_id.to_string()
                && stop["position"]["offsetUtf8"] == "0"
        })
        .ok_or("body stop is missing")?;
    let math = stops
        .iter()
        .find(|stop| stop["position"]["kind"] == "math" && stop["position"]["orderUtf8"] == "1")
        .ok_or("InlineMath text stop is missing")?;
    assert_eq!(body["domainId"], "body");
    assert_eq!(math["domainId"], "body");
    let endpoint = |stop: &Value| {
        let mut position = stop["position"].clone();
        position["visualAffinity"] = stop["visualAffinity"].clone();
        position
    };
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(body),
            "focus": endpoint(math),
        })
        .to_string(),
    )?;
    let mixed_selection = runtime.session.selected_text()?;
    assert!(mixed_selection.starts_with("ab") && mixed_selection.ends_with('a'));
    let root_tree_end = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "mathTree"
                && stop["position"]["offsetUtf8"] == "1"
                && stop["position"]["treePath"][0]["operandIndex"] == 1
        })
        .ok_or("InlineMath denominator endpoint is missing")?;
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(math),
            "focus": endpoint(root_tree_end),
        })
        .to_string(),
    )?;
    assert!(matches!(
        runtime.session.structure_selection_range(),
        Some((
            caret_engine::DocumentRangeEndpoint::InlineMathText { .. },
            caret_engine::DocumentRangeEndpoint::InlineMathTree { .. }
        ))
    ));
    let math_start = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["orderUtf8"] == "1"
                && stop["position"]["path"][1]["index"] == 0
                && stop["domainId"] == "body"
        })
        .ok_or("InlineMath text start stop is missing")?;
    let denominator_text = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["orderUtf8"] == "1"
                && stop["position"]["path"][1]["index"] == 1
        })
        .ok_or("fraction denominator text stop is missing")?;
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(math_start),
            "focus": endpoint(denominator_text),
        })
        .to_string(),
    )?;
    runtime.move_visual_caret_json(true, true)?;
    let (_, stepped_focus) = runtime
        .session
        .structure_selection_range()
        .ok_or("cross-row Shift+Right should extend the math range")?;
    assert!(matches!(
        stepped_focus,
        caret_engine::DocumentRangeEndpoint::InlineMathText { position, .. }
            if position.offset == 2
    ));
    runtime.move_visual_caret_json(false, true)?;
    let (_, restored_focus) = runtime
        .session
        .structure_selection_range()
        .ok_or("cross-row Shift+Left should restore the pointer focus")?;
    assert!(matches!(
        restored_focus,
        caret_engine::DocumentRangeEndpoint::InlineMathText { position, .. }
            if position.offset == 1
    ));
    let math_end = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["orderUtf8"] == "2"
                && stop["domainId"] == "body"
        })
        .ok_or("InlineMath text end stop is missing")?;
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(math_start),
            "focus": endpoint(math_end),
        })
        .to_string(),
    )?;
    let selected: Value = serde_json::from_str(&runtime.selected_text_json()?)?;
    assert_eq!(selected["text"], "b");
    let denominator_end = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["orderUtf8"] == "2"
                && stop["position"]["path"][1]["index"] == 1
        })
        .ok_or("denominator MathText end stop is missing")?;
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(math_start),
            "focus": endpoint(denominator_end),
        })
        .to_string(),
    )?;
    assert!(runtime.session.structure_selection_range().is_some());
    Ok(())
}

#[test]
fn body_drag_from_another_paragraph_into_inline_math_keeps_document_anchor()
-> Result<(), Box<dyn std::error::Error>> {
    let mut tree = inline_math_tree();
    tree.root.content = vec![caret_doc::MathContent::Math(caret_doc::MathNode {
        id: NodeId::generate(),
        kind: caret_doc::MathNodeKind::Group,
        text: None,
        attributes: BTreeMap::new(),
        children: vec![caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![math_text_content("ab")],
        }],
    })];
    let (document, above_id, middle_id, _) = document_with_middle_inline_math(tree);
    let mut runtime = DocumentViewRuntime::new(document)?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"].as_array().ok_or("drag map has no stops")?;
    let body = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "body"
                && stop["position"]["paragraphId"] == above_id.to_string()
                && stop["position"]["offsetUtf8"] == "0"
        })
        .ok_or("preceding paragraph body stop is missing")?;
    let math = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["orderUtf8"] == "1"
                && stop["domainId"] == "body"
        })
        .ok_or("next paragraph InlineMath stop is missing")?;
    assert_eq!(body["domainId"], "body");
    assert_eq!(math["domainId"], "body");
    let endpoint = |stop: &Value| {
        let mut position = stop["position"].clone();
        position["visualAffinity"] = stop["visualAffinity"].clone();
        position
    };
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(body),
            "focus": endpoint(math),
        })
        .to_string(),
    )?;
    let (anchor, focus) = runtime
        .session
        .structure_selection_range()
        .ok_or("cross-paragraph math drag did not install a shared range")?;
    assert!(matches!(
        anchor,
        caret_engine::DocumentRangeEndpoint::Text(position)
            if position.paragraph_id == above_id && position.offset == 0
    ));
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::InlineMathText { paragraph_id, .. }
            if paragraph_id == &middle_id
    ));
    let selected = runtime.session.selected_text()?;
    assert_eq!(selected, "above\naba");
    assert!(!selected.contains('\u{fffc}'));
    Ok(())
}

fn math_text_drag_runtime() -> Result<DocumentViewRuntime, String> {
    math_text_drag_runtime_with_text("ab")
}

fn math_text_drag_runtime_with_text(text: &str) -> Result<DocumentViewRuntime, String> {
    let math_tree = caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![caret_doc::MathContent::Text(caret_doc::TextFlow {
                runs: vec![Run {
                    text: text.to_owned(),
                    language: None,
                    props: BTreeMap::new(),
                }],
            })],
        },
    };
    let mut document = Document::blank();
    document.body.push(
        Block::Equation(caret_doc::Equation {
            id: NodeId::generate(),
            math_tree,
        })
        .into(),
    );
    DocumentViewRuntime::new(document)
}

#[test]
fn math_text_drag_order_ordinal_tracks_multibyte_utf8_offsets() -> Result<(), String> {
    let mut runtime = math_text_drag_runtime_with_text("你1234567890好")?;
    let hit_map: Value =
        serde_json::from_str(&runtime.drag_hit_map_json(0)?).map_err(|error| error.to_string())?;
    let stops = hit_map["stops"]
        .as_array()
        .ok_or_else(|| "drag map omitted stops".to_owned())?;
    let math_stops = stops
        .iter()
        .filter(|stop| stop["position"]["kind"] == "math")
        .collect::<Vec<_>>();
    assert!(math_stops.len() > 10);
    for stop in math_stops {
        let offset = stop["position"]["orderUtf8"]
            .as_str()
            .ok_or_else(|| "math offset was not serialized as a string".to_owned())?
            .parse::<u64>()
            .map_err(|error| error.to_string())?;
        assert_eq!(stop["position"]["orderOrdinal"], offset);
    }
    assert!(stops.iter().any(|stop| {
        stop["position"]["kind"] == "math" && stop["position"]["orderOrdinal"] == 3
    }));
    assert!(stops.iter().any(|stop| {
        stop["position"]["kind"] == "math"
            && stop["position"]["orderOrdinal"]
                .as_u64()
                .is_some_and(|ordinal| ordinal > 9)
    }));
    let segments = hit_map["segments"]
        .as_array()
        .ok_or_else(|| "drag map omitted segments".to_owned())?;
    let math_segments = segments
        .iter()
        .filter(|segment| segment["startPosition"]["kind"] == "math")
        .collect::<Vec<_>>();
    assert!(!math_segments.is_empty());
    for segment in math_segments {
        for position in [&segment["startPosition"], &segment["endPosition"]] {
            let offset = position["orderUtf8"]
                .as_str()
                .ok_or_else(|| "math segment offset was not a string".to_owned())?
                .parse::<u64>()
                .map_err(|error| error.to_string())?;
            assert_eq!(position["orderOrdinal"], offset);
        }
    }
    Ok(())
}

#[test]
fn math_text_drag_reuses_the_shared_hit_map_and_replaces_the_selected_grapheme()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = math_text_drag_runtime()?;
    runtime.insert_text_json("q".to_owned())?;
    runtime.layout_snapshot_json()?;
    let session_id = runtime.session.session_id().clone();
    let generation = runtime.document_generation();
    assert!(generation > 0);
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("drag map omitted stops"))?;
    let anchor = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["orderUtf8"] == "0"
                && stop["visualAffinity"] == "downstream"
        })
        .ok_or_else(|| std::io::Error::other("math start stop is missing"))?;
    let focus = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["orderUtf8"] == "1"
                && stop["visualAffinity"] == "downstream"
                && stop["domainId"] == anchor["domainId"]
        })
        .ok_or_else(|| std::io::Error::other("math focus stop is missing"))?;
    let math_segment = hit_map["segments"]
        .as_array()
        .and_then(|segments| {
            segments
                .iter()
                .find(|segment| segment["domainId"] == anchor["domainId"])
        })
        .ok_or_else(|| std::io::Error::other("math drag segment is missing"))?;
    assert_eq!(math_segment["startPosition"]["kind"], "math");
    assert!(math_segment["endPosition"]["orderUtf8"].is_string());
    assert_eq!(anchor["position"]["orderOrdinal"], 0);
    assert_eq!(focus["position"]["orderOrdinal"], 1);
    assert_eq!(math_segment["startPosition"]["orderOrdinal"], 0);
    assert_eq!(math_segment["endPosition"]["orderOrdinal"], 1);
    let selection = serde_json::json!({
        "anchor": anchor["position"],
        "focus": focus["position"],
    });
    let snapshot: Value =
        serde_json::from_str(&runtime.set_selection_json(&selection.to_string())?)?;
    assert_eq!(runtime.session.session_id(), &session_id);
    assert_eq!(runtime.document_generation(), generation);
    assert!(
        snapshot["selectionRects"]
            .as_array()
            .is_some_and(|rectangles| !rectangles.is_empty())
    );
    let copied: Value = serde_json::from_str(&runtime.selected_text_json()?)?;
    assert_eq!(copied["text"], "a");
    runtime.insert_text_json("Z".to_owned())?;
    let context = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("math drag lost formula focus"))?;
    assert_eq!(context.surrounding_text, "Zb");
    Ok(())
}

#[test]
fn stale_math_drag_stops_do_not_change_the_session() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = math_text_drag_runtime()?;
    runtime.layout_snapshot_json()?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stop = hit_map["stops"]
        .as_array()
        .and_then(|stops| stops.iter().find(|stop| stop["position"]["kind"] == "math"))
        .ok_or_else(|| std::io::Error::other("math drag stop is missing"))?
        .clone();
    runtime.insert_text_json("body".to_owned())?;
    let before = runtime.session.document().clone();
    let generation = runtime.document_generation();
    let selection = serde_json::json!({
        "anchor": stop["position"],
        "focus": stop["position"],
    });
    assert_eq!(
        runtime
            .set_selection_json(&selection.to_string())
            .err()
            .as_deref(),
        Some("selection.stale_math_hit")
    );
    assert_eq!(runtime.document_generation(), generation);
    assert_eq!(runtime.session.document(), &before);
    assert!(runtime.session.math_text_input_context().is_none());
    Ok(())
}

#[test]
fn math_drag_stops_from_a_reopened_session_are_rejected() -> Result<(), Box<dyn std::error::Error>>
{
    let mut original = math_text_drag_runtime()?;
    original.layout_snapshot_json()?;
    let map: Value = serde_json::from_str(&original.drag_hit_map_json(0)?)?;
    let math_stops = map["stops"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("drag map omitted stops"))?
        .iter()
        .filter(|stop| stop["position"]["kind"] == "math")
        .collect::<Vec<_>>();
    let selection = serde_json::json!({
        "anchor": math_stops[0]["position"],
        "focus": math_stops[1]["position"],
    });
    let mut reopened = DocumentViewRuntime::new(original.session.document().clone())?;
    reopened.layout_snapshot_json()?;
    let before = reopened.session.document().clone();
    let result = reopened.set_selection_json(&selection.to_string());
    assert!(matches!(result, Err(error) if error == "selection.stale_math_hit"));
    assert_eq!(reopened.session.document(), &before);
    assert!(reopened.session.math_text_input_context().is_none());
    Ok(())
}

#[test]
fn math_drag_cancels_body_preedit_and_moves_focus_atomically()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = math_text_drag_runtime()?;
    runtime.input_method_event_json("候補".to_owned(), String::new(), 0, 0, 2)?;
    assert!(runtime.composition_id.is_some());
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("drag map omitted stops"))?;
    let math_stops = stops
        .iter()
        .filter(|stop| stop["position"]["kind"] == "math")
        .collect::<Vec<_>>();
    let selection = serde_json::json!({
        "anchor": math_stops[0]["position"],
        "focus": math_stops[1]["position"],
    });
    let generation = runtime.document_generation();
    runtime.set_selection_json(&selection.to_string())?;
    assert!(runtime.composition_id.is_none());
    assert_eq!(runtime.document_generation(), generation);
    assert_eq!(
        runtime
            .session
            .math_text_input_context()
            .map(|context| context.surrounding_text),
        Some("ab".to_owned())
    );
    Ok(())
}

#[test]
fn zero_length_math_drag_enters_formula_text_without_changing_generation()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = math_text_drag_runtime()?;
    runtime.layout_snapshot_json()?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stop = hit_map["stops"]
        .as_array()
        .and_then(|stops| stops.iter().find(|stop| stop["position"]["kind"] == "math"))
        .ok_or_else(|| std::io::Error::other("math drag stop is missing"))?;
    let position = stop["position"].clone();
    let generation = runtime.document_generation();
    runtime.set_selection_json(
        &serde_json::json!({ "anchor": position, "focus": position }).to_string(),
    )?;
    assert!(runtime.session.math_text_input_context().is_some());
    assert_eq!(runtime.document_generation(), generation);
    Ok(())
}

#[test]
fn math_drag_during_math_preedit_rehits_original_text_positions()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = math_text_drag_runtime()?;
    runtime.layout_snapshot_json()?;
    let initial_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let initial_stop = initial_map["stops"]
        .as_array()
        .and_then(|stops| {
            stops.iter().find(|stop| {
                stop["position"]["kind"] == "math" && stop["position"]["orderUtf8"] == "1"
            })
        })
        .ok_or_else(|| std::io::Error::other("middle math drag stop is missing"))?;
    let position = initial_stop["position"].clone();
    runtime.set_selection_json(
        &serde_json::json!({ "anchor": position, "focus": position }).to_string(),
    )?;
    runtime.input_method_event_json("X".to_owned(), String::new(), 0, 0, 1)?;
    assert!(runtime.composition_id.is_some());
    let preview_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let math_stops = preview_map["stops"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("preview drag map omitted stops"))?
        .iter()
        .filter(|stop| stop["position"]["kind"] == "math")
        .collect::<Vec<_>>();
    let first = math_stops
        .iter()
        .find(|stop| stop["position"]["orderUtf8"] == "0")
        .ok_or_else(|| std::io::Error::other("preview start stop is missing"))?;
    let last = math_stops
        .iter()
        .max_by_key(|stop| {
            stop["position"]["orderUtf8"]
                .as_str()
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0)
        })
        .ok_or_else(|| std::io::Error::other("preview end stop is missing"))?;
    let mut selection = serde_json::json!({
        "anchor": first["position"],
        "focus": last["position"],
    });
    // Preedit 文本可能将整块公式推到相邻页；原文重命中按 MathPath 和页面几何定位。
    selection["anchor"]["pageIndex"] =
        serde_json::json!(first["position"]["pageIndex"].as_u64().unwrap_or(0) + 1);
    selection["focus"]["pageIndex"] =
        serde_json::json!(last["position"]["pageIndex"].as_u64().unwrap_or(0) + 1);
    runtime.set_selection_json(&selection.to_string())?;
    assert!(runtime.composition_id.is_none());
    assert_eq!(
        runtime
            .session
            .math_text_input_context()
            .map(|context| context.surrounding_text),
        Some("ab".to_owned())
    );
    let selected: Value = serde_json::from_str(&runtime.selected_text_json()?)?;
    assert_eq!(selected["text"], "ab");
    Ok(())
}

#[test]
fn cross_paragraph_cjk_drag_stops_commit_a_valid_selection()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    let Block::Paragraph(first) = std::sync::Arc::make_mut(&mut document.body[0]) else {
        unreachable!();
    };
    first.inlines = vec![text_flow(Run {
        text: "你好".to_owned(),
        language: Some("zh".to_owned()),
        props: Default::default(),
    })];
    let mut second = first.clone();
    second.id = caret_doc::NodeId::generate();
    second.inlines = vec![text_flow(Run {
        text: "世界".to_owned(),
        language: Some("zh".to_owned()),
        props: Default::default(),
    })];
    document.body.push(Block::Paragraph(second).into());
    let mut runtime = DocumentViewRuntime::new(document)?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("drag map omitted caret stops"))?;
    let first_stop = stops
        .iter()
        .filter(|stop| stop["position"]["paragraphIndex"] == 0)
        .min_by_key(|stop| {
            stop["position"]["offsetUtf8"]
                .as_str()
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(usize::MAX)
        })
        .ok_or_else(|| std::io::Error::other("first paragraph has no stop"))?;
    let last_stop = stops
        .iter()
        .filter(|stop| stop["position"]["paragraphIndex"] == 1)
        .max_by_key(|stop| {
            stop["position"]["offsetUtf8"]
                .as_str()
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0)
        })
        .ok_or_else(|| std::io::Error::other("second paragraph has no stop"))?;
    let endpoint = |stop: &Value| {
        serde_json::json!({
            "paragraphId": stop["position"]["paragraphId"],
            "offsetUtf8": stop["position"]["offsetUtf8"],
            "affinity": stop["position"]["affinity"],
            "visualAffinity": stop["visualAffinity"],
        })
    };
    let result = runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(first_stop),
            "focus": endpoint(last_stop),
        })
        .to_string(),
    )?;
    let snapshot: Value = serde_json::from_str(&result)?;
    assert_eq!(runtime.session.selection().anchor.offset, 0);
    assert_eq!(runtime.session.selection().focus.offset, "世界".len());
    assert!(
        snapshot["selectionRects"]
            .as_array()
            .is_some_and(|rects| rects.len() >= 2)
    );
    runtime.delete_backward_json()?;
    assert_eq!(runtime.session.document().body.len(), 1);
    Ok(())
}

#[test]
fn page_click_updates_the_rust_session_selection() -> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    if let Some(Block::Paragraph(paragraph)) =
        document.body.first_mut().map(std::sync::Arc::make_mut)
    {
        paragraph.inlines.push(text_flow(Run {
            text: "a".to_owned(),
            language: None,
            props: Default::default(),
        }));
    } else {
        panic!("blank document should start with a paragraph");
    }
    let mut runtime = DocumentViewRuntime::new(document)?;

    let result = runtime.place_caret_at_page_json(0, 550.0, 73.0)?;
    let hit: Value = serde_json::from_str(&result)?;
    assert_eq!(hit["position"]["offsetUtf8"], "1");
    assert_eq!(runtime.session.selection().anchor.offset, 1);
    assert_eq!(runtime.session.selection().focus.offset, 1);
    assert_eq!(
        runtime.session.selection_visual_affinity(),
        caret_engine::VisualAffinity::Upstream
    );
    assert_eq!(runtime.session.document_generation(), 0);

    assert_eq!(runtime.place_caret_at_page_json(-1, 550.0, 73.0)?, "null");
    assert_eq!(runtime.session.selection().focus.offset, 1);

    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": {
                "paragraphId": runtime.session.selection().focus.paragraph_id.to_string(),
                "offsetUtf8": "0",
                "affinity": "downstream",
                "visualAffinity": "downstream"
            },
            "focus": {
                "paragraphId": runtime.session.selection().focus.paragraph_id.to_string(),
                "offsetUtf8": "1",
                "affinity": "upstream",
                "visualAffinity": "upstream"
            }
        })
        .to_string(),
    )?;
    assert_ne!(
        runtime.session.selection().anchor,
        runtime.session.selection().focus
    );
    runtime.clear_selection_json()?;
    assert_eq!(
        runtime.session.selection().anchor,
        runtime.session.selection().focus
    );
    assert_eq!(runtime.session.selection().focus.offset, 1);
    Ok(())
}

#[test]
fn current_structure_exposes_heading_kind_and_level() -> Result<(), Box<dyn std::error::Error>> {
    let mut document = caret_doc::Document::blank();
    let Block::Paragraph(paragraph) = std::sync::Arc::make_mut(&mut document.body[0]) else {
        return Err("blank document must contain a paragraph".into());
    };
    paragraph
        .props
        .insert("outlineLevel".into(), serde_json::json!(2));
    let session = caret_engine::Session::new(document)?;
    let state = super::super::snapshot::current_structure_state(&session);
    assert_eq!(state[0]["kind"], "heading");
    assert_eq!(state[0]["level"], 2);
    assert!(state[0].get("label").is_none());
    Ok(())
}

fn paragraph_with_inline_math(
    before: &str,
    math_tree: caret_doc::MathTree,
    after: &str,
) -> (Paragraph, NodeId) {
    let mut paragraph = paragraph_with_text(before);
    let math_id = NodeId::generate();
    paragraph
        .inlines
        .push(ParagraphContent::Math(caret_doc::InlineMath {
            id: math_id.clone(),
            math_tree,
        }));
    paragraph.inlines.push(text_flow(Run {
        text: after.to_owned(),
        language: None,
        props: BTreeMap::new(),
    }));
    (paragraph, math_id)
}

fn document_with_middle_inline_math(
    math_tree: caret_doc::MathTree,
) -> (Document, NodeId, NodeId, NodeId) {
    let above = paragraph_with_text("above");
    let above_id = above.id.clone();
    let (middle, _) = paragraph_with_inline_math("ab", math_tree, "cd");
    let middle_id = middle.id.clone();
    let below = paragraph_with_text("below");
    let below_id = below.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(above).into(),
        Block::Paragraph(middle).into(),
        Block::Paragraph(below).into(),
    ];
    (document, above_id, middle_id, below_id)
}

fn inline_fraction_tree() -> caret_doc::MathTree {
    caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![caret_doc::MathContent::Math(caret_doc::MathNode {
                id: NodeId::generate(),
                kind: caret_doc::MathNodeKind::Fraction,
                text: None,
                attributes: BTreeMap::from([("style".to_owned(), "frac".to_owned())]),
                children: vec![symbol_flow("a"), symbol_flow("b")],
            })],
        },
    }
}

fn enter_inline_math_tree(
    runtime: &mut DocumentViewRuntime,
    paragraph_id: &NodeId,
    offset: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    set_body_caret(runtime, paragraph_id.clone(), offset)?;
    runtime.session.run(caret_engine::Command::EnterMath(
        caret_engine::Direction::Forward,
    ))?;
    assert!(
        runtime.session.math_tree_input_context().is_some(),
        "inline formula should enter MathTree focus"
    );
    Ok(())
}

fn enter_inline_math_text_island(
    runtime: &mut DocumentViewRuntime,
) -> Result<(), Box<dyn std::error::Error>> {
    runtime
        .session
        .run(caret_engine::Command::InsertInlineMath(
            r"\frac{1}{\text{ab}}".to_owned(),
        ))?;
    runtime.session.run(caret_engine::Command::EnterMath(
        caret_engine::Direction::Backward,
    ))?;
    for _ in 0..16 {
        if runtime.session.math_text_input_context().is_some() {
            return Ok(());
        }
        runtime.session.run(caret_engine::Command::MoveCaret(
            caret_engine::Direction::Backward,
        ))?;
    }
    Err("inline math text island focus was not reached".into())
}

#[test]
fn inline_math_vertical_navigation_exits_and_moves_to_adjacent_visual_line()
-> Result<(), Box<dyn std::error::Error>> {
    for (line_delta, target_is_above) in [(-1isize, true), (1, false)] {
        let (document, above_id, middle_id, below_id) =
            document_with_middle_inline_math(inline_math_tree());
        let mut runtime = DocumentViewRuntime::new(document)?;
        runtime.layout_snapshot_json()?;
        enter_inline_math_tree(&mut runtime, &middle_id, 2)?;

        runtime.move_vertical_caret_json(line_delta, false)?;

        assert!(
            runtime.session.math_edit().is_none(),
            "Up/Down from InlineMath must leave the formula editor"
        );
        assert!(!runtime.session.has_structure_selection());
        let expected = if target_is_above {
            &above_id
        } else {
            &below_id
        };
        assert_eq!(
            &runtime.session.selection().focus.paragraph_id,
            expected,
            "one key press should reach the adjacent visual line"
        );
        assert_ne!(
            runtime.session.selection().focus.paragraph_id,
            middle_id,
            "focus should leave the formula paragraph"
        );
    }
    Ok(())
}

#[test]
fn inline_math_shift_vertical_navigation_extends_document_selection()
-> Result<(), Box<dyn std::error::Error>> {
    for (line_delta, anchor_offset, anchor_affinity) in [
        (-1isize, 2usize, caret_engine::Affinity::Downstream),
        (1, 5, caret_engine::Affinity::Upstream),
    ] {
        let (document, _above_id, middle_id, _below_id) =
            document_with_middle_inline_math(inline_math_tree());
        let mut runtime = DocumentViewRuntime::new(document)?;
        runtime.layout_snapshot_json()?;
        enter_inline_math_tree(&mut runtime, &middle_id, 2)?;

        runtime.move_vertical_caret_json(line_delta, true)?;

        assert!(runtime.session.math_edit().is_none());
        assert!(!runtime.session.has_structure_selection());
        let selection = runtime.session.selection().clone();
        assert_ne!(
            selection.anchor, selection.focus,
            "Shift+vertical must extend the document selection instead of being swallowed"
        );
        assert_eq!(selection.anchor.paragraph_id, middle_id);
        assert_eq!(selection.anchor.offset, anchor_offset);
        assert_eq!(selection.anchor.affinity, anchor_affinity);
    }
    Ok(())
}

#[test]
fn shift_down_stops_at_equation_after_inline_math_range_before_continuing()
-> Result<(), Box<dyn std::error::Error>> {
    let math_id = NodeId::generate();
    let mut paragraph = paragraph_with_text("a");
    paragraph
        .inlines
        .push(ParagraphContent::Math(caret_doc::InlineMath {
            id: math_id.clone(),
            math_tree: inline_math_tree(),
        }));
    let paragraph_id = paragraph.id.clone();
    let (equation, equation_id) = formula_block(false);
    let after = paragraph_with_text("after");
    let after_id = after.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph).into(),
        equation.into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let math_anchor = caret_engine::DocumentRangeEndpoint::InlineMathTree {
        paragraph_id: paragraph_id.clone(),
        position: caret_engine::MathTreePosition {
            host: caret_engine::MathPositionHost::InlineMath { owner_id: math_id },
            path: caret_engine::MathSequencePath::root(),
            offset: 0,
            affinity: caret_engine::MathPositionAffinity::Downstream,
        },
        entry_direction: caret_engine::Direction::Forward,
        entry_math_forward: true,
    };
    runtime.session.set_pointer_inline_math_selection(
        caret_engine::StructureSelection {
            anchor: math_anchor.clone(),
            focus: caret_engine::DocumentRangeEndpoint::Text(caret_engine::Pos {
                story: caret_engine::StoryId::Body,
                paragraph_id,
                offset: "a\u{fffc}".len(),
                affinity: caret_engine::Affinity::Upstream,
            }),
        },
        caret_engine::VisualAffinity::Upstream,
        caret_engine::VisualAffinity::Downstream,
    )?;

    runtime.move_vertical_caret_json(1, true)?;
    assert!(matches!(
        runtime.session.structure_selection_range(),
        Some((_, caret_engine::DocumentRangeEndpoint::BlockEdge {
            block_id,
            side: caret_engine::Direction::Forward
        })) if block_id == &equation_id
    ));
    assert_eq!(
        runtime
            .session
            .structure_selection_range()
            .map(|(anchor, _)| anchor),
        Some(&math_anchor)
    );
    runtime.move_vertical_caret_json(1, true)?;
    assert!(matches!(
        runtime.session.structure_selection_range(),
        Some((_, caret_engine::DocumentRangeEndpoint::Text(position)))
            if position.paragraph_id == after_id
    ));
    assert_eq!(
        runtime
            .session
            .structure_selection_range()
            .map(|(anchor, _)| anchor),
        Some(&math_anchor)
    );
    Ok(())
}

#[test]
fn inline_math_fraction_vertical_navigation_moves_inside_then_exits()
-> Result<(), Box<dyn std::error::Error>> {
    let (document, _above_id, middle_id, below_id) =
        document_with_middle_inline_math(inline_fraction_tree());
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    enter_inline_math_tree(&mut runtime, &middle_id, 2)?;

    // 第一次 Down 仍使用公式内部垂直候选，进入分母。
    runtime.move_vertical_caret_json(1, false)?;
    let (target, position) = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("fraction Down should stay in MathTree"))?;
    assert!(matches!(
        target,
        caret_engine::MathEditTarget::Inline { .. }
    ));
    assert!(
        matches!(
            position.path.steps().last(),
            Some(caret_engine::MathSequenceStep::Operand {
                operand_index: 1,
                ..
            })
        ),
        "first Down should focus the denominator operand: {position:?}"
    );

    // 第二次 Down 到达公式底边，退出并继续到下一段落视觉行。
    runtime.move_vertical_caret_json(1, false)?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        below_id,
        "second Down should leave the fraction and reach the next paragraph"
    );
    Ok(())
}

#[test]
fn inline_math_text_island_vertical_edge_exits_at_the_document_edge()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.layout_snapshot_json()?;
    enter_inline_math_text_island(&mut runtime)?;

    // 文档只有这一行：分母文本岛底边没有更下方的候选，按键仍应退出公式编辑。
    runtime.move_vertical_caret_json(1, false)?;

    assert!(runtime.session.math_edit().is_none());
    assert!(!runtime.session.has_structure_selection());
    assert_eq!(runtime.session.selection().focus.offset, 3);
    assert_eq!(
        runtime.session.selection().focus.affinity,
        caret_engine::Affinity::Upstream
    );
    Ok(())
}

#[test]
fn inline_math_vertical_navigation_at_document_edges_only_exits_the_formula()
-> Result<(), Box<dyn std::error::Error>> {
    for (line_delta, expected_offset, expected_affinity) in [
        (-1isize, 2usize, caret_engine::Affinity::Downstream),
        (1, 5, caret_engine::Affinity::Upstream),
    ] {
        let (middle, _) = paragraph_with_inline_math("ab", inline_math_tree(), "cd");
        let middle_id = middle.id.clone();
        let mut document = Document::blank();
        document.body = vec![Block::Paragraph(middle).into()];
        let mut runtime = DocumentViewRuntime::new(document)?;
        runtime.layout_snapshot_json()?;
        enter_inline_math_tree(&mut runtime, &middle_id, 2)?;

        runtime.move_vertical_caret_json(line_delta, false)?;

        assert!(runtime.session.math_edit().is_none());
        assert_eq!(runtime.session.selection().focus.offset, expected_offset);
        assert_eq!(
            runtime.session.selection().focus.affinity,
            expected_affinity
        );
        assert!(!runtime.session.has_structure_selection());
    }
    Ok(())
}

#[test]
fn command_query_vertical_navigation_does_not_leave_inline_math()
-> Result<(), Box<dyn std::error::Error>> {
    let (document, _above_id, middle_id, _below_id) =
        document_with_middle_inline_math(inline_math_tree());
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    enter_inline_math_tree(&mut runtime, &middle_id, 2)?;
    runtime
        .session
        .run(caret_engine::Command::BeginCommandLine)?;
    runtime
        .session
        .run(caret_engine::Command::TypeCommandLine("abc".to_owned()))?;

    runtime.move_vertical_caret_json(-1, false)?;

    assert!(
        runtime.session.command_line().is_some(),
        "command query keeps priority over formula exit"
    );
    assert!(runtime.session.math_edit().is_some());
    Ok(())
}

#[test]
fn ime_composition_vertical_navigation_does_not_leave_inline_math()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.layout_snapshot_json()?;
    enter_inline_math_text_island(&mut runtime)?;
    runtime
        .session
        .run(caret_engine::Command::UpdateComposition {
            id: 902,
            preedit: "中".to_owned(),
        })?;
    let document_before = runtime.session.document().clone();

    runtime.move_vertical_caret_json(-1, false)?;

    assert!(runtime.session.math_edit().is_some());
    assert_eq!(runtime.session.document(), &document_before);
    assert!(runtime.session.composition_preview_with_range(0).is_ok());
    Ok(())
}

#[test]
fn empty_inline_math_vertical_navigation_exits_the_formula()
-> Result<(), Box<dyn std::error::Error>> {
    for (line_delta, expected_offset, expected_affinity) in [
        (-1isize, 0usize, caret_engine::Affinity::Downstream),
        (1, 3, caret_engine::Affinity::Upstream),
    ] {
        let mut runtime = DocumentViewRuntime::new_blank()?;
        runtime
            .session
            .run(caret_engine::Command::InsertInlineMath(String::new()))?;
        runtime.layout_snapshot_json()?;
        runtime.session.run(caret_engine::Command::EnterMath(
            caret_engine::Direction::Backward,
        ))?;
        assert!(runtime.session.math_tree_input_context().is_some());

        runtime.move_vertical_caret_json(line_delta, false)?;

        assert!(runtime.session.math_edit().is_none());
        assert_eq!(runtime.session.selection().focus.offset, expected_offset);
        assert_eq!(
            runtime.session.selection().focus.affinity,
            expected_affinity
        );
    }
    Ok(())
}

/// 页面矩形边界 `(x0, y0, x1, y1)`。
type RectangleBounds = (f64, f64, f64, f64);

/// 返回段落逻辑文本中 InlineMath 的 U+FFFC 槽位选区几何，供边界选区断言。
fn inline_math_slot_geometry(
    runtime: &mut DocumentViewRuntime,
    paragraph_id: &NodeId,
    math_offset: usize,
) -> Result<Vec<RectangleBounds>, Box<dyn std::error::Error>> {
    let selection = caret_engine::Selection {
        anchor: caret_engine::Pos {
            story: caret_engine::StoryId::Body,
            paragraph_id: paragraph_id.clone(),
            offset: math_offset,
            affinity: caret_engine::Affinity::Upstream,
        },
        focus: caret_engine::Pos {
            story: caret_engine::StoryId::Body,
            paragraph_id: paragraph_id.clone(),
            offset: math_offset + "\u{fffc}".len(),
            affinity: caret_engine::Affinity::Downstream,
        },
    };
    Ok(runtime
        .current_snapshot()?
        .selection_geometry(&selection)
        .unwrap_or_default()
        .into_iter()
        .map(|rectangle| {
            (
                rectangle.x0_pt,
                rectangle.y0_pt,
                rectangle.x1_pt,
                rectangle.y1_pt,
            )
        })
        .collect())
}

fn rectangle_bounds(value: &Value) -> Vec<RectangleBounds> {
    value
        .as_array()
        .map(|rectangles| {
            rectangles
                .iter()
                .map(|rectangle| {
                    (
                        rectangle["x0Pt"].as_f64().unwrap_or(-1.0),
                        rectangle["y0Pt"].as_f64().unwrap_or(-1.0),
                        rectangle["x1Pt"].as_f64().unwrap_or(-1.0),
                        rectangle["y1Pt"].as_f64().unwrap_or(-1.0),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn inline_environment_highlight_excludes_adjacent_inline_math()
-> Result<(), Box<dyn std::error::Error>> {
    let mut paragraph = Paragraph::empty(NodeId::generate());
    let paragraph_id = paragraph.id.clone();
    paragraph
        .inlines
        .push(ParagraphContent::Math(caret_doc::InlineMath {
            id: NodeId::generate(),
            math_tree: inline_math_tree(),
        }));
    paragraph
        .inlines
        .push(ParagraphContent::Environment(InlineEnvironment {
            id: NodeId::generate(),
            kind: InlineEnvironmentKind::Bold,
            definition_id: None,
            props: BTreeMap::new(),
            children: vec![text_flow(Run {
                text: "ab".to_owned(),
                language: None,
                props: BTreeMap::new(),
            })],
        }));
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, paragraph_id.clone(), 4)?;

    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let highlight = rectangle_bounds(&interaction["inlineEnvironmentHighlightRects"]);
    assert!(!highlight.is_empty(), "活动 Bold 应发布粉色高亮");
    let slot = inline_math_slot_geometry(&mut runtime, &paragraph_id, 0)?;
    assert!(!slot.is_empty(), "InlineMath 槽位应有选区几何");
    for (x0, _, x1, _) in &highlight {
        assert!(x1 > x0);
        assert!(
            *x0 >= slot[0].2 - 1e-9,
            "InlineEnvironment 高亮不能覆盖相邻 InlineMath：highlight x0={x0}，math 右缘={}",
            slot[0].2
        );
    }
    let full: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    assert_eq!(
        full["inlineEnvironmentHighlightRects"],
        interaction["inlineEnvironmentHighlightRects"]
    );
    Ok(())
}

#[test]
fn text_selection_after_inline_math_excludes_the_math_box() -> Result<(), Box<dyn std::error::Error>>
{
    let mut paragraph = Paragraph::empty(NodeId::generate());
    let paragraph_id = paragraph.id.clone();
    paragraph
        .inlines
        .push(ParagraphContent::Math(caret_doc::InlineMath {
            id: NodeId::generate(),
            math_tree: inline_math_tree(),
        }));
    paragraph.inlines.push(text_flow(Run {
        text: "ab".to_owned(),
        language: None,
        props: BTreeMap::new(),
    }));
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let anchor = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id: paragraph_id.clone(),
        offset: 3,
        affinity: caret_engine::Affinity::Downstream,
    };
    let focus = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id: paragraph_id.clone(),
        offset: 5,
        affinity: caret_engine::Affinity::Upstream,
    };
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            caret_engine::Selection { anchor, focus },
        )))?;

    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let rectangles = rectangle_bounds(&interaction["selectionRects"]);
    assert!(!rectangles.is_empty(), "公式后文本选区应发布矩形");
    let slot = inline_math_slot_geometry(&mut runtime, &paragraph_id, 0)?;
    assert!(!slot.is_empty(), "InlineMath 槽位应有选区几何");
    for (x0, _, x1, _) in &rectangles {
        assert!(x1 > x0);
        assert!(
            *x0 >= slot[0].2 - 1e-9,
            "普通选区不能覆盖未选中的 InlineMath：rect x0={x0}，math 右缘={}",
            slot[0].2
        );
    }
    Ok(())
}

/// 构造 `p / Equation / Align / q` 文档：连续两个显示公式块夹在段落之间。
fn consecutive_math_blocks_document() -> (Document, NodeId, NodeId, NodeId, NodeId) {
    let before = paragraph_with_text("p");
    let before_id = before.id.clone();
    let (first, first_id) = formula_block(false);
    let (second, second_id) = formula_block(true);
    let after = paragraph_with_text("q");
    let after_id = after.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        first.into(),
        second.into(),
        Block::Paragraph(after).into(),
    ];
    (document, before_id, first_id, second_id, after_id)
}

#[test]
fn arrow_keys_enter_consecutive_display_math_blocks_one_at_a_time()
-> Result<(), Box<dyn std::error::Error>> {
    let (document, before_id, first_id, second_id, after_id) = consecutive_math_blocks_document();
    let reverse_document = document.clone();
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, before_id.clone(), 1)?;

    // 第一次 Right 只在第一块外侧停靠，不跨过连续公式链。
    runtime.move_visual_caret_json(true, false)?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((first_id.clone(), caret_engine::Direction::Backward))
    );
    // 第二次 Right 进入第一个 Equation。
    runtime.move_visual_caret_json(true, false)?;
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { block_id, align: false })
            if block_id == &first_id
    ));
    // 继续 Right：文本末尾 → 第一块外侧 → 进入第二个 Align（一次一个块）。
    runtime.move_visual_caret_json(true, false)?;
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((first_id, caret_engine::Direction::Forward))
    );
    runtime.move_visual_caret_json(true, false)?;
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { block_id, align: true })
            if block_id == &second_id
    ));

    // 反向对称：从后段起点 Left，先停在最后一块外侧，再进入。
    let mut runtime = DocumentViewRuntime::new(reverse_document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, after_id.clone(), 0)?;
    runtime.move_visual_caret_json(false, false)?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((second_id.clone(), caret_engine::Direction::Forward))
    );
    runtime.move_visual_caret_json(false, false)?;
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { block_id, align: true })
            if block_id == &second_id
    ));
    Ok(())
}

#[test]
fn shift_arrows_include_consecutive_display_math_blocks_one_at_a_time()
-> Result<(), Box<dyn std::error::Error>> {
    let (document, before_id, first_id, second_id, after_id) = consecutive_math_blocks_document();
    let reverse_document = document.clone();
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, before_id.clone(), 1)?;

    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&first_id)
    );
    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        &[first_id.clone(), second_id.clone()]
    );
    let (_, focus) = runtime
        .session
        .structure_selection_range()
        .ok_or_else(|| "structural range should exist".to_owned())?;
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::BlockEdge {
            block_id,
            side: caret_engine::Direction::Forward,
        } if block_id == &second_id
    ));
    // 第三次 Shift+Right 越过公式链进入后段文本起点。
    runtime.move_visual_caret_json(true, true)?;
    let (_, focus) = runtime
        .session
        .structure_selection_range()
        .ok_or_else(|| "structural range should exist".to_owned())?;
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::Text(position)
            if position.paragraph_id == after_id && position.offset == 0
    ));
    assert!(runtime.session.block_boundary_exit().is_none());

    // 反向对称：Shift+Left 从后段起点逐个纳入公式块。
    let mut runtime = DocumentViewRuntime::new(reverse_document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, after_id.clone(), 0)?;
    runtime.move_visual_caret_json(false, true)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&second_id)
    );
    runtime.move_visual_caret_json(false, true)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        &[first_id.clone(), second_id.clone()]
    );
    runtime.move_visual_caret_json(false, true)?;
    let (_, focus) = runtime
        .session
        .structure_selection_range()
        .ok_or_else(|| "structural range should exist".to_owned())?;
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::Text(position)
            if position.paragraph_id == before_id && position.offset == 1
    ));
    Ok(())
}

fn section_environment_ids(block: &Block) -> (NodeId, NodeId, NodeId) {
    let Block::Environment(environment) = block else {
        panic!("expected environment block");
    };
    let title = environment
        .title
        .as_ref()
        .unwrap_or_else(|| panic!("expected environment title"));
    let Block::Paragraph(body) = &**environment
        .children
        .first()
        .unwrap_or_else(|| panic!("expected environment body paragraph"))
    else {
        panic!("expected environment body paragraph");
    };
    (environment.id.clone(), title.id.clone(), body.id.clone())
}

#[test]
fn horizontal_navigation_steps_through_equation_before_section()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("p");
    let before_id = before.id.clone();
    let (equation, equation_id) = formula_block(false);
    let environment = section("s", "body");
    let (environment_id, title_id, _body_id) = section_environment_ids(&environment);
    let after = paragraph_with_text("q");
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        equation.into(),
        environment.into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, before_id, 1)?;

    // 第一次 Right 只能停在公式外前，不能跳过公式直接进入后面的环境标题。
    runtime.move_visual_caret_json(true, false)?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((equation_id.clone(), caret_engine::Direction::Backward))
    );
    assert_ne!(runtime.session.selection().focus.paragraph_id, title_id);

    // 第二次 Right 进入公式，随后逐个单元离开公式并在下次按键进入环境标题。
    runtime.move_visual_caret_json(true, false)?;
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { block_id, .. })
            if block_id == &equation_id
    ));
    for _ in 0..6 {
        if runtime.session.math_edit().is_none() {
            break;
        }
        runtime.move_visual_caret_json(true, false)?;
    }
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((equation_id.clone(), caret_engine::Direction::Forward))
    );
    runtime.move_visual_caret_json(true, false)?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(runtime.session.selection().focus.paragraph_id, title_id);
    assert_eq!(runtime.session.selected_block_environments(), &[]);
    assert!(runtime.session.selected_atomic_blocks().is_empty());

    // 反向：从环境内部退出后，先进入公式外后再继续向左，不跳过公式。
    let mut runtime = DocumentViewRuntime::new({
        let mut document = Document::blank();
        document.body = vec![
            Block::Paragraph(paragraph_with_text("p")).into(),
            section("s", "body").into(),
            formula_block(false).0.into(),
            Block::Paragraph(paragraph_with_text("q")).into(),
        ];
        document
    })?;
    runtime.layout_snapshot_json()?;
    let q_id = match &*runtime.document().body[3] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    set_body_caret(&mut runtime, q_id, 0)?;
    runtime.move_visual_caret_json(false, false)?;
    let reverse_equation_id = match &*runtime.document().body[2] {
        Block::Equation(equation) => equation.id.clone(),
        _ => unreachable!(),
    };
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((
            reverse_equation_id.clone(),
            caret_engine::Direction::Forward
        ))
    );
    let _ = environment_id;
    Ok(())
}

#[test]
fn shift_navigation_adds_equation_and_section_one_unit_at_a_time()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("p");
    let before_id = before.id.clone();
    let (equation, equation_id) = formula_block(false);
    let environment = section("s", "body");
    let (environment_id, _title_id, _body_id) = section_environment_ids(&environment);
    let after = paragraph_with_text("q");
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        equation.into(),
        environment.into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, before_id, 1)?;

    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&equation_id)
    );
    assert!(
        runtime.session.selected_block_environments().is_empty(),
        "one Shift+Right must not include the following section in the same step"
    );

    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_block_environments(),
        std::slice::from_ref(&environment_id)
    );
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&equation_id)
    );
    Ok(())
}

#[test]
fn backward_navigation_steps_through_section_before_equation()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("p");
    let (environment, environment_id, _title_id, body_id) = {
        let environment = section("s", "body");
        let (environment_id, title_id, body_id) = section_environment_ids(&environment);
        (environment, environment_id, title_id, body_id)
    };
    let (equation, equation_id) = formula_block(false);
    let after = paragraph_with_text("q");
    let after_id = after.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        environment.into(),
        equation.into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, after_id, 0)?;

    // 从后段起点向左先停在公式外后，再进入公式。
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((equation_id.clone(), caret_engine::Direction::Forward))
    );
    runtime.move_visual_caret_json(false, false)?;
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { block_id, .. })
            if block_id == &equation_id
    ));
    for _ in 0..6 {
        if runtime.session.math_edit().is_none() {
            break;
        }
        runtime.move_visual_caret_json(false, false)?;
    }
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((equation_id.clone(), caret_engine::Direction::Backward))
    );

    // 公式外前继续向左必须进入相邻块环境的末位，而不是越过整个环境。
    runtime.move_visual_caret_json(false, false)?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(runtime.session.selection().focus.paragraph_id, body_id);
    assert_eq!(runtime.session.selection().focus.offset, "body".len());
    assert!(runtime.session.selected_block_environments().is_empty());
    let _ = environment_id;
    Ok(())
}

#[test]
fn shift_navigation_backward_adds_equation_then_section_one_unit_at_a_time()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("p");
    let environment = section("s", "body");
    let (environment_id, _title_id, _body_id) = section_environment_ids(&environment);
    let (equation, equation_id) = formula_block(false);
    let after = paragraph_with_text("q");
    let after_id = after.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        environment.into(),
        equation.into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, after_id, 0)?;

    runtime.move_visual_caret_json(false, true)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&equation_id)
    );
    assert!(
        runtime.session.selected_block_environments().is_empty(),
        "one Shift+Left must not include the preceding section in the same step"
    );

    runtime.move_visual_caret_json(false, true)?;
    assert_eq!(
        runtime.session.selected_block_environments(),
        std::slice::from_ref(&environment_id)
    );
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&equation_id)
    );
    Ok(())
}

#[test]
fn shift_navigation_adds_consecutive_environments_one_at_a_time()
-> Result<(), Box<dyn std::error::Error>> {
    let first = section("s1", "b1");
    let (first_id, _first_title, _first_body) = section_environment_ids(&first);
    let second = section("s2", "b2");
    let (second_id, _second_title, _second_body) = section_environment_ids(&second);
    let before = paragraph_with_text("p");
    let before_id = before.id.clone();
    let after = paragraph_with_text("q");
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        first.into(),
        second.into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, before_id, 1)?;

    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_block_environments(),
        std::slice::from_ref(&first_id)
    );

    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_block_environments(),
        &[first_id.clone(), second_id.clone()]
    );
    Ok(())
}

#[test]
fn horizontal_navigation_steps_through_equation_inside_environment()
-> Result<(), Box<dyn std::error::Error>> {
    let a = paragraph_with_text("a");
    let a_id = a.id.clone();
    let (equation, equation_id) = formula_block(false);
    let b = paragraph_with_text("b");
    let b_id = b.id.clone();
    let environment = Block::Environment(caret_doc::BlockEnvironment {
        id: NodeId::generate(),
        kind: caret_doc::BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        title: Some(paragraph_with_text("S")),
        children: vec![
            Block::Paragraph(a).into(),
            equation.into(),
            Block::Paragraph(b).into(),
        ],
        alignment: None,
    });
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_text("p")).into(),
        environment.into(),
        Block::Paragraph(paragraph_with_text("q")).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, a_id, 1)?;

    // 环境内部同样逐个复杂块处理：先停在公式外前，再进入公式，最后落到后段起点。
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((equation_id.clone(), caret_engine::Direction::Backward))
    );
    runtime.move_visual_caret_json(true, false)?;
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { block_id, .. })
            if block_id == &equation_id
    ));
    for _ in 0..6 {
        if runtime.session.math_edit().is_none() {
            break;
        }
        runtime.move_visual_caret_json(true, false)?;
    }
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((equation_id.clone(), caret_engine::Direction::Forward))
    );
    assert_eq!(runtime.session.selection().focus.paragraph_id, b_id);

    // Shift+Right 在环境内部也一次只纳入一个单元：公式对象 → 后段文本起点。
    let mut runtime = DocumentViewRuntime::new({
        let mut document = Document::blank();
        let a = paragraph_with_text("a");
        let (equation, _) = formula_block(false);
        let b = paragraph_with_text("b");
        let environment = Block::Environment(caret_doc::BlockEnvironment {
            id: NodeId::generate(),
            kind: caret_doc::BlockEnvironmentKind::Section,
            definition_id: None,
            props: BTreeMap::new(),
            title: Some(paragraph_with_text("S")),
            children: vec![
                Block::Paragraph(a).into(),
                equation.into(),
                Block::Paragraph(b).into(),
            ],
            alignment: None,
        });
        document.body = vec![environment.into()];
        document
    })?;
    runtime.layout_snapshot_json()?;
    let section_block_id = match &*runtime.document().body[0] {
        Block::Environment(environment) => environment.id.clone(),
        _ => unreachable!(),
    };
    let first_child_a = match &*runtime.document().body[0] {
        Block::Environment(environment) => match &*environment.children[0] {
            Block::Paragraph(paragraph) => paragraph.id.clone(),
            _ => unreachable!(),
        },
        _ => unreachable!(),
    };
    set_body_caret(&mut runtime, first_child_a, 1)?;
    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(runtime.session.selected_atomic_blocks().len(), 1);
    assert!(runtime.session.selected_block_environments().is_empty());
    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(runtime.session.selected_atomic_blocks().len(), 1);
    assert!(runtime.session.selected_block_environments().is_empty());
    let _ = section_block_id;
    Ok(())
}

fn set_title_caret(
    runtime: &mut DocumentViewRuntime,
    environment_id: &NodeId,
    title_id: &NodeId,
    offset: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let position = caret_engine::Pos {
        story: caret_engine::StoryId::EnvironmentTitle(environment_id.clone()),
        paragraph_id: title_id.clone(),
        offset,
        affinity: caret_engine::Affinity::Downstream,
    };
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            caret_engine::Selection {
                anchor: position.clone(),
                focus: position,
            },
        )))?;
    Ok(())
}

#[test]
fn horizontal_navigation_from_environment_outer_stop_stops_at_equation()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_text("p");
    let environment = section("s", "body");
    let (environment_id, _title_id, body_id) = section_environment_ids(&environment);
    let (equation, equation_id) = formula_block(false);
    let after = paragraph_with_text("q");
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        environment.clone().into(),
        equation.into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, body_id.clone(), "body".len())?;

    // 环境内部普通离开仍先停环境外后，不能直接跨过相邻公式。
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((environment_id.clone(), caret_engine::Direction::Forward))
    );

    // 环境外侧停靠状态向公式方向走：先停公式外前，下一次按键进入公式。
    runtime.move_visual_caret_json(true, false)?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((equation_id.clone(), caret_engine::Direction::Backward))
    );
    // 停靠同步折叠选区与可视亲和性，IME/绘制位置与共享宿主一致。
    assert_eq!(
        runtime.session.selection().anchor,
        runtime.session.selection().focus
    );
    assert_eq!(runtime.session.selection().focus.paragraph_id, body_id);
    assert_eq!(runtime.session.selection().focus.offset, "body".len());
    assert_eq!(
        runtime.session.selection_visual_affinity(),
        caret_engine::VisualAffinity::Upstream
    );
    runtime.move_visual_caret_json(true, false)?;
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { block_id, .. })
            if block_id == &equation_id
    ));

    // 反向：从环境标题起点向左，同样先停环境外前，再停公式外后，最后进入公式。
    let mut document = Document::blank();
    let (equation, equation_id) = formula_block(false);
    let environment = section("s", "body");
    let (environment_id, title_id, _body_id) = section_environment_ids(&environment);
    let after = paragraph_with_text("q");
    document.body = vec![
        Block::Paragraph(paragraph_with_text("p")).into(),
        equation.into(),
        environment.into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_title_caret(&mut runtime, &environment_id, &title_id, 0)?;

    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((environment_id, caret_engine::Direction::Backward))
    );
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((equation_id.clone(), caret_engine::Direction::Forward))
    );
    assert_eq!(
        runtime.session.selection().anchor,
        runtime.session.selection().focus
    );
    assert_eq!(runtime.session.selection().focus.paragraph_id, title_id);
    assert_eq!(runtime.session.selection().focus.offset, 0);
    assert_eq!(
        runtime.session.selection_visual_affinity(),
        caret_engine::VisualAffinity::Downstream
    );
    runtime.move_visual_caret_json(false, false)?;
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { block_id, .. })
            if block_id == &equation_id
    ));
    Ok(())
}

#[test]
fn horizontal_navigation_returns_to_equation_between_two_environments()
-> Result<(), Box<dyn std::error::Error>> {
    let first = section("s1", "b1");
    let (first_id, _first_title, first_body) = section_environment_ids(&first);
    let (equation, equation_id) = formula_block(false);
    let second = section("s2", "b2");
    let (_second_id, second_title, _second_body) = section_environment_ids(&second);
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_text("p")).into(),
        first.into(),
        equation.into(),
        second.into(),
        Block::Paragraph(paragraph_with_text("q")).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, first_body.clone(), "b1".len())?;

    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((first_id, caret_engine::Direction::Forward))
    );
    runtime.move_visual_caret_json(true, false)?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((equation_id.clone(), caret_engine::Direction::Backward))
    );
    runtime.move_visual_caret_json(true, false)?;
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.target),
        Some(caret_engine::MathEditTarget::Block { block_id, .. })
            if block_id == &equation_id
    ));

    // 穿过公式后向后离开，下一次按键进入后一个环境标题，不跳过。
    for _ in 0..6 {
        if runtime.session.math_edit().is_none() {
            break;
        }
        runtime.move_visual_caret_json(true, false)?;
    }
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((equation_id, caret_engine::Direction::Forward))
    );
    runtime.move_visual_caret_json(true, false)?;
    assert!(runtime.session.math_edit().is_none());
    assert_eq!(runtime.session.selection().focus.paragraph_id, second_title);
    assert_eq!(runtime.session.selection().focus.offset, 0);
    Ok(())
}

#[test]
fn shift_left_from_selected_environment_continues_by_document_units()
-> Result<(), Box<dyn std::error::Error>> {
    let first = section("s1", "b1");
    let (first_id, _first_title, _first_body) = section_environment_ids(&first);
    let (equation, equation_id) = formula_block(false);
    let second = section("s2", "b2");
    let (second_id, _second_title, _second_body) = section_environment_ids(&second);
    let before = paragraph_with_text("p");
    let before_id = before.id.clone();
    let after = paragraph_with_text("q");
    let after_id = after.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        first.into(),
        equation.into(),
        second.into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, after_id, 0)?;

    runtime.move_visual_caret_json(false, true)?;
    assert_eq!(
        runtime.session.selected_block_environments(),
        std::slice::from_ref(&second_id)
    );
    assert!(runtime.session.selected_atomic_blocks().is_empty());
    assert!(matches!(
        runtime.session.structure_selection_range().map(|(_, focus)| focus),
        Some(caret_engine::DocumentRangeEndpoint::BlockEdge {
            block_id,
            side: caret_engine::Direction::Backward,
        }) if block_id == &second_id
    ));

    // 第二次 Shift+Left 必须把前一个公式作为单元加入，而不是在环境内逐字后退。
    runtime.move_visual_caret_json(false, true)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&equation_id)
    );
    assert_eq!(
        runtime.session.selected_block_environments(),
        std::slice::from_ref(&second_id)
    );
    assert!(matches!(
        runtime.session.structure_selection_range().map(|(_, focus)| focus),
        Some(caret_engine::DocumentRangeEndpoint::BlockEdge {
            block_id,
            side: caret_engine::Direction::Backward,
        }) if block_id == &equation_id
    ));

    // 第三次继续加入前一个环境；复杂单元加完后才进入前段文本。
    runtime.move_visual_caret_json(false, true)?;
    assert_eq!(
        runtime.session.selected_block_environments(),
        &[first_id.clone(), second_id.clone()]
    );
    assert!(matches!(
        runtime.session.structure_selection_range().map(|(_, focus)| focus),
        Some(caret_engine::DocumentRangeEndpoint::BlockEdge {
            block_id,
            side: caret_engine::Direction::Backward,
        }) if block_id == &first_id
    ));
    runtime.move_visual_caret_json(false, true)?;
    assert!(matches!(
        runtime.session.structure_selection_range().map(|(_, focus)| focus),
        Some(caret_engine::DocumentRangeEndpoint::Text(position))
            if position.paragraph_id == before_id && position.offset == 1
    ));
    Ok(())
}

#[test]
fn shift_right_from_text_adds_environment_equation_environment_by_document_units()
-> Result<(), Box<dyn std::error::Error>> {
    let first = section("s1", "b1");
    let (first_id, _first_title, _first_body) = section_environment_ids(&first);
    let (equation, equation_id) = formula_block(false);
    let second = section("s2", "b2");
    let (second_id, _second_title, _second_body) = section_environment_ids(&second);
    let before = paragraph_with_text("p");
    let before_id = before.id.clone();
    let after = paragraph_with_text("q");
    let after_id = after.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before).into(),
        first.into(),
        equation.into(),
        second.into(),
        Block::Paragraph(after).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    set_body_caret(&mut runtime, before_id, 1)?;

    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_block_environments(),
        std::slice::from_ref(&first_id)
    );
    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&equation_id)
    );
    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_block_environments(),
        &[first_id.clone(), second_id.clone()]
    );
    // 复杂单元加完后继续进入后段文本，结构范围仍保留两个环境与公式。
    runtime.move_visual_caret_json(true, true)?;
    assert!(matches!(
        runtime.session.structure_selection_range().map(|(_, focus)| focus),
        Some(caret_engine::DocumentRangeEndpoint::Text(position))
            if position.paragraph_id == after_id
    ));
    assert_eq!(
        runtime.session.selected_block_environments(),
        &[first_id.clone(), second_id.clone()]
    );
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&equation_id)
    );
    Ok(())
}

#[test]
fn inline_math_partial_root_selection_publishes_both_parts_and_its_caret()
-> Result<(), Box<dyn std::error::Error>> {
    let mut view = DocumentViewRuntime::new(Document::blank())?;
    view.session
        .run(caret_engine::Command::InsertText("ab".into()))?;
    view.session
        .run(caret_engine::Command::InsertInlineMath("x+y".into()))?;
    view.session
        .run(caret_engine::Command::InsertText("cd".into()))?;
    let id = view.session.selection().focus.paragraph_id.clone();
    for (start, right, expected) in [(1, true, "bx"), (6, false, "yc")] {
        set_body_caret(&mut view, id.clone(), start)?;
        view.move_visual_caret_json(right, true)?;
        let interaction: Value = serde_json::from_str(&view.move_visual_caret_json(right, true)?)?;
        let parts = view
            .session
            .inline_math_range_parts()
            .ok_or("expected partial formula selection")?;
        assert_eq!(view.session.selected_text()?, expected);
        let snapshot = view.current_snapshot()?;
        let mut rectangles = snapshot
            .selection_geometry(&parts.body)
            .ok_or("missing body geometry")?;
        let math = snapshot
            .inline_math_selection_geometry(&parts)
            .ok_or("missing math geometry")?;
        assert!(!rectangles.is_empty() && !math.is_empty());
        rectangles.extend(math);
        assert!(interaction["caretGeometry"]["xPt"].as_f64().is_some());
        let full: Value = serde_json::from_str(&view.layout_snapshot_json()?)?;
        assert_eq!(interaction["selectionRects"], full["selectionRects"]);
        let projected = interaction["selectionRects"]
            .as_array()
            .ok_or("missing selection rectangles")?;
        assert_eq!(projected.len(), rectangles.len());
        for (rect, dto) in rectangles.iter().zip(projected) {
            assert!((dto["x0Pt"].as_f64().ok_or("missing left edge")? - rect.x0_pt).abs() < 1e-8);
            assert!((dto["x1Pt"].as_f64().ok_or("missing right edge")? - rect.x1_pt).abs() < 1e-8);
        }
        view.move_visual_caret_json(!right, true)?;
        assert!(view.session.inline_math_range_parts().is_none());
    }
    Ok(())
}

#[test]
fn rtl_visual_arrow_enters_inline_math_from_the_crossed_side()
-> Result<(), Box<dyn std::error::Error>> {
    for (boundary, expected_first_offset) in [(10, 1), (13, 2)] {
        let mut math_tree = inline_math_tree();
        math_tree
            .root
            .content
            .extend([symbol_content("+"), symbol_content("y")]);
        let mut paragraph = paragraph_with_text("مرحبا");
        paragraph
            .inlines
            .push(ParagraphContent::Math(caret_doc::InlineMath {
                id: NodeId::generate(),
                math_tree,
            }));
        paragraph
            .inlines
            .push(ParagraphContent::Text(caret_doc::TextFlow {
                runs: vec![Run {
                    text: "شكرا".to_owned(),
                    language: None,
                    props: BTreeMap::new(),
                }],
            }));
        let paragraph_id = paragraph.id.clone();
        let mut document = Document::blank();
        document.body.push(Block::Paragraph(paragraph).into());
        let mut entered = Vec::new();
        for right in [false, true] {
            let mut runtime = DocumentViewRuntime::new(document.clone())?;
            runtime.layout_snapshot_json()?;
            set_body_caret(&mut runtime, paragraph_id.clone(), boundary)?;
            runtime.move_visual_caret_json(right, true)?;
            if let Some((_, caret_engine::DocumentRangeEndpoint::InlineMathTree { position, .. })) =
                runtime.session.structure_selection_range()
            {
                let first_offset = position.offset;
                assert_eq!(first_offset, expected_first_offset);
                runtime.move_visual_caret_json(right, true)?;
                let (_, continued) = runtime
                    .session
                    .structure_selection_range()
                    .ok_or("same visual direction should continue into MathTree")?;
                let expected_second_offset = if expected_first_offset == 1 { 2 } else { 1 };
                assert!(matches!(
                    continued,
                    caret_engine::DocumentRangeEndpoint::InlineMathTree { position, .. }
                        if position.offset == expected_second_offset
                ));
                runtime.move_visual_caret_json(!right, true)?;
                let (_, reversed) = runtime
                    .session
                    .structure_selection_range()
                    .ok_or("opposite visual direction should retract the range")?;
                assert!(matches!(
                    reversed,
                    caret_engine::DocumentRangeEndpoint::InlineMathTree { position, .. }
                        if position.offset == expected_first_offset
                ));
                runtime.move_visual_caret_json(!right, true)?;
                assert!(runtime.session.inline_math_range_parts().is_none());
                let collapsed = runtime.session.selection();
                assert_eq!(
                    collapsed.anchor.offset, boundary,
                    "reversing once more should return to the body boundary"
                );
                assert_eq!(collapsed.focus.offset, boundary);
                assert_eq!(collapsed.anchor.paragraph_id, paragraph_id);
                assert_eq!(collapsed.focus.paragraph_id, paragraph_id);
                assert_eq!(collapsed.anchor.story, caret_engine::StoryId::Body);
                assert_eq!(collapsed.focus.story, caret_engine::StoryId::Body);

                set_body_caret(&mut runtime, paragraph_id.clone(), boundary)?;
                runtime.move_visual_caret_json(right, true)?;
                runtime.move_visual_caret_json(right, true)?;
                let (_, continued) = runtime
                    .session
                    .structure_selection_range()
                    .ok_or("same direction should advance to the second MathTree edge")?;
                assert!(matches!(
                    continued,
                    caret_engine::DocumentRangeEndpoint::InlineMathTree { position, .. }
                        if position.offset != first_offset
                ));
                runtime.move_visual_caret_json(right, true)?;
                assert!(runtime.session.inline_math_range_parts().is_none());
                let edge = if boundary == 10 { 13 } else { 10 };
                assert_eq!(runtime.session.selection().anchor.offset, boundary);
                assert_eq!(runtime.session.selection().focus.offset, edge);
                let body_edge_focus = runtime.session.selection().focus.offset;
                runtime.move_visual_caret_json(right, true)?;
                assert_eq!(runtime.session.selection().anchor.offset, boundary);
                assert_eq!(
                    runtime.session.selection().focus.offset,
                    if boundary == 10 { 15 } else { 8 },
                    "continuing the same visual direction should enter adjacent body text"
                );
                assert_ne!(runtime.session.selection().focus.offset, body_edge_focus);
                assert_eq!(runtime.session.selection().focus.paragraph_id, paragraph_id);
                assert_eq!(
                    runtime.session.selection().focus.story,
                    caret_engine::StoryId::Body
                );
                entered.push((right, first_offset));
            }
        }
        assert_eq!(
            entered.len(),
            1,
            "one visual direction should cross the formula"
        );
        assert_eq!(entered[0].1, expected_first_offset);
    }
    Ok(())
}

#[test]
fn rtl_pointer_math_selection_continues_in_focus_local_direction()
-> Result<(), Box<dyn std::error::Error>> {
    let mut math_tree = inline_math_tree();
    math_tree
        .root
        .content
        .extend([symbol_content("+"), symbol_content("y")]);
    let mut paragraph = paragraph_with_text("مرحبا");
    let math_id = NodeId::generate();
    paragraph
        .inlines
        .push(ParagraphContent::Math(caret_doc::InlineMath {
            id: math_id.clone(),
            math_tree,
        }));
    paragraph
        .inlines
        .push(ParagraphContent::Text(caret_doc::TextFlow {
            runs: vec![Run {
                text: "شكرا".to_owned(),
                language: None,
                props: BTreeMap::new(),
            }],
        }));
    let mut document = Document::blank();
    document.body.push(Block::Paragraph(paragraph).into());
    for boundary in [10, 13] {
        let mut runtime = DocumentViewRuntime::new(document.clone())?;
        let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
        let stops = hit_map["stops"].as_array().ok_or("drag map has no stops")?;
        let body = stops
            .iter()
            .find(|stop| {
                stop["position"]["kind"] == "body"
                    && stop["position"]["offsetUtf8"]
                        .as_str()
                        .and_then(|offset| offset.parse::<usize>().ok())
                        == Some(boundary)
            })
            .ok_or("RTL body boundary stop is missing")?;
        let body_x = body["xPt"].as_f64().ok_or("body stop has no x")?;
        let tree = stops
            .iter()
            .filter(|stop| {
                stop["position"]["kind"] == "mathTree"
                    && stop["position"]["target"]["mathId"] == math_id.to_string()
                    && stop["position"]["offsetUtf8"] == if boundary == 10 { "1" } else { "2" }
            })
            .filter_map(|stop| {
                let x = stop["xPt"].as_f64()?;
                let distance = (x - body_x).abs();
                (distance > 0.01).then_some((distance, stop))
            })
            .min_by(|left, right| left.0.total_cmp(&right.0))
            .map(|(_, stop)| stop)
            .ok_or("distinct RTL MathTree stop is missing")?;
        let endpoint = |stop: &Value| {
            let mut position = stop["position"].clone();
            position["visualAffinity"] = stop["visualAffinity"].clone();
            position
        };
        runtime.set_selection_json(
            &serde_json::json!({
                "anchor": endpoint(body),
                "focus": endpoint(tree),
            })
            .to_string(),
        )?;
        let (_, initial_focus) = runtime
            .session
            .structure_selection_range()
            .ok_or("mixed RTL pointer range was not installed")?;
        let initial_focus = (*initial_focus).clone();
        // 数学内部方向根据焦点处的同序列停靠点决定，不由正文锚点的 x 坐标推断。
        let forward_from_focus = boundary == 10;
        runtime.move_visual_caret_json(forward_from_focus, true)?;
        let (_, continued_focus) = runtime
            .session
            .structure_selection_range()
            .ok_or("same visual direction should continue the mixed range")?;
        assert_ne!(continued_focus, &initial_focus);
        runtime.move_visual_caret_json(!forward_from_focus, true)?;
        let (_, retracted_focus) = runtime
            .session
            .structure_selection_range()
            .ok_or("reverse visual direction should retract to the pointer focus")?;
        assert!(matches!(
            (retracted_focus, &initial_focus),
            (
                caret_engine::DocumentRangeEndpoint::InlineMathTree { position: actual, .. },
                caret_engine::DocumentRangeEndpoint::InlineMathTree { position: expected, .. }
            ) if actual.path == expected.path && actual.offset == expected.offset
        ));
    }
    Ok(())
}

#[test]
fn math_text_range_rechecks_local_direction_after_bidi_boundary()
-> Result<(), Box<dyn std::error::Error>> {
    let mut tree = inline_math_tree();
    tree.root.content = vec![caret_doc::MathContent::Math(caret_doc::MathNode {
        id: NodeId::generate(),
        kind: caret_doc::MathNodeKind::Fraction,
        text: None,
        attributes: BTreeMap::from([("style".to_owned(), "frac".to_owned())]),
        children: vec![
            caret_doc::MathFlow {
                id: NodeId::generate(),
                content: vec![math_text_content("abc "), math_text_content("אבג")],
            },
            symbol_flow("z"),
        ],
    })];
    let (document, _, paragraph_id, _) = document_with_middle_inline_math(tree);
    let mut runtime = DocumentViewRuntime::new(document)?;
    let math_id = match &*runtime.session.document().body[1] {
        Block::Paragraph(paragraph) => match &paragraph.inlines[1] {
            ParagraphContent::Math(math) => math.id.to_string(),
            _ => return Err("middle inline object should be a formula".into()),
        },
        _ => return Err("middle block should be a paragraph".into()),
    };
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"].as_array().ok_or("drag map has no stops")?;
    let math_stops = stops
        .iter()
        .filter(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["target"]["mathId"] == math_id
                && stop["position"]["path"]
                    .as_array()
                    .is_some_and(|path| path.len() == 3 && path[1]["index"] == 0)
        })
        .collect::<Vec<_>>();
    let same_line = |left: &Value, right: &Value| {
        (left["y0Pt"].as_f64().unwrap_or_default() - right["y0Pt"].as_f64().unwrap_or_default())
            .abs()
            < 0.5
    };
    let nearest_right = |current: &Value| {
        math_stops
            .iter()
            .filter(|candidate| {
                candidate["position"]["orderUtf8"] != current["position"]["orderUtf8"]
                    && candidate["xPt"].as_f64().unwrap_or_default()
                        > current["xPt"].as_f64().unwrap_or_default() + 0.01
                    && same_line(current, candidate)
            })
            .min_by(|left, right| {
                left["xPt"]
                    .as_f64()
                    .unwrap_or_default()
                    .total_cmp(&right["xPt"].as_f64().unwrap_or_default())
            })
            .copied()
    };
    let transition = math_stops.iter().find_map(|current| {
        let next = nearest_right(current)?;
        let following = nearest_right(next)?;
        let order = |stop: &Value| {
            stop["position"]["orderUtf8"]
                .as_str()?
                .parse::<usize>()
                .ok()
        };
        let first_forward = order(next)? > order(current)?;
        let second_forward = order(following)? > order(next)?;
        (first_forward != second_forward
            && current["position"]["orderUtf8"] != "0"
            && next["position"]["orderUtf8"] != "0")
            .then_some((current, next, following))
    });
    let (current, next, following) =
        transition.ok_or("bidi run has no local direction transition")?;
    let body_anchor = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "body"
                && stop["position"]["paragraphId"] == paragraph_id.to_string()
                && stop["position"]["offsetUtf8"] == "0"
        })
        .ok_or("body anchor is missing")?;
    let endpoint = |stop: &Value| {
        let mut position = stop["position"].clone();
        position["visualAffinity"] = stop["visualAffinity"].clone();
        position
    };
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(body_anchor),
            "focus": endpoint(current),
        })
        .to_string(),
    )?;
    for expected in [next, following] {
        runtime.move_visual_caret_json(true, true)?;
        let (_, focus) = runtime
            .session
            .structure_selection_range()
            .ok_or("bidi Shift+Right should preserve the mixed range")?;
        let expected_offset = expected["position"]["offsetUtf8"]
            .as_str()
            .ok_or("bidi stop has no offset")?
            .parse::<usize>()?;
        assert!(matches!(
            focus,
            caret_engine::DocumentRangeEndpoint::InlineMathText { position, .. }
                if position.offset == expected_offset
        ));
    }
    let target = caret_engine::MathEditTarget::Inline {
        paragraph_id: paragraph_id.clone(),
        math_id: NodeId::parse(&math_id)?,
    };
    let mut left_text_island = false;
    for _ in 0..12 {
        let (_, focus) = runtime
            .session
            .structure_selection_range()
            .ok_or("bidi range should remain installed")?;
        let caret_engine::DocumentRangeEndpoint::InlineMathText { position, .. } = focus else {
            break;
        };
        let position = position.clone();
        let visual_affinity = runtime.session.selection_visual_affinity();
        if runtime
            .current_snapshot()?
            .move_math_text_visual(&target, &position, visual_affinity, true)
            .is_none()
        {
            runtime.move_visual_caret_json(true, true)?;
            let focus = runtime
                .session
                .structure_selection_range()
                .map(|(_, focus)| focus.clone())
                .unwrap_or_else(|| {
                    caret_engine::DocumentRangeEndpoint::Text(
                        runtime.session.selection().focus.clone(),
                    )
                });
            assert!(matches!(
                focus,
                caret_engine::DocumentRangeEndpoint::Text(position)
                    if position.paragraph_id == paragraph_id && position.offset == 5
            ));
            left_text_island = true;
            break;
        }
        runtime.move_visual_caret_json(true, true)?;
    }
    assert!(
        left_text_island,
        "Shift+Right should leave the bidi text island"
    );
    Ok(())
}

#[test]
fn math_text_range_exits_single_nested_text_flow_at_visual_edge()
-> Result<(), Box<dyn std::error::Error>> {
    let mut tree = inline_math_tree();
    tree.root.content = vec![caret_doc::MathContent::Math(caret_doc::MathNode {
        id: NodeId::generate(),
        kind: caret_doc::MathNodeKind::Group,
        text: None,
        attributes: BTreeMap::new(),
        children: vec![caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![
                math_text_content("abc "),
                math_text_content("אבג"),
                symbol_content("x"),
            ],
        }],
    })];
    let (document, _, paragraph_id, _) = document_with_middle_inline_math(tree);
    let mut runtime = DocumentViewRuntime::new(document)?;
    let math_id = match &*runtime.session.document().body[1] {
        Block::Paragraph(paragraph) => match &paragraph.inlines[1] {
            ParagraphContent::Math(math) => math.id.to_string(),
            _ => return Err("middle inline object should be a formula".into()),
        },
        _ => return Err("middle block should be a paragraph".into()),
    };
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"].as_array().ok_or("drag map has no stops")?;
    let body_anchor = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "body"
                && stop["position"]["paragraphId"] == paragraph_id.to_string()
                && stop["position"]["offsetUtf8"] == "0"
        })
        .ok_or("body anchor is missing")?;
    let body_after_math = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "body"
                && stop["position"]["paragraphId"] == paragraph_id.to_string()
                && stop["position"]["offsetUtf8"] == "5"
        })
        .ok_or("body position after inline Math is missing")?;
    let leftmost_math_text = stops
        .iter()
        .filter(|stop| {
            stop["position"]["kind"] == "math" && stop["position"]["target"]["mathId"] == math_id
        })
        .min_by(|left, right| {
            left["xPt"]
                .as_f64()
                .unwrap_or_default()
                .total_cmp(&right["xPt"].as_f64().unwrap_or_default())
        })
        .ok_or("root MathText visual edge is missing")?;
    let rightmost_math_text = stops
        .iter()
        .filter(|stop| {
            stop["position"]["kind"] == "math" && stop["position"]["target"]["mathId"] == math_id
        })
        .max_by(|left, right| {
            left["xPt"]
                .as_f64()
                .unwrap_or_default()
                .total_cmp(&right["xPt"].as_f64().unwrap_or_default())
        })
        .ok_or("root MathText visual edge is missing")?;
    let endpoint = |stop: &Value| {
        let mut position = stop["position"].clone();
        position["visualAffinity"] = stop["visualAffinity"].clone();
        position
    };
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(body_anchor),
            "focus": endpoint(rightmost_math_text),
        })
        .to_string(),
    )?;
    runtime.move_visual_caret_json(true, true)?;
    let (_, focus) = runtime
        .session
        .structure_selection_range()
        .ok_or("RTL edge step should stay inside the formula for its adjacent symbol")?;
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::InlineMathTree { position, .. }
            if position.path.steps() == [caret_engine::MathSequenceStep::Operand {
                content_index: 0,
                operand_index: 0,
            }] && position.offset == 3
    ));
    runtime.move_visual_caret_json(true, true)?;
    let focus = runtime
        .session
        .structure_selection_range()
        .map(|(_, focus)| focus.clone())
        .unwrap_or_else(|| {
            caret_engine::DocumentRangeEndpoint::Text(runtime.session.selection().focus.clone())
        });
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::Text(position)
            if position.paragraph_id == paragraph_id && position.offset == 5
    ));

    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(body_after_math),
            "focus": endpoint(leftmost_math_text),
        })
        .to_string(),
    )?;
    runtime.move_visual_caret_json(false, true)?;
    let focus = runtime
        .session
        .structure_selection_range()
        .map(|(_, focus)| focus.clone())
        .unwrap_or_else(|| {
            caret_engine::DocumentRangeEndpoint::Text(runtime.session.selection().focus.clone())
        });
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::Text(position)
            if position.paragraph_id == paragraph_id && position.offset == 2
    ));
    Ok(())
}

#[test]
fn rtl_inline_math_visual_right_edge_uses_body_visual_side()
-> Result<(), Box<dyn std::error::Error>> {
    let mut tree = inline_math_tree();
    tree.root.content = vec![caret_doc::MathContent::Math(caret_doc::MathNode {
        id: NodeId::generate(),
        kind: caret_doc::MathNodeKind::Group,
        text: None,
        attributes: BTreeMap::new(),
        children: vec![caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![
                math_text_content("abc "),
                math_text_content("אבג"),
                symbol_content("x"),
            ],
        }],
    })];
    let (paragraph, math_id) = paragraph_with_inline_math("אב", tree, "גד");
    let paragraph_id = paragraph.id.clone();
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"].as_array().ok_or("drag map has no stops")?;
    let body_before_math = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "body"
                && stop["position"]["paragraphId"] == paragraph_id.to_string()
                && stop["position"]["offsetUtf8"] == "4"
        })
        .ok_or("RTL body position before inline Math is missing")?;
    let rightmost_math_text = stops
        .iter()
        .filter(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["target"]["mathId"] == math_id.to_string()
        })
        .max_by(|left, right| {
            left["xPt"]
                .as_f64()
                .unwrap_or_default()
                .total_cmp(&right["xPt"].as_f64().unwrap_or_default())
        })
        .ok_or("RTL MathText visual edge is missing")?;
    let endpoint = |stop: &Value| {
        let mut position = stop["position"].clone();
        position["visualAffinity"] = stop["visualAffinity"].clone();
        position
    };
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(body_before_math),
            "focus": endpoint(rightmost_math_text),
        })
        .to_string(),
    )?;
    runtime.move_visual_caret_json(true, true)?;
    let (_, focus) = runtime
        .session
        .structure_selection_range()
        .ok_or("RTL edge step should stay inside the formula for its adjacent symbol")?;
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::InlineMathTree { position, .. }
            if position.path.steps() == [caret_engine::MathSequenceStep::Operand {
                content_index: 0,
                operand_index: 0,
            }] && position.offset == 3
    ));
    runtime.move_visual_caret_json(true, true)?;
    let focus = runtime
        .session
        .structure_selection_range()
        .map(|(_, focus)| focus.clone())
        .unwrap_or_else(|| {
            caret_engine::DocumentRangeEndpoint::Text(runtime.session.selection().focus.clone())
        });
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::Text(position)
            if position.paragraph_id == paragraph_id && position.offset == 4
    ));
    Ok(())
}

#[test]
fn math_text_range_visits_local_sibling_before_exiting_its_math_node()
-> Result<(), Box<dyn std::error::Error>> {
    let mut tree = inline_math_tree();
    tree.root.content = vec![caret_doc::MathContent::Math(caret_doc::MathNode {
        id: NodeId::generate(),
        kind: caret_doc::MathNodeKind::Fraction,
        text: None,
        attributes: BTreeMap::from([("style".to_owned(), "frac".to_owned())]),
        children: vec![
            caret_doc::MathFlow {
                id: NodeId::generate(),
                content: vec![math_text_content("abc"), symbol_content("x")],
            },
            symbol_flow("z"),
        ],
    })];
    let (document, _, paragraph_id, _) = document_with_middle_inline_math(tree);
    let mut runtime = DocumentViewRuntime::new(document)?;
    let math_id = match &*runtime.session.document().body[1] {
        Block::Paragraph(paragraph) => match &paragraph.inlines[1] {
            ParagraphContent::Math(math) => math.id.to_string(),
            _ => return Err("middle inline object should be a formula".into()),
        },
        _ => return Err("middle block should be a paragraph".into()),
    };
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"].as_array().ok_or("drag map has no stops")?;
    let body_anchor = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "body"
                && stop["position"]["paragraphId"] == paragraph_id.to_string()
                && stop["position"]["offsetUtf8"] == "0"
        })
        .ok_or("body anchor is missing")?;
    let rightmost_math_text = stops
        .iter()
        .filter(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["target"]["mathId"] == math_id
                && stop["position"]["path"]
                    .as_array()
                    .is_some_and(|path| path.len() == 3 && path[1]["index"] == 0)
        })
        .max_by(|left, right| {
            left["xPt"]
                .as_f64()
                .unwrap_or_default()
                .total_cmp(&right["xPt"].as_f64().unwrap_or_default())
        })
        .ok_or("fraction numerator MathText visual edge is missing")?;
    let endpoint = |stop: &Value| {
        let mut position = stop["position"].clone();
        position["visualAffinity"] = stop["visualAffinity"].clone();
        position
    };
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": endpoint(body_anchor),
            "focus": endpoint(rightmost_math_text),
        })
        .to_string(),
    )?;
    runtime.move_visual_caret_json(true, true)?;
    let (_, focus) = runtime
        .session
        .structure_selection_range()
        .ok_or("edge selection should remain installed inside the formula")?;
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::InlineMathTree { position, .. }
            if position.path.steps() == [caret_engine::MathSequenceStep::Operand {
                content_index: 0,
                operand_index: 0,
            }] && position.offset == 2
    ));
    runtime.move_visual_caret_json(true, true)?;
    let focus = runtime
        .session
        .structure_selection_range()
        .map(|(_, focus)| focus.clone())
        .unwrap_or_else(|| {
            caret_engine::DocumentRangeEndpoint::Text(runtime.session.selection().focus.clone())
        });
    assert!(matches!(
        focus,
        caret_engine::DocumentRangeEndpoint::Text(position)
            if position.paragraph_id == paragraph_id && position.offset == 5
    ));
    Ok(())
}

#[test]
fn align_multicolumn_vertical_navigation_handles_varying_widths_and_empty_cells()
-> Result<(), Box<dyn std::error::Error>> {
    // 构造三行两列 Align：第二列含空 cell，列宽明显不同，验证同列跨行、空 cell 聚焦和 Shift+Down 拒绝。
    let align = caret_doc::Align {
        id: NodeId::generate(),
        rows: vec![
            caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![
                    align_text_tree("a"),
                    align_text_tree("very long right cell"),
                ],
            },
            caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![align_text_tree("middle"), align_text_tree("")],
            },
            caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![align_text_tree("b"), align_text_tree("end")],
            },
        ],
    };
    let mut document = Document::blank();
    document.body.push(Block::Align(align).into());
    let mut runtime = DocumentViewRuntime::new(document)?;

    // 从第一行第二列 (0, 1) 内部向下移动，应进入第二行空第二列 (1, 1) 并保持文本焦点。
    place_caret_in_align_cell(&mut runtime, 0, 1, 10)?;
    runtime.move_vertical_caret_json(1, true)?;
    let shifted = runtime
        .session
        .math_text_input_context()
        .ok_or("Shift+Down from non-first Align column should keep text focus")?;
    assert_eq!(shifted.focus.path.align_cell(), Some((0, 1)));
    assert_eq!(shifted.anchor, shifted.focus);

    runtime.move_vertical_caret_json(1, false)?;
    let empty_right_cell = runtime
        .session
        .math_text_input_context()
        .ok_or("Down from column 1 should land in empty cell (1, 1)")?;
    assert_eq!(empty_right_cell.focus.path.align_cell(), Some((1, 1)));
    assert_eq!(empty_right_cell.surrounding_text, "");

    runtime.move_vertical_caret_json(1, false)?;
    let lower_right_cell = runtime
        .session
        .math_text_input_context()
        .ok_or("Down from empty cell (1, 1) should land in cell (2, 1)")?;
    assert_eq!(lower_right_cell.focus.path.align_cell(), Some((2, 1)));
    assert_eq!(lower_right_cell.surrounding_text, "end");

    // 从 `&` 接缝处的 (2, 1, 0) 向上移动应仍留在第二列（(1, 1) 与 (1, 0) 末尾 x 重合）。
    runtime.move_vertical_caret_json(-1, false)?;
    let up_empty_cell = runtime
        .session
        .math_text_input_context()
        .ok_or("Up from column 1 seam should return to empty cell (1, 1)")?;
    assert_eq!(up_empty_cell.focus.path.align_cell(), Some((1, 1)));
    assert_eq!(up_empty_cell.surrounding_text, "");
    Ok(())
}

#[test]
fn set_selection_json_rejects_cross_host_and_stale_math_tree_drag_payloads()
-> Result<(), Box<dyn std::error::Error>> {
    // 文档包含一个普通段落（含 InlineMath）、一个 Equation、以及一个两行 Align。
    let mut paragraph = Paragraph::empty(NodeId::generate());
    let inline_frac = caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![caret_doc::MathContent::Math(caret_doc::MathNode {
                id: NodeId::generate(),
                kind: caret_doc::MathNodeKind::Fraction,
                text: None,
                attributes: BTreeMap::from([("style".to_owned(), "frac".to_owned())]),
                children: vec![
                    caret_doc::MathFlow {
                        id: NodeId::generate(),
                        content: vec![caret_doc::MathContent::Text(caret_doc::TextFlow {
                            runs: vec![Run {
                                text: "in".to_owned(),
                                language: None,
                                props: BTreeMap::new(),
                            }],
                        })],
                    },
                    caret_doc::MathFlow {
                        id: NodeId::generate(),
                        content: vec![caret_doc::MathContent::Math(caret_doc::MathNode {
                            id: NodeId::generate(),
                            kind: caret_doc::MathNodeKind::Symbol,
                            text: Some("x".to_owned()),
                            attributes: BTreeMap::new(),
                            children: Vec::new(),
                        })],
                    },
                ],
            })],
        },
    };
    paragraph.inlines = vec![
        ParagraphContent::Text(caret_doc::TextFlow {
            runs: vec![Run {
                text: "body".to_owned(),
                language: None,
                props: BTreeMap::new(),
            }],
        }),
        ParagraphContent::Math(caret_doc::InlineMath {
            id: NodeId::generate(),
            math_tree: inline_frac,
        }),
    ];
    let equation = caret_doc::Equation {
        id: NodeId::generate(),
        math_tree: align_text_tree("eq"),
    };
    let align = caret_doc::Align {
        id: NodeId::generate(),
        rows: vec![
            caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![align_text_tree("r0")],
            },
            caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![align_text_tree("r1")],
            },
        ],
    };
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph).into(),
        Block::Equation(equation).into(),
        Block::Align(align).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"]
        .as_array()
        .ok_or("drag map omitted stops")?;

    let body_stop = stops
        .iter()
        .find(|stop| stop["position"]["kind"] == "body")
        .ok_or("body stop missing")?["position"]
        .clone();
    let inline_math_stop = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "math" && stop["position"]["target"]["kind"] == "inline"
        })
        .ok_or("inline math stop missing")?["position"]
        .clone();
    let equation_math_stop = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["target"]["kind"] == "block"
                && stop["position"]["target"]["align"] == false
        })
        .ok_or("equation math stop missing")?["position"]
        .clone();
    let align_row0_stop = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["target"]["kind"] == "block"
                && stop["position"]["target"]["align"] == true
                && stop["position"]["alignCell"][0] == 0
        })
        .ok_or("align row 0 stop missing")?["position"]
        .clone();
    let align_row1_stop = stops
        .iter()
        .find(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["target"]["kind"] == "block"
                && stop["position"]["target"]["align"] == true
                && stop["position"]["alignCell"][0] == 1
        })
        .ok_or("align row 1 stop missing")?["position"]
        .clone();
    let math_tree_stop = stops
        .iter()
        .find(|stop| stop["position"]["kind"] == "mathTree")
        .ok_or("mathTree stop missing")?["position"]
        .clone();

    let mut stale_doc_tree_stop = math_tree_stop.clone();
    stale_doc_tree_stop["documentGeneration"] =
        serde_json::json!((runtime.document_generation().saturating_add(99)).to_string());
    let current_font_gen = math_tree_stop["fontGeneration"]
        .as_str()
        .ok_or("mathTree stop missing fontGeneration")?
        .parse::<u64>()?;
    let mut stale_font_tree_stop = math_tree_stop.clone();
    stale_font_tree_stop["fontGeneration"] =
        serde_json::json!((current_font_gen.saturating_add(99)).to_string());

    let before_doc = runtime.session.document().clone();
    let before_selection = runtime.session.selection().clone();
    let before_doc_gen = runtime.document_generation();

    for (label, anchor, focus) in [
        ("cross-align-cell", align_row0_stop, align_row1_stop),
        ("equation-to-body", equation_math_stop.clone(), body_stop),
        (
            "equation-to-inline-math",
            equation_math_stop,
            inline_math_stop,
        ),
        (
            "stale-doc-gen-math-tree",
            stale_doc_tree_stop.clone(),
            stale_doc_tree_stop,
        ),
        (
            "stale-font-gen-math-tree",
            stale_font_tree_stop.clone(),
            stale_font_tree_stop,
        ),
    ] {
        let payload = serde_json::json!({ "anchor": anchor, "focus": focus }).to_string();
        assert!(
            runtime.set_selection_json(&payload).is_err(),
            "{label} drag selection should be rejected"
        );
        assert_eq!(
            runtime.session.document(),
            &before_doc,
            "{label} mutated document"
        );
        assert_eq!(
            runtime.session.selection(),
            &before_selection,
            "{label} mutated selection"
        );
        assert!(
            runtime.session.math_edit().is_none(),
            "{label} installed math_edit on rejection"
        );
        assert_eq!(
            runtime.document_generation(),
            before_doc_gen,
            "{label} bumped document generation"
        );
    }
    Ok(())
}

#[test]
fn math_text_island_mixed_bidi_punctuation_nested_style_and_empty_island()
-> Result<(), Box<dyn std::error::Error>> {
    // 同一公式内包含混合 RTL/LTR + 标点 + 嵌套粗斜体文本岛，以及一个空文本岛。
    let run = |text: &str| {
        caret_doc::MathContent::Text(caret_doc::TextFlow {
            runs: vec![Run {
                text: text.to_owned(),
                language: None,
                props: BTreeMap::new(),
            }],
        })
    };
    let styled_rtl = caret_doc::MathContent::Environment(caret_doc::InlineEnvironment {
        id: NodeId::generate(),
        kind: caret_doc::InlineEnvironmentKind::Bold,
        definition_id: None,
        props: BTreeMap::new(),
        children: vec![caret_doc::MathContent::Environment(
            caret_doc::InlineEnvironment {
                id: NodeId::generate(),
                kind: caret_doc::InlineEnvironmentKind::Italic,
                definition_id: None,
                props: BTreeMap::new(),
                children: vec![run("אב")],
            },
        )],
    });
    let mixed_tree = caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![run("ab, "), styled_rtl, run(", z!")],
        },
    };
    let align = caret_doc::Align {
        id: NodeId::generate(),
        rows: vec![
            caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![mixed_tree],
            },
            caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![align_text_tree("")],
            },
        ],
    };
    let mut document = Document::blank();
    document.body.push(Block::Align(align).into());
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;

    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"]
        .as_array()
        .ok_or("drag map omitted stops")?;
    let row0_math_stops: Vec<&Value> = stops
        .iter()
        .filter(|stop| stop["position"]["kind"] == "math" && stop["position"]["alignCell"][0] == 0)
        .collect();
    assert!(
        row0_math_stops.len() >= 4,
        "mixed bidi + nested bold/italic math text island should expose multiple drag stops"
    );
    for stop in &row0_math_stops {
        let x = stop["xPt"].as_f64().ok_or("stop missing xPt")?;
        let y0 = stop["y0Pt"].as_f64().ok_or("stop missing y0Pt")?;
        let y1 = stop["y1Pt"].as_f64().ok_or("stop missing y1Pt")?;
        assert!(x.is_finite() && y0.is_finite() && y1.is_finite() && y1 > y0);
    }

    // 聚焦混合文本岛后向下移动，应能进入第二行空文本岛并保持合法文本焦点。
    let first_stop = row0_math_stops[0]["position"].clone();
    let last_stop = row0_math_stops[row0_math_stops.len() - 1]["position"].clone();
    runtime.set_selection_json(
        &serde_json::json!({"anchor": first_stop, "focus": last_stop}).to_string(),
    )?;
    let selected = runtime
        .session
        .math_text_input_context()
        .ok_or("mixed bidi math selection should install text context")?;
    assert_ne!(selected.anchor, selected.focus);
    assert!(selected.surrounding_text.contains("אב"));
    assert!(selected.surrounding_text.contains(','));

    runtime.set_selection_json(
        &serde_json::json!({"anchor": first_stop, "focus": first_stop}).to_string(),
    )?;
    runtime.move_vertical_caret_json(1, false)?;
    let empty_row = runtime
        .session
        .math_text_input_context()
        .ok_or("Down from mixed bidi island should enter empty text island")?;
    assert_eq!(empty_row.focus.path.align_cell(), Some((1, 0)));
    assert_eq!(empty_row.surrounding_text, "");
    Ok(())
}

#[test]
fn visual_arrows_leave_inline_environments_and_run_properties_at_paragraph_edges()
-> Result<(), Box<dyn std::error::Error>> {
    // 覆盖用户真实桌面路径（move_visual_caret_json）：右侧无文本/左侧无文本时均可通过统一
    // HostCaretTransition 三态离开 Bold、Italic、Font 与 Run 属性下划线，且后续输入落在环境外。
    for kind in [
        caret_doc::InlineEnvironmentKind::Bold,
        caret_doc::InlineEnvironmentKind::Italic,
        caret_doc::InlineEnvironmentKind::Font,
        caret_doc::InlineEnvironmentKind::Alignment,
    ] {
        let mut props = BTreeMap::new();
        if kind == caret_doc::InlineEnvironmentKind::Font {
            props.insert("fontFamily".to_owned(), serde_json::json!("serif"));
        } else if kind == caret_doc::InlineEnvironmentKind::Alignment {
            props.insert("alignment".to_owned(), serde_json::json!("right"));
        }
        let env_id = NodeId::generate();
        let mut paragraph = Paragraph::empty(NodeId::generate());
        paragraph.inlines = vec![ParagraphContent::Environment(
            caret_doc::InlineEnvironment {
                id: env_id.clone(),
                kind,
                definition_id: None,
                props,
                children: vec![ParagraphContent::Text(caret_doc::TextFlow {
                    runs: vec![Run {
                        text: "ab".to_owned(),
                        language: None,
                        props: BTreeMap::new(),
                    }],
                })],
            },
        )];
        let paragraph_id = paragraph.id.clone();
        let mut document = Document::blank();
        document.body = vec![Block::Paragraph(paragraph).into()];
        let mut runtime = DocumentViewRuntime::new(document)?;

        // 右侧无文本：从环境内部末尾按 Right 应退出到 After，再输入落在环境外。
        let inside_end = serde_json::json!({
            "paragraphId": paragraph_id.to_string(),
            "offsetUtf8": "2",
            "affinity": "upstream",
            "visualAffinity": "upstream",
        });
        runtime.set_selection_json(
            &serde_json::json!({"anchor": inside_end.clone(), "focus": inside_end}).to_string(),
        )?;
        assert_eq!(
            runtime
                .session
                .current_inline_environment()?
                .map(|env| env.environment_id),
            Some(env_id.clone())
        );

        runtime.move_visual_caret_json(true, false)?;
        assert!(
            runtime.session.current_inline_environment()?.is_none(),
            "{kind:?}: Right at end without trailing text must leave the inline environment"
        );
        assert_eq!(
            runtime.session.selection().focus.affinity,
            caret_engine::Affinity::Downstream
        );
        assert!(
            runtime
                .session
                .current_environment_view()?
                .inline()
                .is_empty()
        );

        runtime.insert_text_json("z".to_owned())?;
        assert!(
            runtime.session.current_inline_environment()?.is_none(),
            "{kind:?}: typing after exiting the right edge must stay outside"
        );
        let Block::Paragraph(updated) = runtime.session.document().body[0].as_ref() else {
            return Err("expected paragraph".into());
        };
        assert_eq!(updated.inlines.len(), 2);

        // 左侧无文本：从环境内部起点按 Left 应退出到 Before，再输入落在环境外。
        let inside_start = serde_json::json!({
            "paragraphId": paragraph_id.to_string(),
            "offsetUtf8": "0",
            "affinity": "downstream",
            "visualAffinity": "downstream",
        });
        runtime.set_selection_json(
            &serde_json::json!({"anchor": inside_start.clone(), "focus": inside_start}).to_string(),
        )?;
        assert_eq!(
            runtime
                .session
                .current_inline_environment()?
                .map(|env| env.environment_id),
            Some(env_id.clone())
        );

        runtime.move_visual_caret_json(false, false)?;
        assert!(
            runtime.session.current_inline_environment()?.is_none(),
            "{kind:?}: Left at start without leading text must leave the inline environment"
        );
        assert_eq!(
            runtime.session.selection().focus.affinity,
            caret_engine::Affinity::Upstream
        );
        assert!(
            runtime
                .session
                .current_environment_view()?
                .inline()
                .is_empty()
        );

        runtime.insert_text_json("p".to_owned())?;
        assert!(
            runtime.session.current_inline_environment()?.is_none(),
            "{kind:?}: typing after exiting the left edge must stay outside"
        );
        let Block::Paragraph(updated) = runtime.session.document().body[0].as_ref() else {
            return Err("expected paragraph".into());
        };
        assert_eq!(updated.inlines.len(), 3);
    }

    // Run 属性下划线也共用同一三态边界。
    let mut paragraph = Paragraph::empty(NodeId::generate());
    paragraph.inlines = vec![ParagraphContent::Text(caret_doc::TextFlow {
        runs: vec![Run {
            text: "u".to_owned(),
            language: None,
            props: BTreeMap::from([("underline".to_owned(), serde_json::json!(true))]),
        }],
    })];
    let paragraph_id = paragraph.id.clone();
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let inside_end = serde_json::json!({
        "paragraphId": paragraph_id.to_string(),
        "offsetUtf8": "1",
        "affinity": "upstream",
        "visualAffinity": "upstream",
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": inside_end.clone(), "focus": inside_end}).to_string(),
    )?;
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(
        runtime.session.selection().focus.affinity,
        caret_engine::Affinity::Downstream
    );
    runtime.insert_text_json("r".to_owned())?;
    let Block::Paragraph(updated) = runtime.session.document().body[0].as_ref() else {
        return Err("expected paragraph".into());
    };
    let trailing_is_plain = matches!(
        updated.inlines.first(),
        Some(ParagraphContent::Text(flow))
            if flow.runs.last().is_some_and(|run| run.text == "r" && !run.props.contains_key("underline"))
    );
    assert!(
        trailing_is_plain,
        "typing after exiting underline right edge must stay plain: {:?}",
        updated.inlines
    );

    let inside_start = serde_json::json!({
        "paragraphId": paragraph_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "downstream",
        "visualAffinity": "downstream",
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": inside_start.clone(), "focus": inside_start}).to_string(),
    )?;
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(
        runtime.session.selection().focus.affinity,
        caret_engine::Affinity::Upstream
    );
    runtime.insert_text_json("l".to_owned())?;
    let Block::Paragraph(updated) = runtime.session.document().body[0].as_ref() else {
        return Err("expected paragraph".into());
    };
    let leading_is_plain = matches!(
        updated.inlines.first(),
        Some(ParagraphContent::Text(flow))
            if flow.runs.first().is_some_and(|run| run.text == "l" && !run.props.contains_key("underline"))
    );
    assert!(
        leading_is_plain,
        "typing after exiting underline left edge must stay plain: {:?}",
        updated.inlines
    );
    Ok(())
}

#[test]
fn visual_right_exits_empty_inline_environment_before_crossing_to_next_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    let env_id = NodeId::generate();
    let mut first = Paragraph::empty(NodeId::generate());
    first.inlines = vec![ParagraphContent::Environment(
        caret_doc::InlineEnvironment {
            id: env_id.clone(),
            kind: caret_doc::InlineEnvironmentKind::Bold,
            definition_id: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        },
    )];
    let first_id = first.id.clone();
    let mut second = Paragraph::empty(NodeId::generate());
    second.inlines = vec![ParagraphContent::Text(caret_doc::TextFlow {
        runs: vec![Run {
            text: "next".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }],
    })];
    let second_id = second.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(first).into(),
        Block::Paragraph(second).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;

    // 从第一段空 Bold 的外前（Before）开始：第 1 次 Right 进入 Inside，第 2 次先退出到 After，第 3 次才跨入第二段。
    let before_empty = serde_json::json!({
        "paragraphId": first_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "upstream",
        "visualAffinity": "upstream",
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": before_empty.clone(), "focus": before_empty}).to_string(),
    )?;
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, first_id);
    assert_eq!(
        runtime
            .session
            .current_inline_environment()?
            .map(|env| env.environment_id),
        Some(env_id.clone())
    );
    // 第 2 次 Right 应先退出到 After（仍停在第一段），第 3 次 Right 才跨入第二段。
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, first_id);
    assert!(runtime.session.current_inline_environment()?.is_none());
    assert_eq!(
        runtime.session.selection().focus.affinity,
        caret_engine::Affinity::Downstream
    );
    assert!(
        runtime
            .session
            .current_environment_view()?
            .inline()
            .is_empty()
    );
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, second_id);
    Ok(())
}

#[test]
fn visual_arrows_leave_inline_environment_with_adjacent_text()
-> Result<(), Box<dyn std::error::Error>> {
    let env_id = NodeId::generate();
    let mut paragraph = Paragraph::empty(NodeId::generate());
    paragraph.inlines = vec![
        ParagraphContent::Text(caret_doc::TextFlow {
            runs: vec![Run {
                text: "x".to_owned(),
                language: None,
                props: BTreeMap::new(),
            }],
        }),
        ParagraphContent::Environment(caret_doc::InlineEnvironment {
            id: env_id.clone(),
            kind: caret_doc::InlineEnvironmentKind::Bold,
            definition_id: None,
            props: BTreeMap::new(),
            children: vec![ParagraphContent::Text(caret_doc::TextFlow {
                runs: vec![Run {
                    text: "ab".to_owned(),
                    language: None,
                    props: BTreeMap::new(),
                }],
            })],
        }),
        ParagraphContent::Text(caret_doc::TextFlow {
            runs: vec![Run {
                text: "y".to_owned(),
                language: None,
                props: BTreeMap::new(),
            }],
        }),
    ];
    let paragraph_id = paragraph.id.clone();
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph).into()];
    let mut runtime = DocumentViewRuntime::new(document)?;

    // 从环境内部末尾 (offset 3, Upstream) 向右先退出到 (3, Downstream)，再向右到 offset 4。
    let inside_end = serde_json::json!({
        "paragraphId": paragraph_id.to_string(),
        "offsetUtf8": "3",
        "affinity": "upstream",
        "visualAffinity": "upstream",
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": inside_end.clone(), "focus": inside_end}).to_string(),
    )?;
    assert_eq!(
        runtime
            .session
            .current_inline_environment()?
            .map(|env| env.environment_id),
        Some(env_id.clone())
    );
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.session.selection().focus.offset, 3);
    assert_eq!(
        runtime.session.selection().focus.affinity,
        caret_engine::Affinity::Downstream
    );
    assert!(runtime.session.current_inline_environment()?.is_none());
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.session.selection().focus.offset, 4);

    // 从环境内部起点 (offset 1, Downstream) 向左先退出到 (1, Upstream)，再向左到 offset 0。
    let inside_start = serde_json::json!({
        "paragraphId": paragraph_id.to_string(),
        "offsetUtf8": "1",
        "affinity": "downstream",
        "visualAffinity": "downstream",
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": inside_start.clone(), "focus": inside_start}).to_string(),
    )?;
    assert_eq!(
        runtime
            .session
            .current_inline_environment()?
            .map(|env| env.environment_id),
        Some(env_id)
    );
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(runtime.session.selection().focus.offset, 1);
    assert_eq!(
        runtime.session.selection().focus.affinity,
        caret_engine::Affinity::Upstream
    );
    assert!(runtime.session.current_inline_environment()?.is_none());
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(runtime.session.selection().focus.offset, 0);
    Ok(())
}

#[test]
fn visual_arrows_handle_adjacent_empty_inline_hosts_across_paragraph_boundary()
-> Result<(), Box<dyn std::error::Error>> {
    let first_env_id = NodeId::generate();
    let second_env_id = NodeId::generate();
    let mut first = Paragraph::empty(NodeId::generate());
    first.inlines = vec![
        ParagraphContent::Environment(caret_doc::InlineEnvironment {
            id: first_env_id.clone(),
            kind: caret_doc::InlineEnvironmentKind::Bold,
            definition_id: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        }),
        ParagraphContent::Environment(caret_doc::InlineEnvironment {
            id: second_env_id.clone(),
            kind: caret_doc::InlineEnvironmentKind::Italic,
            definition_id: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        }),
    ];
    let first_id = first.id.clone();
    let mut second = Paragraph::empty(NodeId::generate());
    second.inlines = vec![ParagraphContent::Text(caret_doc::TextFlow {
        runs: vec![Run {
            text: "p2".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }],
    })];
    let second_id = second.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(first).into(),
        Block::Paragraph(second).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;

    // Before first -> Inside first -> After first -> Inside second -> After second -> p2。
    let before_first = serde_json::json!({
        "paragraphId": first_id.to_string(),
        "offsetUtf8": "0",
        "affinity": "upstream",
        "visualAffinity": "upstream",
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": before_first.clone(), "focus": before_first}).to_string(),
    )?;
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(
        runtime
            .session
            .current_inline_environment()?
            .map(|env| env.environment_id),
        Some(first_env_id.clone())
    );
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, first_id);
    assert!(runtime.session.current_inline_environment()?.is_none());
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, first_id);
    assert_eq!(
        runtime
            .session
            .current_inline_environment()?
            .map(|env| env.environment_id),
        Some(second_env_id.clone())
    );
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, first_id);
    assert!(runtime.session.current_inline_environment()?.is_none());
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, second_id);

    // 反向从第二段起点退回第一段末尾：先进入 second，再回到 first。
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, first_id);
    assert!(runtime.session.current_inline_environment()?.is_none());
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(
        runtime
            .session
            .current_inline_environment()?
            .map(|env| env.environment_id),
        Some(second_env_id)
    );
    runtime.move_visual_caret_json(false, false)?;
    assert!(runtime.session.current_inline_environment()?.is_none());
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(
        runtime
            .session
            .current_inline_environment()?
            .map(|env| env.environment_id),
        Some(first_env_id)
    );
    Ok(())
}

#[test]
fn visual_arrows_in_rtl_paragraph_use_logical_direction_for_inline_hosts()
-> Result<(), Box<dyn std::error::Error>> {
    // RTL 段内视觉 Left 才是逻辑前进（离开右边界/进入后继空宿主）。
    let empty_id = NodeId::generate();
    let mut first = Paragraph::empty(NodeId::generate());
    first.inlines = vec![
        ParagraphContent::Text(caret_doc::TextFlow {
            runs: vec![Run {
                text: "אב".to_owned(),
                language: None,
                props: BTreeMap::new(),
            }],
        }),
        ParagraphContent::Environment(caret_doc::InlineEnvironment {
            id: empty_id.clone(),
            kind: caret_doc::InlineEnvironmentKind::Bold,
            definition_id: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        }),
    ];
    let first_id = first.id.clone();
    let mut second = Paragraph::empty(NodeId::generate());
    second.inlines = vec![ParagraphContent::Text(caret_doc::TextFlow {
        runs: vec![Run {
            text: "גד".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }],
    })];
    let second_id = second.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(first).into(),
        Block::Paragraph(second).into(),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;

    let end_offset = "אב".len();
    let before_empty = serde_json::json!({
        "paragraphId": first_id.to_string(),
        "offsetUtf8": end_offset.to_string(),
        "affinity": "upstream",
        "visualAffinity": "upstream",
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": before_empty.clone(), "focus": before_empty}).to_string(),
    )?;
    // 在 RTL 段末尾，视觉 Left 沿逻辑正向跨向下一段前必须先进入空 Bold，再退出到 Downstream。
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, first_id);
    assert_eq!(
        runtime
            .session
            .current_inline_environment()?
            .map(|env| env.environment_id),
        Some(empty_id)
    );
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, first_id);
    assert!(runtime.session.current_inline_environment()?.is_none());
    assert_eq!(
        runtime.session.selection().focus.affinity,
        caret_engine::Affinity::Downstream
    );
    // 再按一次视觉 Left 才真正进入下一段（而非反向退回 Upstream）。
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, second_id);
    Ok(())
}

#[test]
fn visual_right_leaves_inline_environment_in_table_cell_before_moving_to_next_cell()
-> Result<(), Box<dyn std::error::Error>> {
    let env_id = NodeId::generate();
    let mut cell0 = Paragraph::empty(NodeId::generate());
    cell0.inlines = vec![ParagraphContent::Environment(
        caret_doc::InlineEnvironment {
            id: env_id.clone(),
            kind: caret_doc::InlineEnvironmentKind::Bold,
            definition_id: None,
            props: BTreeMap::new(),
            children: vec![ParagraphContent::Text(caret_doc::TextFlow {
                runs: vec![Run {
                    text: "ab".to_owned(),
                    language: None,
                    props: BTreeMap::new(),
                }],
            })],
        },
    )];
    let cell0_id = cell0.id.clone();
    let mut cell1 = Paragraph::empty(NodeId::generate());
    cell1.inlines = vec![ParagraphContent::Text(caret_doc::TextFlow {
        runs: vec![Run {
            text: "cd".to_owned(),
            language: None,
            props: BTreeMap::new(),
        }],
    })];
    let cell1_id = cell1.id.clone();
    let table = caret_doc::Table {
        id: NodeId::generate(),
        alignment_ranges: Vec::new(),
        rows: vec![caret_doc::TableRow {
            id: NodeId::generate(),
            cells: vec![
                caret_doc::TableCell {
                    id: NodeId::generate(),
                    alignment: None,
                    blocks: vec![Block::Paragraph(cell0).into()],
                },
                caret_doc::TableCell {
                    id: NodeId::generate(),
                    alignment: None,
                    blocks: vec![Block::Paragraph(cell1).into()],
                },
            ],
        }],
    };
    let mut document = Document::blank();
    document.body = vec![Block::Table(table).into()];
    let mut runtime = DocumentViewRuntime::new(document)?;

    let inside_end = serde_json::json!({
        "paragraphId": cell0_id.to_string(),
        "offsetUtf8": "2",
        "affinity": "upstream",
        "visualAffinity": "upstream",
    });
    runtime.set_selection_json(
        &serde_json::json!({"anchor": inside_end.clone(), "focus": inside_end}).to_string(),
    )?;
    assert_eq!(
        runtime
            .session
            .current_inline_environment()?
            .map(|env| env.environment_id),
        Some(env_id)
    );
    // 第 1 次 Right 先退出单元格内 Bold，第 2 次 Right 才跳至下一单元格。
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, cell0_id);
    assert!(runtime.session.current_inline_environment()?.is_none());
    assert_eq!(
        runtime.session.selection().focus.affinity,
        caret_engine::Affinity::Downstream
    );
    runtime.move_visual_caret_json(true, false)?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, cell1_id);
    Ok(())
}
