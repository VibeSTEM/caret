//! 验证块对齐命令的目标、状态和撤销事务。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::*;
use crate::editing::{Command, EditorKey, Effect, HostCaretKind, HostCaretPosition, Session};
use caret_doc::{
    BlockEnvironment, Document, Equation, MATH_TREE_SCHEMA_VERSION, MathFlow, MathTree, Paragraph,
    Table, TableCell, TableRow,
};

fn paragraph() -> Paragraph {
    Paragraph::empty(NodeId::generate())
}

fn block_refs(blocks: &[std::sync::Arc<Block>]) -> Vec<&Block> {
    blocks.iter().map(std::sync::Arc::as_ref).collect()
}

fn palette_set(session: &mut Session, alias: &str, id: &str) -> Effect {
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    session
        .run(Command::TypeCommandLine(
            alias.trim_start_matches('\\').to_owned(),
        ))
        .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    let candidate = session
        .command_line_candidates()
        .into_iter()
        .find(|candidate| candidate.alias == alias)
        .unwrap_or_else(|| panic!("alignment command must appear in the palette"));
    assert_eq!(candidate.command_id, id);
    assert!(candidate.available);
    session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"))
}

#[test]
fn alignment_palette_creates_single_line_block_and_undo_redo_preserves_focus() {
    let paragraph = paragraph();
    let paragraph_id = paragraph.id.clone();
    let mut session = Session::new(Document {
        body: vec![Block::Paragraph(paragraph).into()],
        ..Document::blank()
    })
    .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    let change_effect = palette_set(
        &mut session,
        "\\centered",
        crate::editing::command::command_ids::BLOCK_ALIGNMENT_CENTER,
    );
    assert!(change_effect.document_changed);
    let aligned = session.document().body.clone();
    let aligned_refs = block_refs(&aligned);
    let [Block::Environment(environment)] = aligned_refs.as_slice() else {
        panic!("expected alignment block")
    };
    assert_eq!(environment.kind, BlockEnvironmentKind::Alignment);
    assert_eq!(environment.alignment, Some(BlockAlignment::Center));
    assert!(
        matches!(block_refs(&environment.children).as_slice(), [Block::Paragraph(paragraph)] if paragraph.id == paragraph_id)
    );
    let focus = session.selection().focus.clone();
    let generation = session.document_generation();
    session
        .run(Command::SetAlignment(BlockAlignment::Center))
        .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    assert_eq!(session.document_generation(), generation);
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    let Block::Paragraph(paragraph) = &*session.document().body[0] else {
        panic!("expected paragraph")
    };
    assert_eq!(
        paragraph
            .layout
            .as_ref()
            .and_then(|layout| layout.alignment),
        None
    );
    assert_eq!(session.selection().focus, focus);
    session
        .run(Command::Redo)
        .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    assert_eq!(session.document().body, aligned);
    assert_eq!(session.selection().focus, focus);
}

#[test]
fn alignment_block_enter_exits_and_mod_backspace_preserves_text()
-> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::new(Document::blank())?;
    session.run(Command::SetAlignment(BlockAlignment::AlignmentPoints))?;
    session.run(Command::SetAlignment(BlockAlignment::Right))?;
    session.run(Command::TextInput("label".into()))?;
    session.run(Command::InsertSoftBreak)?;
    session.run(Command::TextInput("second line".into()))?;
    let original = session.document().body.clone();
    let focus = session.selection().focus.clone();
    let original_refs = block_refs(&original);
    let [Block::Environment(environment)] = original_refs.as_slice() else {
        panic!("soft break stays in the alignment block");
    };
    assert_eq!(environment.alignment, Some(BlockAlignment::Right));
    assert_eq!(environment.children.len(), 1);
    session.run(Command::InsertParagraphBreak)?;
    let continued = session.document().body.clone();
    let continued_refs = block_refs(&continued);
    let [first, second_block] = continued_refs.as_slice() else {
        panic!("Enter must create a sibling paragraph");
    };
    assert_eq!(first, &block_refs(&original)[0]);
    let Block::Paragraph(second) = second_block else {
        panic!("Enter must create a sibling paragraph");
    };
    assert_eq!(second.id, session.selection().focus.paragraph_id);
    assert!(second.layout.is_none());
    session.document().validate()?;
    session.run(Command::Undo)?;
    assert_eq!(session.document().body, original);
    assert_eq!(session.selection().focus, focus);
    session.run(Command::Redo)?;
    assert_eq!(session.document().body, continued);
    session.run(Command::Undo)?;
    session.run(Command::EditorKey(EditorKey::ModBackspace))?;
    assert_eq!(session.document().body, environment.children);
    assert_eq!(session.selection().focus, focus);
    session.run(Command::Undo)?;
    assert_eq!(session.document().body, original);
    Ok(())
}

#[test]
fn inserting_multiline_content_keeps_the_alignment_block_single_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    for command in [
        Command::PasteText("body\nnext".into()),
        Command::PasteClipboardFragment(Box::new(caret_doc::ClipboardFragment {
            shape: caret_doc::ClipboardFragmentShape::Blocks,
            start_clipped: false,
            end_clipped: false,
            blocks: vec![Block::Paragraph(paragraph()), Block::Paragraph(paragraph())],
        })),
        Command::InsertTable,
    ] {
        let mut session = Session::new(Document::blank())?;
        session.run(Command::SetAlignment(BlockAlignment::Center))?;
        session.run(Command::TextInput("label".into()))?;
        let original = session.document().body.clone();
        assert!(session.run(command)?.document_changed);
        let changed = session.document().body.clone();
        assert!(
            matches!(changed[0].as_ref(), Block::Environment(environment)
            if matches!(block_refs(&environment.children).as_slice(), [Block::Paragraph(_)]))
        );
        assert!(changed.len() > 1);
        session.document().validate()?;
        session.run(Command::Undo)?;
        assert_eq!(session.document().body, original);
        session.run(Command::Redo)?;
        assert_eq!(session.document().body, changed);
    }

    let mut session = Session::new(Document::blank())?;
    session.run(Command::SetAlignment(BlockAlignment::Center))?;
    session.run(Command::TextInput("label".into()))?;
    palette_set(&mut session, "\\equation", "insert.equation");
    assert!(matches!(
        block_refs(&session.document().body).as_slice(),
        [
            Block::Environment(_),
            Block::Equation(_),
            Block::Paragraph(_)
        ]
    ));
    session.document().validate()?;
    Ok(())
}

#[test]
fn clipped_paste_keeps_aligned_suffix_identity_at_the_start_of_a_block()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::editing::text_map::TextMap;
    use crate::editing::{Pos, Selection};
    use caret_doc::{ClipboardFragment, ClipboardFragmentShape, ParagraphContent, Run, TextFlow};

    let mut session = Session::new(Document::blank())?;
    session.run(Command::SetAlignment(BlockAlignment::Right))?;
    session.run(Command::TextInput("label".into()))?;
    let target = Pos {
        offset: 0,
        ..session.selection().focus.clone()
    };
    session.run(Command::SetSelection(Some(Selection {
        anchor: target.clone(),
        focus: target.clone(),
    })))?;
    let before = session.document().body.clone();
    let mut clipped = paragraph();
    clipped.inlines = vec![ParagraphContent::Text(TextFlow {
        runs: vec![Run {
            text: "prefix".into(),
            language: None,
            props: Default::default(),
        }],
    })];
    let fragment = ClipboardFragment {
        shape: ClipboardFragmentShape::Blocks,
        start_clipped: false,
        end_clipped: true,
        blocks: vec![Block::Paragraph(paragraph()), Block::Paragraph(clipped)],
    };
    session.run(Command::PasteClipboardFragment(Box::new(fragment)))?;
    let after = session.document().body.clone();
    let after_refs = block_refs(&after);
    let [Block::Paragraph(_), Block::Environment(aligned)] = after_refs.as_slice() else {
        panic!("only the joined suffix belongs to the alignment block");
    };
    assert_eq!(aligned.alignment, Some(BlockAlignment::Right));
    let aligned_children = block_refs(&aligned.children);
    let [Block::Paragraph(joined)] = aligned_children.as_slice() else {
        panic!("expected one aligned paragraph");
    };
    assert_eq!(joined.id, target.paragraph_id);
    assert_eq!(TextMap::new(joined)?.text, "prefixlabel");
    assert_eq!(session.selection().focus.offset, "prefix".len());
    session.run(Command::Undo)?;
    assert_eq!(session.document().body, before);
    session.run(Command::Redo)?;
    assert_eq!(session.document().body, after);
    Ok(())
}

#[test]
fn section_inserted_from_an_alignment_block_stays_in_its_table_cell()
-> Result<(), Box<dyn std::error::Error>> {
    let environment = Block::Environment(BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Alignment,
        definition_id: None,
        props: Default::default(),
        alignment: Some(BlockAlignment::Right),
        title: None,
        children: vec![Block::Paragraph(paragraph()).into()],
    });
    let table = Table {
        id: NodeId::generate(),
        alignment_ranges: Vec::new(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![TableCell {
                id: NodeId::generate(),
                alignment: None,
                blocks: vec![environment.into()],
            }],
        }],
    };
    let mut session = Session::new(Document {
        body: vec![Block::Table(table).into()],
        ..Document::blank()
    })?;
    let original = session.document().body.clone();
    palette_set(&mut session, "\\section", "struct.section.create");
    let changed = session.document().body.clone();
    let changed_refs = block_refs(&changed);
    let [Block::Table(table)] = changed_refs.as_slice() else {
        panic!("Section creation must stay inside the table");
    };
    let [Block::Environment(_), Block::Environment(section)] =
        block_refs(&table.rows[0].cells[0].blocks).as_slice()
    else {
        panic!("expected sibling Section inside the cell");
    };
    assert_eq!(section.kind, BlockEnvironmentKind::Section);
    session.document().validate()?;
    session.run(Command::Undo)?;
    assert_eq!(session.document().body, original);
    session.run(Command::Redo)?;
    assert_eq!(session.document().body, changed);

    session.run(Command::TextInput("heading".into()))?;
    session.run(Command::InsertParagraphBreak)?;
    session.run(Command::TextInput("body".into()))?;
    let position = crate::editing::Pos {
        offset: 0,
        ..session.selection().focus.clone()
    };
    session.run(Command::SetSelection(Some(crate::editing::Selection {
        anchor: position.clone(),
        focus: position.clone(),
    })))?;
    let separated = session.document().body.clone();
    session.run(Command::EditorKey(EditorKey::Backspace))?;
    assert!(matches!(
        session.selection().focus.story,
        crate::editing::StoryId::EnvironmentTitle(_)
    ));
    assert_eq!(session.selection().focus.offset, "heading".len());
    session.document().validate()?;
    session.run(Command::Undo)?;
    assert_eq!(session.document().body, separated);
    assert_eq!(session.selection().focus, position);
    Ok(())
}

#[test]
fn alignment_targets_innermost_custom_environment() {
    let paragraph = paragraph();
    let paragraph_id = paragraph.id.clone();
    let inner_id = NodeId::generate();
    let outer_id = NodeId::generate();
    let inner = Block::Environment(BlockEnvironment {
        id: inner_id.clone(),
        kind: BlockEnvironmentKind::Custom,
        definition_id: None,
        props: Default::default(),
        alignment: None,
        title: None,
        children: vec![Block::Paragraph(paragraph).into()],
    });
    let outer = Block::Environment(BlockEnvironment {
        id: outer_id,
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: Default::default(),
        alignment: None,
        title: None,
        children: vec![inner.into()],
    });
    let mut session = Session::new(Document {
        body: vec![outer.into()],
        ..Document::blank()
    })
    .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    assert_eq!(session.selection().focus.paragraph_id, paragraph_id);
    palette_set(
        &mut session,
        "\\right",
        crate::editing::command::command_ids::BLOCK_ALIGNMENT_RIGHT,
    );
    let Block::Environment(outer) = &*session.document().body[0] else {
        panic!("expected section")
    };
    let Block::Environment(inner) = &*outer.children[0] else {
        panic!("expected custom environment")
    };
    assert_eq!(outer.alignment, None);
    assert_eq!(inner.id, inner_id);
    assert_eq!(inner.alignment, Some(BlockAlignment::Right));
}

#[test]
fn enter_drops_only_explicit_paragraph_alignment_inside_aligned_section()
-> Result<(), Box<dyn std::error::Error>> {
    let mut paragraph = paragraph();
    let paragraph_id = paragraph.id.clone();
    paragraph.layout = Some(caret_doc::ParagraphLayoutOverrides {
        alignment: Some(BlockAlignment::Center),
        first_line_indent_chars: Some(2),
        ..Default::default()
    });
    let section = Block::Environment(BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: Default::default(),
        alignment: Some(BlockAlignment::Left),
        title: None,
        children: vec![Block::Paragraph(paragraph).into()],
    });
    let mut session = Session::new(Document {
        body: vec![section.into()],
        ..Document::blank()
    })?;
    session.run(Command::TextInput("first paragraph".into()))?;
    session.run(Command::InsertSoftBreak)?;
    let before_split = session.document().body.clone();
    session.run(Command::InsertParagraphBreak)?;
    let split = session.document().body.clone();
    let split_refs = block_refs(&split);
    let [Block::Environment(section)] = split_refs.as_slice() else {
        panic!("expected section");
    };
    let section_children = block_refs(&section.children);
    let [Block::Paragraph(first), Block::Paragraph(second)] = section_children.as_slice() else {
        panic!("expected two paragraphs");
    };
    assert_eq!(section.alignment, Some(BlockAlignment::Left));
    assert_eq!(first.id, paragraph_id);
    assert_eq!(
        first.layout.as_ref().and_then(|layout| layout.alignment),
        Some(BlockAlignment::Center)
    );
    assert_eq!(
        second.layout,
        Some(caret_doc::ParagraphLayoutOverrides {
            first_line_indent_chars: Some(2),
            ..Default::default()
        })
    );
    session.run(Command::Undo)?;
    assert_eq!(session.document().body, before_split);
    session.run(Command::Redo)?;
    assert_eq!(session.document().body, split);
    Ok(())
}

#[test]
fn section_block_edge_targets_section_environment() {
    let section_id = NodeId::generate();
    let section = Block::Environment(BlockEnvironment {
        id: section_id.clone(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: Default::default(),
        alignment: None,
        title: None,
        children: vec![Block::Paragraph(paragraph()).into()],
    });
    let mut session = Session::new(Document {
        body: vec![section.into()],
        ..Document::blank()
    })
    .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    session.set_host_caret_position(Some(HostCaretPosition::Before {
        host_id: section_id.clone(),
        kind: HostCaretKind::Block,
    }));
    palette_set(
        &mut session,
        "\\left",
        crate::editing::command::command_ids::BLOCK_ALIGNMENT_LEFT,
    );
    let Block::Environment(section) = &*session.document().body[0] else {
        panic!("expected section")
    };
    assert_eq!(section.id, section_id);
    assert_eq!(section.alignment, Some(BlockAlignment::Left));
}

#[test]
fn creating_section_moves_alignment_to_the_section_and_preserves_undo()
-> Result<(), Box<dyn std::error::Error>> {
    let mut paragraph = paragraph();
    paragraph.layout = Some(caret_doc::ParagraphLayoutOverrides {
        alignment: Some(BlockAlignment::Right),
        ..Default::default()
    });
    let mut session = Session::new(Document {
        body: vec![Block::Paragraph(paragraph).into()],
        ..Document::blank()
    })?;
    let original = session.document().body.clone();
    session.run(Command::CreateBlockEnvironment(
        BlockEnvironmentKind::Section,
    ))?;
    let created = session.document().body.clone();
    let created_refs = block_refs(&created);
    let [Block::Environment(section)] = created_refs.as_slice() else {
        panic!("expected section");
    };
    assert_eq!(section.alignment, Some(BlockAlignment::Right));
    assert_eq!(
        section
            .title
            .as_ref()
            .and_then(|title| title.layout.as_ref()),
        None
    );
    session.run(Command::Undo)?;
    assert_eq!(session.document().body, original);
    session.run(Command::Redo)?;
    assert_eq!(session.document().body, created);
    Ok(())
}

#[test]
fn section_title_targets_its_innermost_section_and_undo_restores_it() {
    let title = paragraph();
    let title_id = title.id.clone();
    let inner_id = NodeId::generate();
    let outer_id = NodeId::generate();
    let inner = Block::Environment(BlockEnvironment {
        id: inner_id.clone(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: Default::default(),
        alignment: None,
        title: Some(title),
        children: vec![Block::Paragraph(paragraph()).into()],
    });
    let outer = Block::Environment(BlockEnvironment {
        id: outer_id,
        kind: BlockEnvironmentKind::Custom,
        definition_id: None,
        props: Default::default(),
        alignment: None,
        title: None,
        children: vec![inner.into()],
    });
    let mut session = Session::new(Document {
        body: vec![outer.into()],
        ..Document::blank()
    })
    .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    assert_eq!(session.selection().focus.paragraph_id, title_id);
    palette_set(
        &mut session,
        "\\left",
        crate::editing::command::command_ids::BLOCK_ALIGNMENT_LEFT,
    );
    let Block::Environment(outer) = &*session.document().body[0] else {
        panic!("expected custom environment")
    };
    let Block::Environment(inner) = &*outer.children[0] else {
        panic!("expected section")
    };
    assert_eq!(outer.alignment, None);
    assert_eq!(inner.id, inner_id);
    assert_eq!(inner.alignment, Some(BlockAlignment::Left));

    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    let Block::Environment(outer) = &*session.document().body[0] else {
        panic!("expected custom environment")
    };
    let Block::Environment(inner) = &*outer.children[0] else {
        panic!("expected section")
    };
    assert_eq!(inner.alignment, None);
}

#[test]
fn cell_alignment_targets_the_cell_and_points_are_rejected() {
    let cell_id = NodeId::generate();
    let cell = TableCell {
        id: cell_id.clone(),
        alignment: None,
        blocks: vec![Block::Paragraph(paragraph()).into()],
    };
    let table = Table {
        id: NodeId::generate(),
        alignment_ranges: Vec::new(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![cell],
        }],
    };
    let mut session = Session::new(Document {
        body: vec![Block::Table(table).into()],
        ..Document::blank()
    })
    .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    palette_set(
        &mut session,
        "\\left",
        crate::editing::command::command_ids::BLOCK_ALIGNMENT_LEFT,
    );
    let Block::Table(table) = &*session.document().body[0] else {
        panic!("expected table")
    };
    assert_eq!(table.rows[0].cells[0].id, cell_id);
    assert_eq!(table.rows[0].cells[0].alignment, Some(BlockAlignment::Left));
    let before = session.document().clone();
    assert!(
        session
            .run(Command::SetAlignment(BlockAlignment::AlignmentPoints))
            .is_err()
    );
    assert_eq!(session.document(), &before);
}

#[test]
fn parked_equation_edge_disables_alignment_without_falling_back_to_paragraph() {
    let equation_id = NodeId::generate();
    let math_tree = MathTree {
        schema_version: MATH_TREE_SCHEMA_VERSION,
        root: MathFlow {
            id: NodeId::generate(),
            content: Vec::new(),
        },
    };
    let mut session = Session::new(Document {
        body: vec![
            Block::Paragraph(paragraph()).into(),
            Block::Equation(Equation {
                id: equation_id.clone(),
                math_tree,
            })
            .into(),
        ],
        ..Document::blank()
    })
    .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    session.set_host_caret_position(Some(HostCaretPosition::Before {
        host_id: equation_id,
        kind: HostCaretKind::Block,
    }));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    session
        .run(Command::TypeCommandLine("left".to_owned()))
        .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    assert!(
        session
            .command_line_candidates()
            .iter()
            .find(|candidate| candidate.alias == "\\left")
            .is_some_and(|candidate| !candidate.available)
    );
    session
        .run(Command::CancelCommandLine)
        .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));

    let before = session.document().clone();
    assert!(
        session
            .run(Command::SetAlignment(BlockAlignment::Left))
            .is_err()
    );
    assert_eq!(session.document(), &before);
}

#[test]
fn same_byte_with_different_affinities_chooses_the_collapsed_alignment_target()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::editing::{Affinity, Selection};

    let set_two_affinities = |session: &mut Session| -> Result<(), EditError> {
        let focus = session.selection().focus.clone();
        let anchor = crate::editing::Pos {
            affinity: Affinity::Upstream,
            ..focus.clone()
        };
        session.run(Command::SetSelection(Some(Selection { anchor, focus })))?;
        assert_ne!(session.selection().anchor, session.selection().focus);
        Ok(())
    };
    let mut blank = Session::new(Document::blank())?;
    set_two_affinities(&mut blank)?;
    palette_set(
        &mut blank,
        "\\center",
        crate::editing::command::command_ids::BLOCK_ALIGNMENT_CENTER,
    );
    assert!(
        matches!(block_refs(&blank.document().body).as_slice(), [Block::Environment(environment)]
        if environment.kind == BlockEnvironmentKind::Alignment)
    );

    let mut session = Session::new(Document::blank())?;
    session.run(Command::InsertTable)?;
    set_two_affinities(&mut session)?;
    assert!(
        session
            .run(Command::SetAlignment(BlockAlignment::Center))?
            .document_changed
    );
    let table = session
        .document()
        .body
        .iter()
        .find_map(|block| match &**block {
            Block::Table(table) => Some(table),
            _ => None,
        })
        .ok_or("expected inserted table")?;
    assert_eq!(
        table.rows[0].cells[0].alignment,
        Some(BlockAlignment::Center)
    );
    Ok(())
}

#[test]
fn undo_restores_original_paragraph_layout_and_rejects_unrelated_mutations() {
    let mut empty_layout_paragraph = paragraph();
    empty_layout_paragraph.layout = Some(Default::default());
    let mut session = Session::new(Document {
        body: vec![Block::Paragraph(empty_layout_paragraph).into()],
        ..Document::blank()
    })
    .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    palette_set(
        &mut session,
        "\\centered",
        crate::editing::command::command_ids::BLOCK_ALIGNMENT_CENTER,
    );
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    let Block::Paragraph(styled_paragraph) = &*session.document().body[0] else {
        panic!("expected paragraph")
    };
    assert_eq!(styled_paragraph.layout, Some(Default::default()));

    let mut session = Session::new(Document {
        body: vec![Block::Paragraph(paragraph()).into()],
        ..Document::blank()
    })
    .unwrap_or_else(|error| panic!("alignment test command or setup failed: {error}"));
    palette_set(
        &mut session,
        "\\centered",
        crate::editing::command::command_ids::BLOCK_ALIGNMENT_CENTER,
    );
    let document = std::sync::Arc::make_mut(&mut session.document);
    let Block::Environment(environment) = std::sync::Arc::make_mut(&mut document.body[0]) else {
        panic!("expected alignment block")
    };
    environment
        .props
        .insert("external-change".to_owned(), serde_json::json!(true));
    let before_failed_undo = session.document().clone();
    assert!(session.run(Command::Undo).is_err());
    assert_eq!(session.document(), &before_failed_undo);
}
