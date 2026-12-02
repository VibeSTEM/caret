//! 验证文档视图布局快照、绘制与错误隔离。

use super::*;
use caret_doc::{
    Align, Block, BlockAlignment, BlockEnvironment, BlockEnvironmentKind, Equation,
    InlineEnvironment, InlineEnvironmentKind, InlineMath, MathAlignRow, MathContent, MathFlow,
    MathTree, NodeId, Paragraph, ParagraphContent, ParagraphLayoutOverrides, Run, TextFlow,
};
use std::collections::BTreeMap;

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn blank_document_snapshot_contains_page_and_paragraph_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    let json = runtime.layout_snapshot_json()?;
    let snapshot: Value = serde_json::from_str(&json)?;

    assert_eq!(snapshot["documentGeneration"], "0");
    assert!(
        snapshot["fontGeneration"]
            .as_str()
            .and_then(|generation| generation.parse::<u64>().ok())
            .is_some_and(|generation| generation > 0)
    );
    assert_eq!(snapshot["pages"].as_array().map(Vec::len), Some(1));
    assert_eq!(snapshot["pages"][0]["widthPt"], 595.2755905511812);
    assert_eq!(snapshot["paragraphs"].as_array().map(Vec::len), Some(1));
    assert_eq!(snapshot["paragraphs"][0]["text"], "");
    assert_eq!(
        snapshot["blockEnvironmentHighlightRects"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
    assert_eq!(snapshot["paragraphs"][0]["lines"][0]["sourceStart"], 0);
    assert!(
        snapshot["paragraphs"][0]["lines"][0]["heightPt"]
            .as_f64()
            .is_some_and(|height| height > 0.0)
    );

    let hit_json = runtime.hit_test_json(0, 73.0, 73.0)?;
    let hit: Value = serde_json::from_str(&hit_json)?;
    assert_eq!(hit["position"]["offsetUtf8"], "0");
    assert_eq!(hit["position"]["affinity"], "downstream");
    assert_eq!(hit["visualAffinity"], "downstream");
    assert_eq!(hit["caret"]["pageIndex"], 0);
    assert!(hit["caret"]["xPt"].as_f64().is_some());
    assert!(hit["caret"]["y0Pt"].as_f64().is_some());
    assert!(hit["caret"]["y1Pt"].as_f64().is_some());
    assert_eq!(runtime.hit_test_json(-1, 73.0, 73.0)?, "null");
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn formatting_commands_reshape_the_selection_and_reuse_other_paragraphs()
-> Result<(), Box<dyn std::error::Error>> {
    for command in ["underline", "bold", "italic"] {
        let selected = paragraph_with_text("Selected text");
        let mut document = Document::blank();
        let start = caret_engine::Pos {
            story: caret_engine::StoryId::Body,
            paragraph_id: selected.id.clone(),
            offset: 0,
            affinity: caret_engine::Affinity::Downstream,
        };
        document.body = vec![
            Block::Paragraph(selected),
            Block::Paragraph(paragraph_with_text("An independent paragraph")),
        ];
        let original = document.clone();
        let mut runtime = DocumentViewRuntime::new(document)?;
        runtime
            .session
            .run(caret_engine::Command::SetSelection(Some(
                caret_engine::Selection {
                    anchor: start.clone(),
                    focus: caret_engine::Pos { offset: 8, ..start },
                },
            )))?;
        runtime.layout_snapshot_json()?;
        let before = runtime
            .last_snapshot
            .clone()
            .ok_or("initial layout missing")?;
        let selection = runtime.session.selection().clone();

        runtime.command_line_command_json("begin", String::new())?;
        runtime.command_line_command_json("type", command.to_owned())?;
        runtime.command_line_command_json("accept", String::new())?;

        let after = runtime
            .last_snapshot
            .clone()
            .ok_or("updated layout missing")?;
        assert!(
            after.document_generation > before.document_generation,
            "{command}"
        );
        assert!(
            !std::sync::Arc::ptr_eq(&before.paragraphs[0].layout, &after.paragraphs[0].layout,),
            "{command}: formatting must reshape the selected paragraph"
        );
        assert!(
            std::sync::Arc::ptr_eq(&before.paragraphs[1].layout, &after.paragraphs[1].layout,),
            "{command}: unchanged paragraphs must reuse shaping"
        );
        let formatted = runtime.session.document().clone();
        assert_ne!(
            formatted, original,
            "{command}: formatting changes the document"
        );

        runtime.undo_json()?;
        assert_eq!(
            runtime.session.document(),
            &original,
            "{command}: undo formats"
        );
        assert_eq!(
            runtime.session.selection(),
            &selection,
            "{command}: undo selection"
        );
        runtime.redo_json()?;
        assert_eq!(
            runtime.session.document(),
            &formatted,
            "{command}: redo formats"
        );
        assert_eq!(
            runtime.session.selection(),
            &selection,
            "{command}: redo selection"
        );
        let redone = runtime
            .last_snapshot
            .as_ref()
            .ok_or("redo layout missing")?;
        assert!(
            std::sync::Arc::ptr_eq(&before.paragraphs[1].layout, &redone.paragraphs[1].layout),
            "{command}: undo and redo should reuse unchanged shaping"
        );
    }
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn block_environment_highlight_geometry_tracks_the_active_block_environment()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    let environment_id = NodeId::generate();
    document.body = vec![Block::Environment(BlockEnvironment {
        id: environment_id.clone(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        title: Some(Paragraph::empty(NodeId::generate())),
        children: vec![Block::Paragraph(Paragraph::empty(NodeId::generate()))],
        alignment: None,
        extra: BTreeMap::new(),
    })];
    let mut runtime = DocumentViewRuntime::new(document)?;

    let snapshot: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    let rectangles = snapshot["blockEnvironmentHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("focus rectangles were omitted"))?;
    assert_eq!(rectangles.len(), 1);
    assert_eq!(rectangles[0]["pageIndex"], 0);
    assert!(rectangles[0]["x1Pt"].as_f64() > rectangles[0]["x0Pt"].as_f64());
    assert!(rectangles[0]["y1Pt"].as_f64() > rectangles[0]["y0Pt"].as_f64());

    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    assert_eq!(
        interaction["blockEnvironmentHighlightRects"],
        snapshot["blockEnvironmentHighlightRects"]
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn explicit_paragraph_alignment_uses_block_highlight_and_clears_when_focus_leaves()
-> Result<(), Box<dyn std::error::Error>> {
    let mut aligned = paragraph_with_text("aligned paragraph text");
    let aligned_id = aligned.id.clone();
    aligned.layout = Some(ParagraphLayoutOverrides {
        alignment: Some(BlockAlignment::Right),
        ..ParagraphLayoutOverrides::default()
    });
    let other = paragraph_with_text("ordinary paragraph");
    let other_id = other.id.clone();
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(aligned), Block::Paragraph(other)];
    let mut runtime = DocumentViewRuntime::new(document)?;

    let focus = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id: aligned_id,
        offset: 0,
        affinity: caret_engine::Affinity::Downstream,
    };
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            caret_engine::Selection {
                anchor: focus.clone(),
                focus,
            },
        )))?;
    let snapshot: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    let rectangles = snapshot["blockEnvironmentHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("paragraph block highlight was omitted"))?;
    assert!(
        !rectangles.is_empty(),
        "explicit paragraph alignment should show a block highlight"
    );
    assert!(rectangles.iter().all(|rectangle| {
        rectangle["x1Pt"].as_f64() > rectangle["x0Pt"].as_f64()
            && rectangle["y1Pt"].as_f64() > rectangle["y0Pt"].as_f64()
    }));
    assert_eq!(
        serde_json::from_str::<Value>(&runtime.interaction_state_json()?)?["blockEnvironmentHighlightRects"],
        snapshot["blockEnvironmentHighlightRects"]
    );

    let focus = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id: other_id,
        offset: 0,
        affinity: caret_engine::Affinity::Downstream,
    };
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            caret_engine::Selection {
                anchor: focus.clone(),
                focus,
            },
        )))?;
    let moved: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    assert_eq!(
        moved["blockEnvironmentHighlightRects"],
        serde_json::json!([])
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn empty_inline_and_pending_format_carets_publish_visible_highlight_slots()
-> Result<(), Box<dyn std::error::Error>> {
    let mut pending_runtime = DocumentViewRuntime::new_blank()?;
    pending_runtime
        .session
        .run(caret_engine::Command::ToggleInlineFormat(
            InlineEnvironmentKind::Bold,
        ))?;
    let pending: Value = serde_json::from_str(&pending_runtime.layout_snapshot_json()?)?;
    let pending_rectangles = pending["inlineEnvironmentHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("pending style slot was omitted"))?;
    assert_eq!(pending_rectangles.len(), 1);
    assert!(pending_rectangles[0]["x1Pt"].as_f64() > pending_rectangles[0]["x0Pt"].as_f64());
    assert!(pending_rectangles[0]["y1Pt"].as_f64() > pending_rectangles[0]["y0Pt"].as_f64());
    pending_runtime
        .session
        .run(caret_engine::Command::ToggleInlineFormat(
            InlineEnvironmentKind::Bold,
        ))?;
    let inactive: Value = serde_json::from_str(&pending_runtime.layout_snapshot_json()?)?;
    assert_eq!(
        inactive["inlineEnvironmentHighlightRects"],
        serde_json::json!([])
    );

    let mut formatted_document = Document::blank();
    let Block::Paragraph(paragraph) = &mut formatted_document.body[0] else {
        return Err(std::io::Error::other("blank document has no paragraph").into());
    };
    paragraph.inlines = vec![ParagraphContent::Environment(InlineEnvironment {
        id: NodeId::generate(),
        kind: InlineEnvironmentKind::Bold,
        definition_id: None,
        props: BTreeMap::from([("enabled".to_owned(), serde_json::Value::Bool(true))]),
        children: vec![ParagraphContent::Text(TextFlow {
            runs: vec![Run {
                text: "ab".to_owned(),
                language: None,
                props: BTreeMap::new(),
                extra: BTreeMap::new(),
            }],
            extra: BTreeMap::new(),
        })],
        extra: BTreeMap::new(),
    })];
    let mut formatted_runtime = DocumentViewRuntime::new(formatted_document)?;
    let mut position = formatted_runtime.session.selection().focus.clone();
    position.offset = 1;
    position.affinity = caret_engine::Affinity::Downstream;
    formatted_runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            caret_engine::Selection {
                anchor: position.clone(),
                focus: position,
            },
        )))?;
    formatted_runtime
        .session
        .run(caret_engine::Command::ToggleInlineFormat(
            InlineEnvironmentKind::Italic,
        ))?;
    let formatted: Value = serde_json::from_str(&formatted_runtime.layout_snapshot_json()?)?;
    assert!(
        formatted["inlineEnvironmentHighlightRects"]
            .as_array()
            .is_some_and(|rects| {
                rects.len() >= 2
                    && rects.iter().all(|rectangle| {
                        rectangle["x1Pt"].as_f64() > rectangle["x0Pt"].as_f64()
                            && rectangle["y1Pt"].as_f64() > rectangle["y0Pt"].as_f64()
                    })
            })
    );

    let mut document = Document::blank();
    let Block::Paragraph(paragraph) = &mut document.body[0] else {
        return Err(std::io::Error::other("blank document has no paragraph").into());
    };
    paragraph.inlines = vec![ParagraphContent::Environment(InlineEnvironment {
        id: NodeId::generate(),
        kind: InlineEnvironmentKind::Italic,
        definition_id: None,
        props: BTreeMap::from([("enabled".to_owned(), serde_json::Value::Bool(true))]),
        children: Vec::new(),
        extra: BTreeMap::new(),
    })];
    let mut empty_runtime = DocumentViewRuntime::new(document)?;
    let mut outside = empty_runtime.session.selection().focus.clone();
    outside.affinity = caret_engine::Affinity::Upstream;
    empty_runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            caret_engine::Selection {
                anchor: outside.clone(),
                focus: outside,
            },
        )))?;
    empty_runtime.session.run(caret_engine::Command::MoveCaret(
        caret_engine::Direction::Forward,
    ))?;
    let empty: Value = serde_json::from_str(&empty_runtime.layout_snapshot_json()?)?;
    let empty_rectangles = empty["inlineEnvironmentHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("empty inline slot was omitted"))?;
    assert_eq!(empty_rectangles.len(), 1);
    assert!(empty_rectangles[0]["x1Pt"].as_f64() > empty_rectangles[0]["x0Pt"].as_f64());
    assert!(empty_rectangles[0]["y1Pt"].as_f64() > empty_rectangles[0]["y0Pt"].as_f64());
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn clicking_math_text_installs_tree_focus_and_publishes_its_caret()
-> Result<(), Box<dyn std::error::Error>> {
    let math_tree = caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: caret_doc::NodeId::generate(),
            content: vec![caret_doc::MathContent::Text(caret_doc::TextFlow {
                runs: vec![Run {
                    text: "ab".to_owned(),
                    language: None,
                    props: BTreeMap::new(),
                    extra: BTreeMap::new(),
                }],
                extra: BTreeMap::new(),
            })],
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    };
    let mut document = Document::blank();
    document.body.push(Block::Equation(caret_doc::Equation {
        id: caret_doc::NodeId::generate(),
        math_tree,
        extra: BTreeMap::new(),
    }));
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;

    let (x_pt, y_pt) = {
        let snapshot = runtime.current_snapshot()?;
        let page = &snapshot.pages[0];
        let fragment = page
            .layout
            .math_fragments
            .first()
            .ok_or_else(|| std::io::Error::other("equation fragment is missing"))?;
        let left = page.margin_left_pt + f64::from(fragment.x_offset_pt);
        let top = page.margin_top_pt + f64::from(fragment.y_offset_pt);
        let right = left + f64::from(fragment.width_pt);
        let bottom = top + f64::from(fragment.height_pt);
        let mut hit_point = None;
        let mut y = top;
        while y <= bottom && hit_point.is_none() {
            let mut x = left;
            while x <= right {
                if snapshot.hit_test_math_text(0, x, y).is_some() {
                    hit_point = Some((x, y));
                    break;
                }
                x += 0.5;
            }
            y += 0.5;
        }
        hit_point.ok_or_else(|| std::io::Error::other("equation TextFlow was not hittable"))?
    };

    let placed: Value = serde_json::from_str(&runtime.place_caret_at_page_json(0, x_pt, y_pt)?)?;
    assert_eq!(placed["valid"], true);
    assert_eq!(placed["mathText"], true);
    assert!(placed["caret"]["xPt"].as_f64().is_some());
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    assert_eq!(interaction["inputMethodContext"]["enabled"], true);
    assert_eq!(interaction["inputMethodContext"]["surroundingText"], "ab");
    assert_eq!(
        interaction["blockEnvironmentHighlightRects"],
        serde_json::json!([])
    );
    assert_eq!(
        interaction["inlineEnvironmentHighlightRects"],
        serde_json::json!([])
    );
    let math_block_rectangles = interaction["mathBlockHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("math block highlight was omitted"))?;
    assert_eq!(math_block_rectangles.len(), 1);
    assert_eq!(math_block_rectangles[0]["pageIndex"], 0);
    assert!(math_block_rectangles[0]["x1Pt"].as_f64() > math_block_rectangles[0]["x0Pt"].as_f64());
    assert!(math_block_rectangles[0]["y1Pt"].as_f64() > math_block_rectangles[0]["y0Pt"].as_f64());
    let math_text_rectangles = interaction["mathTextHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("math text highlight was omitted"))?;
    assert!(!math_text_rectangles.is_empty());
    assert_eq!(
        interaction["selectionRects"].as_array().map(Vec::len),
        Some(0)
    );
    assert_eq!(interaction["caretGeometry"]["xPt"], placed["caret"]["xPt"]);
    assert_eq!(
        interaction["caretGeometry"]["y0Pt"],
        placed["caret"]["y0Pt"]
    );
    let caret: Value = serde_json::from_str(&runtime.current_caret_json()?)?;
    assert_eq!(caret["xPt"], placed["caret"]["xPt"]);
    assert_eq!(caret["y0Pt"], placed["caret"]["y0Pt"]);
    assert_eq!(caret["y1Pt"], placed["caret"]["y1Pt"]);
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.branch),
        Some(caret_engine::MathEditBranch::Text { .. })
    ));

    let original_focus = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("math text input context is missing"))?
        .focus;
    runtime
        .move_visual_caret_json(true, false)
        .map_err(|e| format!("right: {e}"))?;
    let moved_focus = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("visual movement left math text"))?
        .focus;
    assert_ne!(moved_focus, original_focus);
    let moved_interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let moved_caret: Value = serde_json::from_str(&runtime.current_caret_json()?)?;
    assert_eq!(
        moved_interaction["caretGeometry"]["xPt"],
        moved_caret["xPt"]
    );
    assert_eq!(
        moved_interaction["caretGeometry"]["y0Pt"],
        moved_caret["y0Pt"]
    );
    runtime.move_visual_caret_json(true, true)?;
    let selected_interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    assert!(
        selected_interaction["selectionRects"]
            .as_array()
            .is_some_and(|rectangles| !rectangles.is_empty())
    );
    let selected_text: Value = serde_json::from_str(&runtime.selected_text_json()?)?;
    assert!(matches!(selected_text["text"].as_str(), Some("a" | "b")));
    let refreshed: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    assert!(
        refreshed["selectionRects"]
            .as_array()
            .is_some_and(|rectangles| !rectangles.is_empty())
    );
    assert_eq!(
        refreshed["caretGeometry"]["xPt"],
        selected_interaction["caretGeometry"]["xPt"]
    );
    runtime.move_to_visual_line_edge_json(false, false)?;
    runtime.move_to_visual_line_edge_json(true, true)?;
    let deleted: Value = serde_json::from_str(&runtime.delete_backward_json()?)?;
    assert!(
        runtime.session.math_text_input_context().is_some(),
        "math edit: {:?}",
        runtime.session.math_edit()
    );
    assert_eq!(deleted["inputMethodContext"]["surroundingText"], "");
    let empty_interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    assert_eq!(
        empty_interaction["caretGeometry"]["fontSizeCentipoints"],
        1200
    );
    assert!(
        empty_interaction["caretGeometry"]["y1Pt"].as_f64()
            > empty_interaction["caretGeometry"]["y0Pt"].as_f64()
    );
    let resumed: Value = serde_json::from_str(&runtime.paste_text_json("z".to_owned())?)?;
    assert_eq!(resumed["inputMethodContext"]["surroundingText"], "z");

    runtime.insert_text_json("\\".to_owned())?;
    assert_eq!(
        runtime.session.command_line().map(|line| line.mode),
        Some(caret_engine::CommandLineMode::Math)
    );
    runtime.insert_text_json("alpha".to_owned())?;
    let cursor_before_navigation = runtime
        .session
        .command_line()
        .ok_or_else(|| std::io::Error::other("math command line was not retained"))?
        .cursor;
    runtime
        .move_visual_caret_json(false, false)
        .map_err(|e| format!("left: {e}"))?;
    let cursor_after_navigation = runtime
        .session
        .command_line()
        .ok_or_else(|| std::io::Error::other("math command line was lost by navigation"))?
        .cursor;
    assert_eq!(cursor_after_navigation, cursor_before_navigation - 1);
    runtime
        .move_vertical_caret_json(1, false)
        .map_err(|e| format!("down: {e}"))?;
    runtime.move_to_visual_line_edge_json(false, false)?;
    runtime.move_to_visual_line_edge_json(true, false)?;
    assert_eq!(
        runtime.session.command_line().map(|line| line.mode),
        Some(caret_engine::CommandLineMode::Math)
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn equation_and_align_text_focus_publish_full_width_block_highlights()
-> Result<(), Box<dyn std::error::Error>> {
    for align in [false, true] {
        let tree = MathTree {
            schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
            root: MathFlow {
                id: NodeId::generate(),
                content: vec![MathContent::Text(TextFlow {
                    runs: vec![Run {
                        text: "x".to_owned(),
                        language: None,
                        props: BTreeMap::new(),
                        extra: BTreeMap::new(),
                    }],
                    extra: BTreeMap::new(),
                })],
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        };
        let block_id = NodeId::generate();
        let block = if align {
            Block::Align(caret_doc::Align {
                id: block_id.clone(),
                rows: vec![caret_doc::MathAlignRow {
                    id: NodeId::generate(),
                    cells: vec![tree],
                    extra: BTreeMap::new(),
                }],
                extra: BTreeMap::new(),
            })
        } else {
            Block::Equation(Equation {
                id: block_id.clone(),
                math_tree: tree,
                extra: BTreeMap::new(),
            })
        };
        let mut document = Document::blank();
        let section_id = NodeId::generate();
        let mut section_children = (0..48)
            .map(|_| Block::Paragraph(Paragraph::empty(NodeId::generate())))
            .collect::<Vec<_>>();
        section_children.push(block);
        document.body.push(Block::Environment(BlockEnvironment {
            id: section_id.clone(),
            kind: BlockEnvironmentKind::Section,
            definition_id: None,
            props: BTreeMap::new(),
            title: Some(Paragraph::empty(NodeId::generate())),
            children: section_children,
            alignment: None,
            extra: BTreeMap::new(),
        }));
        let mut runtime = DocumentViewRuntime::new(document)?;
        runtime.layout_snapshot_json()?;
        let unfocused: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
        assert_eq!(unfocused["mathBlockHighlightRects"], serde_json::json!([]));

        let (page_index, x_pt, y_pt) = {
            let snapshot = runtime.current_snapshot()?;
            let (page_index, page, fragment) = snapshot
                .pages
                .iter()
                .enumerate()
                .find_map(|(page_index, page)| {
                    page.layout
                        .math_fragments
                        .iter()
                        .find(|fragment| fragment.math_id == block_id)
                        .map(|fragment| (page_index, page, fragment))
                })
                .ok_or_else(|| std::io::Error::other("math host fragment is missing"))?;
            let left = page.margin_left_pt + f64::from(fragment.x_offset_pt);
            let top = page.margin_top_pt + f64::from(fragment.y_offset_pt);
            let right = left + f64::from(fragment.width_pt);
            let bottom = top + f64::from(fragment.height_pt);
            let mut hit = None;
            let mut y = top;
            while y <= bottom && hit.is_none() {
                let mut x = left;
                while x <= right {
                    if snapshot.hit_test_math_text(page_index, x, y).is_some() {
                        hit = Some((x, y));
                        break;
                    }
                    x += 0.5;
                }
                y += 0.5;
            }
            let (x, y) =
                hit.ok_or_else(|| std::io::Error::other("math TextFlow was not hittable"))?;
            (page_index, x, y)
        };
        assert!(page_index > 0, "the focus case must exercise a later page");
        let placed: Value = serde_json::from_str(&runtime.place_caret_at_page_json(
            i32::try_from(page_index)?,
            x_pt,
            y_pt,
        )?)?;
        assert_eq!(placed["mathText"], true);

        let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
        let block_rectangles = interaction["mathBlockHighlightRects"]
            .as_array()
            .ok_or_else(|| std::io::Error::other("math block highlight was omitted"))?;
        assert_eq!(block_rectangles.len(), 1, "align={align}");
        assert_eq!(block_rectangles[0]["pageIndex"], page_index);
        let page = &runtime.current_snapshot()?.pages[page_index];
        assert_eq!(block_rectangles[0]["x0Pt"], page.margin_left_pt);
        assert_eq!(
            block_rectangles[0]["x1Pt"],
            page.width_pt - page.margin_right_pt
        );
        assert!(
            interaction["mathTextHighlightRects"]
                .as_array()
                .is_some_and(|rectangles| !rectangles.is_empty())
        );
        assert_eq!(
            interaction["blockEnvironmentHighlightRects"],
            serde_json::json!([])
        );
        assert_eq!(
            interaction["inlineEnvironmentHighlightRects"],
            serde_json::json!([])
        );
        runtime.session.select_block_environment(section_id)?;
        let selected: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
        assert_eq!(selected["mathBlockHighlightRects"], serde_json::json!([]));
        assert_eq!(selected["mathTextHighlightRects"], serde_json::json!([]));
        assert_eq!(
            selected["blockEnvironmentHighlightRects"],
            serde_json::json!([])
        );
    }
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn overwide_block_math_text_highlight_is_clipped_to_the_page()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    document.body.push(Block::Equation(Equation {
        id: NodeId::generate(),
        math_tree: MathTree {
            schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
            root: MathFlow {
                id: NodeId::generate(),
                content: vec![MathContent::Text(TextFlow {
                    runs: vec![Run {
                        text: "x".repeat(300),
                        language: None,
                        props: BTreeMap::new(),
                        extra: BTreeMap::new(),
                    }],
                    extra: BTreeMap::new(),
                })],
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    }));
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let (page_width, page_height, page_index, x_pt, y_pt) = {
        let snapshot = runtime.current_snapshot()?;
        let page = snapshot
            .pages
            .first()
            .ok_or_else(|| std::io::Error::other("math page is missing"))?;
        let fragment = page
            .layout
            .math_fragments
            .first()
            .ok_or_else(|| std::io::Error::other("equation fragment is missing"))?;
        let x = page.width_pt / 2.0;
        let top = page.margin_top_pt + f64::from(fragment.y_offset_pt);
        let bottom = top + f64::from(fragment.height_pt);
        let mut hit = None;
        let mut y = top;
        while y <= bottom.min(top + 30.0) && hit.is_none() {
            if snapshot.hit_test_math_text(0, x, y).is_some() {
                hit = Some((x, y));
            }
            y += 0.5;
        }
        let (x, y) = hit.ok_or_else(|| std::io::Error::other("wide TextFlow was not hittable"))?;
        (page.width_pt, page.height_pt, 0, x, y)
    };
    let placed: Value =
        serde_json::from_str(&runtime.place_caret_at_page_json(page_index, x_pt, y_pt)?)?;
    assert_eq!(placed["mathText"], true);

    let context = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("wide TextFlow input context is missing"))?;
    let target = context.target.clone();
    let island_start = context.island_start.clone();
    let island_end = context.island_end.clone();
    let raw_geometry = runtime
        .current_snapshot()?
        .math_text_selection_geometry(&target, &island_start, &island_end)
        .ok_or_else(|| std::io::Error::other("wide TextFlow geometry is missing"))?;
    assert!(
        raw_geometry
            .iter()
            .any(|rectangle| rectangle.x0_pt < 0.0 || rectangle.x1_pt > page_width)
    );
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let rectangles = interaction["mathTextHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("clipped math highlight was omitted"))?;
    assert!(!rectangles.is_empty());
    assert!(rectangles.iter().all(|rectangle| {
        rectangle["pageIndex"] == page_index
            && rectangle["x0Pt"]
                .as_f64()
                .is_some_and(|x| (0.0..page_width).contains(&x))
            && rectangle["x1Pt"].as_f64().is_some_and(|x| x <= page_width)
            && rectangle["y0Pt"]
                .as_f64()
                .is_some_and(|y| (0.0..page_height).contains(&y))
            && rectangle["y1Pt"].as_f64().is_some_and(|y| y <= page_height)
    }));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn inline_math_focus_uses_the_existing_inline_highlight_without_a_block_highlight()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime
        .session
        .run(caret_engine::Command::InsertInlineMath("x".to_owned()))?;
    runtime.session.run(caret_engine::Command::EnterMath(
        caret_engine::Direction::Backward,
    ))?;
    runtime.layout_snapshot_json()?;

    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    assert_eq!(
        interaction["mathBlockHighlightRects"],
        serde_json::json!([])
    );
    assert_eq!(interaction["mathTextHighlightRects"], serde_json::json!([]));
    assert!(
        interaction["inlineEnvironmentHighlightRects"]
            .as_array()
            .is_some_and(|rectangles| !rectangles.is_empty())
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn empty_align_cell_focus_publishes_the_shared_parent_block_highlight()
-> Result<(), Box<dyn std::error::Error>> {
    let align_id = NodeId::generate();
    let tree = MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: MathFlow {
            id: NodeId::generate(),
            content: Vec::new(),
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    };
    let mut document = Document::blank();
    document.body.push(Block::Align(caret_doc::Align {
        id: align_id.clone(),
        rows: vec![caret_doc::MathAlignRow {
            id: NodeId::generate(),
            cells: vec![tree],
            extra: BTreeMap::new(),
        }],
        extra: BTreeMap::new(),
    }));
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let (x_pt, y_pt) = {
        let snapshot = runtime.current_snapshot()?;
        let page = &snapshot.pages[0];
        let fragment = page
            .layout
            .math_fragments
            .iter()
            .find(|fragment| fragment.math_id == align_id)
            .ok_or_else(|| std::io::Error::other("empty Align cell fragment is missing"))?;
        (
            page.margin_left_pt
                + f64::from(fragment.x_offset_pt)
                + f64::from(fragment.width_pt) / 2.0,
            page.margin_top_pt
                + f64::from(fragment.y_offset_pt)
                + f64::from(fragment.height_pt) / 2.0,
        )
    };
    let placed: Value = serde_json::from_str(&runtime.place_caret_at_page_json(0, x_pt, y_pt)?)?;
    assert_eq!(placed["mathTree"], true);
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let block_rectangles = interaction["mathBlockHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("empty Align block highlight is missing"))?;
    assert_eq!(block_rectangles.len(), 1);
    assert_eq!(interaction["mathTextHighlightRects"], serde_json::json!([]));
    assert_eq!(
        interaction["blockEnvironmentHighlightRects"],
        serde_json::json!([])
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn vertical_math_navigation_moves_between_align_rows_and_edits_the_new_cell()
-> Result<(), Box<dyn std::error::Error>> {
    let text_tree = |text: &str| caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![caret_doc::MathContent::Text(caret_doc::TextFlow {
                runs: vec![Run {
                    text: text.to_owned(),
                    language: None,
                    props: BTreeMap::new(),
                    extra: BTreeMap::new(),
                }],
                extra: BTreeMap::new(),
            })],
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    };
    let align = caret_doc::Align {
        id: NodeId::generate(),
        rows: vec![
            caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![text_tree("ab"), text_tree("x")],
                extra: BTreeMap::new(),
            },
            caret_doc::MathAlignRow {
                id: NodeId::generate(),
                cells: vec![text_tree("cd"), text_tree("y")],
                extra: BTreeMap::new(),
            },
        ],
        extra: BTreeMap::new(),
    };
    let mut document = Document::blank();
    document.body.push(Block::Align(align));
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;

    let (page_index, x_pt, y_pt) = {
        let snapshot = runtime.current_snapshot()?;
        let mut hit_point = None;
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
                            .is_some_and(|hit| hit.position.path.align_cell() == Some((0, 0)))
                        {
                            hit_point = Some((page_index, x, y));
                            break 'pages;
                        }
                        x += 0.5;
                    }
                    y += 0.5;
                }
            }
        }
        hit_point.ok_or_else(|| std::io::Error::other("first Align text cell is not hittable"))?
    };
    let placed: Value =
        serde_json::from_str(&runtime.place_caret_at_page_json(page_index as i32, x_pt, y_pt)?)?;
    assert_eq!(placed["mathText"], true);
    runtime
        .move_vertical_caret_json(1, false)
        .map_err(|e| format!("down: {e}"))?;
    let context = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("vertical navigation left math text"))?;
    assert_eq!(context.focus.path.align_cell(), Some((1, 0)));
    assert!(context.surrounding_text.contains("cd"));
    runtime.insert_text_json("Z".to_owned())?;
    let context = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("typing left math TextFlow"))?;
    assert!(context.surrounding_text.contains('Z'));
    assert!(context.surrounding_text.contains("cd"));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn empty_equation_host_keeps_hit_caret_edit_and_history_without_placeholder_box()
-> Result<(), Box<dyn std::error::Error>> {
    let equation_id = NodeId::generate();
    let math_tree = MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: MathFlow {
            id: NodeId::generate(),
            content: Vec::new(),
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    };
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(Paragraph::empty(NodeId::generate())),
        Block::Equation(caret_doc::Equation {
            id: equation_id.clone(),
            math_tree,
            extra: BTreeMap::new(),
        }),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;

    let (x_pt, y_pt) = {
        let snapshot = runtime.current_snapshot()?;
        let page = &snapshot.pages[0];
        let fragment = page
            .layout
            .math_fragments
            .iter()
            .find(|fragment| fragment.math_id == equation_id)
            .ok_or_else(|| std::io::Error::other("empty Equation fragment is missing"))?;
        let left = page.margin_left_pt + f64::from(fragment.x_offset_pt);
        let top = page.margin_top_pt + f64::from(fragment.y_offset_pt);
        assert!(fragment.width_pt > 0.0 && fragment.height_pt > 0.0);
        let glyphs = snapshot
            .page_glyphs(0)
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        assert!(
            !glyphs
                .shapes
                .iter()
                .any(|shape| shape.kind == caret_engine::PageMathShapeKind::Rectangle)
        );
        (
            left + f64::from(fragment.width_pt) / 2.0,
            top + f64::from(fragment.height_pt) / 2.0,
        )
    };

    let placed: Value = serde_json::from_str(&runtime.place_caret_at_page_json(0, x_pt, y_pt)?)?;
    assert_eq!(placed["mathTree"], true);
    let empty_interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    assert!(
        empty_interaction["mathBlockHighlightRects"]
            .as_array()
            .is_some_and(|rectangles| rectangles.len() == 1)
    );
    assert_eq!(
        empty_interaction["blockEnvironmentHighlightRects"],
        serde_json::json!([])
    );
    let focus_before_edit = runtime
        .session
        .math_tree_input_context()
        .ok_or_else(|| std::io::Error::other("empty Equation did not receive tree focus"))?;
    assert_eq!(focus_before_edit.1.offset, 0);
    let caret: Value = serde_json::from_str(&runtime.current_caret_json()?)?;
    assert!(caret["y1Pt"].as_f64() > caret["y0Pt"].as_f64());

    runtime
        .insert_text_json("x".to_owned())
        .map_err(|e| format!("type: {e}"))?;
    assert!(matches!(
        &runtime.document().body[1],
        Block::Equation(equation) if !equation.math_tree.root.content.is_empty()
    ));
    runtime.undo_json()?;
    assert!(matches!(
        &runtime.document().body[1],
        Block::Equation(equation) if equation.math_tree.root.content.is_empty()
    ));
    assert!(runtime.session.math_tree_input_context().is_some());
    runtime.redo_json()?;
    assert!(matches!(
        &runtime.document().body[1],
        Block::Equation(equation) if !equation.math_tree.root.content.is_empty()
    ));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn clicking_empty_math_operand_installs_tree_focus_and_accepts_text()
-> Result<(), Box<dyn std::error::Error>> {
    let empty_numerator = caret_doc::MathFlow {
        id: NodeId::generate(),
        content: Vec::new(),
        extra: BTreeMap::new(),
    };
    let denominator = caret_doc::MathFlow {
        id: NodeId::generate(),
        content: vec![caret_doc::MathContent::Text(caret_doc::TextFlow {
            runs: vec![Run {
                text: "x".to_owned(),
                language: None,
                props: BTreeMap::new(),
                extra: BTreeMap::new(),
            }],
            extra: BTreeMap::new(),
        })],
        extra: BTreeMap::new(),
    };
    let math_tree = caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![caret_doc::MathContent::Math(caret_doc::MathNode {
                id: NodeId::generate(),
                kind: caret_doc::MathNodeKind::Fraction,
                text: None,
                attributes: BTreeMap::from([("style".to_owned(), "frac".to_owned())]),
                children: vec![empty_numerator, denominator],
                extra: BTreeMap::new(),
            })],
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    };
    let mut document = Document::blank();
    document.body.push(Block::Equation(caret_doc::Equation {
        id: NodeId::generate(),
        math_tree,
        extra: BTreeMap::new(),
    }));
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;

    let (x_pt, y_pt) = {
        let snapshot = runtime.current_snapshot()?;
        let page = &snapshot.pages[0];
        let fragment = page
            .layout
            .math_fragments
            .first()
            .ok_or_else(|| std::io::Error::other("equation fragment is missing"))?;
        let left = page.margin_left_pt + f64::from(fragment.x_offset_pt);
        let top = page.margin_top_pt + f64::from(fragment.y_offset_pt);
        let right = left + f64::from(fragment.width_pt);
        let bottom = top + f64::from(fragment.height_pt);
        let mut hit_point = None;
        let mut y = top;
        while y <= bottom && hit_point.is_none() {
            let mut x = left;
            while x <= right {
                if snapshot.hit_test_math_structure(0, x, y).is_some() {
                    hit_point = Some((x, y));
                    break;
                }
                x += 0.5;
            }
            y += 0.5;
        }
        hit_point.ok_or_else(|| std::io::Error::other("empty fraction operand was not hittable"))?
    };

    let placed: Value = serde_json::from_str(&runtime.place_caret_at_page_json(0, x_pt, y_pt)?)?;
    assert_eq!(placed["valid"], true);
    assert_eq!(placed["mathTree"], true);
    assert!(runtime.session.math_tree_input_context().is_some());
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let full: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    let caret: Value = serde_json::from_str(&runtime.current_caret_json()?)?;
    assert_eq!(caret["xPt"], placed["caret"]["xPt"]);
    assert_eq!(caret["y0Pt"], placed["caret"]["y0Pt"]);
    assert_eq!(interaction["caretGeometry"]["xPt"], caret["xPt"]);
    assert_eq!(interaction["caretGeometry"]["fontSizeCentipoints"], 1200);
    assert_eq!(full["caretGeometry"]["xPt"], caret["xPt"]);
    assert_eq!(full["caretGeometry"]["fontSizeCentipoints"], 1200);

    let generation = runtime.document_generation();
    let inserted: Value = serde_json::from_str(&runtime.insert_text_json("n".to_owned())?)?;
    assert_eq!(runtime.document_generation(), generation + 1);
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.branch),
        Some(caret_engine::MathEditBranch::Tree { .. })
    ));
    let updated_caret: Value = serde_json::from_str(&runtime.current_caret_json()?)?;
    let updated_interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let updated_full: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    assert!(updated_caret["xPt"].as_f64().is_some());
    assert_eq!(inserted["caretGeometry"]["xPt"], updated_caret["xPt"]);
    assert_eq!(
        updated_interaction["caretGeometry"]["xPt"],
        updated_caret["xPt"]
    );
    assert_eq!(updated_full["caretGeometry"]["xPt"], updated_caret["xPt"]);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn nonempty_math_structure_can_be_hit_and_focused() -> Result<(), Box<dyn std::error::Error>> {
    let mut editing_runtime = DocumentViewRuntime::new_blank()?;
    editing_runtime.command_line_command_json("begin", String::new())?;
    editing_runtime.command_line_command_json("type", "math".to_owned())?;
    editing_runtime.command_line_command_json("accept", String::new())?;
    editing_runtime
        .insert_text_json("x".to_owned())
        .map_err(|e| format!("type: {e}"))?;
    let bytes = caret_doc::CdocFile::new(editing_runtime.session.document().clone())?.to_bytes()?;
    let opened = caret_doc::open(&bytes)?;
    let caret_doc::OpenedDocument::Editable(reopened) = opened else {
        return Err("saved math document should reopen as editable".into());
    };
    let mut runtime = DocumentViewRuntime::new(reopened.document().clone())?;
    runtime.layout_snapshot_json()?;

    let hit_point = {
        let snapshot = runtime.current_snapshot()?;
        let page = &snapshot.pages[0];
        let left = page.margin_left_pt;
        let top = page.margin_top_pt;
        let right = left + 120.0;
        let bottom = top + 100.0;
        let mut found = None;
        let mut y = top;
        while y <= bottom && found.is_none() {
            let mut x = left;
            while x <= right {
                if snapshot.hit_test_math_structure(0, x, y).is_some() {
                    found = Some((x, y));
                    break;
                }
                x += 1.0;
            }
            y += 1.0;
        }
        found.ok_or("nonempty math structure should be hittable")?
    };
    let placed: Value =
        serde_json::from_str(&runtime.place_caret_at_page_json(0, hit_point.0, hit_point.1)?)?;
    assert_eq!(placed["mathTree"], true);
    assert!(runtime.session.math_tree_input_context().is_some());
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn math_split_inline_publishes_visible_structure_geometry_and_restores_it_in_history()
-> Result<(), Box<dyn std::error::Error>> {
    let equation_id = NodeId::generate();
    let mut document = caret_doc::Document::blank();
    document.body.push(caret_doc::Block::Equation(Equation {
        id: equation_id.clone(),
        math_tree: MathTree {
            schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
            root: MathFlow {
                id: NodeId::generate(),
                content: vec![MathContent::Text(TextFlow {
                    runs: vec![Run {
                        text: "ab".to_owned(),
                        language: None,
                        props: BTreeMap::new(),
                        extra: BTreeMap::new(),
                    }],
                    extra: BTreeMap::new(),
                })],
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    }));
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;

    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let split_caret = hit_map["stops"]
        .as_array()
        .and_then(|stops| {
            stops.iter().find(|stop| {
                stop["position"]["kind"] == "math"
                    && stop["position"]["orderUtf8"] == "1"
                    && stop["visualAffinity"] == "downstream"
            })
        })
        .ok_or("middle math text caret stop is missing")?;
    runtime.set_selection_json(
        &serde_json::json!({
            "anchor": split_caret["position"],
            "focus": split_caret["position"],
        })
        .to_string(),
    )?;
    assert!(runtime.session.math_text_input_context().is_some());

    runtime.command_line_command_json("begin", String::new())?;
    runtime.command_line_command_json("type", "math".to_owned())?;
    assert!(
        runtime
            .session
            .command_line_candidates()
            .iter()
            .any(|candidate| candidate.command_id == "math.split_inline" && candidate.available)
    );
    runtime.command_line_command_json("accept", String::new())?;
    assert!(matches!(
        runtime.session.math_edit().map(|edit| &edit.branch),
        Some(caret_engine::MathEditBranch::Tree { .. })
    ));

    let published: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    let caret = &published["caretGeometry"];
    let caret_top = caret["y0Pt"].as_f64().ok_or("tree caret has no top edge")?;
    let caret_bottom = caret["y1Pt"]
        .as_f64()
        .ok_or("tree caret has no bottom edge")?;
    assert!(
        caret_bottom > caret_top,
        "split caret must have visible height"
    );
    let snapshot = runtime.current_snapshot()?;
    let math_layout = snapshot
        .math_blocks
        .get(&equation_id)
        .ok_or("split equation layout is missing")?;
    assert!(math_layout.width > 0.0 && math_layout.ascent + math_layout.descent > 0.0);
    assert!(
        snapshot
            .hit_test_math_structure(
                0,
                caret["xPt"].as_f64().ok_or("tree caret has no x")?,
                (caret_top + caret_bottom) / 2.0
            )
            .is_some(),
        "split structure caret must remain hittable in the published snapshot"
    );

    runtime.session.run(caret_engine::Command::Undo)?;
    let undone: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    assert!(undone["caretGeometry"]["y1Pt"].as_f64() > undone["caretGeometry"]["y0Pt"].as_f64());
    runtime.session.run(caret_engine::Command::Redo)?;
    let redone: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    assert!(redone["caretGeometry"]["y1Pt"].as_f64() > redone["caretGeometry"]["y0Pt"].as_f64());
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn leaving_math_text_inside_environment_publishes_tree_caret_geometry()
-> Result<(), Box<dyn std::error::Error>> {
    let text_flow = caret_doc::TextFlow {
        runs: vec![Run {
            text: "a\nb".to_owned(),
            language: None,
            props: BTreeMap::new(),
            extra: BTreeMap::new(),
        }],
        extra: BTreeMap::new(),
    };
    let mut document = Document::blank();
    let equation_id = NodeId::generate();
    document.body.push(Block::Equation(caret_doc::Equation {
        id: equation_id,
        math_tree: caret_doc::MathTree {
            schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
            root: caret_doc::MathFlow {
                id: NodeId::generate(),
                content: vec![caret_doc::MathContent::Environment(InlineEnvironment {
                    id: NodeId::generate(),
                    kind: InlineEnvironmentKind::Bold,
                    definition_id: None,
                    props: BTreeMap::new(),
                    children: vec![
                        caret_doc::MathContent::Text(text_flow),
                        caret_doc::MathContent::Math(caret_doc::MathNode {
                            id: NodeId::generate(),
                            kind: caret_doc::MathNodeKind::Symbol,
                            text: Some("x".to_owned()),
                            attributes: BTreeMap::new(),
                            children: Vec::new(),
                            extra: BTreeMap::new(),
                        }),
                    ],
                    extra: BTreeMap::new(),
                })],
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    }));
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;

    let (x_pt, y_pt, math_height) = {
        let snapshot = runtime.current_snapshot()?;
        let page = &snapshot.pages[0];
        let fragment = page
            .layout
            .math_fragments
            .first()
            .ok_or_else(|| std::io::Error::other("equation fragment is missing"))?;
        let left = page.margin_left_pt + f64::from(fragment.x_offset_pt);
        let top = page.margin_top_pt + f64::from(fragment.y_offset_pt);
        let right = left + f64::from(fragment.width_pt);
        let bottom = top + f64::from(fragment.height_pt);
        let mut hit_point = None;
        let mut y = top;
        while y <= bottom && hit_point.is_none() {
            let mut x = left;
            while x <= right {
                if snapshot.hit_test_math_text(0, x, y).is_some() {
                    hit_point = Some((x, y));
                    break;
                }
                x += 0.5;
            }
            y += 0.5;
        }
        let (x_pt, y_pt) = hit_point
            .ok_or_else(|| std::io::Error::other("environment TextFlow was not hittable"))?;
        (x_pt, y_pt, f64::from(fragment.height_pt))
    };
    let placed: Value = serde_json::from_str(&runtime.place_caret_at_page_json(0, x_pt, y_pt)?)?;
    assert_eq!(placed["mathText"], true);
    runtime
        .session
        .run(caret_engine::Command::SetMathTextSelection {
            anchor: 3,
            focus: 3,
        })?;
    let moved: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, false)?)?;
    assert!(runtime.session.math_tree_input_context().is_some());
    let caret_height = moved["caretGeometry"]["y1Pt"]
        .as_f64()
        .ok_or_else(|| std::io::Error::other("tree caret has no lower edge"))?
        - moved["caretGeometry"]["y0Pt"]
            .as_f64()
            .ok_or_else(|| std::io::Error::other("tree caret has no upper edge"))?;
    assert!(caret_height < math_height);

    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let full: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    let caret: Value = serde_json::from_str(&runtime.current_caret_json()?)?;
    assert_eq!(interaction["caretGeometry"]["xPt"], caret["xPt"]);
    assert_eq!(full["caretGeometry"]["xPt"], caret["xPt"]);
    assert!(caret["y1Pt"].as_f64() > caret["y0Pt"].as_f64());
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn space_only_math_tree_keeps_a_published_tree_caret() -> Result<(), Box<dyn std::error::Error>> {
    for source in [r"\,", r"\!"] {
        let mut runtime = DocumentViewRuntime::new_blank()?;
        runtime
            .session
            .run(caret_engine::Command::InsertInlineMath(source.to_owned()))?;
        runtime.session.run(caret_engine::Command::EnterMath(
            caret_engine::Direction::Backward,
        ))?;

        let full: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
        let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
        let caret: Value = serde_json::from_str(&runtime.current_caret_json()?)?;
        assert!(runtime.session.math_tree_input_context().is_some());
        assert!(caret["xPt"].as_f64().is_some(), "{source} has no caret x");
        let caret_height = caret["y1Pt"]
            .as_f64()
            .ok_or_else(|| std::io::Error::other("space-only math caret has no lower edge"))?
            - caret["y0Pt"]
                .as_f64()
                .ok_or_else(|| std::io::Error::other("space-only math caret has no upper edge"))?;
        assert!(caret_height > 0.0, "{source} has no caret height");
        assert_eq!(full["caretGeometry"]["xPt"], caret["xPt"]);
        assert_eq!(interaction["caretGeometry"]["xPt"], caret["xPt"]);
    }
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn inserting_mandatory_break_into_math_text_commits_and_publishes_both_lines()
-> Result<(), Box<dyn std::error::Error>> {
    let math_tree = caret_doc::MathTree {
        schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
        root: caret_doc::MathFlow {
            id: NodeId::generate(),
            content: vec![caret_doc::MathContent::Text(caret_doc::TextFlow {
                runs: vec![Run {
                    text: "ab".to_owned(),
                    language: None,
                    props: BTreeMap::new(),
                    extra: BTreeMap::new(),
                }],
                extra: BTreeMap::new(),
            })],
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    };
    let mut document = Document::blank();
    let equation_id = NodeId::generate();
    document.body.push(Block::Equation(caret_doc::Equation {
        id: equation_id.clone(),
        math_tree,
        extra: BTreeMap::new(),
    }));
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;

    let (x_pt, y_pt) = {
        let snapshot = runtime.current_snapshot()?;
        let page = &snapshot.pages[0];
        let fragment = page
            .layout
            .math_fragments
            .first()
            .ok_or_else(|| std::io::Error::other("equation fragment is missing"))?;
        let left = page.margin_left_pt + f64::from(fragment.x_offset_pt);
        let top = page.margin_top_pt + f64::from(fragment.y_offset_pt);
        let right = left + f64::from(fragment.width_pt);
        let bottom = top + f64::from(fragment.height_pt);
        let mut hit_point = None;
        let mut y = top;
        while y <= bottom && hit_point.is_none() {
            let mut x = left;
            while x <= right {
                if snapshot
                    .hit_test_math_text(0, x, y)
                    .is_some_and(|hit| hit.position.offset == 1)
                {
                    hit_point = Some((x, y));
                    break;
                }
                x += 0.5;
            }
            y += 0.5;
        }
        hit_point.ok_or_else(|| std::io::Error::other("equation TextFlow was not hittable"))?
    };
    let placed: Value = serde_json::from_str(&runtime.place_caret_at_page_json(0, x_pt, y_pt)?)?;
    assert_eq!(placed["mathText"], true);
    let generation_before = runtime.document_generation();
    runtime.insert_text_json("\u{0085}".to_owned())?;

    assert_eq!(runtime.document_generation(), generation_before + 1);
    let context = runtime
        .session
        .math_text_input_context()
        .ok_or_else(|| std::io::Error::other("mandatory break left the math text branch"))?;
    assert!(context.surrounding_text.contains('\u{0085}'));
    let caret: Value = serde_json::from_str(&runtime.current_caret_json()?)?;
    assert!(caret["y0Pt"].as_f64() > placed["caret"]["y0Pt"].as_f64());
    let second_line_hit = runtime
        .current_snapshot()?
        .hit_test_math_text(
            0,
            caret["xPt"].as_f64().ok_or("caret x is missing")?,
            (caret["y0Pt"].as_f64().ok_or("caret y0 is missing")?
                + caret["y1Pt"].as_f64().ok_or("caret y1 is missing")?)
                / 2.0,
        )
        .ok_or_else(|| std::io::Error::other("second line text was not hittable"))?;
    assert_eq!(second_line_hit.position.offset, 3);
    let page = runtime
        .current_snapshot()?
        .page_glyphs(0)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    let baselines = page
        .runs
        .iter()
        .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.baseline_y_pt))
        .collect::<Vec<_>>();
    let min_baseline = baselines
        .iter()
        .copied()
        .reduce(f64::min)
        .ok_or_else(|| std::io::Error::other("first-line glyph is missing"))?;
    let max_baseline = baselines
        .iter()
        .copied()
        .reduce(f64::max)
        .ok_or_else(|| std::io::Error::other("second-line glyph is missing"))?;
    assert!(
        max_baseline - min_baseline > 5.0,
        "glyph baselines: {baselines:?}; text: {:?}; generation: {}",
        context.surrounding_text,
        runtime.document_generation()
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn inline_environment_highlight_uses_layout_geometry_and_replaces_block_highlight()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    let Block::Paragraph(paragraph) = &mut document.body[0] else {
        return Err("blank document should start with a paragraph".into());
    };
    let prefix = "outside ";
    let text = "Latin العربية 日本語 mixed content ".repeat(24);
    let paragraph_id = paragraph.id.clone();
    paragraph.inlines = vec![
        text_flow(Run {
            text: prefix.to_owned(),
            language: None,
            props: BTreeMap::new(),
            extra: BTreeMap::new(),
        }),
        ParagraphContent::Environment(InlineEnvironment {
            id: NodeId::generate(),
            kind: InlineEnvironmentKind::Bold,
            definition_id: None,
            props: BTreeMap::new(),
            children: vec![text_flow(Run {
                text: text.clone(),
                language: None,
                props: BTreeMap::new(),
                extra: BTreeMap::new(),
            })],
            extra: BTreeMap::new(),
        }),
        text_flow(Run {
            text: " outside".to_owned(),
            language: None,
            props: BTreeMap::new(),
            extra: BTreeMap::new(),
        }),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let caret = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id: paragraph_id.clone(),
        offset: prefix.len(),
        affinity: caret_engine::Affinity::Downstream,
    };
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            caret_engine::Selection {
                anchor: caret.clone(),
                focus: caret,
            },
        )))?;

    let snapshot: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    let rectangles = snapshot["inlineEnvironmentHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("inline environment rectangles were omitted"))?;
    assert!(
        rectangles.len() > 1,
        "wrapped text should produce per-line rectangles"
    );
    assert_eq!(
        snapshot["blockEnvironmentHighlightRects"],
        serde_json::json!([])
    );
    assert!(rectangles.iter().all(|rectangle| {
        rectangle["x1Pt"].as_f64() > rectangle["x0Pt"].as_f64()
            && rectangle["y1Pt"].as_f64() > rectangle["y0Pt"].as_f64()
    }));
    let range = runtime
        .session
        .current_inline_environment()?
        .ok_or_else(|| std::io::Error::other("caret did not resolve the inline environment"))?;
    assert_eq!(range.start_utf8, prefix.len());
    assert_eq!(range.end_utf8, prefix.len() + text.len());
    let selection = caret_engine::Selection {
        anchor: caret_engine::Pos {
            story: range.story.clone(),
            paragraph_id: range.paragraph_id.clone(),
            offset: range.start_utf8,
            affinity: caret_engine::Affinity::Downstream,
        },
        focus: caret_engine::Pos {
            story: range.story,
            paragraph_id: range.paragraph_id,
            offset: range.end_utf8,
            affinity: caret_engine::Affinity::Upstream,
        },
    };
    let expected = runtime
        .current_snapshot()?
        .selection_geometry(&selection)
        .ok_or_else(|| std::io::Error::other("bidi environment selection has no geometry"))?
        .into_iter()
        .map(|rectangle| {
            serde_json::json!({
                "pageIndex": rectangle.page_index,
                "x0Pt": rectangle.x0_pt,
                "y0Pt": rectangle.y0_pt,
                "x1Pt": rectangle.x1_pt,
                "y1Pt": rectangle.y1_pt,
            })
        })
        .collect::<Vec<_>>();
    let actual = snapshot["inlineEnvironmentHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("inline highlight snapshot is not an array"))?;
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(expected) {
        assert_eq!(actual["pageIndex"], expected["pageIndex"]);
        for coordinate in ["x0Pt", "y0Pt", "x1Pt", "y1Pt"] {
            let actual = actual[coordinate]
                .as_f64()
                .ok_or_else(|| std::io::Error::other("inline rectangle coordinate is missing"))?;
            let expected = expected[coordinate]
                .as_f64()
                .ok_or_else(|| std::io::Error::other("expected rectangle coordinate is missing"))?;
            assert!(
                (actual - expected).abs() < 1e-6,
                "{coordinate} differs: {actual} != {expected}"
            );
        }
    }

    let outside = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id,
        offset: prefix.len() + text.len(),
        affinity: caret_engine::Affinity::Downstream,
    };
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            caret_engine::Selection {
                anchor: outside.clone(),
                focus: outside,
            },
        )))?;
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    assert_eq!(
        interaction["inlineEnvironmentHighlightRects"],
        serde_json::json!([])
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn run_property_environment_highlight_uses_its_inline_range()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    let Block::Paragraph(paragraph) = &mut document.body[0] else {
        return Err("blank document should start with a paragraph".into());
    };
    let paragraph_id = paragraph.id.clone();
    paragraph.inlines = vec![text_flow(Run {
        text: "underlined text".to_owned(),
        language: None,
        props: BTreeMap::from([("underline".to_owned(), Value::Bool(true))]),
        extra: BTreeMap::new(),
    })];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let caret = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id,
        offset: 3,
        affinity: caret_engine::Affinity::Downstream,
    };
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            caret_engine::Selection {
                anchor: caret.clone(),
                focus: caret,
            },
        )))?;

    let view = runtime.session.current_environment_view()?;
    assert_eq!(
        view.innermost_inline().map(|entry| entry.source),
        Some(caret_engine::EnvironmentSource::RunProperty)
    );
    assert_eq!(
        view.innermost_inline().map(|entry| entry.kind),
        Some(caret_engine::EnvironmentKind::Underline)
    );

    let snapshot: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    let rectangles = snapshot["inlineEnvironmentHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("inline environment rectangles were omitted"))?;
    assert_eq!(rectangles.len(), 1);
    assert!(rectangles[0]["x1Pt"].as_f64() > rectangles[0]["x0Pt"].as_f64());
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn empty_inline_environment_does_not_hide_visible_block_highlight()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    let section_id = NodeId::generate();
    let mut paragraph = Paragraph::empty(NodeId::generate());
    let paragraph_id = paragraph.id.clone();
    paragraph.inlines = vec![ParagraphContent::Environment(InlineEnvironment {
        id: NodeId::generate(),
        kind: InlineEnvironmentKind::Bold,
        definition_id: None,
        props: BTreeMap::new(),
        children: Vec::new(),
        extra: BTreeMap::new(),
    })];
    document.body = vec![Block::Environment(BlockEnvironment {
        id: section_id,
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        title: Some(Paragraph::empty(NodeId::generate())),
        children: vec![Block::Paragraph(paragraph)],
        alignment: None,
        extra: BTreeMap::new(),
    })];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let position = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id,
        offset: 0,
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

    let snapshot: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    assert_eq!(
        snapshot["inlineEnvironmentHighlightRects"],
        serde_json::json!([])
    );
    assert!(
        snapshot["blockEnvironmentHighlightRects"]
            .as_array()
            .is_some_and(|rectangles| !rectangles.is_empty())
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn block_environment_geometry_is_emitted_as_page_fragments()
-> Result<(), Box<dyn std::error::Error>> {
    let environment_id = NodeId::generate();
    let children = (0..80)
        .map(|_| Block::Paragraph(Paragraph::empty(NodeId::generate())))
        .collect();
    let mut document = Document::blank();
    document.body = vec![Block::Environment(BlockEnvironment {
        id: environment_id.clone(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        title: Some(Paragraph::empty(NodeId::generate())),
        children,
        alignment: None,
        extra: BTreeMap::new(),
    })];

    let mut runtime = DocumentViewRuntime::new(document)?;
    let snapshot: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    let ranges = snapshot["blockEnvironmentHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("focus rectangles were omitted"))?;

    let page_indices = ranges
        .iter()
        .filter_map(|range| range["pageIndex"].as_u64())
        .collect::<std::collections::BTreeSet<_>>();
    assert!(page_indices.len() > 1, "the environment should span pages");
    assert!(ranges.iter().all(|range| {
        range["x1Pt"].as_f64() > range["x0Pt"].as_f64()
            && range["y1Pt"].as_f64() > range["y0Pt"].as_f64()
    }));

    let layout = runtime.current_snapshot()?;
    let environment_ranges = layout
        .environment_ranges
        .iter()
        .filter(|range| range.environment_id == environment_id)
        .collect::<Vec<_>>();
    assert_eq!(ranges.len(), environment_ranges.len());
    assert_eq!(environment_ranges.len(), page_indices.len());
    for (snapshot_range, layout_range) in ranges.iter().zip(&environment_ranges) {
        assert_eq!(
            snapshot_range["pageIndex"].as_u64(),
            Some(layout_range.page_index as u64)
        );
        assert_eq!(snapshot_range["x0Pt"].as_f64(), Some(layout_range.x0_pt));
        assert_eq!(snapshot_range["y0Pt"].as_f64(), Some(layout_range.y0_pt));
        assert_eq!(snapshot_range["x1Pt"].as_f64(), Some(layout_range.x1_pt));
        assert_eq!(snapshot_range["y1Pt"].as_f64(), Some(layout_range.y1_pt));
        let page = &layout.pages[layout_range.page_index];
        assert!(layout_range.x0_pt >= 0.0 && layout_range.x1_pt <= page.width_pt);
        assert!(layout_range.y0_pt >= 0.0 && layout_range.y1_pt <= page.height_pt);
    }
    assert!(environment_ranges.windows(2).all(|ranges| {
        ranges[0].page_index < ranges[1].page_index
            && ranges[0].y0_pt < ranges[0].y1_pt
            && ranges[1].y0_pt < ranges[1].y1_pt
    }));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn visible_page_rasterization_returns_binary_glyph_images() -> Result<(), Box<dyn std::error::Error>>
{
    let mut document = Document::blank();
    let Block::Paragraph(paragraph) = &mut document.body[0] else {
        panic!("blank document should contain a paragraph");
    };
    paragraph.inlines = vec![text_flow(Run {
        text: "A".to_owned(),
        language: Some("en".to_owned()),
        props: Default::default(),
        extra: Default::default(),
    })];
    let mut runtime = DocumentViewRuntime::new(document)?;

    let page = runtime.rasterize_page_glyphs(0, 1.0, [0.25, 0.75], [32, 32, 32, 255])?;
    assert_eq!(page.page_index, 0);
    assert_eq!(page.document_generation, 0);
    assert!(page.font_generation > 0);
    assert_eq!(page.images.len(), 1);
    assert_eq!(page.placements.len(), 1);
    assert_eq!(page.placements[0].image_index, 0);
    assert!(page.images[0].pixels.len() > 4);
    assert!(page.images[0].pixels.as_chunks::<4>().1.is_empty());
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn rejected_edit_and_invalid_page_requests_preserve_the_published_document()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    let snapshot = runtime.insert_text_json("valid".to_owned())?;
    let selection = runtime.session.selection().clone();

    assert_eq!(
        runtime.insert_text_json("invalid\ninput".to_owned()),
        Err("text.insert: edit.newline_requires_paragraph_command".to_owned())
    );
    assert_eq!(
        runtime.rasterize_page_glyphs(usize::MAX, 1.0, [0.0, 0.0], [0, 0, 0, 255]),
        Err("layout.glyphs.invalid_page_index".to_owned())
    );
    assert_eq!(
        runtime.rasterize_page_glyphs(0, f64::NAN, [0.0, 0.0], [0, 0, 0, 255]),
        Err("layout.glyphs.invalid_raster_geometry".to_owned())
    );
    assert_eq!(runtime.place_caret_at_page_json(0, f64::NAN, 73.0)?, "null");
    assert_eq!(runtime.session.selection(), &selection);
    assert_eq!(runtime.layout_snapshot_json()?, snapshot);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn ordinary_same_paragraph_input_reuses_the_rest_of_the_document_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("first paragraph".to_owned())?;
    runtime.split_paragraph_json()?;
    runtime.insert_text_json("unchanged paragraph".to_owned())?;
    runtime.split_paragraph_json()?;
    runtime.insert_text_json("active paragraph".to_owned())?;

    let updated: Value = serde_json::from_str(&runtime.insert_text_json("!".to_owned())?)?;
    assert_eq!(updated["paragraphs"][0]["text"], "first paragraph");
    assert_eq!(updated["paragraphs"][1]["text"], "unchanged paragraph");
    assert_eq!(updated["paragraphs"][2]["text"], "active paragraph!");

    let incremental = runtime
        .last_snapshot
        .as_deref()
        .ok_or("incremental layout snapshot was not installed")?;
    let full = runtime.layout.layout_session(&runtime.session)?;
    assert_eq!(
        caret_engine::DocumentLayoutView::from(incremental),
        caret_engine::DocumentLayoutView::from(&full)
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn paragraph_split_and_single_paragraph_paste_reuse_untouched_layouts()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("first paragraph".to_owned())?;
    runtime.split_paragraph_json()?;
    runtime.insert_text_json("active paragraph".to_owned())?;

    let split: Value = serde_json::from_str(&runtime.split_paragraph_json()?)?;
    assert_eq!(split["paragraphs"].as_array().map(Vec::len), Some(3));
    let split_layout = runtime
        .last_snapshot
        .as_deref()
        .ok_or("split layout snapshot was not installed")?;
    let full_after_split = runtime.layout.layout_session(&runtime.session)?;
    assert_eq!(
        caret_engine::DocumentLayoutView::from(split_layout),
        caret_engine::DocumentLayoutView::from(&full_after_split)
    );

    let pasted: Value =
        serde_json::from_str(&runtime.paste_text_json("multi-line\npaste".to_owned())?)?;
    assert_eq!(pasted["paragraphs"].as_array().map(Vec::len), Some(4));
    let paste_layout = runtime
        .last_snapshot
        .as_deref()
        .ok_or("paste layout snapshot was not installed")?;
    let full_after_paste = runtime.layout.layout_session(&runtime.session)?;
    assert_eq!(
        caret_engine::DocumentLayoutView::from(paste_layout),
        caret_engine::DocumentLayoutView::from(&full_after_paste)
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn ordinary_input_delta_contains_only_the_changed_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("first".to_owned())?;
    runtime.split_paragraph_json()?;
    runtime.insert_text_json("second".to_owned())?;

    let delta: Value = serde_json::from_str(&runtime.insert_text_delta_json("!".to_owned())?)?;
    assert_eq!(delta["partial"], true);
    assert_eq!(delta["paragraphs"].as_array().map(Vec::len), Some(1));
    assert_eq!(delta["paragraphs"][0]["text"], "second!");
    assert_eq!(delta["pages"].as_array().map(Vec::len), Some(1));

    let full: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    assert_eq!(full["paragraphs"].as_array().map(Vec::len), Some(2));
    assert_eq!(full["paragraphs"][0]["text"], "first");
    assert_eq!(full["paragraphs"][1]["text"], "second!");
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn invalid_model_is_rejected_and_unknown_content_does_not_publish_a_partial_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let mut invalid = Document::blank();
    invalid.page_sections.clear();
    assert!(matches!(
        DocumentViewRuntime::new(invalid),
        Err(error) if error.starts_with("edit.invalid_document:")
    ));

    let mut future = Document::blank();
    future.body.push(Block::Opaque(caret_doc::OpaqueNode {
        raw: serde_json::json!({"type": "futureBlock", "payload": true}),
    }));
    let mut runtime = DocumentViewRuntime::new(future)?;
    assert_eq!(
        runtime.layout_snapshot_json(),
        Err("layout.unsupported_content".to_owned())
    );
    assert!(runtime.last_snapshot.is_none());
    assert_eq!(runtime.session.document_generation(), 0);
    Ok(())
}

/// 构造带一个文本片段的段落。
fn paragraph_with_id(id: &NodeId, text: &str) -> Paragraph {
    let mut paragraph = Paragraph::empty(id.clone());
    paragraph.inlines = vec![ParagraphContent::Text(TextFlow {
        runs: vec![Run {
            text: text.to_owned(),
            language: None,
            props: BTreeMap::new(),
            extra: BTreeMap::new(),
        }],
        extra: BTreeMap::new(),
    })];
    paragraph
}

/// 构造带一个文本片段的显示公式块。
fn equation_block(id: &NodeId, text: &str) -> Block {
    Block::Equation(Equation {
        id: id.clone(),
        math_tree: MathTree {
            schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
            root: MathFlow {
                id: NodeId::generate(),
                content: vec![MathContent::Text(TextFlow {
                    runs: vec![Run {
                        text: text.to_owned(),
                        language: None,
                        props: BTreeMap::new(),
                        extra: BTreeMap::new(),
                    }],
                    extra: BTreeMap::new(),
                })],
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    })
}

/// 构造带两行的 Align 块，用于块级结构选区几何断言。
fn align_block(id: &NodeId) -> Block {
    Block::Align(Align {
        id: id.clone(),
        rows: ["a&=b", "c&=d"]
            .iter()
            .map(|text| MathAlignRow {
                id: NodeId::generate(),
                cells: vec![MathTree {
                    schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                    root: MathFlow {
                        id: NodeId::generate(),
                        content: vec![MathContent::Text(TextFlow {
                            runs: vec![Run {
                                text: (*text).to_owned(),
                                language: None,
                                props: BTreeMap::new(),
                                extra: BTreeMap::new(),
                            }],
                            extra: BTreeMap::new(),
                        })],
                        extra: BTreeMap::new(),
                    },
                    extra: BTreeMap::new(),
                }],
                extra: BTreeMap::new(),
            })
            .collect(),
        extra: BTreeMap::new(),
    })
}

fn collapsed_selection(paragraph_id: &NodeId, offset: usize) -> caret_engine::Selection {
    let position = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id: paragraph_id.clone(),
        offset,
        affinity: caret_engine::Affinity::Upstream,
    };
    caret_engine::Selection {
        anchor: position.clone(),
        focus: position,
    }
}

fn rectangle_close(
    actual: &(i64, f64, f64, f64, f64),
    expected: (i64, f64, f64, f64, f64),
) -> bool {
    actual.0 == expected.0
        && (actual.1 - expected.1).abs() < 1e-9
        && (actual.2 - expected.2).abs() < 1e-9
        && (actual.3 - expected.3).abs() < 1e-9
        && (actual.4 - expected.4).abs() < 1e-9
}

/// 连续扩选直到公式块被结构范围覆盖；单步的边界停靠不属于本测试的契约。
fn extend_until_math_selected(
    runtime: &mut DocumentViewRuntime,
    forward: bool,
    math_id: &NodeId,
) -> Result<(), Box<dyn std::error::Error>> {
    for _ in 0..4 {
        if runtime.session.selected_atomic_blocks() == std::slice::from_ref(math_id) {
            return Ok(());
        }
        runtime.move_visual_caret_json(forward, true)?;
    }
    Err(std::io::Error::other("structural extension did not cover the equation").into())
}

fn rectangle_tuples(value: &Value) -> Vec<(i64, f64, f64, f64, f64)> {
    value
        .as_array()
        .map(|rectangles| {
            rectangles
                .iter()
                .map(|rectangle| {
                    (
                        rectangle["pageIndex"].as_i64().unwrap_or_default(),
                        rectangle["x0Pt"].as_f64().unwrap_or_default(),
                        rectangle["y0Pt"].as_f64().unwrap_or_default(),
                        rectangle["x1Pt"].as_f64().unwrap_or_default(),
                        rectangle["y1Pt"].as_f64().unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn structural_selection_geometry_covers_equation_hosts_across_host_boundaries()
-> Result<(), Box<dyn std::error::Error>> {
    let before_id = NodeId::generate();
    let after_id = NodeId::generate();
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_id(&before_id, "before")),
        equation_block(&math_id, "x"),
        Block::Paragraph(paragraph_with_id(&after_id, "after")),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let page = runtime.current_snapshot()?.pages[0].clone();
    let math_rectangles = runtime
        .current_snapshot()?
        .atomic_block_geometry(std::slice::from_ref(&math_id))
        .ok_or_else(|| std::io::Error::other("equation fragment is missing"))?;
    assert_eq!(math_rectangles.len(), 1);
    let math_rectangle = math_rectangles[0];
    let math_tuple = (
        i64::try_from(math_rectangle.page_index)?,
        math_rectangle.x0_pt,
        math_rectangle.y0_pt,
        math_rectangle.x1_pt,
        math_rectangle.y1_pt,
    );
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            collapsed_selection(&before_id, "before".len()),
        )))?;

    // 第一次 Shift+Right：公式整体进入结构选区，选区层由公式整栏矩形表示。
    let first: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, true)?)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&math_id)
    );
    assert!(
        runtime.session.structure_selection_range().is_some(),
        "cross-host selection must publish structural endpoints"
    );
    let first_rectangles = rectangle_tuples(&first["selectionRects"]);
    assert_eq!(
        first_rectangles.len(),
        1,
        "the selected equation must be the only visible selection geometry"
    );
    assert!(
        rectangle_close(&first_rectangles[0], math_tuple),
        "selection geometry must match the equation host rectangle"
    );
    assert!(
        (math_rectangle.x1_pt - (page.width_pt - page.margin_right_pt)).abs() < 1e-9
            && (math_rectangle.x0_pt - page.margin_left_pt).abs() < 1e-9,
        "the equation selection must span the page content width"
    );
    assert_eq!(
        first["mathBlockHighlightRects"],
        serde_json::json!([]),
        "a structural selection belongs to the selection layer, not the block highlight layer"
    );

    // 继续 Shift+Right：结构范围保留公式并延伸到后一段文字。
    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&math_id)
    );
    assert_eq!(runtime.session.selection().focus.paragraph_id, after_id);
    let extended: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, true)?)?;
    let extended_rectangles = rectangle_tuples(&extended["selectionRects"]);
    assert!(
        extended_rectangles
            .iter()
            .any(|rectangle| rectangle_close(rectangle, math_tuple)),
        "the equation rectangle must survive further extension"
    );
    assert!(
        extended_rectangles
            .iter()
            .any(|(_, x0, _, x1, _)| { (x1 - x0) < (math_rectangle.x1_pt - math_rectangle.x0_pt) }),
        "extension into the following paragraph must add its text rectangle"
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn structural_selection_geometry_covers_align_hosts_across_host_boundaries()
-> Result<(), Box<dyn std::error::Error>> {
    let before_id = NodeId::generate();
    let after_id = NodeId::generate();
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_id(&before_id, "before")),
        align_block(&math_id),
        Block::Paragraph(paragraph_with_id(&after_id, "after")),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let page = runtime.current_snapshot()?.pages[0].clone();
    let math_rectangles = runtime
        .current_snapshot()?
        .atomic_block_geometry(std::slice::from_ref(&math_id))
        .ok_or_else(|| std::io::Error::other("align fragment is missing"))?;
    assert!(!math_rectangles.is_empty());
    let math_tuples = math_rectangles
        .iter()
        .map(|rectangle| {
            (
                i64::try_from(rectangle.page_index).unwrap_or_default(),
                rectangle.x0_pt,
                rectangle.y0_pt,
                rectangle.x1_pt,
                rectangle.y1_pt,
            )
        })
        .collect::<Vec<_>>();
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            collapsed_selection(&before_id, "before".len()),
        )))?;

    // 第一次 Shift+Right：Align 整体进入结构选区，选区层由所有行矩形表示。
    let first: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, true)?)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&math_id)
    );
    assert!(
        runtime.session.structure_selection_range().is_some(),
        "cross-host selection must publish structural endpoints"
    );
    let first_rectangles = rectangle_tuples(&first["selectionRects"]);
    assert_eq!(
        first_rectangles.len(),
        math_tuples.len(),
        "the selected align rows must be the only visible selection geometry"
    );
    for (actual, expected) in first_rectangles.iter().zip(&math_tuples) {
        assert!(
            rectangle_close(actual, *expected),
            "selection geometry must match every align row rectangle"
        );
    }
    for rectangle in &math_rectangles {
        assert!(
            (rectangle.x1_pt - (page.width_pt - page.margin_right_pt)).abs() < 1e-9
                && (rectangle.x0_pt - page.margin_left_pt).abs() < 1e-9,
            "the align selection must span the page content width"
        );
    }
    assert_eq!(
        first["mathBlockHighlightRects"],
        serde_json::json!([]),
        "a structural selection belongs to the selection layer, not the block highlight layer"
    );

    // 继续 Shift+Right：结构范围保留 Align 并延伸到后一段文字。
    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&math_id)
    );
    assert_eq!(runtime.session.selection().focus.paragraph_id, after_id);
    let extended: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, true)?)?;
    let extended_rectangles = rectangle_tuples(&extended["selectionRects"]);
    for expected in &math_tuples {
        assert!(
            extended_rectangles
                .iter()
                .any(|rectangle| rectangle_close(rectangle, *expected)),
            "every align row rectangle must survive further extension"
        );
    }
    assert!(
        extended_rectangles.iter().any(|(_, x0, _, x1, _)| {
            (x1 - x0) < (page.width_pt - page.margin_left_pt - page.margin_right_pt)
        }),
        "extension into the following paragraph must add its text rectangle"
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn block_edge_structural_selection_geometry_resolves_without_a_preceding_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    let after_id = NodeId::generate();
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        equation_block(&math_id, "x"),
        Block::Paragraph(paragraph_with_id(&after_id, "after")),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let math_rectangle = runtime
        .current_snapshot()?
        .atomic_block_geometry(std::slice::from_ref(&math_id))
        .and_then(|rectangles| rectangles.first().copied())
        .ok_or_else(|| std::io::Error::other("equation fragment is missing"))?;
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            collapsed_selection(&after_id, 0),
        )))?;

    extend_until_math_selected(&mut runtime, false, &math_id)?;
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    assert!(
        runtime
            .session
            .structure_selection_range()
            .is_some_and(|(anchor, focus)| {
                [anchor, focus].into_iter().any(|endpoint| {
                    matches!(
                        endpoint,
                        caret_engine::DocumentRangeEndpoint::BlockEdge {
                            side: caret_engine::Direction::Backward,
                            ..
                        }
                    )
                })
            }),
        "an equation without a preceding paragraph must use the block backward edge"
    );
    let bounds = runtime
        .session
        .structure_selection_text_bounds()
        .ok_or_else(|| std::io::Error::other("block edge text bounds are missing"))?;
    assert_eq!(bounds.0.paragraph_id, after_id);
    assert_eq!(bounds.1.paragraph_id, after_id);
    let interaction_rectangles = rectangle_tuples(&interaction["selectionRects"]);
    assert_eq!(interaction_rectangles.len(), 1);
    assert!(rectangle_close(
        &interaction_rectangles[0],
        (
            i64::try_from(math_rectangle.page_index)?,
            math_rectangle.x0_pt,
            math_rectangle.y0_pt,
            math_rectangle.x1_pt,
            math_rectangle.y1_pt,
        )
    ));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn block_edge_forward_endpoint_projects_a_trailing_equation_selection()
-> Result<(), Box<dyn std::error::Error>> {
    let before_id = NodeId::generate();
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_id(&before_id, "before")),
        equation_block(&math_id, "x"),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let math_rectangle = runtime
        .current_snapshot()?
        .atomic_block_geometry(std::slice::from_ref(&math_id))
        .and_then(|rectangles| rectangles.first().copied())
        .ok_or_else(|| std::io::Error::other("equation fragment is missing"))?;
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            collapsed_selection(&before_id, "before".len()),
        )))?;

    extend_until_math_selected(&mut runtime, true, &math_id)?;
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let bounds = runtime
        .session
        .structure_selection_text_bounds()
        .ok_or_else(|| std::io::Error::other("block edge text bounds are missing"))?;
    assert_eq!(bounds.0.paragraph_id, before_id);
    assert_eq!(bounds.1.paragraph_id, before_id);
    assert!(
        runtime
            .session
            .structure_selection_range()
            .is_some_and(|(anchor, focus)| {
                [anchor, focus].into_iter().any(|endpoint| {
                    matches!(
                        endpoint,
                        caret_engine::DocumentRangeEndpoint::BlockEdge {
                            side: caret_engine::Direction::Forward,
                            ..
                        }
                    )
                })
            }),
        "a trailing equation selection must include the block forward edge"
    );
    let rectangles = rectangle_tuples(&interaction["selectionRects"]);
    assert_eq!(rectangles.len(), 1);
    assert!(rectangle_close(
        &rectangles[0],
        (
            i64::try_from(math_rectangle.page_index)?,
            math_rectangle.x0_pt,
            math_rectangle.y0_pt,
            math_rectangle.x1_pt,
            math_rectangle.y1_pt,
        )
    ));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn equation_selection_inside_a_section_suppresses_block_and_inline_highlights()
-> Result<(), Box<dyn std::error::Error>> {
    let section_id = NodeId::generate();
    let title_id = NodeId::generate();
    let p0_id = NodeId::generate();
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![Block::Environment(BlockEnvironment {
        id: section_id.clone(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        title: Some(paragraph_with_id(&title_id, "title")),
        children: vec![
            Block::Paragraph(paragraph_with_id(&p0_id, "p0")),
            equation_block(&math_id, "x"),
        ],
        alignment: None,
        extra: BTreeMap::new(),
    })];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let math_rectangle = runtime
        .current_snapshot()?
        .atomic_block_geometry(std::slice::from_ref(&math_id))
        .and_then(|rectangles| rectangles.first().copied())
        .ok_or_else(|| std::io::Error::other("equation fragment is missing"))?;
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            collapsed_selection(&p0_id, "p0".len()),
        )))?;

    extend_until_math_selected(&mut runtime, true, &math_id)?;
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;

    // 该范围一端是公式块外侧边界：`structure_selection()` 为 `None`，但结构选区实际存在。
    assert!(runtime.session.has_structure_selection());
    assert!(runtime.session.structure_selection().is_none());
    assert!(
        runtime
            .session
            .structure_selection_range()
            .is_some_and(|(_, focus)| matches!(
                focus,
                caret_engine::DocumentRangeEndpoint::BlockEdge { .. }
            )),
        "the regression case needs a block edge endpoint"
    );
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&math_id)
    );
    assert!(runtime.session.selected_block_environment().is_none());
    // 结构选区激活时不得回落到外层 Section 的块高亮、公式块高亮或行内空槽。
    assert_eq!(
        interaction["blockEnvironmentHighlightRects"],
        serde_json::json!([])
    );
    assert_eq!(
        interaction["mathBlockHighlightRects"],
        serde_json::json!([])
    );
    assert_eq!(
        interaction["inlineEnvironmentHighlightRects"],
        serde_json::json!([])
    );
    assert!(!runtime.session.has_pending_inline_style());
    // 选中的公式只由选区层对象矩形呈现。
    let rectangles = rectangle_tuples(&interaction["selectionRects"]);
    assert_eq!(rectangles.len(), 1);
    assert!(rectangle_close(
        &rectangles[0],
        (
            i64::try_from(math_rectangle.page_index)?,
            math_rectangle.x0_pt,
            math_rectangle.y0_pt,
            math_rectangle.x1_pt,
            math_rectangle.y1_pt,
        )
    ));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn replacing_an_equation_only_structural_range_publishes_a_full_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let before_id = NodeId::generate();
    let after_id = NodeId::generate();
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_id(&before_id, "before")),
        equation_block(&math_id, "x"),
        Block::Paragraph(paragraph_with_id(&after_id, "after")),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            collapsed_selection(&before_id, "before".len()),
        )))?;
    runtime.move_visual_caret_json(true, true)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&math_id)
    );
    assert!(runtime.session.selected_block_environment().is_none());

    // 只覆盖公式块的结构范围也必须发布完整快照，不能走单段增量路径。
    let result: Value = serde_json::from_str(&runtime.insert_text_delta_json("Z".to_owned())?)?;
    assert!(
        result.get("partial").is_none(),
        "a structural replacement must not publish a delta view"
    );
    assert!(
        result.get("baseDocumentGeneration").is_none(),
        "a structural replacement must not publish delta base metadata"
    );
    assert_eq!(result["documentGeneration"], "1");
    let paragraphs = result["paragraphs"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("full snapshot paragraphs are missing"))?
        .iter()
        .map(|paragraph| paragraph["text"].as_str().unwrap_or_default().to_owned())
        .collect::<Vec<_>>();
    // 两端文本端点与纯文本跨段替换一致：合并两端段落后在切口插入，公式块移除。
    assert_eq!(paragraphs, ["beforeZafter"]);
    // 文档中不再有公式块，替换后的插入点折叠在合并段落切口处。
    assert!(
        runtime
            .session
            .document()
            .body
            .iter()
            .all(|block| { matches!(block, Block::Paragraph(_)) })
    );
    assert!(!runtime.session.has_structure_selection());
    assert!(runtime.session.selected_atomic_blocks().is_empty());
    let selection = runtime.session.selection();
    assert_eq!(selection.anchor, selection.focus);
    assert_eq!(selection.focus.paragraph_id, before_id);
    assert_eq!(selection.focus.offset, "beforeZ".len());
    assert_eq!(runtime.document().body.len(), 1);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn incremental_and_full_snapshots_publish_equal_structural_selection_geometry()
-> Result<(), Box<dyn std::error::Error>> {
    let before_id = NodeId::generate();
    let after_id = NodeId::generate();
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_id(&before_id, "before")),
        equation_block(&math_id, "x"),
        Block::Paragraph(paragraph_with_id(&after_id, "after")),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            collapsed_selection(&before_id, "before".len()),
        )))?;
    runtime.move_visual_caret_json(true, true)?;
    runtime.move_visual_caret_json(true, true)?;
    let full: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    let generation = runtime
        .last_snapshot
        .as_ref()
        .ok_or_else(|| std::io::Error::other("layout snapshot is missing"))?
        .document_generation;

    let delta: Value = serde_json::from_str(
        &runtime.layout_snapshot_json_with_delta(Some((&after_id, 0, generation)))?,
    )?;
    assert_eq!(delta["partial"], true);
    assert_eq!(delta["documentGeneration"], full["documentGeneration"]);
    assert_eq!(delta["fontGeneration"], full["fontGeneration"]);
    assert_eq!(delta["selectionRects"], full["selectionRects"]);
    assert_eq!(
        delta["mathBlockHighlightRects"],
        full["mathBlockHighlightRects"]
    );
    assert_eq!(
        delta["blockEnvironmentHighlightRects"],
        full["blockEnvironmentHighlightRects"]
    );
    assert_eq!(
        delta["inlineEnvironmentHighlightRects"],
        full["inlineEnvironmentHighlightRects"]
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn plain_arrow_collapses_a_structural_selection_instead_of_moving_from_its_focus()
-> Result<(), Box<dyn std::error::Error>> {
    let before_id = NodeId::generate();
    let after_id = NodeId::generate();
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_id(&before_id, "before")),
        equation_block(&math_id, "x"),
        Block::Paragraph(paragraph_with_id(&after_id, "after")),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            collapsed_selection(&before_id, "before".len()),
        )))?;

    // 布局候选路径的 Shift+Right 把公式对象纳入文本范围：终点是公式后段落起点。
    runtime.move_visual_caret_json(true, true)?;
    assert!(runtime.session.has_structure_selection());

    let collapsed: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, false)?)?;

    // 普通 Right 折叠到范围终点并停靠在公式后边界，而不是从焦点再前移一个字符。
    assert!(!runtime.session.has_structure_selection());
    assert!(runtime.session.selected_atomic_blocks().is_empty());
    assert_eq!(
        runtime.session.selection().anchor,
        runtime.session.selection().focus
    );
    assert_eq!(runtime.session.selection().focus.paragraph_id, after_id);
    assert_eq!(runtime.session.selection().focus.offset, 0);
    assert_eq!(
        collapsed["selectionRects"],
        serde_json::json!([]),
        "折叠后不应继续绘制结构选区矩形"
    );

    // 折叠消费了本次按键；再从折叠落点按 Right 正常前进一个视觉步长。
    runtime
        .move_visual_caret_json(true, false)
        .map_err(|e| format!("right: {e}"))?;
    assert_eq!(runtime.session.selection().focus.paragraph_id, after_id);
    assert_eq!(runtime.session.selection().focus.offset, 1);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn plain_left_collapses_a_text_structural_selection_to_its_document_start()
-> Result<(), Box<dyn std::error::Error>> {
    let before_id = NodeId::generate();
    let after_id = NodeId::generate();
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_id(&before_id, "before")),
        equation_block(&math_id, "x"),
        Block::Paragraph(paragraph_with_id(&after_id, "after")),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            collapsed_selection(&before_id, "before".len()),
        )))?;
    // 两次 Shift+Right：先覆盖公式，再把焦点写进后一段文字。
    runtime.move_visual_caret_json(true, true)?;
    runtime.move_visual_caret_json(true, true)?;
    assert!(runtime.session.has_structure_selection());
    assert_eq!(runtime.session.selection().focus.paragraph_id, after_id);

    runtime
        .move_visual_caret_json(false, false)
        .map_err(|e| format!("left: {e}"))?;

    // Left 折叠到结构范围起点（前一端段落末尾），而不是从焦点向左退一个字符。
    assert!(!runtime.session.has_structure_selection());
    assert_eq!(
        runtime.session.selection().anchor,
        runtime.session.selection().focus
    );
    assert_eq!(runtime.session.selection().focus.paragraph_id, before_id);
    assert_eq!(runtime.session.selection().focus.offset, "before".len());
    Ok(())
}

fn empty_inline_math_runtime(
    font_size_centipoints: u16,
) -> Result<(DocumentViewRuntime, NodeId), Box<dyn std::error::Error>> {
    let mut paragraph = Paragraph::empty(NodeId::generate());
    paragraph.inlines = vec![
        ParagraphContent::Text(TextFlow {
            runs: vec![Run {
                text: "A".to_owned(),
                language: None,
                props: BTreeMap::new(),
                extra: BTreeMap::new(),
            }],
            extra: BTreeMap::new(),
        }),
        ParagraphContent::Math(InlineMath {
            id: NodeId::generate(),
            math_tree: MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root: MathFlow {
                    id: NodeId::generate(),
                    content: Vec::new(),
                    extra: BTreeMap::new(),
                },
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        }),
        ParagraphContent::Text(TextFlow {
            runs: vec![Run {
                text: "B".to_owned(),
                language: None,
                props: BTreeMap::new(),
                extra: BTreeMap::new(),
            }],
            extra: BTreeMap::new(),
        }),
    ];
    let paragraph_id = paragraph.id.clone();
    let mut document = Document::blank();
    document.global_settings.default_font_size_centipoints = font_size_centipoints;
    document.body = vec![Block::Paragraph(paragraph)];
    Ok((DocumentViewRuntime::new(document)?, paragraph_id))
}

fn focus_empty_inline_math(
    runtime: &mut DocumentViewRuntime,
    paragraph_id: &NodeId,
) -> Result<(), Box<dyn std::error::Error>> {
    let position = caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id: paragraph_id.clone(),
        offset: 1,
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
    runtime.session.run(caret_engine::Command::EnterMath(
        caret_engine::Direction::Forward,
    ))?;
    runtime.layout_snapshot_json()?;
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn empty_inline_math_focus_publishes_the_shared_insertion_slot()
-> Result<(), Box<dyn std::error::Error>> {
    // 0.01/0.9pt 覆盖合法下端点与插入槽宽度下限；9/12/20pt 覆盖常规字号。
    for font_size_centipoints in [1u16, 90, 900, 1200, 2000] {
        let (mut runtime, paragraph_id) = empty_inline_math_runtime(font_size_centipoints)?;
        let body_caret = caret_engine::Pos {
            story: caret_engine::StoryId::Body,
            paragraph_id: paragraph_id.clone(),
            offset: 0,
            affinity: caret_engine::Affinity::Downstream,
        };
        runtime
            .session
            .run(caret_engine::Command::SetSelection(Some(
                caret_engine::Selection {
                    anchor: body_caret.clone(),
                    focus: body_caret,
                },
            )))?;
        let body_interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
        assert_eq!(
            body_interaction["caretGeometry"]["fontSizeCentipoints"],
            font_size_centipoints
        );

        focus_empty_inline_math(&mut runtime, &paragraph_id)?;
        let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
        let caret_x = interaction["caretGeometry"]["xPt"]
            .as_f64()
            .ok_or_else(|| std::io::Error::other("empty inline math caret is missing"))?;
        let rectangles = interaction["inlineEnvironmentHighlightRects"]
            .as_array()
            .ok_or_else(|| std::io::Error::other("inline highlight was omitted"))?;
        assert_eq!(rectangles.len(), 1);
        let x0 = rectangles[0]["x0Pt"]
            .as_f64()
            .ok_or_else(|| std::io::Error::other("slot x0 is missing"))?;
        let x1 = rectangles[0]["x1Pt"]
            .as_f64()
            .ok_or_else(|| std::io::Error::other("slot x1 is missing"))?;
        let expected_width = (f64::from(font_size_centipoints) / 100.0 * 0.5).max(4.0);
        assert!(
            (x1 - x0 - expected_width).abs() < 1e-6,
            "slot width mismatch at {font_size_centipoints}: {x0}..{x1}"
        );
        assert!(
            ((x0 + x1) / 2.0 - caret_x).abs() < 1e-6,
            "slot must be centered on the math caret at {font_size_centipoints}"
        );
        assert_eq!(interaction["selectionRects"], serde_json::json!([]));
        assert_eq!(
            interaction["mathBlockHighlightRects"],
            serde_json::json!([])
        );
    }

    // 与待输入格式槽完全同宽（12pt 时都是 6pt）。
    let (mut math_runtime, paragraph_id) = empty_inline_math_runtime(1200)?;
    focus_empty_inline_math(&mut math_runtime, &paragraph_id)?;
    let math_snapshot: Value = serde_json::from_str(&math_runtime.layout_snapshot_json()?)?;
    let math_rectangles = math_snapshot["inlineEnvironmentHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("empty inline math highlight is missing"))?;
    let mut pending_runtime = DocumentViewRuntime::new_blank()?;
    pending_runtime
        .session
        .run(caret_engine::Command::ToggleInlineFormat(
            InlineEnvironmentKind::Bold,
        ))?;
    let pending: Value = serde_json::from_str(&pending_runtime.layout_snapshot_json()?)?;
    let pending_rectangles = pending["inlineEnvironmentHighlightRects"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("pending format slot is missing"))?;
    assert_eq!(math_rectangles.len(), 1);
    assert_eq!(pending_rectangles.len(), 1);
    let math_x0 = math_rectangles[0]["x0Pt"]
        .as_f64()
        .ok_or_else(|| std::io::Error::other("math slot x0 is missing"))?;
    let math_x1 = math_rectangles[0]["x1Pt"]
        .as_f64()
        .ok_or_else(|| std::io::Error::other("math slot x1 is missing"))?;
    let pending_x0 = pending_rectangles[0]["x0Pt"]
        .as_f64()
        .ok_or_else(|| std::io::Error::other("pending slot x0 is missing"))?;
    let pending_x1 = pending_rectangles[0]["x1Pt"]
        .as_f64()
        .ok_or_else(|| std::io::Error::other("pending slot x1 is missing"))?;
    let math_width = math_x1 - math_x0;
    let pending_width = pending_x1 - pending_x0;
    assert!((math_width - pending_width).abs() < 1e-6);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn empty_inline_math_hit_tracks_the_highlight_shifted_at_the_page_edge()
-> Result<(), Box<dyn std::error::Error>> {
    for (font_size_centipoints, expected_width_pt) in [(90, 4.0), (1200, 6.0)] {
        let (original, _) = empty_inline_math_runtime(font_size_centipoints)?;
        for with_placeholder in [false, true] {
            let mut document = original.session.document().clone();
            let Block::Paragraph(paragraph) = &mut document.body[0] else {
                panic!("fixture should start with a paragraph");
            };
            paragraph
                .inlines
                .retain(|content| matches!(content, ParagraphContent::Math(_)));
            let ParagraphContent::Math(inline) = &mut paragraph.inlines[0] else {
                panic!("fixture should contain the empty inline formula");
            };
            if with_placeholder {
                inline
                    .math_tree
                    .root
                    .content
                    .push(MathContent::Math(caret_doc::MathNode {
                        id: NodeId::generate(),
                        kind: caret_doc::MathNodeKind::Placeholder,
                        text: None,
                        attributes: BTreeMap::new(),
                        children: Vec::new(),
                        extra: BTreeMap::new(),
                    }));
            }
            let mut runtime = DocumentViewRuntime::new(document)?;
            let mut geometry = caret_doc::PageGeometry::default();
            geometry.margins.left = 0.0;
            runtime
                .session
                .run(caret_engine::Command::SetPageGeometry(geometry))?;
            runtime.session.run(caret_engine::Command::EnterMath(
                caret_engine::Direction::Forward,
            ))?;
            let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
            let slot = &interaction["inlineEnvironmentHighlightRects"][0];
            assert_eq!(slot["x0Pt"], 0.0);
            assert_eq!(slot["x1Pt"], expected_width_pt);
            let top = slot["y0Pt"]
                .as_f64()
                .ok_or_else(|| std::io::Error::other("slot top is missing"))?;
            let bottom = slot["y1Pt"]
                .as_f64()
                .ok_or_else(|| std::io::Error::other("slot bottom is missing"))?;
            let y_pt = (top + bottom) / 2.0;

            // 内侧四分之一落在页面整体内移后的槽内，超出旧的对称命中区。
            let inside: Value = serde_json::from_str(&runtime.place_caret_at_page_json(
                0,
                expected_width_pt * 0.75,
                y_pt,
            )?)?;
            assert_eq!(inside["mathTree"], true);
            let outside: Value = serde_json::from_str(&runtime.place_caret_at_page_json(
                0,
                expected_width_pt + 0.5,
                y_pt,
            )?)?;
            assert_ne!(outside["mathTree"], true);
        }
    }
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn empty_inline_slots_stay_in_their_table_cell_when_the_page_is_narrow()
-> Result<(), Box<dyn std::error::Error>> {
    let (original, formula_paragraph_id) = empty_inline_math_runtime(9600)?;
    let mut document = original.session.document().clone();
    let Block::Paragraph(mut formula) = document.body.remove(0) else {
        panic!("fixture should start with a paragraph");
    };
    formula
        .inlines
        .retain(|content| matches!(content, ParagraphContent::Math(_)));
    let table_id = NodeId::generate();
    let row_id = NodeId::generate();
    let formula_cell_id = NodeId::generate();
    let text_id = NodeId::generate();
    document.body = vec![Block::Table(caret_doc::Table {
        id: table_id.clone(),
        alignment_ranges: Vec::new(),
        rows: vec![caret_doc::TableRow {
            id: row_id.clone(),
            cells: vec![
                caret_doc::TableCell {
                    id: formula_cell_id.clone(),
                    alignment: None,
                    blocks: vec![Block::Paragraph(formula)],
                },
                caret_doc::TableCell {
                    id: NodeId::generate(),
                    alignment: None,
                    blocks: vec![Block::Paragraph(Paragraph::empty(text_id.clone()))],
                },
            ],
        }],
    })];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let mut geometry = caret_doc::PageGeometry::default();
    geometry.margins.left = 0.0;
    geometry.margins.right = geometry.page_size_pt().0 - 72.0;
    runtime
        .session
        .run(caret_engine::Command::SetPageGeometry(geometry))?;
    let snapshot = runtime.current_snapshot()?;
    let cells = snapshot.table_cell_hit_regions(0);
    assert_eq!(cells.len(), 2);
    let divider = cells[1].x0_pt;
    let right_edge = cells[1].x1_pt;
    let caret = snapshot
        .caret_geometry(
            &caret_engine::Pos {
                story: caret_engine::StoryId::TableCell {
                    table_id,
                    row_id,
                    cell_id: formula_cell_id,
                },
                paragraph_id: formula_paragraph_id,
                offset: 0,
                affinity: caret_engine::Affinity::Downstream,
            },
            caret_engine::VisualAffinity::Downstream,
        )
        .ok_or("missing empty formula boundary")?;
    let y_pt = (caret.y0_pt + caret.y1_pt) / 2.0;
    let hit: Value = serde_json::from_str(&runtime.place_caret_at_page_json(0, caret.x_pt, y_pt)?)?;
    assert_eq!(hit["mathTree"], true);
    let math: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let formula_slot = &math["inlineEnvironmentHighlightRects"][0];
    let formula_x0 = formula_slot["x0Pt"]
        .as_f64()
        .ok_or("missing formula slot")?;
    let formula_x1 = formula_slot["x1Pt"]
        .as_f64()
        .ok_or("missing formula slot")?;
    assert!(formula_x0 >= caret.x_pt && formula_x1 <= divider);
    let inner_edge: Value =
        serde_json::from_str(&runtime.place_caret_at_page_json(0, formula_x1 - 0.5, y_pt)?)?;
    assert_eq!(inner_edge["mathTree"], true);
    let text: Value =
        serde_json::from_str(&runtime.place_caret_at_page_json(0, divider + 6.0, y_pt)?)?;
    assert_eq!(text["position"]["paragraphId"], text_id.as_str());

    runtime
        .session
        .run(caret_engine::Command::ToggleInlineFormat(
            InlineEnvironmentKind::Bold,
        ))?;
    let pending: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let pending_slot = &pending["inlineEnvironmentHighlightRects"][0];
    let pending_x0 = pending_slot["x0Pt"]
        .as_f64()
        .ok_or("missing pending format slot")?;
    let pending_x1 = pending_slot["x1Pt"]
        .as_f64()
        .ok_or("missing pending format slot")?;
    let pending_caret = pending["caretGeometry"]["xPt"]
        .as_f64()
        .ok_or("missing right cell caret")?;
    assert!(pending_x0 >= pending_caret && pending_caret > divider && pending_x1 <= right_edge);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn overflowing_display_formula_leaves_the_adjacent_cell_clickable()
-> Result<(), Box<dyn std::error::Error>> {
    let formula_id = NodeId::generate();
    let formula_cell_id = NodeId::generate();
    let text_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![Block::Table(caret_doc::Table {
        id: NodeId::generate(),
        alignment_ranges: Vec::new(),
        rows: vec![caret_doc::TableRow {
            id: NodeId::generate(),
            cells: vec![
                caret_doc::TableCell {
                    id: formula_cell_id.clone(),
                    alignment: None,
                    blocks: vec![equation_block(&formula_id, &"M".repeat(120))],
                },
                caret_doc::TableCell {
                    id: NodeId::generate(),
                    alignment: None,
                    blocks: vec![Block::Paragraph(Paragraph::empty(text_id.clone()))],
                },
            ],
        }],
    })];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let (inside_x, outside_x, y, clip) = {
        let snapshot = runtime.current_snapshot()?;
        let cells = snapshot.table_cell_hit_regions(0);
        assert_eq!(cells.len(), 2);
        let glyphs = snapshot.page_glyphs(0)?;
        let run = glyphs.runs.first().ok_or("missing wide formula run")?;
        let first = run.glyphs.first().ok_or("missing formula glyph")?;
        let outside_x = cells[1].x0_pt + 6.0;
        assert!(run.glyphs.iter().any(|glyph| glyph.x_pt > outside_x));
        (
            (cells[0].x0_pt + cells[0].x1_pt) / 2.0,
            outside_x,
            first.baseline_y_pt - f64::from(run.font_size_pt) / 3.0,
            run.line_clip_x_pt.ok_or("missing formula content clip")?,
        )
    };
    let formula: Value = serde_json::from_str(&runtime.place_caret_at_page_json(0, inside_x, y)?)?;
    assert_eq!(formula["mathText"], true);
    let neighbor: Value =
        serde_json::from_str(&runtime.place_caret_at_page_json(0, outside_x, y)?)?;
    assert_eq!(neighbor["position"]["paragraphId"], text_id.as_str());
    let drag: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let visible_edges = drag["stops"].as_array().ok_or("missing drag stops")?;
    let formula_edges: Vec<_> = visible_edges
        .iter()
        .filter(|stop| {
            stop["domainId"] == "body"
                && stop["position"]["kind"] == "mathTree"
                && stop["position"]["target"]["blockId"] == formula_id.as_str()
        })
        .collect();
    assert_eq!(formula_edges.len(), 2);
    for edge in formula_edges {
        assert_eq!(edge["cellId"], formula_cell_id.as_str());
        let x = edge["xPt"].as_f64().ok_or("missing formula edge x")?;
        assert!((clip[0]..=clip[1]).contains(&x));
    }
    Ok(())
}

fn narrow_table_runtime(
    left: Block,
    font_size_centipoints: u16,
) -> Result<DocumentViewRuntime, Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    document.global_settings.default_font_size_centipoints = font_size_centipoints;
    document.body = vec![Block::Table(caret_doc::Table {
        id: NodeId::generate(),
        alignment_ranges: Vec::new(),
        rows: vec![caret_doc::TableRow {
            id: NodeId::generate(),
            cells: vec![
                caret_doc::TableCell {
                    id: NodeId::generate(),
                    alignment: None,
                    blocks: vec![left],
                },
                caret_doc::TableCell {
                    id: NodeId::generate(),
                    alignment: None,
                    blocks: vec![Block::Paragraph(Paragraph::empty(NodeId::generate()))],
                },
            ],
        }],
    })];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let mut geometry = caret_doc::PageGeometry::default();
    geometry.margins.left = 0.0;
    geometry.margins.right = geometry.page_size_pt().0 - 72.0;
    runtime
        .session
        .run(caret_engine::Command::SetPageGeometry(geometry))?;
    Ok(runtime)
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn clipped_math_grapheme_can_be_selected_from_its_visible_edges()
-> Result<(), Box<dyn std::error::Error>> {
    let formula_id = NodeId::generate();
    let mut runtime = narrow_table_runtime(equation_block(&formula_id, "M"), 9600)?;
    let clip = {
        let snapshot = runtime.current_snapshot()?;
        let glyphs = snapshot.page_glyphs(0)?;
        let run = glyphs.runs.first().ok_or("missing clipped math glyph")?;
        assert_eq!(run.glyphs.len(), 1);
        run.line_clip_x_pt.ok_or("missing cell clip")?
    };
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"].as_array().ok_or("missing drag stops")?;
    let edge = |offset: &str| {
        stops.iter().find(|stop| {
            stop["position"]["kind"] == "math"
                && stop["position"]["target"]["blockId"] == formula_id.as_str()
                && stop["position"]["orderUtf8"] == offset
        })
    };
    let before = edge("0").ok_or("missing clipped start")?;
    let after = edge("1").ok_or("missing clipped end")?;
    assert_eq!(before["xPt"], clip[0]);
    assert_eq!(after["xPt"], clip[1]);
    for (anchor, focus) in [(before, after), (after, before)] {
        runtime.set_selection_json(
            &serde_json::json!({"anchor": anchor["position"], "focus": focus["position"]})
                .to_string(),
        )?;
        let selected: Value = serde_json::from_str(&runtime.selected_text_json()?)?;
        assert_eq!(selected["text"], "M");
    }
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn overflowing_cell_text_click_returns_the_same_clipped_caret_as_the_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let paragraph_id = NodeId::generate();
    let mut runtime = narrow_table_runtime(
        Block::Paragraph(paragraph_with_id(&paragraph_id, "M")),
        4800,
    )?;
    let (x, y, clip) = {
        let snapshot = runtime.current_snapshot()?;
        let glyphs = snapshot.page_glyphs(0)?;
        let run = glyphs.runs.first().ok_or("missing clipped body glyph")?;
        let clip = run.line_clip_x_pt.ok_or("missing cell clip")?;
        let glyph = run.glyphs.first().ok_or("missing body glyph")?;
        (
            snapshot.table_cell_hit_regions(0)[0].x1_pt - 0.5,
            glyph.baseline_y_pt - f64::from(run.font_size_pt) / 3.0,
            clip,
        )
    };
    assert!(x > clip[1]);
    let placed: Value = serde_json::from_str(&runtime.place_caret_at_page_json(0, x, y)?)?;
    assert_eq!(placed["position"]["paragraphId"], paragraph_id.as_str());
    assert_eq!(placed["position"]["offsetUtf8"], "1");
    assert_eq!(placed["caret"]["xPt"], clip[1]);
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    assert_eq!(placed["caret"]["xPt"], interaction["caretGeometry"]["xPt"]);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn stale_math_text_preedit_stops_cannot_cancel_a_newer_composition()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    let formula_id = NodeId::generate();
    document.body.push(equation_block(&formula_id, "word"));
    let mut runtime = DocumentViewRuntime::new(document.clone())?;
    let select_math_text = |map: Value| -> Result<Value, Box<dyn std::error::Error>> {
        let stops = map["stops"].as_array().ok_or("missing drag stops")?;
        let endpoint = |offset: &str| {
            stops
                .iter()
                .find(|stop| {
                    stop["position"]["kind"] == "math"
                        && stop["position"]["target"]["blockId"] == formula_id.as_str()
                        && stop["position"]["orderUtf8"] == offset
                })
                .map(|stop| stop["position"].clone())
                .ok_or("missing math endpoint")
        };
        Ok(serde_json::json!({"anchor": endpoint("0")?, "focus": endpoint("4")?}))
    };
    runtime.input_method_event_json("alpha".to_owned(), String::new(), 0, 0, 5)?;
    let first = select_math_text(serde_json::from_str(&runtime.drag_hit_map_json(0)?)?)?;
    runtime.input_method_event_json("bravo".to_owned(), String::new(), 0, 0, 5)?;
    let second = select_math_text(serde_json::from_str(&runtime.drag_hit_map_json(0)?)?)?;
    assert!(first["anchor"]["compositionRevision"].is_string());
    assert_ne!(
        first["anchor"]["compositionRevision"],
        second["anchor"]["compositionRevision"]
    );
    let preview = runtime.session.composition().cloned();
    assert_eq!(
        runtime.set_selection_json(&first.to_string()),
        Err("selection.stale_math_hit".to_owned())
    );
    assert_eq!(runtime.session.composition(), preview.as_ref());
    assert_eq!(runtime.document(), &document);
    runtime.set_selection_json(&second.to_string())?;
    assert!(runtime.session.composition().is_none());
    assert_eq!(runtime.document(), &document);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn selecting_only_an_empty_inline_math_publishes_no_zero_width_rectangles()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut runtime, paragraph_id) = empty_inline_math_runtime(1200)?;
    runtime.layout_snapshot_json()?;
    let position = |offset, affinity| caret_engine::Pos {
        story: caret_engine::StoryId::Body,
        paragraph_id: paragraph_id.clone(),
        offset,
        affinity,
    };
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            caret_engine::Selection {
                anchor: position(1, caret_engine::Affinity::Downstream),
                focus: position(4, caret_engine::Affinity::Upstream),
            },
        )))?;

    for json in [
        runtime.interaction_state_json()?,
        runtime.layout_snapshot_json()?,
    ] {
        let value: Value = serde_json::from_str(&json)?;
        let rectangles = value["selectionRects"]
            .as_array()
            .ok_or_else(|| std::io::Error::other("selectionRects is missing"))?;
        for rectangle in rectangles {
            let x0 = rectangle["x0Pt"]
                .as_f64()
                .ok_or_else(|| std::io::Error::other("x0Pt is missing"))?;
            let x1 = rectangle["x1Pt"]
                .as_f64()
                .ok_or_else(|| std::io::Error::other("x1Pt is missing"))?;
            let y0 = rectangle["y0Pt"]
                .as_f64()
                .ok_or_else(|| std::io::Error::other("y0Pt is missing"))?;
            let y1 = rectangle["y1Pt"]
                .as_f64()
                .ok_or_else(|| std::io::Error::other("y1Pt is missing"))?;
            assert!(
                x1 > x0 && y1 > y0,
                "empty inline math selection produced a degenerate rectangle: {rectangle:?}"
            );
        }
    }
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn empty_inline_math_click_hits_the_slot_without_swallowing_following_text()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut runtime, paragraph_id) = empty_inline_math_runtime(1200)?;
    let snapshot = runtime.current_snapshot()?.clone();

    // 右侧相邻文本内部仍归正文，不因空公式槽重叠而进入公式。
    let following_caret = snapshot
        .caret_geometry(
            &caret_engine::Pos {
                story: caret_engine::StoryId::Body,
                paragraph_id: paragraph_id.clone(),
                offset: 4,
                affinity: caret_engine::Affinity::Downstream,
            },
            caret_engine::VisualAffinity::Downstream,
        )
        .ok_or_else(|| std::io::Error::other("following text caret is missing"))?;
    let body: Value = serde_json::from_str(&runtime.place_caret_at_page_json(
        0,
        following_caret.x_pt + 2.5,
        following_caret.y0_pt + 2.0,
    )?)?;
    assert_ne!(body["mathTree"], true);
    let offset = body["position"]["offsetUtf8"]
        .as_str()
        .ok_or_else(|| std::io::Error::other("body position is missing"))?;
    assert!(
        offset == "4" || offset == "5",
        "unexpected body offset {offset}"
    );

    // 插入槽中心（公式 caret 处）仍可命中并进入公式。
    let (mut runtime, paragraph_id) = empty_inline_math_runtime(1200)?;
    let snapshot = runtime.current_snapshot()?.clone();
    let math_caret = snapshot
        .caret_geometry(
            &caret_engine::Pos {
                story: caret_engine::StoryId::Body,
                paragraph_id,
                offset: 1,
                affinity: caret_engine::Affinity::Downstream,
            },
            caret_engine::VisualAffinity::Upstream,
        )
        .ok_or_else(|| std::io::Error::other("empty inline math caret is missing"))?;
    let placed: Value = serde_json::from_str(&runtime.place_caret_at_page_json(
        0,
        math_caret.x_pt,
        math_caret.y0_pt + 2.0,
    )?)?;
    assert_eq!(placed["valid"], true);
    assert_eq!(placed["mathTree"], true);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn empty_inline_math_zero_advance_keeps_delete_undo_and_redo()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut runtime, paragraph_id) = empty_inline_math_runtime(1200)?;
    focus_empty_inline_math(&mut runtime, &paragraph_id)?;
    runtime.delete_backward_json()?;
    assert_eq!(paragraph_plain_text(runtime.document()), "AB");
    runtime.undo_json()?;
    assert_eq!(paragraph_plain_text(runtime.document()), "A\u{fffc}B");
    runtime.redo_json()?;
    assert_eq!(paragraph_plain_text(runtime.document()), "AB");
    Ok(())
}

fn paragraph_plain_text(document: &Document) -> String {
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
    if let Some(Block::Paragraph(paragraph)) = document.body.first() {
        collect(&paragraph.inlines, &mut text);
    }
    text
}

/// 构造与 C++ `setSelection` 桥接一致的正文拖选载荷，模拟拖动中的每次提交。
fn body_drag_payload(anchor: (&NodeId, usize), focus: (&NodeId, usize)) -> String {
    let position = |paragraph_id: &NodeId, offset: usize| {
        serde_json::json!({
            "kind": "body",
            "domainId": "body",
            "paragraphId": paragraph_id.to_string(),
            "offsetUtf8": offset.to_string(),
            "orderUtf8": offset.to_string(),
            "affinity": "downstream",
            "visualAffinity": "downstream",
        })
    };
    serde_json::json!({
        "anchor": position(anchor.0, anchor.1),
        "focus": position(focus.0, focus.1),
    })
    .to_string()
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn dragging_across_display_math_previews_the_math_block_rect_before_release()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_id(&NodeId::generate(), "abc");
    let before_id = before.id.clone();
    let after = paragraph_with_id(&NodeId::generate(), "xyz");
    let after_id = after.id.clone();
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before),
        equation_block(&math_id, "x+y"),
        Block::Paragraph(after),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let math_rectangle = runtime
        .current_snapshot()?
        .atomic_block_geometry(std::slice::from_ref(&math_id))
        .and_then(|rectangles| rectangles.first().copied())
        .ok_or_else(|| std::io::Error::other("equation fragment is missing"))?;
    let math_tuple = (
        i64::try_from(math_rectangle.page_index)?,
        math_rectangle.x0_pt,
        math_rectangle.y0_pt,
        math_rectangle.x1_pt,
        math_rectangle.y1_pt,
    );

    // 根因确认：现有拖选命中映射只有正文片段，没有覆盖公式块对象的预览矩形。
    let drag_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let drag_map_rows = drag_map["segments"]
        .as_array()
        .ok_or_else(|| std::io::Error::other("drag hit map segments are missing"))?;
    assert!(
        !drag_map_rows
            .iter()
            .any(|segment| rectangle_close(&tuple_from_rect(segment), math_tuple)),
        "drag hit map must not yet expose the display math rectangle"
    );

    // 拖动过程（松手前）：每次焦点变化提交同一套 Rust 选区投影，公式块矩形必须可见。
    let drag_payload = body_drag_payload((&before_id, 1), (&after_id, 1));
    let dragging: Value = serde_json::from_str(&runtime.set_selection_json(&drag_payload)?)?;
    let dragging_rectangles = rectangle_tuples(&dragging["selectionRects"]);
    assert!(
        dragging_rectangles
            .iter()
            .any(|rectangle| rectangle_close(rectangle, math_tuple)),
        "dragging across an equation must preview its full-width block rectangle"
    );
    assert!(runtime.session.has_structure_selection());
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&math_id)
    );

    // 松手后的提交与拖动中几何一致。
    let released: Value = serde_json::from_str(&runtime.set_selection_json(&drag_payload)?)?;
    assert_eq!(released["selectionRects"], dragging["selectionRects"]);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn mixed_inline_math_selection_keeps_block_and_math_geometry_in_both_snapshots()
-> Result<(), Box<dyn std::error::Error>> {
    let equation = equation_block(&NodeId::generate(), "x+y");
    let equation_id = match &equation {
        Block::Equation(equation) => equation.id.clone(),
        _ => unreachable!(),
    };
    let math_id = NodeId::generate();
    let paragraph_id = NodeId::generate();
    let paragraph = Paragraph {
        id: paragraph_id.clone(),
        inlines: vec![ParagraphContent::Math(InlineMath {
            id: math_id.clone(),
            math_tree: MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root: MathFlow {
                    id: NodeId::generate(),
                    content: vec![MathContent::Math(caret_doc::MathNode {
                        id: NodeId::generate(),
                        kind: caret_doc::MathNodeKind::Group,
                        text: None,
                        attributes: BTreeMap::new(),
                        children: vec![MathFlow {
                            id: NodeId::generate(),
                            content: vec![MathContent::Text(TextFlow {
                                runs: vec![Run {
                                    text: "ab".to_owned(),
                                    language: None,
                                    props: BTreeMap::new(),
                                    extra: BTreeMap::new(),
                                }],
                                extra: BTreeMap::new(),
                            })],
                            extra: BTreeMap::new(),
                        }],
                        extra: BTreeMap::new(),
                    })],
                    extra: BTreeMap::new(),
                },
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        })],
        ..Paragraph::empty(paragraph_id.clone())
    };
    let mut document = Document::blank();
    document.body = vec![equation, Block::Paragraph(paragraph)];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let equation_rect = runtime
        .current_snapshot()?
        .atomic_block_geometry(std::slice::from_ref(&equation_id))
        .and_then(|rectangles| rectangles.first().copied())
        .ok_or_else(|| std::io::Error::other("equation rectangle is missing"))?;
    let equation_tuple = (
        i64::try_from(equation_rect.page_index)?,
        equation_rect.x0_pt,
        equation_rect.y0_pt,
        equation_rect.x1_pt,
        equation_rect.y1_pt,
    );
    let path = caret_engine::MathTextFlowPath::from_interaction_path(
        vec![
            caret_doc::MathPathStep::Content(0),
            caret_doc::MathPathStep::Operand(0),
            caret_doc::MathPathStep::Content(0),
        ],
        None,
    );
    runtime.session.set_pointer_inline_math_selection(
        caret_engine::StructureSelection {
            anchor: caret_engine::DocumentRangeEndpoint::BlockEdge {
                block_id: equation_id.clone(),
                side: caret_engine::Direction::Backward,
            },
            focus: caret_engine::DocumentRangeEndpoint::InlineMathText {
                paragraph_id,
                math_id,
                position: caret_engine::MathTextPosition::new(
                    path,
                    1,
                    caret_engine::MathPositionAffinity::Downstream,
                ),
                entry_direction: caret_engine::Direction::Forward,
                entry_math_forward: true,
            },
        },
        caret_engine::VisualAffinity::Upstream,
        caret_engine::VisualAffinity::Downstream,
    )?;
    assert_eq!(runtime.session.selected_atomic_blocks(), &[equation_id]);

    let full: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let rectangles = rectangle_tuples(&interaction["selectionRects"]);
    assert!(
        rectangles
            .iter()
            .any(|rectangle| rectangle_close(rectangle, equation_tuple)),
        "mixed selection must retain the selected equation rectangle"
    );
    assert!(
        rectangles.len() >= 2,
        "mixed selection must include both block and inline math geometry"
    );
    assert_eq!(full["selectionRects"], interaction["selectionRects"]);
    Ok(())
}

fn tuple_from_rect(value: &Value) -> (i64, f64, f64, f64, f64) {
    (
        value["pageIndex"].as_i64().unwrap_or_default(),
        value["x0Pt"].as_f64().unwrap_or_default(),
        value["y0Pt"].as_f64().unwrap_or_default(),
        value["x1Pt"].as_f64().unwrap_or_default(),
        value["y1Pt"].as_f64().unwrap_or_default(),
    )
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn dragging_within_paragraph_before_display_math_does_not_preview_the_block()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_id(&NodeId::generate(), "abc");
    let before_id = before.id.clone();
    let math_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(before), equation_block(&math_id, "x+y")];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let math_rectangle = runtime
        .current_snapshot()?
        .atomic_block_geometry(std::slice::from_ref(&math_id))
        .and_then(|rectangles| rectangles.first().copied())
        .ok_or_else(|| std::io::Error::other("equation fragment is missing"))?;
    let math_tuple = (
        i64::try_from(math_rectangle.page_index)?,
        math_rectangle.x0_pt,
        math_rectangle.y0_pt,
        math_rectangle.x1_pt,
        math_rectangle.y1_pt,
    );
    let selection: Value = serde_json::from_str(
        &runtime.set_selection_json(&body_drag_payload((&before_id, 0), (&before_id, 2)))?,
    )?;
    let rectangles = rectangle_tuples(&selection["selectionRects"]);
    assert!(!rectangles.is_empty());
    assert!(!runtime.session.has_structure_selection());
    assert!(
        !rectangles
            .iter()
            .any(|rectangle| rectangle_close(rectangle, math_tuple))
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn dragging_across_a_block_environment_previews_its_environment_rect()
-> Result<(), Box<dyn std::error::Error>> {
    let before = paragraph_with_id(&NodeId::generate(), "before");
    let before_id = before.id.clone();
    let environment_id = NodeId::generate();
    let title_id = NodeId::generate();
    let child = paragraph_with_id(&NodeId::generate(), "inside");
    let child_id = child.id.clone();
    let after = paragraph_with_id(&NodeId::generate(), "after");
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(before),
        Block::Environment(BlockEnvironment {
            id: environment_id.clone(),
            kind: BlockEnvironmentKind::Section,
            definition_id: None,
            props: BTreeMap::new(),
            title: Some(paragraph_with_id(&title_id, "title")),
            children: vec![Block::Paragraph(child)],
            alignment: None,
            extra: BTreeMap::new(),
        }),
        Block::Paragraph(after),
    ];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let environment_rectangles = runtime
        .current_snapshot()?
        .environment_ranges
        .iter()
        .filter(|range| range.environment_id == environment_id)
        .map(|range| {
            (
                i64::try_from(range.page_index).unwrap_or_default(),
                range.x0_pt,
                range.y0_pt,
                range.x1_pt,
                range.y1_pt,
            )
        })
        .collect::<Vec<_>>();
    assert!(!environment_rectangles.is_empty());
    let selection: Value = serde_json::from_str(
        &runtime.set_selection_json(&body_drag_payload((&before_id, 1), (&child_id, 1)))?,
    )?;
    let rectangles = rectangle_tuples(&selection["selectionRects"]);
    assert!(runtime.session.has_structure_selection());
    assert_eq!(
        runtime.session.selected_block_environments(),
        std::slice::from_ref(&environment_id)
    );
    for expected in environment_rectangles {
        assert!(
            rectangles
                .iter()
                .any(|rectangle| rectangle_close(rectangle, expected)),
            "dragging across a block environment must preview its environment rect"
        );
    }
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn dragging_across_inline_math_and_rtl_text_keeps_page_bounded_rects()
-> Result<(), Box<dyn std::error::Error>> {
    // InlineMath：先经命令面板插入并输入内容，再退出公式编辑后整体拖选。
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.command_line_command_json("begin", String::new())?;
    runtime.command_line_command_json("type", "math".to_owned())?;
    runtime.command_line_command_json("accept", String::new())?;
    runtime
        .insert_text_json("x".to_owned())
        .map_err(|e| format!("type: {e}"))?;
    runtime.handle_editor_key_json("escape")?;
    runtime.layout_snapshot_json()?;
    let paragraph_id = runtime
        .document()
        .body
        .first()
        .and_then(|block| match block {
            Block::Paragraph(paragraph) => Some(paragraph.id.clone()),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("paragraph is missing"))?;
    let text_len = runtime
        .session
        .document()
        .body
        .first()
        .and_then(|block| match block {
            Block::Paragraph(paragraph) => Some(paragraph_text_len(paragraph)),
            _ => None,
        });
    let text_len = text_len.ok_or_else(|| std::io::Error::other("paragraph text is missing"))?;
    let selection: Value = serde_json::from_str(&runtime.set_selection_json(
        &body_drag_payload((&paragraph_id, 0), (&paragraph_id, text_len)),
    )?)?;
    let rectangles = rectangle_tuples(&selection["selectionRects"]);
    assert!(!rectangles.is_empty());
    assert!(!runtime.session.has_structure_selection());
    let page = &runtime.current_snapshot()?.pages[0];
    assert!(rectangles.iter().all(|rectangle| {
        rectangle.0 == 0
            && rectangle.1 >= 0.0
            && rectangle.2 >= 0.0
            && rectangle.3 <= page.width_pt
            && rectangle.4 <= page.height_pt
            && rectangle.1 < rectangle.3
    }));

    // RTL 文本：提交与释放路径几何一致，且不越出页面。
    let rtl = paragraph_with_id(&NodeId::generate(), "شكرا");
    let rtl_id = rtl.id.clone();
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(rtl)];
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let selection: Value = serde_json::from_str(
        &runtime.set_selection_json(&body_drag_payload((&rtl_id, 0), (&rtl_id, 8)))?,
    )?;
    let rectangles = rectangle_tuples(&selection["selectionRects"]);
    assert!(!rectangles.is_empty());
    let page = &runtime.current_snapshot()?.pages[0];
    assert!(rectangles.iter().all(|rectangle| {
        rectangle.1 >= 0.0
            && rectangle.2 >= 0.0
            && rectangle.3 <= page.width_pt
            && rectangle.4 <= page.height_pt
    }));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn dragging_across_pages_previews_page_clipped_rectangles() -> Result<(), Box<dyn std::error::Error>>
{
    let mut document = Document::blank();
    document.body = (0..60)
        .map(|index| {
            Block::Paragraph(paragraph_with_id(
                &NodeId::generate(),
                &format!("line {index}"),
            ))
        })
        .collect();
    let first_id = match &document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let last_id = match document.body.last() {
        Some(Block::Paragraph(paragraph)) => paragraph.id.clone(),
        _ => unreachable!(),
    };
    let mut runtime = DocumentViewRuntime::new(document)?;
    runtime.layout_snapshot_json()?;
    let pages = runtime.current_snapshot()?.pages.len();
    assert!(pages > 1, "test document must paginate");
    let selection: Value = serde_json::from_str(
        &runtime.set_selection_json(&body_drag_payload((&first_id, 1), (&last_id, 5)))?,
    )?;
    let rectangles = rectangle_tuples(&selection["selectionRects"]);
    assert!(!rectangles.is_empty());
    let page_count = runtime.current_snapshot()?.pages.len();
    assert!(
        rectangles
            .iter()
            .all(|rectangle| usize::try_from(rectangle.0).is_ok_and(|page| page < page_count))
    );
    assert!(
        rectangles.iter().any(|rectangle| rectangle.0 > 0),
        "multi-page selection must include later-page rectangles"
    );
    Ok(())
}

fn paragraph_text_len(paragraph: &Paragraph) -> usize {
    let mut text = String::new();
    paragraph_text_into(paragraph, &mut text);
    text.len()
}

fn paragraph_text_into(paragraph: &Paragraph, out: &mut String) {
    for inline in &paragraph.inlines {
        match inline {
            ParagraphContent::Text(flow) => {
                for run in &flow.runs {
                    out.push_str(&run.text);
                }
            }
            ParagraphContent::Math(_) => out.push('\u{fffc}'),
            ParagraphContent::Environment(environment) => {
                for child in &environment.children {
                    if let ParagraphContent::Text(flow) = child {
                        for run in &flow.runs {
                            out.push_str(&run.text);
                        }
                    }
                }
            }
            ParagraphContent::SoftBreak(_) => out.push('\n'),
            ParagraphContent::Opaque(_) => out.push('\u{fffc}'),
        }
    }
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn tall_cell_layout_snapshot_stays_inside_page_bounds() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.handle_editor_key_json("insert-table")?;
    for _ in 0..40 {
        runtime.handle_editor_key_json("enter")?;
    }
    let json = runtime.layout_snapshot_json()?;
    let snapshot: Value = serde_json::from_str(&json)?;
    let pages = snapshot["pages"]
        .as_array()
        .ok_or("layout snapshot must publish pages")?;
    assert!(!pages.is_empty());
    let page_height = pages[0]["heightPt"].as_f64().ok_or("page height")?;
    for fragment in pages[0]["fragments"].as_array().ok_or("page fragments")? {
        let y_offset = fragment["yOffsetPt"].as_f64().ok_or("fragment offset")?;
        assert!(y_offset <= page_height);
    }
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn empty_body_paragraph_vertical_arrow_stays_put() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    let before = runtime.session.selection().focus.clone();
    runtime
        .move_vertical_caret_json(1, false)
        .map_err(|e| format!("empty body down: {e}"))?;
    assert_eq!(runtime.session.selection().focus, before);
    runtime
        .move_vertical_caret_json(-1, false)
        .map_err(|e| format!("empty body up: {e}"))?;
    assert_eq!(runtime.session.selection().focus, before);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn table_host_horizontal_navigation_and_selection_use_same_block_geometry()
-> Result<(), Box<dyn std::error::Error>> {
    use caret_engine::{Direction, Selection};

    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("BEFORE".to_owned())?;
    let before = runtime.session.selection().focus.clone();
    let inserted: Value = serde_json::from_str(&runtime.handle_editor_key_json("insert-table")?)?;
    let table_id = runtime
        .session
        .focused_table_cell()
        .ok_or("table focus")?
        .table_id;
    let table_rect = &inserted["blockEnvironmentHighlightRects"][0];

    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(Selection {
            anchor: before.clone(),
            focus: before,
        })))?;
    let edge: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, false)?)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((table_id.clone(), Direction::Backward))
    );
    assert_eq!(edge["caretGeometry"]["xPt"], table_rect["x0Pt"]);
    assert_eq!(edge["tableGuidelines"], serde_json::json!([]));

    let selected: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, true)?)?;
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&table_id)
    );
    assert_eq!(selected["selectionRects"], serde_json::json!([table_rect]));
    assert_eq!(selected["tableGuidelines"], serde_json::json!([]));
    runtime.move_visual_caret_json(false, false)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((table_id, Direction::Backward))
    );
    let selected_vertical: Value =
        serde_json::from_str(&runtime.move_vertical_caret_json(1, true)?)?;
    assert_eq!(
        selected_vertical["selectionRects"],
        selected["selectionRects"]
    );
    assert_eq!(runtime.session.selected_atomic_blocks().len(), 1);
    runtime.move_visual_caret_json(false, false)?;
    let entered: Value = serde_json::from_str(&runtime.move_visual_caret_json(true, false)?)?;
    assert!(runtime.session.focused_table_cell().is_some());
    assert!(runtime.session.block_boundary_exit().is_none());
    assert_eq!(entered["tableGuidelines"].as_array().map(Vec::len), Some(1));
    for _ in 0..2 {
        let expanded: Value =
            serde_json::from_str(&runtime.handle_editor_key_json("expand-structure")?)?;
        assert_eq!(expanded["selectionRects"], selected["selectionRects"]);
        assert_eq!(expanded["tableGuidelines"], serde_json::json!([]));
    }
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn shift_extension_at_cell_boundary_with_active_selection_stays_in_cell()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.handle_editor_key_json("insert-table")?;
    runtime.insert_text_json("ab".to_owned())?;
    let cell = match &runtime.session.selection().focus.story {
        caret_engine::StoryId::TableCell { cell_id, .. } => cell_id.clone(),
        story => return Err(format!("focus must start in a table cell: {story:?}").into()),
    };
    for _ in 0..3 {
        runtime
            .move_visual_caret_json(false, true)
            .map_err(|error| format!("shift left with active selection: {error}"))?;
    }
    assert!(
        matches!(&runtime.session.selection().focus.story, caret_engine::StoryId::TableCell { cell_id: current, .. } if current == &cell),
        "Shift extension must stay inside the focused cell"
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn table_structure_keys_outside_table_are_noops() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("body".to_owned())?;
    let generation = runtime.session.document_generation();
    for key in [
        "table-insert-row-before",
        "table-insert-row-after",
        "table-insert-col-before",
        "table-insert-col-after",
        "table-delete-row-backspace",
        "table-delete-row-delete",
        "table-delete-column-backspace",
        "table-delete-column-delete",
    ] {
        runtime
            .handle_editor_key_json(key)
            .map_err(|error| format!("{key} outside table: {error}"))?;
        assert_eq!(runtime.session.document_generation(), generation);
    }
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn structure_keys_enter_and_leave_table_across_block_boundaries()
-> Result<(), Box<dyn std::error::Error>> {
    use caret_engine::{Direction, Selection};

    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("BEFORE".to_owned())?;
    let before = runtime.session.selection().focus.clone();
    runtime.handle_editor_key_json("insert-table")?;
    let table_id = runtime
        .session
        .focused_table_cell()
        .ok_or("table focus")?
        .table_id;
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(Selection {
            anchor: before.clone(),
            focus: before,
        })))?;
    runtime.handle_editor_key_json("structure-next")?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((table_id.clone(), Direction::Backward))
    );
    runtime.handle_editor_key_json("structure-next")?;
    assert_eq!(
        runtime
            .session
            .focused_table_cell()
            .map(|cell| cell.table_id),
        Some(table_id.clone())
    );
    runtime.handle_editor_key_json("structure-previous")?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((table_id, Direction::Backward))
    );
    runtime.handle_editor_key_json("structure-previous")?;
    assert!(runtime.session.block_boundary_exit().is_none());
    assert!(matches!(
        runtime.session.selection().focus.story,
        caret_engine::StoryId::Body
    ));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn table_after_display_equation_does_not_swallow_horizontal_edge()
-> Result<(), Box<dyn std::error::Error>> {
    let mut base = Document::blank();
    base.body = vec![
        Block::Paragraph(paragraph_with_id(&NodeId::generate(), "P")),
        Block::Equation(Equation {
            id: NodeId::generate(),
            math_tree: MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root: MathFlow {
                    id: NodeId::generate(),
                    content: vec![MathContent::Text(TextFlow {
                        runs: vec![Run {
                            text: "ab".to_owned(),
                            language: None,
                            props: BTreeMap::new(),
                            extra: BTreeMap::new(),
                        }],
                        extra: BTreeMap::new(),
                    })],
                    extra: BTreeMap::new(),
                },
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        }),
    ];
    let without_table = base.clone();
    base.body.push(serde_json::from_value(serde_json::json!({
        "type": "table",
        "id": "table-after-equation",
        "rows": [
            {"id": "row-a", "cells": [
                {"id": "cell-a0", "blocks": [{"type": "paragraph", "id": "p-a0", "inlines": []}]},
                {"id": "cell-a1", "blocks": [{"type": "paragraph", "id": "p-a1", "inlines": []}]}
            ]}
        ]
    }))?);
    let mut control = DocumentViewRuntime::new(without_table)?;
    let mut with_table = DocumentViewRuntime::new(base)?;
    for index in 0..3 {
        control
            .move_visual_caret_json(true, false)
            .map_err(|error| format!("control right {index}: {error}"))?;
        with_table
            .move_visual_caret_json(true, false)
            .map_err(|error| format!("table right {index}: {error}"))?;
    }
    let control_interaction: Value = serde_json::from_str(&control.interaction_state_json()?)?;
    let table_interaction: Value = serde_json::from_str(&with_table.interaction_state_json()?)?;
    assert_eq!(
        table_interaction["caretGeometry"], control_interaction["caretGeometry"],
        "a table after a display equation must not swallow the horizontal edge"
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn unavailable_table_key_is_noop_and_escape_parks_at_block_end()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("BEFORE".to_owned())?;
    runtime.handle_editor_key_json("insert-table")?;
    let generation = runtime.session.document_generation();
    runtime
        .handle_editor_key_json("insert-table")
        .map_err(|error| format!("insert-table inside cell must not error: {error}"))?;
    assert_eq!(runtime.session.document_generation(), generation);
    let table_id = runtime
        .session
        .focused_table_cell()
        .ok_or("table focus")?
        .table_id;
    let first: Value = serde_json::from_str(&runtime.handle_editor_key_json("escape")?)?;
    assert_eq!(
        runtime.session.block_boundary_exit(),
        Some((table_id, caret_engine::Direction::Forward))
    );
    assert_eq!(first["tableGuidelines"], serde_json::json!([]));
    let second: Value = serde_json::from_str(&runtime.handle_editor_key_json("escape")?)?;
    assert_eq!(second["caretGeometry"], first["caretGeometry"]);
    assert_eq!(runtime.session.document_generation(), generation);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn shift_arrows_at_cell_boundary_extend_inside_cell_without_error()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.handle_editor_key_json("insert-table")?;
    runtime.insert_text_json("ab".to_owned())?;
    let cell = match &runtime.session.selection().focus.story {
        caret_engine::StoryId::TableCell { cell_id, .. } => cell_id.clone(),
        story => return Err(format!("focus must start in a table cell: {story:?}").into()),
    };
    runtime
        .move_visual_caret_json(true, true)
        .map_err(|error| format!("shift right: {error}"))?;
    assert_eq!(
        runtime.session.selection().anchor,
        runtime.session.selection().focus
    );
    assert!(
        matches!(&runtime.session.selection().focus.story, caret_engine::StoryId::TableCell { cell_id: current, .. } if current == &cell),
        "Shift+Right at the cell content boundary must not cross to another cell"
    );
    runtime.move_visual_caret_json(false, false)?;
    let caret = runtime.session.selection().clone();
    assert_eq!(caret.focus.offset, 1);
    runtime
        .move_vertical_caret_json(1, true)
        .map_err(|error| format!("shift down: {error}"))?;
    assert_eq!(runtime.session.selection(), &caret);
    assert!(
        matches!(&runtime.session.selection().focus.story, caret_engine::StoryId::TableCell { cell_id: current, .. } if current == &cell),
        "Shift+Down at the cell boundary must not leave the cell"
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn populated_table_cells_move_up_and_down_with_shared_targets()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.handle_editor_key_json("insert-table")?;
    let first_row = match &runtime.session.selection().focus.story {
        caret_engine::StoryId::TableCell { row_id, .. } => row_id.clone(),
        story => return Err(format!("focus must start in a table cell: {story:?}").into()),
    };
    runtime.insert_text_json("a".to_owned())?;
    runtime.move_vertical_caret_json(1, false)?;
    runtime.insert_text_json("b".to_owned())?;
    runtime.move_vertical_caret_json(-1, false)?;
    let up_focus = runtime.session.selection().focus.clone();
    assert!(
        matches!(&up_focus.story, caret_engine::StoryId::TableCell { row_id, .. } if row_id == &first_row),
        "Up from a populated target cell must return to the first row"
    );
    assert_eq!(up_focus.offset, 1, "Up enters the source cell at line end");
    runtime.move_vertical_caret_json(1, false)?;
    let down_focus = runtime.session.selection().focus.clone();
    assert!(
        matches!(&down_focus.story, caret_engine::StoryId::TableCell { row_id, .. } if row_id != &first_row),
        "Down from a populated cell must reach the second row"
    );
    assert_eq!(
        down_focus.offset, 0,
        "Down enters the target cell at line start"
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn wrapped_cell_text_vertical_arrows_move_visual_lines_not_cells()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.handle_editor_key_json("insert-table")?;
    runtime.insert_text_json("word ".repeat(30))?;
    let paragraph_id = runtime.session.selection().focus.paragraph_id.clone();
    let text_len = runtime.session.selection().focus.offset;
    runtime
        .move_vertical_caret_json(-1, false)
        .map_err(|e| format!("wrapped up: {e}"))?;
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        paragraph_id,
        "Up in wrapped cell text must stay in the same paragraph"
    );
    assert!(
        runtime.session.selection().focus.offset < text_len,
        "Up in wrapped cell text must move to the previous visual line"
    );

    // 回到首视觉行起点，再按 Down 必须留在同段落到下一视觉行。
    for _ in 0..text_len {
        if runtime.session.selection().focus.offset == 0 {
            break;
        }
        runtime
            .move_visual_caret_json(false, false)
            .map_err(|e| format!("wrapped left: {e}"))?;
    }
    assert_eq!(runtime.session.selection().focus.offset, 0);
    runtime
        .move_vertical_caret_json(1, false)
        .map_err(|e| format!("wrapped down: {e}"))?;
    assert_eq!(
        runtime.session.selection().focus.paragraph_id,
        paragraph_id,
        "Down in wrapped cell text must stay in the same paragraph"
    );
    assert!(
        runtime.session.selection().focus.offset > 0,
        "Down in wrapped cell text must move to the next visual line"
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn table_wire_intents_reach_row_and_column_commands() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.handle_editor_key_json("insert-table")?;
    let table_shape = |runtime: &DocumentViewRuntime| {
        runtime
            .session
            .document()
            .body
            .iter()
            .find_map(|block| match block {
                Block::Table(table) => Some((table.rows.len(), table.rows[0].cells.len())),
                _ => None,
            })
            .unwrap_or_else(|| panic!("table must exist"))
    };
    assert_eq!(table_shape(&runtime), (2, 2));
    runtime.handle_editor_key_json("table-insert-row-before")?;
    assert_eq!(table_shape(&runtime), (3, 2));
    runtime.handle_editor_key_json("table-insert-col-after")?;
    assert_eq!(table_shape(&runtime), (3, 3));
    runtime.handle_editor_key_json("table-delete-row-backspace")?;
    assert_eq!(table_shape(&runtime), (2, 3));
    runtime.handle_editor_key_json("table-delete-column-delete")?;
    assert_eq!(table_shape(&runtime), (2, 2));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn table_cells_move_with_visual_and_vertical_arrows_at_boundaries()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.handle_editor_key_json("insert-table")?;
    let first_root = match &runtime.session.selection().focus.story {
        caret_engine::StoryId::TableCell {
            row_id, cell_id, ..
        } => (row_id.clone(), cell_id.clone()),
        story => return Err(format!("focus must start in a table cell: {story:?}").into()),
    };
    let before_caret: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    runtime
        .move_visual_caret_json(true, false)
        .map_err(|e| format!("right: {e}"))?;
    let after_right = match &runtime.session.selection().focus.story {
        caret_engine::StoryId::TableCell {
            row_id, cell_id, ..
        } => (row_id.clone(), cell_id.clone()),
        story => return Err(format!("right arrow left the table: {story:?}").into()),
    };
    assert_eq!(after_right.0, first_root.0, "Right stays on the same row");
    assert_ne!(after_right.1, first_root.1, "Right moves to the next cell");
    runtime
        .move_visual_caret_json(false, false)
        .map_err(|e| format!("left: {e}"))?;
    runtime
        .move_vertical_caret_json(1, false)
        .map_err(|e| format!("down1: {e}"))?;
    let after_down_row = match &runtime.session.selection().focus.story {
        caret_engine::StoryId::TableCell { row_id, .. } => row_id.clone(),
        story => return Err(format!("Down left the table: {story:?}").into()),
    };
    assert_ne!(after_down_row, first_root.0, "Down moves to the next row");
    assert_eq!(
        runtime.session.selection().focus.offset,
        0,
        "Down enters the target cell at its first paragraph start"
    );
    let down_caret: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    let down_x = down_caret["caretGeometry"]["xPt"]
        .as_f64()
        .ok_or("down caret x")?;
    let before_x = before_caret["caretGeometry"]["xPt"]
        .as_f64()
        .ok_or("before caret x")?;
    assert!(
        (down_x - before_x).abs() < 0.01,
        "Down must keep the same column x (before {before_x}, after {down_x})"
    );
    assert!(
        down_caret["caretGeometry"]["y0Pt"].as_f64()
            > before_caret["caretGeometry"]["y0Pt"].as_f64(),
        "Down caret must move to the lower row"
    );
    runtime
        .insert_text_json("x".to_owned())
        .map_err(|e| format!("type: {e}"))?;
    runtime
        .move_vertical_caret_json(1, false)
        .map_err(|e| format!("down2: {e}"))?;
    assert!(matches!(
        runtime.session.block_boundary_exit(),
        Some((_, caret_engine::Direction::Forward))
    ));
    let parked = runtime.session.selection().focus.clone();
    runtime.move_vertical_caret_json(1, false)?;
    assert_eq!(runtime.session.selection().focus, parked);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn body_before_table_keeps_cell_caret_and_fragment_identity()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.insert_text_json("BODYTEXT".to_owned())?;
    runtime.handle_editor_key_json("insert-table")?;
    runtime.insert_text_json("CELLTEXT".to_owned())?;
    let interaction: Value = serde_json::from_str(&runtime.interaction_state_json()?)?;
    assert!(
        interaction["caretGeometry"].is_object(),
        "cell caret geometry must publish when body precedes the table"
    );
    let json = runtime.layout_snapshot_json()?;
    let snapshot: Value = serde_json::from_str(&json)?;
    let paragraphs = snapshot["paragraphs"]
        .as_array()
        .ok_or("paragraph layout array")?;
    let body_id = paragraphs[0]["paragraphId"]
        .as_str()
        .ok_or("body paragraph id")?;
    let cell_id = paragraphs
        .iter()
        .find_map(|paragraph| {
            (paragraph["text"].as_str() == Some("CELLTEXT"))
                .then(|| paragraph["paragraphId"].as_str())
                .flatten()
        })
        .ok_or("cell paragraph id")?;
    let pages = snapshot["pages"].as_array().ok_or("pages")?;
    let fragment_ids: Vec<&str> = pages
        .iter()
        .flat_map(|page| page["fragments"].as_array().into_iter().flatten())
        .filter_map(|fragment| fragment["paragraphId"].as_str())
        .collect();
    assert_eq!(
        fragment_ids.iter().filter(|id| **id == body_id).count(),
        1,
        "body paragraph must appear exactly once"
    );
    assert_eq!(
        fragment_ids.iter().filter(|id| **id == cell_id).count(),
        1,
        "cell paragraph must appear exactly once"
    );
    // 单元格左边缘内边距区域也应命中单元格；内容起点约 76.5，点 73.5 仍应在 cell。
    let hit: Value = serde_json::from_str(&runtime.hit_test_json(0, 73.5, 105.0)?)?;
    assert_eq!(
        hit["position"]["paragraphId"].as_str(),
        Some(cell_id),
        "click inside cell padding must hit the cell paragraph"
    );
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn cell_display_equation_publishes_layout_and_accepts_typing()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.handle_editor_key_json("insert-table")?;
    runtime.command_line_command_json("begin", String::new())?;
    runtime.command_line_command_json("type", "equation".to_owned())?;
    runtime.command_line_command_json("select", "0".to_owned())?;
    let accepted: Value = serde_json::from_str(&runtime.handle_editor_key_json("enter")?)?;
    assert!(
        !accepted["pages"].as_array().is_none_or(Vec::is_empty),
        "cell equation insertion must publish pages"
    );
    let typed: Value = serde_json::from_str(&runtime.insert_text_json("x".to_owned())?)?;
    assert!(!typed["pages"].as_array().is_none_or(Vec::is_empty));
    runtime
        .handle_editor_key_json("escape")
        .unwrap_or_else(|error| panic!("cell equation exit must publish layout: {error}"));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn inserted_table_renders_cell_paragraphs_and_navigates() -> Result<(), Box<dyn std::error::Error>>
{
    let mut runtime = DocumentViewRuntime::new_blank()?;
    let json = runtime.handle_editor_key_json("insert-table")?;
    let snapshot: Value = serde_json::from_str(&json)?;
    assert_eq!(snapshot["pages"].as_array().map(Vec::len), Some(1));
    assert_eq!(snapshot["paragraphs"].as_array().map(Vec::len), Some(5));
    assert_eq!(
        snapshot["pages"][0]["fragments"].as_array().map(Vec::len),
        Some(5)
    );
    let _first_paragraph = snapshot["paragraphs"][1]["paragraphId"]
        .as_str()
        .ok_or("cell paragraph id must serialize")?;
    assert_eq!(
        snapshot["tableGuidelines"].as_array().map(Vec::len),
        Some(1),
        "focused cell must publish one table guideline"
    );
    assert_eq!(
        snapshot["tableGuidelines"][0]["pageIndex"],
        serde_json::json!(0)
    );

    let first_guideline = snapshot["tableGuidelines"][0].clone();
    let first_highlight = snapshot["blockEnvironmentHighlightRects"][0].clone();
    assert_eq!(
        snapshot["blockEnvironmentHighlightRects"]
            .as_array()
            .map(Vec::len),
        Some(1),
        "focused table must use the shared block highlight layer"
    );
    let interaction: Value = serde_json::from_str(&runtime.handle_editor_key_json("tab")?)?;
    assert_eq!(
        interaction["tableGuidelines"].as_array().map(Vec::len),
        Some(1),
        "selection-only navigation must refresh table guidelines"
    );
    assert_eq!(
        interaction["blockEnvironmentHighlightRects"]
            .as_array()
            .map(Vec::len),
        Some(1),
        "cell focus change must refresh shared block highlight"
    );
    assert_ne!(
        interaction["tableGuidelines"][0], first_guideline,
        "guideline must move with the focused cell"
    );
    assert_eq!(
        interaction["blockEnvironmentHighlightRects"][0], first_highlight,
        "whole-table block highlight stays stable while moving between cells"
    );
    let json = runtime.layout_snapshot_json()?;
    let snapshot: Value = serde_json::from_str(&json)?;
    assert_eq!(snapshot["pages"].as_array().map(Vec::len), Some(1));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn backspace_at_new_empty_table_cell_paragraph_start_removes_the_extra_line()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = DocumentViewRuntime::new_blank()?;
    runtime.handle_editor_key_json("insert-table")?;
    let (table_id, row_id, cell_id) = match &runtime.session.selection().focus.story {
        caret_engine::StoryId::TableCell {
            table_id,
            row_id,
            cell_id,
        } => (table_id.clone(), row_id.clone(), cell_id.clone()),
        story => return Err(format!("focus must start in a table cell: {story:?}").into()),
    };
    let cell_blocks = |runtime: &DocumentViewRuntime, wanted_cell_id: &NodeId| {
        runtime
            .session
            .document()
            .body
            .iter()
            .find_map(|block| match block {
                Block::Table(table) if table.id == table_id => table
                    .rows
                    .iter()
                    .find(|row| row.id == row_id)
                    .and_then(|row| row.cells.iter().find(|cell| cell.id == *wanted_cell_id))
                    .map(|cell| cell.blocks.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("inserted table cell {wanted_cell_id} is missing"))
    };
    let (other_cell_id, other_blocks) = {
        let table = runtime
            .session
            .document()
            .body
            .iter()
            .find_map(|block| match block {
                Block::Table(table) if table.id == table_id => Some(table),
                _ => None,
            })
            .ok_or("insert-table must create a table")?;
        let row = table
            .rows
            .iter()
            .find(|row| row.id == row_id)
            .ok_or("missing row")?;
        let other = row
            .cells
            .iter()
            .find(|cell| cell.id != cell_id)
            .ok_or("missing peer cell")?;
        assert_eq!(cell_blocks(&runtime, &cell_id).len(), 1);
        (other.id.clone(), other.blocks.clone())
    };
    let row_height =
        |runtime: &mut DocumentViewRuntime| -> Result<f64, Box<dyn std::error::Error>> {
            let snapshot = runtime.current_snapshot()?;
            let region = snapshot
                .table_cell_hit_regions(0)
                .iter()
                .find(|region| region.cell_id == cell_id)
                .ok_or("focused cell has no hit region")?;
            Ok(region.y1_pt - region.y0_pt)
        };
    let height_before = row_height(&mut runtime)?;

    runtime.handle_editor_key_json("enter")?;
    let height_after_enter = row_height(&mut runtime)?;
    assert!(
        height_after_enter > height_before,
        "Enter should add a visible line in the cell"
    );
    assert_eq!(
        cell_blocks(&runtime, &cell_id).len(),
        2,
        "Enter should split the cell paragraph"
    );
    let selection_before_backspace = runtime.session.selection().clone();

    runtime
        .handle_editor_key_json("backspace")
        .map_err(|error| format!("Backspace at cell paragraph start: {error}"))?;
    let height_after_backspace = row_height(&mut runtime)
        .map_err(|error| format!("cell geometry after Backspace: {error}"))?;
    assert_eq!(height_after_backspace, height_before);
    assert_eq!(
        cell_blocks(&runtime, &cell_id).len(),
        1,
        "Backspace should merge the empty paragraph"
    );
    assert_eq!(
        cell_blocks(&runtime, &other_cell_id),
        other_blocks,
        "the peer cell must remain unchanged"
    );
    let selection_after_backspace = runtime.session.selection().clone();

    runtime
        .session
        .run(caret_engine::Command::Undo)
        .map_err(|error| format!("undo cell paragraph merge: {error}"))?;
    assert_eq!(runtime.session.selection(), &selection_before_backspace);
    assert_eq!(cell_blocks(&runtime, &cell_id).len(), 2);
    assert!(row_height(&mut runtime)? > height_after_backspace);
    runtime.session.run(caret_engine::Command::Redo)?;
    assert_eq!(runtime.session.selection(), &selection_after_backspace);
    assert_eq!(cell_blocks(&runtime, &cell_id).len(), 1);
    assert_eq!(row_height(&mut runtime)?, height_after_backspace);
    assert!(matches!(
        &runtime.session.selection().focus.story,
        caret_engine::StoryId::TableCell { cell_id: current, .. } if current == &cell_id
    ));
    assert_eq!(
        cell_blocks(&runtime, &cell_id).len(),
        1,
        "the first paragraph must remain in its cell"
    );
    assert_eq!(
        cell_blocks(&runtime, &other_cell_id),
        other_blocks,
        "the peer cell must remain unchanged through undo and redo"
    );

    // 首段末尾的前向 Delete 也必须只合并同一单元格内的相邻段落。
    runtime.handle_editor_key_json("enter")?;
    runtime
        .session
        .run(caret_engine::Command::SetSelection(Some(
            selection_after_backspace,
        )))?;
    let height_before_delete = row_height(&mut runtime)?;
    runtime.handle_editor_key_json("delete")?;
    assert_eq!(cell_blocks(&runtime, &cell_id).len(), 1);
    assert!(row_height(&mut runtime)? < height_before_delete);
    assert_eq!(cell_blocks(&runtime, &other_cell_id), other_blocks);

    runtime.handle_editor_key_json("backspace")?;
    assert!(
        runtime
            .current_snapshot()?
            .table_cell_hit_regions(0)
            .is_empty()
    );
    runtime.session.run(caret_engine::Command::Undo)?;
    assert_eq!(row_height(&mut runtime)?, height_before);
    assert!(matches!(
        &runtime.session.selection().focus.story,
        caret_engine::StoryId::TableCell { cell_id: current, .. } if current == &cell_id
    ));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn dragging_across_table_cells_selects_each_page_fragment() -> Result<(), Box<dyn std::error::Error>>
{
    let table_id = NodeId::generate();
    let first = NodeId::generate();
    let last = NodeId::generate();
    let row_count = 120;
    let rows = (0..row_count)
        .map(|index| {
            let paragraph_id = match index {
                0 => first.clone(),
                index if index == row_count - 1 => last.clone(),
                _ => NodeId::generate(),
            };
            caret_doc::TableRow {
                id: NodeId::generate(),
                cells: vec![caret_doc::TableCell {
                    id: NodeId::generate(),
                    alignment: None,
                    blocks: vec![Block::Paragraph(paragraph_with_id(&paragraph_id, "cell"))],
                }],
            }
        })
        .collect();
    let mut document = Document::blank();
    document.body = vec![Block::Table(caret_doc::Table {
        id: table_id.clone(),
        alignment_ranges: Vec::new(),
        rows,
    })];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let layout = runtime.current_snapshot()?;
    let mut expected = Vec::new();
    for (page_index, page) in layout.pages.iter().enumerate() {
        // 用页面实际绘制的表格横线验证每个分页片段的四条边。
        let glyphs = layout.page_glyphs(page_index)?;
        let mut horizontal_rules = glyphs
            .shapes
            .iter()
            .filter(|shape| shape.dy_pt == 0.0 && shape.dx_pt > 0.0);
        let top = horizontal_rules.next().ok_or("缺少表格上边框")?;
        let bottom = horizontal_rules.next_back().ok_or("缺少表格下边框")?;
        expected.push((
            i64::try_from(page_index)?,
            top.x_pt.clamp(0.0, page.width_pt),
            top.y_pt.clamp(0.0, page.height_pt),
            (top.x_pt + top.dx_pt).clamp(0.0, page.width_pt),
            bottom.y_pt.clamp(0.0, page.height_pt),
        ));
    }
    assert!(expected.len() >= 3, "表格须覆盖首尾之外的完整页面");

    let selection: Value = serde_json::from_str(
        &runtime.set_selection_json(&body_drag_payload((&first, 1), (&last, 2)))?,
    )?;
    let selected = rectangle_tuples(&selection["selectionRects"]);
    assert_eq!(
        runtime.session.selected_atomic_blocks(),
        std::slice::from_ref(&table_id)
    );
    assert_eq!(selected.len(), expected.len());
    for (actual, expected) in selected.iter().zip(expected) {
        assert!(
            rectangle_close(actual, expected),
            "{actual:?} != {expected:?}"
        );
    }
    assert_eq!(selection["tableGuidelines"], serde_json::json!([]));

    let snapshot: Value = serde_json::from_str(&runtime.layout_snapshot_json()?)?;
    assert_eq!(rectangle_tuples(&snapshot["selectionRects"]), selected);
    assert_eq!(
        snapshot["caretGeometry"]["pageIndex"],
        selected.last().ok_or("缺少表格选区")?.0
    );
    Ok(())
}

fn paragraph_with_math_text_island(paragraph_id: &NodeId, math_id: &NodeId) -> Block {
    let Block::Equation(equation) = equation_block(math_id, "island") else {
        unreachable!();
    };
    let mut math_tree = equation.math_tree;
    let content = std::mem::take(&mut math_tree.root.content);
    math_tree
        .root
        .content
        .push(MathContent::Math(caret_doc::MathNode {
            id: NodeId::generate(),
            kind: caret_doc::MathNodeKind::Group,
            text: None,
            attributes: BTreeMap::new(),
            children: vec![MathFlow {
                id: NodeId::generate(),
                content,
                extra: BTreeMap::new(),
            }],
            extra: BTreeMap::new(),
        }));
    let mut paragraph = paragraph_with_id(paragraph_id, "text");
    paragraph.inlines.push(ParagraphContent::Math(InlineMath {
        id: math_id.clone(),
        math_tree,
        extra: BTreeMap::new(),
    }));
    Block::Paragraph(paragraph)
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn body_drag_hit_map_includes_display_formula_cells_and_selects_the_table()
-> Result<(), Box<dyn std::error::Error>> {
    for use_align in [false, true] {
        let table_id = NodeId::generate();
        let text_id = NodeId::generate();
        let formula_id = NodeId::generate();
        let inline_id = NodeId::generate();
        let formula_cell_id = NodeId::generate();
        let formula = if use_align {
            align_block(&formula_id)
        } else {
            equation_block(&formula_id, "x")
        };
        let outside_id = NodeId::generate();
        let outside_math_id = NodeId::generate();
        let mut document = Document::blank();
        document.body = vec![
            Block::Table(caret_doc::Table {
                id: table_id.clone(),
                alignment_ranges: Vec::new(),
                rows: vec![caret_doc::TableRow {
                    id: NodeId::generate(),
                    cells: vec![
                        caret_doc::TableCell {
                            id: NodeId::generate(),
                            alignment: None,
                            blocks: vec![paragraph_with_math_text_island(&text_id, &inline_id)],
                        },
                        caret_doc::TableCell {
                            id: formula_cell_id.clone(),
                            alignment: None,
                            blocks: vec![formula],
                        },
                    ],
                }],
            }),
            paragraph_with_math_text_island(&outside_id, &outside_math_id),
        ];
        let mut runtime = DocumentViewRuntime::new(document)?;
        let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
        let stops = hit_map["stops"].as_array().ok_or("drag stops")?;
        let body_stop = stops
            .iter()
            .find(|stop| {
                stop["position"]["paragraphId"] == text_id.as_str()
                    && stop["position"]["offsetUtf8"] == "4"
            })
            .ok_or("body drag stop")?;
        let formula_stop = stops
            .iter()
            .find(|stop| {
                stop["position"]["kind"] == "mathTree"
                    && stop["position"]["target"]["kind"] == "block"
                    && stop["position"]["target"]["blockId"] == formula_id.as_str()
                    && stop["cellId"] == formula_cell_id.as_str()
                    && stop["position"]["affinity"] == "upstream"
            })
            .ok_or(if use_align {
                "Align block tree stop"
            } else {
                "Equation block tree stop"
            })?;
        let snapshot = runtime.current_snapshot()?;
        let formula_cell_region = snapshot
            .table_cell_hit_regions(0)
            .iter()
            .find(|region| region.cell_id == formula_cell_id)
            .ok_or("formula cell hit region")?;
        let whitespace_x = (formula_cell_region.x0_pt + formula_cell_region.x1_pt) / 2.0;
        let whitespace_y = formula_cell_region.y1_pt - 1.0;
        assert!(
            snapshot
                .hit_test_math_structure(0, whitespace_x, whitespace_y)
                .is_none(),
            "cell padding beneath a formula must use cell ownership fallback"
        );
        let start_domain: Value = serde_json::from_str(&runtime.drag_start_domain_json(
            0,
            whitespace_x,
            whitespace_y,
        )?)?;
        assert_eq!(start_domain["domainId"], "body");
        let mut body_position = body_stop["position"].clone();
        body_position["visualAffinity"] = body_stop["visualAffinity"].clone();
        let selection = serde_json::json!({
            "anchor": body_position,
            "focus": formula_stop["position"],
        });
        runtime.set_selection_json(&selection.to_string())?;
        assert_eq!(
            runtime.session.selected_atomic_blocks(),
            std::slice::from_ref(&table_id),
            "dragging from body text into a formula-only cell must promote to the table"
        );
        let reverse = serde_json::json!({
            "anchor": formula_stop["position"],
            "focus": body_position,
        });
        runtime.set_selection_json(&reverse.to_string())?;
        assert_eq!(
            runtime.session.selected_atomic_blocks(),
            std::slice::from_ref(&table_id),
            "dragging from a formula-only cell back into body text must promote to the table"
        );
        for math_id in [&inline_id, &outside_math_id] {
            let inline_stop = stops
                .iter()
                .find(|stop| {
                    stop["domainId"] == "body"
                        && stop["position"]["kind"] == "math"
                        && stop["position"]["target"]["mathId"] == math_id.as_str()
                        && stop["position"]["orderUtf8"] == "3"
                })
                .ok_or("inline MathText stop")?;
            for (anchor, focus) in [(inline_stop, formula_stop), (formula_stop, inline_stop)] {
                runtime.clear_selection_json()?;
                assert!(runtime.session.selected_atomic_blocks().is_empty());
                runtime.set_selection_json(
                    &serde_json::json!({"anchor": anchor["position"], "focus": focus["position"]})
                        .to_string(),
                )?;
                assert_eq!(
                    runtime.session.selected_atomic_blocks(),
                    std::slice::from_ref(&table_id),
                    "dragging between a display formula edge and an inline math island must select the table"
                );
            }
        }
    }
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn mixed_math_drag_reprojects_its_anchor_after_preedit_repagination()
-> Result<(), Box<dyn std::error::Error>> {
    let table_id = NodeId::generate();
    let formula_id = NodeId::generate();
    let inline_id = NodeId::generate();
    let first_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(paragraph_with_id(&first_id, "first")),
        Block::Table(caret_doc::Table {
            id: table_id.clone(),
            alignment_ranges: Vec::new(),
            rows: vec![caret_doc::TableRow {
                id: NodeId::generate(),
                cells: vec![caret_doc::TableCell {
                    id: NodeId::generate(),
                    alignment: None,
                    blocks: vec![equation_block(&formula_id, "x")],
                }],
            }],
        }),
        paragraph_with_math_text_island(&NodeId::generate(), &inline_id),
    ];
    let mut runtime = DocumentViewRuntime::new(document.clone())?;
    let endpoints = |map: &Value| {
        let stops = map["stops"].as_array().ok_or("missing drag stops")?;
        let find = |kind: &str, target_key: &str, id: &NodeId| {
            stops
                .iter()
                .find(|stop| {
                    stop["domainId"] == "body"
                        && stop["position"]["kind"] == kind
                        && stop["position"]["target"][target_key] == id.as_str()
                        && (kind != "math" || stop["position"]["orderUtf8"] == "3")
                })
                .cloned()
        };
        Ok::<_, Box<dyn std::error::Error>>((
            find("math", "mathId", &inline_id),
            find("mathTree", "blockId", &formula_id),
        ))
    };
    let committed: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let (committed_inline, committed_tree) = endpoints(&committed)?;
    let committed_inline = committed_inline.ok_or("missing committed inline stop")?;
    let committed_tree = committed_tree.ok_or("missing committed display stop")?;
    for inline_is_anchor in [true, false] {
        runtime
            .session
            .run(caret_engine::Command::SetSelection(Some(
                collapsed_selection(&first_id, 5),
            )))?;
        let preedit = "wide line word ".repeat(450);
        let cursor = preedit.len();
        runtime.input_method_event_json(preedit, String::new(), 0, 0, cursor)?;
        let pages = runtime.current_snapshot()?.pages.len();
        let mut preview_inline = None;
        let mut preview_tree = None;
        for page_index in 1..pages {
            let map: Value =
                serde_json::from_str(&runtime.drag_hit_map_json(i32::try_from(page_index)?)?)?;
            let (inline, tree) = endpoints(&map)?;
            preview_inline = preview_inline.or(inline);
            preview_tree = preview_tree.or(tree);
        }
        let preview_inline =
            preview_inline.ok_or("composition must move the inline formula off the first page")?;
        let preview_tree =
            preview_tree.ok_or("composition must move the display formula off the first page")?;
        let (anchor, focus, committed_anchor) = if inline_is_anchor {
            (&preview_inline, &preview_tree, &committed_inline)
        } else {
            (&preview_tree, &preview_inline, &committed_tree)
        };
        let response: Value = serde_json::from_str(
            &runtime.set_selection_json(
                &serde_json::json!({"anchor": anchor["position"], "focus": focus["position"]})
                    .to_string(),
            )?,
        )?;
        assert_eq!(response["compositionCancelled"], true);
        assert_eq!(&response["dragAnchor"], committed_anchor);
        assert_eq!(
            runtime.session.selected_atomic_blocks(),
            std::slice::from_ref(&table_id)
        );
        assert_eq!(runtime.document(), &document);
    }
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn drag_hit_uses_right_cell_on_blank_lines_beside_taller_neighbor()
-> Result<(), Box<dyn std::error::Error>> {
    let table_id = NodeId::generate();
    let left_id = NodeId::generate();
    let right_id = NodeId::generate();
    let right_cell_id = NodeId::generate();
    let mut document = Document::blank();
    document.body = vec![Block::Table(caret_doc::Table {
        id: table_id.clone(),
        alignment_ranges: Vec::new(),
        rows: vec![caret_doc::TableRow {
            id: NodeId::generate(),
            cells: vec![
                caret_doc::TableCell {
                    id: NodeId::generate(),
                    alignment: None,
                    blocks: vec![Block::Paragraph(paragraph_with_id(
                        &left_id,
                        &"left text ".repeat(40),
                    ))],
                },
                caret_doc::TableCell {
                    id: right_cell_id.clone(),
                    alignment: None,
                    blocks: vec![Block::Paragraph(paragraph_with_id(&right_id, "short"))],
                },
            ],
        }],
    })];
    let mut runtime = DocumentViewRuntime::new(document)?;
    let hit_map: Value = serde_json::from_str(&runtime.drag_hit_map_json(0)?)?;
    let stops = hit_map["stops"].as_array().ok_or("drag stops")?;
    let left_stops: Vec<_> = stops
        .iter()
        .filter(|stop| stop["position"]["paragraphId"] == left_id.as_str())
        .collect();
    let right_stops: Vec<_> = stops
        .iter()
        .filter(|stop| stop["position"]["paragraphId"] == right_id.as_str())
        .collect();
    assert!(
        left_stops.len() > right_stops.len(),
        "left cell should wrap to more lines"
    );
    assert!(
        right_stops
            .iter()
            .all(|stop| stop["cellId"] == right_cell_id.as_str())
    );
    let right_x = right_stops
        .iter()
        .map(|stop| stop["xPt"].as_f64().ok_or("right stop x"))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .max_by(f64::total_cmp)
        .ok_or("right cell stop")?;
    let tall_line = left_stops
        .iter()
        .max_by(|left, right| {
            left["position"]["yPt"]
                .as_f64()
                .unwrap_or_default()
                .total_cmp(&right["position"]["yPt"].as_f64().unwrap_or_default())
        })
        .ok_or("left cell stop")?;
    let y = tall_line["position"]["yPt"].as_f64().ok_or("left stop y")?;
    let hit: Value = serde_json::from_str(&runtime.hit_test_json(0, right_x, y)?)?;
    assert_eq!(hit["position"]["story"]["cellId"], right_cell_id.as_str());
    let regions = hit_map["cellHitRegions"]
        .as_array()
        .ok_or("drag cell regions")?;
    let mut matching_regions = regions
        .iter()
        .zip(rectangle_tuples(&hit_map["cellHitRegions"]))
        .filter(|(_, (_, x0, y0, x1, y1))| {
            (*x0..=*x1).contains(&right_x) && (*y0..=*y1).contains(&y)
        });
    let (region, _) = matching_regions.next().ok_or("right cell region")?;
    assert_eq!(region["cellId"], right_cell_id.as_str());
    assert!(matching_regions.next().is_none());

    let anchor = left_stops[0];
    let target = right_stops[0];
    let endpoint = |stop: &Value| {
        let mut position = stop["position"].clone();
        position["visualAffinity"] = stop["visualAffinity"].clone();
        position
    };
    let selection = serde_json::json!({
        "anchor": endpoint(anchor),
        "focus": endpoint(target),
    });
    runtime.set_selection_json(&selection.to_string())?;
    assert_eq!(runtime.session.selected_atomic_blocks(), &[table_id]);
    Ok(())
}
