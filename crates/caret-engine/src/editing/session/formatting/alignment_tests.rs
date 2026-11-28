//! 验证正文行内对齐的选区、插入和历史语义。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::*;
use crate::editing::{Command, Selection};
use caret_doc::{Block, Document, InlineEnvironment, NodeId, Run, TextFlow};
use serde_json::Value;
use std::collections::BTreeMap;

fn text(value: &str) -> ParagraphContent {
    ParagraphContent::Text(TextFlow {
        runs: vec![Run {
            text: value.to_owned(),
            language: None,
            props: BTreeMap::new(),
            extra: BTreeMap::new(),
        }],
        extra: BTreeMap::new(),
    })
}

fn paragraph(value: &str) -> Paragraph {
    let mut paragraph = Paragraph::empty(NodeId::generate());
    paragraph.inlines = vec![text(value)];
    paragraph
}

fn session(paragraph: Paragraph) -> Session {
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(paragraph)];
    Session::new(document).unwrap_or_else(|error| panic!("session setup failed: {error}"))
}

fn select(session: &mut Session, anchor: Pos, focus: Pos) {
    session
        .run(Command::SetSelection(Some(Selection { anchor, focus })))
        .unwrap_or_else(|error| panic!("selection setup failed: {error}"));
}

fn alignment_at(nodes: &[ParagraphContent]) -> Option<BlockAlignment> {
    nodes.iter().find_map(|node| match node {
        FlowContent::Environment(environment)
            if environment.kind == InlineEnvironmentKind::Alignment =>
        {
            environment.alignment()
        }
        FlowContent::Environment(environment) => alignment_at(&environment.children),
        _ => None,
    })
}

fn visible_text(nodes: &[ParagraphContent]) -> String {
    nodes
        .iter()
        .map(|node| match node {
            FlowContent::Text(flow) => flow.runs.iter().map(|run| run.text.as_str()).collect(),
            FlowContent::Environment(environment) => visible_text(&environment.children),
            _ => String::new(),
        })
        .collect()
}

#[test]
fn selected_text_alignment_is_undoable_and_redoable() -> Result<(), EditError> {
    let mut session = session(paragraph("abcd"));
    let start = Pos {
        offset: 1,
        ..session.selection.focus.clone()
    };
    let end = Pos {
        offset: 3,
        ..session.selection.focus.clone()
    };
    select(&mut session, start.clone(), end.clone());

    let effect = session.set_inline_alignment(BlockAlignment::Center)?;
    assert!(effect.document_changed);
    let paragraph = session.paragraph_for(&end)?;
    assert_eq!(visible_text(&paragraph.inlines), "abcd");
    assert_eq!(
        alignment_at(&paragraph.inlines),
        Some(BlockAlignment::Center)
    );

    session.run(Command::Undo)?;
    assert_eq!(visible_text(&session.paragraph_for(&end)?.inlines), "abcd");
    assert_eq!(alignment_at(&session.paragraph_for(&end)?.inlines), None);
    session.run(Command::Redo)?;
    assert_eq!(
        alignment_at(&session.paragraph_for(&end)?.inlines),
        Some(BlockAlignment::Center)
    );
    Ok(())
}

#[test]
fn mod_backspace_removes_the_alignment_region_after_typing() -> Result<(), EditError> {
    let mut session = session(paragraph("label"));
    let end = Pos {
        offset: "label".len(),
        ..session.selection.focus.clone()
    };
    select(&mut session, end.clone(), end);
    session.set_inline_alignment(BlockAlignment::Right)?;
    session.run(Command::TextInput("suffix".into()))?;
    let focus = session.selection.focus.clone();
    assert_eq!(
        alignment_at(&session.paragraph_for(&focus)?.inlines),
        Some(BlockAlignment::Right)
    );
    session.run(Command::EditorKey(crate::editing::EditorKey::ModBackspace))?;
    assert_eq!(
        visible_text(&session.paragraph_for(&focus)?.inlines),
        "labelsuffix"
    );
    assert_eq!(alignment_at(&session.paragraph_for(&focus)?.inlines), None);
    assert_eq!(session.selection.focus, focus);
    session.run(Command::Undo)?;
    assert_eq!(
        alignment_at(&session.paragraph_for(&focus)?.inlines),
        Some(BlockAlignment::Right)
    );
    Ok(())
}

#[test]
fn collapsed_alignment_applies_to_inserted_text_and_undo_restores_pending_style()
-> Result<(), EditError> {
    let mut session = session(paragraph("ab"));
    let caret = Pos {
        offset: 1,
        ..session.selection.focus.clone()
    };
    select(&mut session, caret.clone(), caret);

    session.set_inline_alignment(BlockAlignment::Right)?;
    assert_eq!(
        session.pending_inline_style.alignment,
        Some(BlockAlignment::Right)
    );
    session.run(Command::InsertText("x".to_owned()))?;
    let paragraph = session.paragraph_for(&session.selection.focus)?;
    assert_eq!(visible_text(&paragraph.inlines), "axb");
    assert_eq!(
        alignment_at(&paragraph.inlines),
        Some(BlockAlignment::Right)
    );

    session.run(Command::Undo)?;
    assert_eq!(
        session.pending_inline_style.alignment,
        Some(BlockAlignment::Right)
    );
    session.run(Command::Undo)?;
    assert_eq!(session.pending_inline_style.alignment, None);
    Ok(())
}

#[test]
fn current_alignment_environment_is_updated_in_place() -> Result<(), EditError> {
    let environment_id = NodeId::generate();
    let mut model = paragraph("abc");
    model.inlines = vec![ParagraphContent::Environment(InlineEnvironment {
        id: environment_id.clone(),
        kind: InlineEnvironmentKind::Alignment,
        definition_id: None,
        props: BTreeMap::from([(
            "alignment".to_owned(),
            serde_json::to_value(BlockAlignment::Left).unwrap_or(Value::Null),
        )]),
        children: vec![text("abc")],
        extra: BTreeMap::new(),
    })];
    let mut session = session(model);
    let caret = Pos {
        offset: 1,
        ..session.selection.focus.clone()
    };
    select(&mut session, caret.clone(), caret.clone());

    assert!(session.has_current_inline_alignment());
    session.set_inline_alignment(BlockAlignment::Right)?;
    let paragraph = session.paragraph_for(&caret)?;
    let [ParagraphContent::Environment(environment)] = paragraph.inlines.as_slice() else {
        return Err(EditError::InvalidPosition);
    };
    assert_eq!(environment.id, environment_id);
    assert_eq!(environment.alignment(), Some(BlockAlignment::Right));
    Ok(())
}

#[test]
fn alignment_points_are_rejected_without_mutation() -> Result<(), EditError> {
    let mut session = session(paragraph("abc"));
    let before = session.document().clone();
    assert!(matches!(
        session.set_inline_alignment(BlockAlignment::AlignmentPoints),
        Err(EditError::UnsupportedInlineFormat)
    ));
    assert_eq!(session.document(), &before);
    Ok(())
}
