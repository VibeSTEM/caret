//! 验证编辑会话缓存与修订代际。

use super::*;
use crate::editing::{
    DocumentRangeEndpoint, EditorKey, EnvironmentKind, EnvironmentSource, StructureSelection,
};
use caret_doc::{
    Block, BlockEnvironment, BlockEnvironmentKind, Document, DocumentFontTarget, InlineEnvironment,
    InlineEnvironmentKind, NodeId, Paragraph, ParagraphContent, Run, Table, TableCell, TableRow,
    TextFlow,
};
use std::collections::BTreeMap;
use unicode_segmentation::UnicodeSegmentation;

fn paragraph_text(session: &Session, block_index: usize) -> String {
    let Some(Block::Paragraph(paragraph)) = session.document.body.get(block_index) else {
        panic!("expected paragraph at block index {block_index}");
    };
    TextMap::new(paragraph)
        .unwrap_or_else(|error| panic!("paragraph text map failed: {error}"))
        .text
}

fn text_flow(run: Run) -> ParagraphContent {
    ParagraphContent::Text(TextFlow {
        runs: vec![run],
        extra: Default::default(),
    })
}

#[test]
fn paragraph_locator_rejects_a_stale_path_that_points_to_another_paragraph() {
    let first = Paragraph::empty(NodeId::generate());
    let first_id = first.id.clone();
    let second = Paragraph::empty(NodeId::generate());
    let second_id = second.id.clone();
    let mut session = Session::new(Document {
        body: vec![Block::Paragraph(first), Block::Paragraph(second)],
        ..Document::blank()
    })
    .unwrap_or_else(|error| panic!("session creation failed: {error}"));
    let Some(second_path) = session
        .paragraph_index
        .get(&second_id)
        .map(|location| location.block_path.clone())
    else {
        panic!("second paragraph location exists");
    };
    let Some(first_location) = session.paragraph_index.get_mut(&first_id) else {
        panic!("first paragraph location exists");
    };
    first_location.block_path = second_path;

    let stale = Pos {
        story: StoryId::Body,
        paragraph_id: first_id,
        offset: 0,
        affinity: Affinity::Downstream,
    };
    assert_eq!(
        super::super::paragraph_ops::compare_positions(
            &session.document.body,
            &session.paragraph_index,
            &stale,
            &stale,
        ),
        Err(EditError::InvalidPosition)
    );
    assert!(session.paragraph_for(&session.selection().focus).is_err());
}

#[test]
fn paragraph_locator_rejects_same_id_and_slot_after_parent_environment_changes() {
    let paragraph = Paragraph::empty(NodeId::generate());
    let paragraph_id = paragraph.id.clone();
    let first_environment_id = NodeId::generate();
    let second_environment_id = NodeId::generate();
    let first_environment = Block::Environment(BlockEnvironment {
        id: first_environment_id.clone(),
        kind: BlockEnvironmentKind::Custom,
        definition_id: None,
        props: Default::default(),
        title: None,
        children: vec![Block::Paragraph(paragraph)],
        alignment: None,
        extra: Default::default(),
    });
    let second_environment = Block::Environment(BlockEnvironment {
        id: second_environment_id,
        kind: BlockEnvironmentKind::Custom,
        definition_id: None,
        props: Default::default(),
        title: None,
        children: Vec::new(),
        alignment: None,
        extra: Default::default(),
    });
    let mut session = Session::new(Document {
        body: vec![first_environment, second_environment],
        ..Document::blank()
    })
    .unwrap_or_else(|error| panic!("session creation failed: {error}"));

    let (first_block, rest) = session.document.body.split_at_mut(1);
    let Block::Environment(first) = &mut first_block[0] else {
        panic!("first block should be an environment");
    };
    let Block::Environment(second) = &mut rest[0] else {
        panic!("second block should be an environment");
    };
    let Some(moved_paragraph) = first.children.pop() else {
        panic!("paragraph exists");
    };
    second.children.push(moved_paragraph);
    session.document.body.swap(0, 1);

    let position = Pos {
        story: StoryId::Body,
        paragraph_id,
        offset: 0,
        affinity: Affinity::Downstream,
    };
    assert!(session.paragraph_for(&position).is_err());
}

#[test]
fn dollar_text_enters_inline_math_but_remains_query_text_in_command_line() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("session creation failed: {error}"));

    session
        .run(crate::editing::Command::TextInput("、¥￥".to_owned()))
        .unwrap_or_else(|error| panic!("punctuation insertion failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "、¥￥");

    session
        .run(crate::editing::Command::TextInput("$".to_owned()))
        .unwrap_or_else(|error| panic!("dollar input failed: {error}"));
    assert!(session.math_edit().is_some());
    assert!(matches!(
        session.document().body[0],
        Block::Paragraph(ref paragraph)
            if paragraph.inlines.iter().any(|inline| matches!(inline, ParagraphContent::Math(_)))
    ));

    let mut command_session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("command session creation failed: {error}"));
    command_session
        .run(crate::editing::Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    command_session
        .run(crate::editing::Command::TextInput("$".to_owned()))
        .unwrap_or_else(|error| panic!("command line dollar input failed: {error}"));
    assert_eq!(
        command_session
            .command_line()
            .map(|line| line.query.as_str()),
        Some("$")
    );
}

#[test]
fn current_inline_environment_respects_nested_scope_and_boundary_affinity() {
    let mut document = Document::blank();
    let outer_id = NodeId::generate();
    let inner_id = NodeId::generate();
    let Block::Paragraph(paragraph) = &mut document.body[0] else {
        panic!("blank document should start with a paragraph");
    };
    paragraph.inlines = vec![ParagraphContent::Environment(InlineEnvironment {
        id: outer_id,
        kind: InlineEnvironmentKind::Bold,
        definition_id: None,
        props: BTreeMap::new(),
        children: vec![ParagraphContent::Environment(InlineEnvironment {
            id: inner_id.clone(),
            kind: InlineEnvironmentKind::Italic,
            definition_id: None,
            props: BTreeMap::new(),
            children: vec![text_flow(Run {
                text: "inside".to_owned(),
                language: None,
                props: BTreeMap::new(),
                extra: BTreeMap::new(),
            })],
            extra: BTreeMap::new(),
        })],
        extra: BTreeMap::new(),
    })];
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("session creation failed: {error}"));
    let focus = session.selection().focus.clone();
    let paragraph_id = focus.paragraph_id.clone();

    let inside = session
        .current_inline_environment()
        .unwrap_or_else(|error| panic!("inline environment lookup failed: {error}"))
        .unwrap_or_else(|| panic!("caret should inherit nested inline environments"));

    assert_eq!(inside.environment_id, inner_id);
    assert_eq!(inside.paragraph_id, paragraph_id);
    assert_eq!(inside.start_utf8, 0);
    assert_eq!(inside.end_utf8, "inside".len());

    let outside_start = Pos {
        affinity: Affinity::Upstream,
        ..focus.clone()
    };
    session
        .run(Command::SetSelection(Some(Selection {
            anchor: outside_start.clone(),
            focus: outside_start,
        })))
        .unwrap_or_else(|error| panic!("moving outside the environment failed: {error}"));
    assert!(
        session
            .current_inline_environment()
            .unwrap_or_else(|error| panic!("inline environment lookup failed: {error}"))
            .is_none()
    );
}

#[test]
fn text_map_cache_keeps_both_paragraphs_of_a_cross_paragraph_selection() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("session creation failed: {error}"));
    session
        .run(Command::InsertParagraphBreak)
        .unwrap_or_else(|error| panic!("paragraph split failed: {error}"));
    let Block::Paragraph(first) = &session.document.body[0] else {
        panic!("first block should be a paragraph");
    };
    let Block::Paragraph(second) = &session.document.body[1] else {
        panic!("second block should be a paragraph");
    };
    let first_id = first.id.clone();
    let second_id = second.id.clone();
    let first_position = Pos {
        story: StoryId::Body,
        paragraph_id: first_id.clone(),
        offset: 0,
        affinity: Affinity::Downstream,
    };
    let second_position = Pos {
        paragraph_id: second_id.clone(),
        ..first_position.clone()
    };

    session
        .text_map_for(&first_position)
        .unwrap_or_else(|error| panic!("first text map failed: {error}"));
    session
        .text_map_for(&second_position)
        .unwrap_or_else(|error| panic!("second text map failed: {error}"));
    session
        .text_map_for(&first_position)
        .unwrap_or_else(|error| panic!("cached first text map failed: {error}"));

    assert_eq!(session.text_map_cache.len(), TEXT_MAP_CACHE_CAPACITY);
    assert!(
        session
            .text_map_cache
            .iter()
            .any(|(id, _, _)| id == &first_id)
    );
    assert!(
        session
            .text_map_cache
            .iter()
            .any(|(id, _, _)| id == &second_id)
    );
}

#[test]
fn revision_overflow_rotates_session_identity_before_reusing_generation_zero() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    let old_session_id = session.session_id().clone();
    session.document_generation = u64::MAX;

    let effect = session
        .run(Command::InsertText("new revision".to_owned()))
        .unwrap_or_else(|error| panic!("text insertion failed: {error}"));

    assert!(effect.document_changed);
    assert_eq!(session.document_generation(), 0);
    assert_ne!(session.session_id(), &old_session_id);
    assert_eq!(session.selection().focus.offset, "new revision".len());
}

#[test]
fn caret_snapshot_rejects_another_session_or_document_generation() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    let snapshot = session
        .current_caret_snapshot()
        .unwrap_or_else(|error| panic!("current caret snapshot failed: {error}"));
    assert_eq!(session.validate_caret_snapshot_revision(&snapshot), Ok(()));

    let cloned_session = session.clone();
    assert_eq!(
        cloned_session.validate_caret_snapshot_revision(&snapshot),
        Err(EditError::InvalidPosition)
    );

    session
        .run(Command::InsertText("changed".to_owned()))
        .unwrap_or_else(|error| panic!("text insertion failed: {error}"));
    assert_eq!(
        session.validate_caret_snapshot_revision(&snapshot),
        Err(EditError::InvalidPosition)
    );
}

#[test]
fn caret_snapshot_does_not_fall_back_for_an_invalid_text_position() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session.selection.focus.offset = usize::MAX;
    assert!(session.current_caret_snapshot().is_err());
}

#[test]
fn failed_editor_command_keeps_the_active_command_query() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("sec".to_owned()))
        .unwrap_or_else(|error| panic!("command query failed: {error}"));
    let expected_command_line = session
        .command_line()
        .cloned()
        .unwrap_or_else(|| panic!("command query should remain active"));
    let invalid_position = Pos {
        offset: usize::MAX,
        ..session.selection().focus.clone()
    };

    let result = session.run(Command::SetSelection(Some(Selection {
        anchor: invalid_position.clone(),
        focus: invalid_position,
    })));

    assert!(matches!(result, Err(EditError::InvalidPosition)));
    assert_eq!(session.command_line(), Some(&expected_command_line));
}

#[test]
fn escape_cancels_command_query_without_changing_document_or_structure() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("sec".to_owned()))
        .unwrap_or_else(|error| panic!("command query failed: {error}"));
    let revision = session.document_generation();

    let effect = session
        .run(Command::EditorKey(EditorKey::Escape))
        .unwrap_or_else(|error| panic!("Escape failed: {error}"));

    assert!(session.command_line().is_none());
    assert!(!effect.document_changed);
    assert_eq!(session.document_generation(), revision);
    assert_eq!(paragraph_text(&session, 0), "");
}

#[test]
fn enter_accepts_command_query_while_shift_enter_cannot_edit_behind_it() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("newparagraph".to_owned()))
        .unwrap_or_else(|error| panic!("command query failed: {error}"));
    let revision = session.document_generation();

    let shifted = session
        .run(Command::EditorKey(EditorKey::ShiftEnter))
        .unwrap_or_else(|error| panic!("Shift+Enter dispatch failed: {error}"));
    assert!(!shifted.document_changed);
    assert_eq!(session.document_generation(), revision);
    assert!(session.command_line().is_some());

    let accepted = session
        .run(Command::EditorKey(EditorKey::Enter))
        .unwrap_or_else(|error| panic!("Enter dispatch failed: {error}"));
    assert!(accepted.document_changed);
    assert!(session.command_line().is_none());
    assert_eq!(session.document().body.len(), 2);
}

#[test]
fn escape_cancels_ime_preedit_before_collapsing_an_existing_selection() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertText("hello".to_owned()))
        .unwrap_or_else(|error| panic!("text insertion failed: {error}"));
    let focus = session.selection().focus.clone();
    session
        .run(Command::SetSelection(Some(Selection {
            anchor: Pos {
                offset: 0,
                ..focus.clone()
            },
            focus: focus.clone(),
        })))
        .unwrap_or_else(|error| panic!("selection setup failed: {error}"));
    let selected = session.selection().clone();
    session
        .run(Command::UpdateComposition {
            id: 4,
            preedit: "にほん".to_owned(),
        })
        .unwrap_or_else(|error| panic!("composition update failed: {error}"));

    let effect = session
        .run(Command::EditorKey(EditorKey::Escape))
        .unwrap_or_else(|error| panic!("Escape failed: {error}"));

    assert!(effect.composition_changed);
    assert!(!effect.selection_changed);
    assert!(session.composition().is_none());
    assert_eq!(*session.selection(), selected);
    assert_eq!(paragraph_text(&session, 0), "hello");
}

#[test]
fn editor_delete_keys_leave_document_and_composition_owned_state_unchanged() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    run_ok(&mut session, Command::InsertText("hello".to_owned()));
    run_ok(
        &mut session,
        Command::UpdateComposition {
            id: 8,
            preedit: "にほん".to_owned(),
        },
    );
    let document_before_keys = session.document().clone();
    let composition_before_keys = session.composition().cloned();

    for key in [EditorKey::Backspace, EditorKey::Delete] {
        run_ok(&mut session, Command::EditorKey(key));
        assert_eq!(session.document(), &document_before_keys);
        assert_eq!(session.composition().cloned(), composition_before_keys);
    }
}

#[test]
fn tab_completes_a_filtered_command_without_editing_the_document() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("sec".to_owned()))
        .unwrap_or_else(|error| panic!("command query failed: {error}"));
    let command_line = session
        .command_line()
        .unwrap_or_else(|| panic!("command query should remain active"));
    assert_eq!(
        command_line
            .selected_candidate()
            .map(|candidate| candidate.alias),
        Some(std::borrow::Cow::Borrowed("\\section"))
    );
    let revision = session.document_generation();

    session
        .run(Command::TabCommandLine)
        .unwrap_or_else(|error| panic!("Tab completion failed: {error}"));

    let command_line = session
        .command_line()
        .unwrap_or_else(|| panic!("Tab should keep command mode active"));
    assert_eq!(command_line.query, "section");
    assert_eq!(session.document_generation(), revision);
    assert_eq!(paragraph_text(&session, 0), "");

    session
        .run(Command::TypeCommandLine(" ".to_owned()))
        .unwrap_or_else(|error| panic!("space handling failed: {error}"));
    assert_eq!(
        session
            .command_line()
            .map(|command_line| command_line.query.as_str()),
        Some("section")
    );
}

#[test]
fn command_line_preedit_blocks_tab_and_cancel_reports_composition_change() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .input_method_command_line("ni".to_owned(), String::new(), 0, 0, 2)
        .unwrap_or_else(|error| panic!("command-line preedit failed: {error}"));
    let generation = session.document_generation();

    session
        .run(Command::TabCommandLine)
        .unwrap_or_else(|error| panic!("Tab during preedit should be ignored: {error}"));

    let line = session
        .command_line()
        .unwrap_or_else(|| panic!("preedit should keep command line active"));
    assert_eq!(line.preedit, "ni");
    assert_eq!(line.query, "");
    assert_eq!(session.document_generation(), generation);
    assert_eq!(paragraph_text(&session, 0), "");

    let effect = session
        .run(Command::CancelCommandLine)
        .unwrap_or_else(|error| panic!("command-line cancellation failed: {error}"));
    assert!(effect.composition_changed);
    assert!(session.command_line().is_none());
    assert_eq!(session.document_generation(), generation);
}

#[test]
fn font_picker_cursor_never_stops_inside_a_combining_grapheme() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("font".to_owned()))
        .unwrap_or_else(|error| panic!("font command query failed: {error}"));
    session
        .run_command_line_with_font_families(
            Command::AcceptCommandLine,
            vec!["Avenir Next".to_owned()],
        )
        .unwrap_or_else(|error| panic!("font picker did not open: {error}"));
    session
        .run(Command::TypeCommandLine("\u{301}".to_owned()))
        .unwrap_or_else(|error| panic!("combining mark input failed: {error}"));
    session
        .run(Command::MoveCommandLineCursor(Direction::Backward))
        .unwrap_or_else(|error| panic!("font query cursor move failed: {error}"));
    session
        .run(Command::TypeCommandLine("e".to_owned()))
        .unwrap_or_else(|error| panic!("base character input failed: {error}"));

    let line = session
        .command_line()
        .unwrap_or_else(|| panic!("font picker should remain active"));
    assert_eq!(line.query, "e\u{301}");
    assert_eq!(line.cursor, line.query.len());
    assert!(line.query.is_char_boundary(line.cursor));
    assert!(!line.query[..line.cursor].is_empty());
    assert_eq!(line.query[..line.cursor].graphemes(true).count(), 1);
}

#[test]
fn default_font_picker_navigates_script_and_script_language_targets() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    let font_targets = vec![
        (
            "Latn · Latin".to_owned(),
            DocumentFontTarget::Script("Latn".to_owned()),
        ),
        (
            "Cyrl · Cyrillic".to_owned(),
            DocumentFontTarget::Script("Cyrl".to_owned()),
        ),
    ];
    let fonts = vec!["Avenir Next".to_owned()];
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("defaultfont".to_owned()))
        .unwrap_or_else(|error| panic!("default-font query failed: {error}"));
    session
        .run_command_line_with_font_choices(Command::AcceptCommandLine, fonts.clone(), font_targets)
        .unwrap_or_else(|error| panic!("default-font picker did not open: {error}"));
    assert_eq!(
        session.command_line().map(|line| line.mode),
        Some(crate::editing::CommandLineMode::DefaultFontTarget)
    );
    assert_eq!(
        session.command_line_candidates()[0].command_id,
        "command_line.close_font_picker"
    );

    session
        .run(Command::SelectCommandLineCandidate(2))
        .unwrap_or_else(|error| panic!("Cyrillic script selection failed: {error}"));
    session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("script scope did not open: {error}"));
    assert_eq!(
        session.command_line().map(|line| line.mode),
        Some(crate::editing::CommandLineMode::DefaultFontScope)
    );

    session
        .run(Command::SelectCommandLineCandidate(2))
        .unwrap_or_else(|error| panic!("Script+ selection failed: {error}"));
    session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("language override input did not open: {error}"));
    assert_eq!(
        session.command_line().map(|line| line.mode),
        Some(crate::editing::CommandLineMode::DefaultFontLanguage)
    );
    assert_eq!(
        session.command_line().map(|line| line.prefix()),
        Some("\\defaultfont Cyrl: ".to_owned())
    );

    session
        .run(Command::TypeCommandLine("sr".to_owned()))
        .unwrap_or_else(|error| panic!("language tag input failed: {error}"));
    session
        .run(Command::MoveCommandLineSelection(Direction::Forward))
        .unwrap_or_else(|error| panic!("language target selection failed: {error}"));
    session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("language font list did not open: {error}"));
    assert_eq!(
        session.command_line().map(|line| line.prefix()),
        Some("\\defaultfont Cyrl:sr ".to_owned())
    );

    session
        .run(Command::TypeCommandLine("Avenir".to_owned()))
        .unwrap_or_else(|error| panic!("family query failed: {error}"));
    session
        .run(Command::MoveCommandLineSelection(Direction::Forward))
        .unwrap_or_else(|error| panic!("family selection failed: {error}"));
    session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("language font preference failed: {error}"));

    assert_eq!(
        session
            .document()
            .global_settings
            .language_script_font_families["Cyrl"]["sr"],
        "Avenir Next"
    );
    assert_eq!(
        session.command_line().map(|line| line.mode),
        Some(crate::editing::CommandLineMode::DefaultFontTarget)
    );
}

#[test]
fn font_command_opens_unicode_family_picker_and_applies_selected_family() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("font".to_owned()))
        .unwrap_or_else(|error| panic!("font command query failed: {error}"));

    session
        .run_command_line_with_font_families(
            Command::TabCommandLine,
            vec!["Avenir Next".to_owned(), "思源 宋体".to_owned()],
        )
        .unwrap_or_else(|error| panic!("font command alias completion failed: {error}"));
    assert_eq!(
        session.command_line().map(|line| line.mode),
        Some(crate::editing::CommandLineMode::Command)
    );

    session
        .run_command_line_with_font_families(
            Command::AcceptCommandLine,
            vec!["Avenir Next".to_owned(), "思源 宋体".to_owned()],
        )
        .unwrap_or_else(|error| panic!("font picker did not open: {error}"));
    let command_line = session
        .command_line()
        .unwrap_or_else(|| panic!("font picker should stay active"));
    assert_eq!(
        command_line.mode,
        crate::editing::CommandLineMode::FontFamily
    );
    assert_eq!(command_line.prefix(), "\\font ");

    session
        .run(Command::TypeCommandLine("\\".to_owned()))
        .unwrap_or_else(|error| panic!("font picker slash input failed: {error}"));
    assert_eq!(
        session.command_line().map(|line| line.query.as_str()),
        Some("\\")
    );
    session
        .run(Command::BackspaceCommandLine)
        .unwrap_or_else(|error| panic!("font picker slash removal failed: {error}"));

    session
        .input_method_command_line("拼音".to_owned(), String::new(), 0, 0, 1)
        .unwrap_or_else(|error| panic!("font picker preedit failed: {error}"));
    assert_eq!(
        session.command_line().map(|line| line.preedit.as_str()),
        Some("拼音")
    );
    session
        .input_method_command_line(String::new(), "思源 宋体".to_owned(), 0, 0, 0)
        .unwrap_or_else(|error| panic!("font picker IME commit failed: {error}"));
    assert_eq!(
        session.command_line().map(|line| line.query.as_str()),
        Some("思源 宋体")
    );

    let candidate = session
        .command_line_candidates()
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("matching family should be suggested"));
    assert_eq!(candidate.command_id, "text.format.font_family");
    assert_eq!(candidate.value.as_deref(), Some("思源 宋体"));

    session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("font family command failed: {error}"));
    assert!(session.command_line().is_none());
    session
        .run(Command::InsertText("字".to_owned()))
        .unwrap_or_else(|error| panic!("font-styled input failed: {error}"));
    let paragraph = session
        .paragraph_for(&session.selection.focus)
        .unwrap_or_else(|error| panic!("paragraph lookup failed: {error}"));
    let Some(ParagraphContent::Environment(environment)) = paragraph.inlines.first() else {
        panic!("font command should create a Font environment");
    };
    assert_eq!(environment.kind, InlineEnvironmentKind::Font);
}

#[test]
fn literal_slash_at_empty_query_does_not_open_highlighted_font_picker() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    let font_candidate_index = session
        .command_line_candidates()
        .iter()
        .position(|candidate| candidate.command_id == "text.format.font")
        .unwrap_or_else(|| panic!("font command candidate is missing"));
    session
        .run(Command::SelectCommandLineCandidate(font_candidate_index))
        .unwrap_or_else(|error| panic!("font candidate selection failed: {error}"));

    session
        .run_command_line_with_font_families(
            Command::TypeCommandLine("\\".to_owned()),
            vec!["Avenir Next".to_owned()],
        )
        .unwrap_or_else(|error| panic!("literal slash input failed: {error}"));

    assert!(session.command_line().is_none());
    assert_eq!(paragraph_text(&session, 0), "\\");
}

#[test]
fn font_picker_ime_replacement_replaces_the_requested_query_range() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run_command_line_with_font_families(
            Command::BeginCommandLine,
            vec!["Avenir Next".to_owned()],
        )
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("font".to_owned()))
        .unwrap_or_else(|error| panic!("font command query failed: {error}"));
    session
        .run_command_line_with_font_families(
            Command::AcceptCommandLine,
            vec!["Avenir Next".to_owned()],
        )
        .unwrap_or_else(|error| panic!("font picker did not open: {error}"));
    session
        .run(Command::TypeCommandLine("ABCD".to_owned()))
        .unwrap_or_else(|error| panic!("font picker query failed: {error}"));
    session
        .run(Command::MoveCommandLineCursor(Direction::Backward))
        .unwrap_or_else(|error| panic!("font picker cursor move failed: {error}"));
    session
        .input_method_command_line(String::new(), "界".to_owned(), -1, 1, 0)
        .unwrap_or_else(|error| panic!("font picker replacement failed: {error}"));

    assert_eq!(
        session.command_line().map(|line| line.query.as_str()),
        Some("AB界D")
    );
}

#[test]
fn unavailable_candidates_are_hidden_until_prefix_matches_and_cannot_execute() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    let empty_candidates = session
        .command_line()
        .unwrap_or_else(|| panic!("command line should remain active"))
        .candidates();
    assert!(empty_candidates.iter().all(|candidate| candidate.available));
    assert!(
        !empty_candidates
            .iter()
            .any(|candidate| candidate.alias == "\\chapter")
    );

    session
        .run(Command::TypeCommandLine("chapter".to_owned()))
        .unwrap_or_else(|error| panic!("command query failed: {error}"));
    let command_line = session
        .command_line()
        .unwrap_or_else(|| panic!("command query should remain active"));
    let candidate = command_line
        .selected_candidate()
        .unwrap_or_else(|| panic!("matching unavailable candidate should be visible"));
    assert_eq!(candidate.alias, "\\chapter");
    assert!(!candidate.available);
    let generation = session.document_generation();

    session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("disabled command should be safely ignored: {error}"));

    assert!(session.command_line().is_some());
    assert_eq!(session.document_generation(), generation);
    assert_eq!(paragraph_text(&session, 0), "");
}

#[test]
fn math_commands_insert_supported_carriers_and_enter_their_edit_focus() {
    for (query, alias) in [
        ("math", "\\math"),
        ("equation", "\\equation"),
        ("align", "\\align"),
    ] {
        let mut session = Session::new(Document::blank())
            .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
        session
            .run(Command::BeginCommandLine)
            .unwrap_or_else(|error| panic!("command line did not start: {error}"));
        session
            .run(Command::TypeCommandLine(query.to_owned()))
            .unwrap_or_else(|error| panic!("command query failed: {error}"));
        let candidate = session
            .command_line()
            .and_then(|line| line.selected_candidate())
            .unwrap_or_else(|| panic!("{alias} candidate should remain discoverable"));
        assert_eq!(candidate.alias, alias);
        assert!(candidate.available);

        let generation = session.document_generation();
        session
            .run(Command::AcceptCommandLine)
            .unwrap_or_else(|error| panic!("supported math command should execute: {error}"));
        assert!(session.command_line().is_none());
        assert_eq!(session.document_generation(), generation + 1);
        match query {
            "math" => assert!(matches!(
                session.math_edit().map(|edit| &edit.target),
                Some(MathEditTarget::Inline { .. })
            )),
            "equation" => assert!(matches!(
                session.math_edit().map(|edit| &edit.target),
                Some(MathEditTarget::Block { align: false, .. })
            )),
            "align" => assert!(matches!(
                session.math_edit().map(|edit| &edit.target),
                Some(MathEditTarget::Block { align: true, .. })
            )),
            _ => unreachable!(),
        }
    }
}

#[test]
fn math_insertion_candidates_are_disabled_for_selection_and_math_mode() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertText("selected".to_owned()))
        .unwrap_or_else(|error| panic!("fixture text should insert: {error}"));
    let mut anchor = session.selection().focus.clone();
    anchor.offset = 0;
    let mut focus = anchor.clone();
    focus.offset = "selected".len();
    session
        .run(Command::SetSelection(Some(Selection { anchor, focus })))
        .unwrap_or_else(|error| panic!("fixture selection should be valid: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("math".to_owned()))
        .unwrap_or_else(|error| panic!("math query should type: {error}"));
    assert!(
        !session
            .command_line_candidates()
            .into_iter()
            .find(|candidate| candidate.alias == "\\math")
            .unwrap_or_else(|| panic!("math candidate should be discoverable"))
            .available
    );
    session
        .run(Command::CancelCommandLine)
        .unwrap_or_else(|error| panic!("command line should close: {error}"));

    session
        .run(Command::SetSelection(None))
        .unwrap_or_else(|error| panic!("selection should collapse: {error}"));
    session
        .run(Command::InsertInlineMath(String::new()))
        .unwrap_or_else(|error| panic!("inline math fixture should insert: {error}"));
    session
        .run(Command::EnterMath(Direction::Backward))
        .unwrap_or_else(|error| panic!("math focus should enter: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("math command line should start: {error}"));
    session
        .run(Command::TypeCommandLine("equation".to_owned()))
        .unwrap_or_else(|error| panic!("equation query should type: {error}"));
    let generation = session.document_generation();
    let document = session.document().clone();
    assert!(
        session
            .command_line_candidates()
            .into_iter()
            .all(|candidate| candidate.alias != "\\equation")
    );
    session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("unlisted display command should be ignored: {error}"));
    assert_eq!(session.document_generation(), generation);
    assert_eq!(session.document(), &document);
}

#[test]
fn inline_math_candidate_is_disabled_when_atomic_insertion_would_reject_metadata() {
    for metadata_kind in ["flow", "run"] {
        let mut document = Document::blank();
        let Some(Block::Paragraph(paragraph)) = document.body.first_mut() else {
            panic!("blank document should start with a paragraph");
        };
        let mut run = Run {
            text: "abc".to_owned(),
            language: None,
            props: BTreeMap::new(),
            extra: BTreeMap::new(),
        };
        if metadata_kind == "run" {
            run.extra
                .insert("futureRunValue".to_owned(), serde_json::json!(1));
        }
        let mut flow = match text_flow(run) {
            ParagraphContent::Text(flow) => flow,
            _ => unreachable!(),
        };
        if metadata_kind == "flow" {
            flow.extra
                .insert("futureRunBoundaries".to_owned(), serde_json::json!([1]));
        }
        paragraph.inlines = vec![ParagraphContent::Text(flow)];
        let mut session = Session::new(document)
            .unwrap_or_else(|error| panic!("metadata fixture rejected: {error}"));
        let caret = Pos {
            offset: 1,
            ..session.selection().focus.clone()
        };
        session
            .run(Command::SetSelection(Some(Selection {
                anchor: caret.clone(),
                focus: caret,
            })))
            .unwrap_or_else(|error| panic!("caret setup failed: {error}"));
        session
            .run(Command::BeginCommandLine)
            .unwrap_or_else(|error| panic!("command line did not start: {error}"));
        session
            .run(Command::TypeCommandLine("math".to_owned()))
            .unwrap_or_else(|error| panic!("math query failed: {error}"));

        let candidate = session
            .command_line_candidates()
            .into_iter()
            .find(|candidate| candidate.alias == "\\math")
            .unwrap_or_else(|| panic!("math candidate should remain discoverable"));
        assert!(
            !candidate.available,
            "{metadata_kind} metadata blocks insertion"
        );
        let document_before = session.document().clone();
        let selection_before = session.selection().clone();
        let generation_before = session.document_generation();
        let edit_before = session.math_edit().cloned();
        session
            .run(Command::AcceptCommandLine)
            .unwrap_or_else(|error| panic!("disabled candidate should be a no-op: {error}"));
        assert_eq!(session.document(), &document_before);
        assert_eq!(session.selection(), &selection_before);
        assert_eq!(session.document_generation(), generation_before);
        assert_eq!(session.math_edit(), edit_before.as_ref());
        assert!(session.command_line().is_some());

        session
            .run(Command::CancelCommandLine)
            .unwrap_or_else(|error| panic!("command line should close: {error}"));
        assert!(matches!(
            session.run(Command::InsertInlineMath(String::new())),
            Err(EditError::UnsupportedOpaqueContent)
        ));
        assert_eq!(session.document(), &document_before);
        assert_eq!(session.selection(), &selection_before);
        assert_eq!(session.document_generation(), generation_before);
        assert_eq!(session.math_edit(), edit_before.as_ref());
    }
}

#[test]
fn inline_math_candidate_remains_available_in_section_titles() {
    let mut document = Document::blank();
    let environment_id = NodeId::generate();
    let title_id = NodeId::generate();
    document.body = vec![Block::Environment(BlockEnvironment {
        id: environment_id.clone(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        title: Some(Paragraph::empty(title_id.clone())),
        children: vec![Block::Paragraph(Paragraph::empty(NodeId::generate()))],
        alignment: None,
        extra: BTreeMap::new(),
    })];
    let mut session = Session::new(document)
        .unwrap_or_else(|error| panic!("section title document rejected: {error}"));
    let position = Pos {
        story: StoryId::EnvironmentTitle(environment_id.clone()),
        paragraph_id: title_id,
        offset: 0,
        affinity: Affinity::Downstream,
    };
    session
        .run(Command::SetSelection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        })))
        .unwrap_or_else(|error| panic!("section title caret rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("math".to_owned()))
        .unwrap_or_else(|error| panic!("math query failed: {error}"));

    let candidate = session
        .command_line_candidates()
        .into_iter()
        .find(|candidate| candidate.alias == "\\math")
        .unwrap_or_else(|| panic!("math candidate should remain discoverable"));
    assert!(candidate.available);
    let generation = session.document_generation();
    session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("math insertion in section title failed: {error}"));

    assert_eq!(session.document_generation(), generation + 1);
    assert!(matches!(
        session.math_edit().map(|edit| &edit.target),
        Some(MathEditTarget::Inline { .. })
    ));
    assert_eq!(
        session.selection().focus.story,
        StoryId::EnvironmentTitle(environment_id)
    );
}

#[test]
fn display_math_candidates_are_disabled_when_paragraph_split_is_unsafe() {
    for (query, command_id) in [("equation", "insert.equation"), ("align", "insert.align")] {
        let mut document = Document::blank();
        let Some(Block::Paragraph(paragraph)) = document.body.first_mut() else {
            panic!("blank document should start with a paragraph");
        };
        paragraph.inlines = vec![text_flow(Run {
            text: "keep".to_owned(),
            language: None,
            props: BTreeMap::new(),
            extra: BTreeMap::new(),
        })];
        paragraph.extra.insert(
            "futureParagraphField".to_owned(),
            serde_json::json!({"v": 1}),
        );
        let mut session = Session::new(document).unwrap_or_else(|error| {
            panic!("document with unknown optional data should open: {error}")
        });
        session
            .run(Command::BeginCommandLine)
            .unwrap_or_else(|error| panic!("command line did not start: {error}"));
        session
            .run(Command::TypeCommandLine(query.to_owned()))
            .unwrap_or_else(|error| panic!("command query failed: {error}"));

        let candidates = session.command_line_candidates();
        assert!(
            candidates
                .iter()
                .any(|candidate| candidate.command_id == command_id && !candidate.available),
            "{command_id} must be visible but unavailable when insertion would reject the paragraph"
        );
        let generation = session.document_generation();
        let focus = session.selection().focus.clone();
        session
            .run(Command::AcceptCommandLine)
            .unwrap_or_else(|error| panic!("unavailable command should be ignored: {error}"));

        assert!(session.command_line().is_some());
        assert!(session.math_edit().is_none());
        assert_eq!(session.document_generation(), generation);
        assert_eq!(session.selection().focus, focus);
        assert_eq!(paragraph_text(&session, 0), "keep");
    }
}

#[test]
fn custom_environment_is_not_registered_as_a_user_command_candidate() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank document rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    assert!(
        session
            .command_line_candidates()
            .iter()
            .all(|candidate| candidate.alias != "\\environment")
    );
    session
        .run(Command::TypeCommandLine("env".to_owned()))
        .unwrap_or_else(|error| panic!("command prefix failed: {error}"));
    assert!(
        session
            .command_line_candidates()
            .iter()
            .all(|candidate| candidate.alias != "\\environment")
    );
}

#[test]
fn environment_creation_candidates_are_disabled_in_section_titles() {
    let mut document = Document::blank();
    let title = Paragraph::empty(NodeId::generate());
    let title_id = title.id.clone();
    let section = BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        title: Some(title),
        children: vec![Block::Paragraph(Paragraph::empty(NodeId::generate()))],
        alignment: None,
        extra: BTreeMap::new(),
    };
    document.body = vec![Block::Environment(section)];
    let mut session = Session::new(document)
        .unwrap_or_else(|error| panic!("valid section document rejected: {error}"));
    assert_eq!(session.selection().focus.paragraph_id, title_id);

    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("sec".to_owned()))
        .unwrap_or_else(|error| panic!("command prefix failed: {error}"));

    let candidate = session
        .command_line_candidates()
        .into_iter()
        .find(|candidate| candidate.alias == "\\section")
        .unwrap_or_else(|| panic!("section command is missing from prefix results"));
    assert!(!candidate.available);
    let document_generation = session.document_generation();
    session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("disabled command acceptance failed: {error}"));
    assert!(session.command_line().is_some());
    assert_eq!(session.document_generation(), document_generation);
}

#[test]
fn accepting_the_newline_command_inserts_a_soft_break_and_closes_the_query() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertText("hello".to_owned()))
        .unwrap_or_else(|error| panic!("text insertion failed: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("new".to_owned()))
        .unwrap_or_else(|error| panic!("command query failed: {error}"));
    session
        .run(Command::SelectCommandLineCandidate(1))
        .unwrap_or_else(|error| panic!("newline candidate selection failed: {error}"));

    let effect = session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("newline command failed: {error}"));

    assert!(effect.document_changed);
    assert_eq!(paragraph_text(&session, 0), "hello\n");
    assert!(session.command_line().is_none());

    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("undoing the newline command failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "hello");

    session
        .run(Command::Redo)
        .unwrap_or_else(|error| panic!("redoing the newline command failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "hello\n");
}

#[test]
fn accepting_newparagraph_command_creates_a_paragraph_and_is_one_undo_step() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertText("hello".to_owned()))
        .unwrap_or_else(|error| panic!("text insertion failed: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("newparagraph".to_owned()))
        .unwrap_or_else(|error| panic!("command query failed: {error}"));
    session
        .run(Command::SelectCommandLineCandidate(0))
        .unwrap_or_else(|error| panic!("new paragraph candidate selection failed: {error}"));

    let effect = session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("new paragraph command failed: {error}"));

    assert!(effect.document_changed);
    assert_eq!(paragraph_text(&session, 0), "hello");
    assert_eq!(paragraph_text(&session, 1), "");
    assert!(session.command_line().is_none());

    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("undoing new paragraph failed: {error}"));
    assert_eq!(session.document().body.len(), 1);
    assert_eq!(paragraph_text(&session, 0), "hello");

    session
        .run(Command::Redo)
        .unwrap_or_else(|error| panic!("redoing new paragraph failed: {error}"));
    assert_eq!(paragraph_text(&session, 1), "");
}

#[test]
fn first_line_indent_command_is_available_anywhere_and_is_undoable() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertText("hello".to_owned()))
        .unwrap_or_else(|error| panic!("text insertion failed: {error}"));
    let text_before = paragraph_text(&session, 0);
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    session
        .run(Command::TypeCommandLine("firstlineindent".to_owned()))
        .unwrap_or_else(|error| panic!("command query failed: {error}"));
    assert!(
        session
            .command_line_candidates()
            .iter()
            .any(|candidate| { candidate.alias == "\\firstlineindent" && candidate.available })
    );
    let applied = session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("first-line indent command failed: {error}"));

    assert!(applied.document_changed);
    assert_eq!(paragraph_text(&session, 0), text_before);
    let Block::Paragraph(paragraph) = &session.document.body[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(
        paragraph
            .layout
            .as_ref()
            .and_then(|layout| layout.first_line_indent_chars),
        Some(2)
    );

    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("undo failed: {error}"));
    let Block::Paragraph(paragraph) = &session.document.body[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(paragraph.layout, None);
    session
        .run(Command::Redo)
        .unwrap_or_else(|error| panic!("redo failed: {error}"));
    let Block::Paragraph(paragraph) = &session.document.body[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(
        paragraph
            .layout
            .as_ref()
            .and_then(|layout| layout.first_line_indent_chars),
        Some(2)
    );
}

#[test]
fn tab_inserts_two_character_width_spaces_at_the_current_caret_position() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertText("abcd".to_owned()))
        .unwrap_or_else(|error| panic!("text insertion failed: {error}"));
    session
        .run(Command::MoveCaret(Direction::Backward))
        .unwrap_or_else(|error| panic!("first caret move failed: {error}"));
    session
        .run(Command::MoveCaret(Direction::Backward))
        .unwrap_or_else(|error| panic!("second caret move failed: {error}"));
    let effect = session
        .run(Command::EditorKey(EditorKey::Tab))
        .unwrap_or_else(|error| panic!("Tab insertion failed: {error}"));
    assert!(effect.document_changed);
    assert_eq!(paragraph_text(&session, 0), "ab\u{2003}\u{2003}cd");
}

#[test]
fn width_commands_insert_spaces_with_their_named_widths() {
    for (query, expected_text) in [
        ("singlecharspace", "\u{2003}"),
        ("doublecharspace", "\u{2003}\u{2003}"),
    ] {
        let mut session = Session::new(Document::blank())
            .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
        session
            .run(Command::BeginCommandLine)
            .unwrap_or_else(|error| panic!("command line did not start: {error}"));
        session
            .run(Command::TypeCommandLine(query.to_owned()))
            .unwrap_or_else(|error| panic!("space command query failed: {error}"));
        let candidate = session
            .command_line_candidates()
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("\\{query} candidate missing"));
        assert!(candidate.available);
        session
            .run(Command::AcceptCommandLine)
            .unwrap_or_else(|error| panic!("{query} command failed: {error}"));
        assert_eq!(paragraph_text(&session, 0), expected_text);
    }
}

#[test]
fn multiline_paste_rebuilds_structure_navigation_for_created_paragraphs() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));

    session
        .run(Command::PasteText("first\nsecond".to_owned()))
        .unwrap_or_else(|error| panic!("multiline paste failed: {error}"));

    let Block::Paragraph(first) = &session.document.body[0] else {
        panic!("first pasted block should be a paragraph");
    };
    let Block::Paragraph(second) = &session.document.body[1] else {
        panic!("second pasted block should be a paragraph");
    };
    let first_id = first.id.clone();
    let second_id = second.id.clone();
    assert_eq!(
        session.structure_index().navigation_paragraphs(),
        &[first_id.clone(), second_id]
    );

    session
        .run(Command::MoveStructure(Direction::Backward))
        .unwrap_or_else(|error| panic!("structure navigation after paste failed: {error}"));
    assert_eq!(session.selection().focus.paragraph_id, first_id);
}

#[test]
fn structure_navigation_ends_the_current_deletion_undo_group() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertParagraphBreak)
        .unwrap_or_else(|error| panic!("paragraph split failed: {error}"));
    session
        .run(Command::InsertText("ab".to_owned()))
        .unwrap_or_else(|error| panic!("text insertion failed: {error}"));
    let Block::Paragraph(second) = &session.document.body[1] else {
        panic!("second block should be a paragraph");
    };
    session
        .run(Command::SetSelection(Some(Selection {
            anchor: Pos {
                paragraph_id: second.id.clone(),
                offset: 0,
                ..session.selection().focus.clone()
            },
            focus: Pos {
                paragraph_id: second.id.clone(),
                offset: 0,
                ..session.selection().focus.clone()
            },
        })))
        .unwrap_or_else(|error| {
            panic!("moving the caret to the second paragraph start failed: {error}")
        });
    session
        .run(Command::Delete(Direction::Forward))
        .unwrap_or_else(|error| panic!("first forward deletion failed: {error}"));
    session
        .run(Command::MoveStructure(Direction::Backward))
        .unwrap_or_else(|error| panic!("moving to the previous paragraph failed: {error}"));
    session
        .run(Command::MoveStructure(Direction::Forward))
        .unwrap_or_else(|error| panic!("moving to the next paragraph failed: {error}"));
    session
        .run(Command::Delete(Direction::Forward))
        .unwrap_or_else(|error| panic!("second forward deletion failed: {error}"));

    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("undoing the second deletion failed: {error}"));

    assert_eq!(paragraph_text(&session, 1), "b");
}

#[test]
fn empty_command_tab_inserts_a_literal_prefix() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));
    let revision = session.document_generation();

    session
        .run(Command::TabCommandLine)
        .unwrap_or_else(|error| panic!("empty-query Tab failed: {error}"));

    assert_eq!(paragraph_text(&session, 0), "\\");
    assert!(session.command_line().is_none());
    assert_eq!(session.document_generation(), revision + 1);
}

#[test]
fn repeating_the_command_prefix_with_an_empty_query_inserts_a_literal_prefix() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line did not start: {error}"));

    session
        .run(Command::TypeCommandLine("\\".to_owned()))
        .unwrap_or_else(|error| panic!("repeated command prefix failed: {error}"));

    assert_eq!(paragraph_text(&session, 0), "\\");
    assert!(session.command_line().is_none());
}

#[test]
fn command_line_does_not_start_during_input_composition() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::UpdateComposition {
            id: 1,
            preedit: "にほん".to_owned(),
        })
        .unwrap_or_else(|error| panic!("composition update failed: {error}"));

    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("begin command during composition failed: {error}"));

    assert!(session.command_line().is_none());
    assert_eq!(
        session
            .composition()
            .map(|composition| composition.preedit.as_str()),
        Some("にほん")
    );
    assert_eq!(paragraph_text(&session, 0), "");
}

#[test]
fn undo_and_redo_restore_typed_text_and_selection() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertText("hello".to_owned()))
        .unwrap_or_else(|error| panic!("text insertion failed: {error}"));
    session
        .run(Command::InsertText(" world".to_owned()))
        .unwrap_or_else(|error| panic!("second insertion failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "hello world");

    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("undo failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "");
    assert_eq!(session.selection().focus.offset, 0);

    session
        .run(Command::Redo)
        .unwrap_or_else(|error| panic!("redo failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "hello world");
    assert_eq!(session.selection().focus.offset, "hello world".len());
}

#[test]
fn coalesced_typing_counts_retained_history_memory_instead_of_temporary_snapshots() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    for _ in 0..1_000 {
        session
            .run(Command::InsertText("x".to_owned()))
            .unwrap_or_else(|error| panic!("text insertion failed: {error}"));
    }
    assert!(session.history_estimated_bytes < history::history_memory_limit());

    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("coalesced typing undo failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "");
}

#[test]
fn undoing_a_paragraph_split_restores_the_original_paragraph_id_and_text() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertText("alpha beta".to_owned()))
        .unwrap_or_else(|error| panic!("text insertion failed: {error}"));
    let original_id = session.selection().focus.paragraph_id.clone();
    session
        .run(Command::SetSelection(Some(Selection {
            anchor: Pos {
                offset: 5,
                ..session.selection().focus.clone()
            },
            focus: Pos {
                offset: 5,
                ..session.selection().focus.clone()
            },
        })))
        .unwrap_or_else(|error| panic!("selection failed: {error}"));
    session
        .run(Command::InsertParagraphBreak)
        .unwrap_or_else(|error| panic!("paragraph split failed: {error}"));
    assert_eq!(session.document.body.len(), 2);

    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("split undo failed: {error}"));
    assert_eq!(session.document.body.len(), 1);
    assert_eq!(paragraph_text(&session, 0), "alpha beta");
    assert_eq!(session.selection().focus.paragraph_id, original_id);

    session
        .run(Command::Redo)
        .unwrap_or_else(|error| panic!("split redo failed: {error}"));
    assert_eq!(session.document.body.len(), 2);
    assert_eq!(paragraph_text(&session, 0), "alpha");
    assert_eq!(paragraph_text(&session, 1), " beta");
}

#[test]
fn editing_after_undo_keeps_the_old_redo_branch() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertText("first".to_owned()))
        .unwrap_or_else(|error| panic!("first insertion failed: {error}"));
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("undo failed: {error}"));
    session
        .run(Command::InsertText("second".to_owned()))
        .unwrap_or_else(|error| panic!("branch insertion failed: {error}"));

    assert_eq!(paragraph_text(&session, 0), "second");
    assert!(session.edit_history.branches().count() > 0);
}

#[test]
fn undo_then_new_typing_does_not_merge_into_the_old_branch_ancestor() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertText("a".to_owned()))
        .unwrap_or_else(|error| panic!("first insertion failed: {error}"));
    session
        .run(Command::Delete(Direction::Backward))
        .unwrap_or_else(|error| panic!("deletion failed: {error}"));
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("deletion undo failed: {error}"));
    session
        .run(Command::InsertText("b".to_owned()))
        .unwrap_or_else(|error| panic!("branch insertion failed: {error}"));

    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("branch insertion undo failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "a");
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("ancestor insertion undo failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "");
    assert!(session.edit_history.branches().count() > 0);
}

#[test]
fn ime_replacement_is_one_undoable_transaction_that_restores_replaced_text() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertText("hello".to_owned()))
        .unwrap_or_else(|error| panic!("initial insertion failed: {error}"));
    let position = session.selection().focus.clone();
    session
        .run(Command::SetSelection(Some(Selection {
            anchor: Pos {
                offset: 1,
                ..position.clone()
            },
            focus: Pos {
                offset: 4,
                ..position
            },
        })))
        .unwrap_or_else(|error| panic!("selection failed: {error}"));

    session
        .commit_composition_replacement(None, 10, 11, 0, 0, "i")
        .unwrap_or_else(|error| panic!("IME replacement failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "hio");

    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("IME replacement undo failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "hello");

    session
        .run(Command::Redo)
        .unwrap_or_else(|error| panic!("IME replacement redo failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "hio");
}

#[test]
fn undo_restores_a_cross_paragraph_deletion_and_original_paragraph_ids() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::InsertText("alpha".to_owned()))
        .unwrap_or_else(|error| panic!("first insertion failed: {error}"));
    session
        .run(Command::InsertParagraphBreak)
        .unwrap_or_else(|error| panic!("paragraph split failed: {error}"));
    session
        .run(Command::InsertText("gamma".to_owned()))
        .unwrap_or_else(|error| panic!("second insertion failed: {error}"));
    let first_id = match &session.document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => panic!("first block should be a paragraph"),
    };
    let second_id = match &session.document.body[1] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => panic!("second block should be a paragraph"),
    };
    session
        .run(Command::SetSelection(Some(Selection {
            anchor: Pos {
                paragraph_id: first_id.clone(),
                offset: 2,
                ..session.selection().focus.clone()
            },
            focus: Pos {
                paragraph_id: second_id.clone(),
                offset: 3,
                ..session.selection().focus.clone()
            },
        })))
        .unwrap_or_else(|error| panic!("cross-paragraph selection failed: {error}"));
    session
        .run(Command::Delete(Direction::Backward))
        .unwrap_or_else(|error| panic!("cross-paragraph delete failed: {error}"));

    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("cross-paragraph undo failed: {error}"));
    assert_eq!(session.document.body.len(), 2);
    assert_eq!(paragraph_text(&session, 0), "alpha");
    assert_eq!(paragraph_text(&session, 1), "gamma");
    assert!(matches!(&session.document.body[0], Block::Paragraph(p) if p.id == first_id));
    assert!(matches!(&session.document.body[1], Block::Paragraph(p) if p.id == second_id));
}

#[test]
fn undo_is_rejected_while_input_composition_is_active() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session rejected: {error}"));
    session
        .run(Command::UpdateComposition {
            id: 1,
            preedit: "にほん".to_owned(),
        })
        .unwrap_or_else(|error| panic!("composition update failed: {error}"));
    assert_eq!(
        session.run(Command::Undo),
        Err(EditError::CompositionPending)
    );
    assert_eq!(paragraph_text(&session, 0), "");
}

fn run_ok(session: &mut Session, command: Command) {
    session
        .run(command.clone())
        .unwrap_or_else(|error| panic!("{command:?} failed: {error}"));
}

fn first_paragraph_math_count(session: &Session) -> usize {
    let Some(Block::Paragraph(paragraph)) = session.document.body.first() else {
        panic!("first block should be a paragraph");
    };
    paragraph
        .inlines
        .iter()
        .filter(|node| matches!(node, ParagraphContent::Math(_)))
        .count()
}

fn session_with_inline_math(source: &str) -> Session {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("session creation failed: {error}"));
    run_ok(&mut session, Command::InsertInlineMath(source.to_owned()));
    run_ok(&mut session, Command::EnterMath(Direction::Backward));
    session
}

#[test]
fn paragraph_position_order_crosses_inline_math_object_span() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("session creation failed: {error}"));
    run_ok(&mut session, Command::InsertText("a".to_owned()));
    run_ok(&mut session, Command::InsertInlineMath("x".to_owned()));
    run_ok(&mut session, Command::EnterMath(Direction::Backward));
    run_ok(&mut session, Command::EditorKey(EditorKey::Escape));
    run_ok(&mut session, Command::InsertText("b".to_owned()));

    let Some(Block::Paragraph(paragraph)) = session.document.body.first() else {
        panic!("first block should be a paragraph");
    };
    let map = TextMap::new(paragraph)
        .unwrap_or_else(|error| panic!("text map construction failed: {error}"));
    assert_eq!(
        map.text,
        format!("a{}b", super::super::text_map::OBJECT_REPLACEMENT)
    );
    let before_math = Pos {
        story: StoryId::Body,
        paragraph_id: paragraph.id.clone(),
        offset: 1,
        affinity: Affinity::Downstream,
    };
    let after_math = Pos {
        offset: 1 + super::super::text_map::OBJECT_REPLACEMENT.len_utf8(),
        ..before_math.clone()
    };
    assert!(
        super::super::paragraph_ops::compare_positions(
            &session.document.body,
            &session.paragraph_index,
            &before_math,
            &after_math,
        )
        .unwrap_or_else(|error| panic!("paragraph positions should compare: {error}"))
        .is_lt()
    );
}

#[test]
fn paragraph_position_order_places_environment_title_before_nested_children() {
    let environment_id = NodeId::generate();
    let mut title = Paragraph::empty(NodeId::generate());
    title.inlines.push(text_flow(Run {
        text: "title".to_owned(),
        language: None,
        props: Default::default(),
        extra: Default::default(),
    }));
    let title_id = title.id.clone();
    let mut child = Paragraph::empty(NodeId::generate());
    child.inlines.push(text_flow(Run {
        text: "child".to_owned(),
        language: None,
        props: Default::default(),
        extra: Default::default(),
    }));
    let child_id = child.id.clone();
    let mut document = Document::blank();
    document.body = vec![Block::Environment(BlockEnvironment {
        id: environment_id.clone(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: Default::default(),
        title: Some(title),
        children: vec![Block::Paragraph(child)],
        alignment: None,
        extra: Default::default(),
    })];
    let session =
        Session::new(document).unwrap_or_else(|error| panic!("session creation failed: {error}"));
    let title_position = Pos {
        story: StoryId::EnvironmentTitle(environment_id),
        paragraph_id: title_id,
        offset: 0,
        affinity: Affinity::Downstream,
    };
    let child_position = Pos {
        story: StoryId::Body,
        paragraph_id: child_id,
        offset: 0,
        affinity: Affinity::Downstream,
    };
    assert!(
        super::super::paragraph_ops::compare_positions(
            &session.document.body,
            &session.paragraph_index,
            &title_position,
            &child_position,
        )
        .unwrap_or_else(|error| panic!("title and child positions should compare: {error}"))
        .is_lt()
    );
    assert!(
        super::super::paragraph_ops::compare_positions(
            &session.document.body,
            &session.paragraph_index,
            &child_position,
            &title_position,
        )
        .unwrap_or_else(|error| panic!("child and title positions should compare: {error}"))
        .is_gt()
    );
}

#[test]
fn lazy_editor_key_adapter_keeps_stale_math_escape_transaction_semantics() {
    let mut session = session_with_inline_math("x");
    session.document_generation += 1;

    let effect = session
        .run_editor_key_with_font_choices_lazy(EditorKey::Escape, || {
            panic!("Escape must not load font choices")
        })
        .unwrap_or_else(|error| panic!("Escape should discard the stale projection: {error}"));

    assert!(effect.selection_changed);
    assert!(session.math_edit().is_none());
}

fn first_inline_math_source(session: &Session) -> String {
    let Some(Block::Paragraph(paragraph)) = session.document.body.first() else {
        panic!("first block should be a paragraph");
    };
    let Some(ParagraphContent::Math(math)) = paragraph
        .inlines
        .iter()
        .find(|content| matches!(content, ParagraphContent::Math(_)))
    else {
        panic!("paragraph should contain inline math");
    };
    caret_math::serialize_tree(&math.math_tree)
}

fn switch_math_edit_to_source(session: &mut Session) {
    let source = first_inline_math_source(session);
    let projection = caret_math::parse_projection(&source, caret_math::MathInputKind::Inline)
        .unwrap_or_else(|error| panic!("math source projection failed: {error}"))
        .into_parts()
        .1;
    let edit = session
        .math_edit
        .as_mut()
        .unwrap_or_else(|| panic!("formula should be active"));
    edit.source_projection = Some(std::sync::Arc::new(projection));
    edit.cursor = source.len();
    edit.branch = MathEditBranch::Source;
}

#[test]
fn cloning_rebinds_current_tree_math_edit_without_sharing_documents() {
    let original = session_with_inline_math("x");
    assert!(matches!(
        original.math_edit().map(|edit| &edit.branch),
        Some(MathEditBranch::Tree { .. })
    ));
    let original_document = original.document.clone();
    let mut cloned = original.clone();

    assert_ne!(original.session_id(), cloned.session_id());
    assert_eq!(cloned.document_generation(), 0);
    assert!(cloned.ensure_math_edit_revision_current().is_ok());
    run_ok(&mut cloned, Command::InsertText("y".to_owned()));

    assert_eq!(first_inline_math_source(&cloned), "xy");
    assert_eq!(original.document, original_document);
    assert_eq!(first_inline_math_source(&original), "x");
    assert!(original.ensure_math_edit_revision_current().is_ok());
    run_ok(&mut cloned, Command::Undo);
    assert_eq!(first_inline_math_source(&cloned), "x");
}

#[test]
fn cloning_rebinds_current_text_math_edit() {
    let mut original = session_with_inline_math(r"\frac{\text{abc}}{z}");
    // 分子 TextFlow 位于根 content[0] 的第一个操作数内。
    let expected_text_path = [
        MathTextFlowPathStep::Content(0),
        MathTextFlowPathStep::Operand(0),
        MathTextFlowPathStep::Content(0),
    ];
    let mut visited_positions = Vec::new();
    loop {
        let edit = original
            .math_edit()
            .unwrap_or_else(|| panic!("formula ended before reaching the numerator TextFlow"));
        if matches!(
            &edit.branch,
            MathEditBranch::Text { path, .. } if path.steps() == expected_text_path
        ) {
            break;
        }
        let position = (edit.branch.clone(), edit.cursor);
        assert!(
            !visited_positions.contains(&position),
            "backward navigation cycled before reaching the numerator TextFlow"
        );
        visited_positions.push(position);
        run_ok(&mut original, Command::MoveCaret(Direction::Backward));
    }
    let mut cloned = original.clone();

    assert!(matches!(
        cloned.math_edit().map(|edit| &edit.branch),
        Some(MathEditBranch::Text { .. })
    ));
    assert!(cloned.ensure_math_edit_revision_current().is_ok());
    run_ok(&mut cloned, Command::InsertText("Z".to_owned()));

    assert_eq!(first_inline_math_source(&cloned), r"\frac{\text{abcZ}}{z}");
    assert_eq!(first_inline_math_source(&original), r"\frac{\text{abc}}{z}");
    assert!(original.ensure_math_edit_revision_current().is_ok());
}

#[test]
fn stale_math_text_revision_disables_inline_split_candidate() {
    let mut session = session_with_inline_math(r"\frac{\text{abc}}{z}");
    let mut visited_positions = Vec::new();
    while !matches!(
        session.math_edit().map(|edit| &edit.branch),
        Some(MathEditBranch::Text { .. })
    ) {
        let edit = session
            .math_edit()
            .unwrap_or_else(|| panic!("formula edit ended before entering TextFlow"));
        let position = (edit.branch.clone(), edit.cursor);
        assert!(
            !visited_positions.contains(&position),
            "backward navigation cycled before reaching the TextFlow"
        );
        visited_positions.push(position);
        run_ok(&mut session, Command::MoveCaret(Direction::Backward));
    }
    run_ok(&mut session, Command::BeginCommandLine);
    assert!(super::math_edit::math_text_split_is_available(&session));

    let stale_generation = session.document_generation() + 1;
    session
        .math_edit
        .as_mut()
        .unwrap_or_else(|| panic!("math edit should remain active"))
        .revision
        .document_generation = stale_generation;
    assert!(!super::math_edit::math_text_split_is_available(&session));
}

#[test]
fn cloning_rebinds_current_source_edit_and_valid_pending_draft() {
    let mut original = session_with_inline_math("x");
    switch_math_edit_to_source(&mut original);
    run_ok(&mut original, Command::InsertText("y".to_owned()));
    let mut cloned = original.clone();

    assert!(matches!(
        cloned.math_edit().map(|edit| &edit.branch),
        Some(MathEditBranch::Source)
    ));
    assert!(cloned.ensure_math_edit_revision_current().is_ok());
    run_ok(&mut cloned, Command::InsertText("z".to_owned()));
    assert_eq!(first_inline_math_source(&cloned), "xyz");
    assert_eq!(first_inline_math_source(&original), "xy");

    switch_math_edit_to_source(&mut original);
    run_ok(&mut original, Command::PasteText(r"\frac{".to_owned()));
    assert!(
        original
            .math_edit()
            .is_some_and(MathEdit::source_draft_is_pending)
    );
    let mut pending_clone = original.clone();
    assert!(
        pending_clone
            .math_edit()
            .is_some_and(MathEdit::source_draft_is_pending)
    );
    assert!(pending_clone.ensure_math_edit_revision_current().is_ok());
    run_ok(&mut pending_clone, Command::Undo);
    assert_eq!(
        pending_clone.math_edit().and_then(MathEdit::source),
        Some("xy")
    );
    assert!(
        original
            .math_edit()
            .is_some_and(MathEdit::source_draft_is_pending)
    );
}

#[test]
fn cloning_does_not_rebind_a_stale_pending_math_draft() {
    let mut original = session_with_inline_math("x");
    switch_math_edit_to_source(&mut original);
    run_ok(&mut original, Command::PasteText(r"\frac{".to_owned()));
    assert!(
        original
            .math_edit()
            .is_some_and(MathEdit::source_draft_is_pending)
    );
    let stale_revision = original
        .math_edit()
        .unwrap_or_else(|| panic!("formula should remain active"))
        .revision
        .clone();
    original.document_generation += 1;

    let mut cloned = original.clone();
    assert_eq!(
        cloned
            .math_edit()
            .unwrap_or_else(|| panic!("stale formula state should be retained"))
            .revision,
        stale_revision
    );
    assert_eq!(
        cloned.run(Command::InsertText("a".to_owned())),
        Err(EditError::InvalidPosition)
    );
    assert!(
        cloned
            .math_edit()
            .is_some_and(MathEdit::source_draft_is_pending)
    );
}

#[test]
fn inline_math_is_one_atomic_object_for_insert_caret_and_delete() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("session creation failed: {error}"));
    run_ok(&mut session, Command::InsertText("a".to_owned()));
    run_ok(&mut session, Command::InsertInlineMath(r"x^2".to_owned()));
    run_ok(&mut session, Command::InsertText("b".to_owned()));
    assert_eq!(paragraph_text(&session, 0), "a\u{fffc}b");
    assert_eq!(first_paragraph_math_count(&session), 1);

    // 光标左移两次：越过 b，再一步越过整个公式。
    run_ok(&mut session, Command::MoveCaret(Direction::Backward));
    run_ok(&mut session, Command::MoveCaret(Direction::Backward));
    assert_eq!(session.selection().focus.offset, 1);

    // 向后删除一次即删去整个公式。
    run_ok(&mut session, Command::Delete(Direction::Forward));
    assert_eq!(paragraph_text(&session, 0), "ab");
    assert_eq!(first_paragraph_math_count(&session), 0);

    run_ok(&mut session, Command::Undo);
    assert_eq!(paragraph_text(&session, 0), "a\u{fffc}b");
    assert_eq!(first_paragraph_math_count(&session), 1);
}

#[test]
fn invalid_inline_math_leaves_document_unchanged() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("session creation failed: {error}"));
    let result = session.run(Command::InsertInlineMath(r"\frac{".to_owned()));
    assert!(matches!(result, Err(EditError::InvalidMath(_))));
    assert_eq!(paragraph_text(&session, 0), "");
}

#[test]
fn environment_stack_reports_math_and_mod_backspace_downgrades_it() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("session creation failed: {error}"));
    run_ok(
        &mut session,
        Command::ToggleInlineFormat(InlineEnvironmentKind::Bold),
    );
    run_ok(&mut session, Command::InsertText("a".to_owned()));
    run_ok(&mut session, Command::InsertInlineMath("y".to_owned()));
    let inactive_view = session
        .current_environment_view()
        .unwrap_or_else(|error| panic!("environment stack failed: {error}"));
    assert!(
        inactive_view
            .inline()
            .iter()
            .all(|entry| entry.kind != crate::editing::EnvironmentKind::InlineMath)
    );
    run_ok(&mut session, Command::EnterMath(Direction::Backward));
    let view = session
        .current_environment_view()
        .unwrap_or_else(|error| panic!("environment stack failed: {error}"));
    let kinds = view
        .inline()
        .iter()
        .map(|entry| entry.kind)
        .collect::<Vec<_>>();
    assert_eq!(
        kinds,
        vec![
            crate::editing::EnvironmentKind::Bold,
            crate::editing::EnvironmentKind::InlineMath
        ]
    );
    let math = view
        .innermost_inline()
        .and_then(|entry| entry.inline_range.clone())
        .unwrap_or_else(|| panic!("inline math should carry its range"));
    assert_eq!(math.end_utf8 - math.start_utf8, '\u{fffc}'.len_utf8());
    let mut before_math = session.selection().focus.clone();
    before_math.offset = math.start_utf8;
    before_math.affinity = crate::editing::Affinity::Upstream;
    let mut after_math = session.selection().focus.clone();
    after_math.offset = math.end_utf8;
    after_math.affinity = crate::editing::Affinity::Downstream;

    // Mod+Backspace 将公式原子替换为源码文本，保留包围它的 Bold 环境。
    let before_document = session.document.clone();
    let before_math_edit = session.math_edit().cloned();
    let before_pending_style = session.pending_inline_style.clone();
    let effect = session
        .run(Command::EditorKey(EditorKey::ModBackspace))
        .unwrap_or_else(|error| panic!("formula downgrade failed: {error}"));
    assert!(effect.document_changed);
    assert_eq!(session.selection().focus.offset, 2);
    assert_eq!(session.pending_inline_style, Default::default());
    let position_map = effect
        .position_map
        .as_ref()
        .unwrap_or_else(|| panic!("formula downgrade must publish a position map"));
    let mapped_before = position_map.map(&before_math);
    let mapped_after = position_map.map(&after_math);
    assert_eq!(mapped_before.offset, 1);
    assert_eq!(mapped_before.affinity, crate::editing::Affinity::Upstream);
    assert_eq!(mapped_after.offset, 2);
    assert_eq!(mapped_after.affinity, crate::editing::Affinity::Downstream);
    assert_ne!(session.document, before_document);
    assert!(session.math_edit().is_none());
    assert_eq!(first_paragraph_math_count(&session), 0);
    assert_eq!(paragraph_text(&session, 0), "ay");
    let Some(Block::Paragraph(paragraph)) = session.document.body.first() else {
        panic!("first block should be a paragraph");
    };
    assert!(matches!(
        paragraph.inlines.as_slice(),
        [ParagraphContent::Environment(_)]
    ));

    run_ok(&mut session, Command::Undo);
    assert_eq!(session.document, before_document);
    assert_eq!(session.math_edit(), before_math_edit.as_ref());
    assert_eq!(session.pending_inline_style, before_pending_style);
    run_ok(&mut session, Command::Redo);
    assert!(session.math_edit().is_none());
    assert_eq!(session.pending_inline_style, Default::default());
    assert_eq!(paragraph_text(&session, 0), "ay");
    run_ok(&mut session, Command::InsertText("!".to_owned()));
    assert_eq!(paragraph_text(&session, 0), "ay!");
    let Some(Block::Paragraph(paragraph)) = session.document.body.first() else {
        panic!("first block should be a paragraph");
    };
    assert!(matches!(
        paragraph.inlines.as_slice(),
        [ParagraphContent::Environment(environment), ParagraphContent::Text(text)]
            if environment.kind == InlineEnvironmentKind::Bold
                && text.runs.iter().map(|run| run.text.as_str()).collect::<String>() == "!"
    ));
}

#[test]
fn current_inline_environment_is_the_view_projection_for_innermost_inline_environment() {
    let mut document = Document::blank();
    let outer_id = NodeId::generate();
    let inner_id = NodeId::generate();
    let Block::Paragraph(paragraph) = &mut document.body[0] else {
        panic!("blank document should start with a paragraph");
    };
    paragraph.inlines = vec![ParagraphContent::Environment(InlineEnvironment {
        id: outer_id,
        kind: InlineEnvironmentKind::Bold,
        definition_id: None,
        props: BTreeMap::new(),
        children: vec![ParagraphContent::Environment(InlineEnvironment {
            id: inner_id.clone(),
            kind: InlineEnvironmentKind::Italic,
            definition_id: None,
            props: BTreeMap::new(),
            children: vec![text_flow(Run {
                text: "inside".to_owned(),
                language: None,
                props: BTreeMap::new(),
                extra: BTreeMap::new(),
            })],
            extra: BTreeMap::new(),
        })],
        extra: BTreeMap::new(),
    })];
    // 空覆盖范围不再是结构选区（install_structure_selection 拒绝）；用一个真实的
    // 块环境覆盖范围制造“结构选区期间无行内候选”的状态。
    let selected_environment_id = NodeId::generate();
    document.body.push(Block::Environment(BlockEnvironment {
        id: selected_environment_id.clone(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        title: None,
        children: Vec::new(),
        alignment: None,
        extra: BTreeMap::new(),
    }));
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("session creation failed: {error}"));

    let projected = session
        .current_inline_environment()
        .unwrap_or_else(|error| panic!("inline environment lookup failed: {error}"))
        .unwrap_or_else(|| panic!("caret should inherit nested inline environments"));
    let view = session
        .current_environment_view()
        .unwrap_or_else(|error| panic!("environment view failed: {error}"));
    let innermost = view
        .inline()
        .iter()
        .rev()
        .find(|entry| entry.source == EnvironmentSource::InlineEnvironment)
        .unwrap_or_else(|| panic!("view should expose the inline environment"));
    let range = innermost
        .inline_range
        .as_ref()
        .unwrap_or_else(|| panic!("view entry should carry an inline range"));
    assert_eq!(Some(projected.environment_id), innermost.id);
    assert_eq!(projected.paragraph_id, range.paragraph_id);
    assert_eq!(projected.start_utf8, range.start_utf8);
    assert_eq!(projected.end_utf8, range.end_utf8);

    // 结构选区期间视图没有行内候选，投影必须一致地返回空。
    session
        .install_structure_selection(StructureSelection {
            anchor: DocumentRangeEndpoint::BlockEdge {
                block_id: selected_environment_id.clone(),
                side: Direction::Backward,
            },
            focus: DocumentRangeEndpoint::BlockEdge {
                block_id: selected_environment_id,
                side: Direction::Forward,
            },
        })
        .unwrap_or_else(|error| panic!("structure selection failed: {error}"));
    assert!(
        session
            .current_inline_environment()
            .unwrap_or_else(|error| panic!("inline environment lookup failed: {error}"))
            .is_none()
    );
}

#[test]
fn install_structure_selection_rejects_empty_coverage_without_side_effects() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("session creation failed: {error}"));
    run_ok(&mut session, Command::InsertText("abcd".to_owned()));
    let Some(Block::Paragraph(paragraph)) = session.document.body.first() else {
        panic!("first block should be a paragraph");
    };
    let paragraph_id = paragraph.id.clone();
    let environment_id = NodeId::generate();
    session
        .document
        .body
        .push(Block::Environment(BlockEnvironment {
            id: environment_id.clone(),
            kind: BlockEnvironmentKind::Custom,
            definition_id: None,
            props: BTreeMap::new(),
            title: None,
            children: Vec::new(),
            alignment: None,
            extra: BTreeMap::new(),
        }));
    // 先安装一个合法结构选区，确保“拒绝空覆盖”不会清空已有范围。
    session
        .install_structure_selection(StructureSelection {
            anchor: DocumentRangeEndpoint::BlockEdge {
                block_id: environment_id.clone(),
                side: Direction::Backward,
            },
            focus: DocumentRangeEndpoint::BlockEdge {
                block_id: environment_id,
                side: Direction::Forward,
            },
        })
        .unwrap_or_else(|error| panic!("valid structure selection failed: {error}"));
    let position = |offset, affinity| Pos {
        story: StoryId::Body,
        paragraph_id: paragraph_id.clone(),
        offset,
        affinity,
    };
    let selection_before = session.selection().clone();
    let visual_affinity_before = session.selection_visual_affinity();
    let anchor_visual_affinity_before = session.selection_anchor_visual_affinity();
    let structure_before = session
        .structure_selection_range()
        .map(|(anchor, focus)| (anchor.clone(), focus.clone()));
    let environments_before = session.selected_block_environments().to_vec();
    let math_blocks_before = session.selected_atomic_blocks().to_vec();
    let generation_before = session.document_generation();
    let can_undo_before = session.can_undo();

    // 纯文本段落范围覆盖不到任何块环境或公式块：空覆盖不是结构选区。
    assert_eq!(
        session.install_structure_selection(StructureSelection {
            anchor: DocumentRangeEndpoint::Text(position(0, Affinity::Downstream)),
            focus: DocumentRangeEndpoint::Text(position(3, Affinity::Upstream)),
        }),
        Err(EditError::InvalidPosition)
    );
    assert_eq!(session.selection(), &selection_before);
    assert_eq!(session.selection_visual_affinity(), visual_affinity_before);
    assert_eq!(
        session.selection_anchor_visual_affinity(),
        anchor_visual_affinity_before
    );
    assert_eq!(
        session
            .structure_selection_range()
            .map(|(anchor, focus)| (anchor.clone(), focus.clone())),
        structure_before
    );
    assert_eq!(session.selected_block_environments(), environments_before);
    assert_eq!(session.selected_atomic_blocks(), math_blocks_before);
    assert_eq!(session.document_generation(), generation_before);
    assert_eq!(session.can_undo(), can_undo_before);
}

fn table_document_for_session() -> (Document, NodeId, NodeId, NodeId, NodeId) {
    let value = serde_json::json!({
        "type": "table",
        "id": "table-1",
        "rows": [{
            "id": "row-1",
            "cells": [{
                "id": "cell-1",
                "blocks": [{
                    "type": "paragraph",
                    "id": "cell-paragraph-1",
                    "inlines": [{
                        "type": "text",
                        "runs": [{"text": "one", "props": {}}]
                    }]
                }]
            }]
        }]
    });
    let table: Block = serde_json::from_value(value)
        .unwrap_or_else(|error| panic!("table fixture must parse: {error}"));
    let mut document = Document::blank();
    document.body.push(table);
    (
        document,
        NodeId::parse("table-1").unwrap_or_else(|error| panic!("table id: {error}")),
        NodeId::parse("row-1").unwrap_or_else(|error| panic!("row id: {error}")),
        NodeId::parse("cell-1").unwrap_or_else(|error| panic!("cell id: {error}")),
        NodeId::parse("cell-paragraph-1").unwrap_or_else(|error| panic!("paragraph id: {error}")),
    )
}

#[test]
fn table_cell_text_editing_uses_the_shared_history_and_document_validation() {
    let (document, table_id, row_id, cell_id, paragraph_id) = table_document_for_session();
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("table document must open: {error}"));
    let story = StoryId::TableCell {
        table_id: table_id.clone(),
        row_id,
        cell_id,
    };
    let anchor = Pos {
        story: story.clone(),
        paragraph_id: paragraph_id.clone(),
        offset: 1,
        affinity: Affinity::Downstream,
    };
    let focus = Pos {
        offset: 3,
        affinity: Affinity::Upstream,
        ..anchor.clone()
    };
    session
        .set_selection(Some(Selection { anchor, focus }))
        .unwrap_or_else(|error| panic!("cell selection must be valid: {error}"));
    session
        .run(Command::InsertText("X".to_owned()))
        .unwrap_or_else(|error| panic!("cell replacement must succeed: {error}"));
    let location = session
        .paragraph_index
        .get(&paragraph_id)
        .unwrap_or_else(|| panic!("cell paragraph must stay indexed"))
        .clone();
    let paragraph =
        super::super::paragraph_ops::paragraph_at_location(&session.document.body, &location)
            .unwrap_or_else(|| panic!("cell paragraph must resolve"));
    assert_eq!(
        TextMap::new(paragraph)
            .unwrap_or_else(|error| panic!("cell text map failed: {error}"))
            .text,
        "oX"
    );
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("cell undo must succeed: {error}"));
    let paragraph =
        super::super::paragraph_ops::paragraph_at_location(&session.document.body, &location)
            .unwrap_or_else(|| panic!("cell paragraph must resolve after undo"));
    assert_eq!(
        TextMap::new(paragraph)
            .unwrap_or_else(|error| panic!("cell text map failed: {error}"))
            .text,
        "one"
    );
}

#[test]
fn table_cell_enter_splits_inside_the_cell_transaction() {
    let (document, table_id, row_id, cell_id, paragraph_id) = table_document_for_session();
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("table document must open: {error}"));
    let story = StoryId::TableCell {
        table_id: table_id.clone(),
        row_id: row_id.clone(),
        cell_id: cell_id.clone(),
    };
    let position = Pos {
        story,
        paragraph_id,
        offset: 3,
        affinity: Affinity::Downstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        }))
        .unwrap_or_else(|error| panic!("cell caret must be valid: {error}"));
    session
        .run(Command::InsertParagraphBreak)
        .unwrap_or_else(|error| panic!("cell paragraph break must succeed: {error}"));
    let cell_blocks = caret_structure::block_list_by_table_cell(
        &session.document.body,
        &[],
        &table_id,
        &row_id,
        &cell_id,
    )
    .unwrap_or_else(|| panic!("cell blocks must resolve"));
    assert_eq!(cell_blocks.len(), 2);
    let generation_after_split = session.document_generation();
    session
        .run(Command::InsertText("X".to_owned()))
        .unwrap_or_else(|error| panic!("typing after cell split must succeed: {error}"));
    assert!(matches!(
        session.selection.focus.story,
        StoryId::TableCell { .. }
    ));
    assert_eq!(session.document_generation(), generation_after_split + 1);
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("typing undo must succeed: {error}"));
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("cell split undo must succeed: {error}"));
    let cell_blocks = caret_structure::block_list_by_table_cell(
        &session.document.body,
        &[],
        &table_id,
        &row_id,
        &cell_id,
    )
    .unwrap_or_else(|| panic!("cell blocks must resolve"));
    assert_eq!(cell_blocks.len(), 1);
}

fn two_by_two_table_session() -> (Session, NodeId, NodeId, NodeId, NodeId) {
    let value = serde_json::json!({
        "type": "table",
        "id": "table-2x2",
        "rows": [
            {"id": "row-a", "cells": [
                {"id": "cell-a0", "blocks": [{"type": "paragraph", "id": "p-a0", "inlines": [{"type": "text", "runs": [{"text": "ab", "props": {}}]}]}]},
                {"id": "cell-a1", "blocks": [{"type": "paragraph", "id": "p-a1", "inlines": [{"type": "text", "runs": [{"text": "cd", "props": {}}]}]}]}
            ]},
            {"id": "row-b", "cells": [
                {"id": "cell-b0", "blocks": [{"type": "paragraph", "id": "p-b0", "inlines": [{"type": "text", "runs": [{"text": "ef", "props": {}}]}]}]},
                {"id": "cell-b1", "blocks": [{"type": "paragraph", "id": "p-b1", "inlines": [{"type": "text", "runs": [{"text": "gh", "props": {}}]}]}]}
            ]}
        ]
    });
    let table: Block = serde_json::from_value(value)
        .unwrap_or_else(|error| panic!("2x2 table fixture must parse: {error}"));
    let mut document = Document::blank();
    document.body.push(table);
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("table document must open: {error}"));
    let table_id = NodeId::parse("table-2x2").unwrap_or_else(|error| panic!("table id: {error}"));
    let row_id = NodeId::parse("row-a").unwrap_or_else(|error| panic!("row id: {error}"));
    let cell_id = NodeId::parse("cell-a0").unwrap_or_else(|error| panic!("cell id: {error}"));
    let paragraph_id =
        NodeId::parse("p-a0").unwrap_or_else(|error| panic!("paragraph id: {error}"));
    session
        .set_selection(Some(Selection {
            anchor: Pos {
                story: StoryId::TableCell {
                    table_id: table_id.clone(),
                    row_id: row_id.clone(),
                    cell_id: cell_id.clone(),
                },
                paragraph_id: paragraph_id.clone(),
                offset: 2,
                affinity: Affinity::Downstream,
            },
            focus: Pos {
                story: StoryId::TableCell {
                    table_id: table_id.clone(),
                    row_id: row_id.clone(),
                    cell_id: cell_id.clone(),
                },
                paragraph_id: paragraph_id.clone(),
                offset: 2,
                affinity: Affinity::Downstream,
            },
        }))
        .unwrap_or_else(|error| panic!("cell selection must work: {error}"));
    (session, table_id, row_id, cell_id, paragraph_id)
}

#[test]
fn table_arrows_enter_multi_paragraph_cell_at_first_or_last_paragraph() {
    let value = serde_json::json!({
        "type": "table",
        "id": "table-multi",
        "rows": [
            {"id": "row-a", "cells": [
                {"id": "cell-a0", "blocks": [{"type": "paragraph", "id": "p-a0", "inlines": [{"type": "text", "runs": [{"text": "ab", "props": {}}]}]}]},
                {"id": "cell-a1", "blocks": [{"type": "paragraph", "id": "p-a1", "inlines": [{"type": "text", "runs": [{"text": "cd", "props": {}}]}]}]}
            ]},
            {"id": "row-b", "cells": [
                {"id": "cell-b0", "blocks": [
                    {"type": "paragraph", "id": "p-b0a", "inlines": [{"type": "text", "runs": [{"text": "ef", "props": {}}]}]},
                    {"type": "paragraph", "id": "p-b0b", "inlines": [{"type": "text", "runs": [{"text": "gh", "props": {}}]}]}
                ]},
                {"id": "cell-b1", "blocks": [{"type": "paragraph", "id": "p-b1", "inlines": [{"type": "text", "runs": [{"text": "ij", "props": {}}]}]}]}
            ]}
        ]
    });
    let table: Block = serde_json::from_value(value)
        .unwrap_or_else(|error| panic!("multi paragraph table must parse: {error}"));
    let mut document = Document::blank();
    document.body.push(table);
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("table document must open: {error}"));
    let table_id = NodeId::parse("table-multi").unwrap_or_else(|error| panic!("{error}"));
    let row_a = NodeId::parse("row-a").unwrap_or_else(|error| panic!("{error}"));
    let cell_a0 = NodeId::parse("cell-a0").unwrap_or_else(|error| panic!("{error}"));
    let p_a0 = NodeId::parse("p-a0").unwrap_or_else(|error| panic!("{error}"));
    let row_b = NodeId::parse("row-b").unwrap_or_else(|error| panic!("{error}"));
    let cell_b0 = NodeId::parse("cell-b0").unwrap_or_else(|error| panic!("{error}"));
    let p_b0a = NodeId::parse("p-b0a").unwrap_or_else(|error| panic!("{error}"));

    let select =
        |session: &mut Session, row: &NodeId, cell: &NodeId, paragraph: &NodeId, offset| {
            let position = Pos {
                story: StoryId::TableCell {
                    table_id: table_id.clone(),
                    row_id: row.clone(),
                    cell_id: cell.clone(),
                },
                paragraph_id: paragraph.clone(),
                offset,
                affinity: Affinity::Downstream,
            };
            session
                .set_selection(Some(Selection {
                    anchor: position.clone(),
                    focus: position,
                }))
                .unwrap_or_else(|error| panic!("cell selection must work: {error}"));
        };
    select(&mut session, &row_a, &cell_a0, &p_a0, 2);
    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::DownArrow {
            candidate: None,
            extend: false,
            structure: false,
        }),
    );
    assert_eq!(session.selection.focus.paragraph_id, p_b0a);
    assert_eq!(session.selection.focus.offset, 0);

    select(&mut session, &row_b, &cell_b0, &p_b0a, 0);
    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::UpArrow {
            candidate: None,
            extend: false,
            structure: false,
        }),
    );
    assert_eq!(session.selection.focus.paragraph_id, p_a0);
    assert_eq!(session.selection.focus.offset, 2);

    let cell_b1 = NodeId::parse("cell-b1").unwrap_or_else(|error| panic!("{error}"));
    let p_b1 = NodeId::parse("p-b1").unwrap_or_else(|error| panic!("{error}"));
    select(&mut session, &row_b, &cell_b1, &p_b1, 0);
    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::LeftArrow {
            candidate: None,
            extend: false,
        }),
    );
    assert_eq!(
        session.selection.focus.paragraph_id,
        NodeId::parse("p-b0b").unwrap_or_else(|error| panic!("{error}"))
    );
    assert_eq!(session.selection.focus.offset, 2);

    let cell_a1 = NodeId::parse("cell-a1").unwrap_or_else(|error| panic!("{error}"));
    let p_a1 = NodeId::parse("p-a1").unwrap_or_else(|error| panic!("{error}"));
    select(&mut session, &row_a, &cell_a1, &p_a1, 0);
    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::LeftArrow {
            candidate: None,
            extend: false,
        }),
    );
    assert_eq!(session.selection.focus.paragraph_id, p_a0);
    assert_eq!(session.selection.focus.offset, 2);
}

#[test]
fn arrow_keys_move_between_cells_at_content_boundaries() {
    let (mut session, table_id, row_a, cell_a0, paragraph_a0) = two_by_two_table_session();
    let generation = session.document_generation();
    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::RightArrow {
            candidate: None,
            extend: false,
        }),
    );
    let focus = &session.selection.focus;
    assert_eq!(session.document_generation(), generation);
    assert!(
        matches!(&focus.story, StoryId::TableCell { cell_id, .. } if cell_id.to_string() == "cell-a1")
    );

    // 回到首格开头，Left 应进入上一格（表格边缘则保持）。
    let start = Pos {
        story: StoryId::TableCell {
            table_id: table_id.clone(),
            row_id: row_a.clone(),
            cell_id: cell_a0.clone(),
        },
        paragraph_id: paragraph_a0.clone(),
        offset: 0,
        affinity: Affinity::Upstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: start.clone(),
            focus: start.clone(),
        }))
        .unwrap_or_else(|error| panic!("cell start selection must work: {error}"));
    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::LeftArrow {
            candidate: None,
            extend: false,
        }),
    );
    assert!(
        matches!(&session.selection.focus.story, StoryId::Body),
        "Left at the first cell exits to the adjacent body paragraph like a block host"
    );

    // 首格首段开头 Down 应进入同一列下一行。
    session
        .set_selection(Some(Selection {
            anchor: start.clone(),
            focus: start,
        }))
        .unwrap_or_else(|error| panic!("cell start selection must work: {error}"));
    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::DownArrow {
            candidate: None,
            extend: false,
            structure: false,
        }),
    );
    assert!(matches!(
        &session.selection.focus.story,
        StoryId::TableCell { row_id, cell_id, .. }
            if row_id.to_string() == "row-b" && cell_id.to_string() == "cell-b0"
    ));
}

#[test]
fn table_block_enter_and_exit_follow_adjacent_paragraph_navigation() {
    let before = Paragraph::empty(NodeId::generate());
    let before_id = before.id.clone();
    let after = Paragraph::empty(NodeId::generate());
    let after_id = after.id.clone();
    let table = serde_json::from_value::<Block>(serde_json::json!({
        "type": "table",
        "id": "table-blocks",
        "rows": [
            {"id": "row-a", "cells": [
                {"id": "cell-a0", "blocks": [{"type": "paragraph", "id": "p-a0", "inlines": [{"type": "text", "runs": [{"text": "ab", "props": {}}]}]}]},
                {"id": "cell-a1", "blocks": [{"type": "paragraph", "id": "p-a1", "inlines": [{"type": "text", "runs": [{"text": "cd", "props": {}}]}]}]}
            ]},
            {"id": "row-b", "cells": [
                {"id": "cell-b0", "blocks": [{"type": "paragraph", "id": "p-b0", "inlines": [{"type": "text", "runs": [{"text": "ef", "props": {}}]}]}]},
                {"id": "cell-b1", "blocks": [{"type": "paragraph", "id": "p-b1", "inlines": [{"type": "text", "runs": [{"text": "gh", "props": {}}]}]}]}
            ]}
        ]
    }))
    .unwrap_or_else(|error| panic!("table fixture: {error}"));
    let mut document = Document::blank();
    document.body = vec![Block::Paragraph(before), table, Block::Paragraph(after)];
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("session must open: {error}"));
    let before_pos = Pos {
        story: StoryId::Body,
        paragraph_id: before_id,
        offset: 0,
        affinity: Affinity::Downstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: before_pos.clone(),
            focus: before_pos,
        }))
        .unwrap_or_else(|error| panic!("before selection: {error}"));
    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::DownArrow {
            candidate: None,
            extend: false,
            structure: false,
        }),
    );
    assert!(
        matches!(session.block_boundary_exit(), Some((id, Direction::Backward)) if id.to_string() == "table-blocks")
    );
    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::DownArrow {
            candidate: None,
            extend: false,
            structure: false,
        }),
    );
    assert_eq!(session.selection.focus.paragraph_id.to_string(), "p-a0");

    let table_id = NodeId::parse("table-blocks").unwrap_or_else(|error| panic!("{error}"));
    let row_b = NodeId::parse("row-b").unwrap_or_else(|error| panic!("{error}"));
    let cell_b1 = NodeId::parse("cell-b1").unwrap_or_else(|error| panic!("{error}"));
    let p_b1 = NodeId::parse("p-b1").unwrap_or_else(|error| panic!("{error}"));
    let last = Pos {
        story: StoryId::TableCell {
            table_id,
            row_id: row_b,
            cell_id: cell_b1,
        },
        paragraph_id: p_b1,
        offset: 2,
        affinity: Affinity::Downstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: last.clone(),
            focus: last,
        }))
        .unwrap_or_else(|error| panic!("last cell selection: {error}"));
    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::DownArrow {
            candidate: None,
            extend: false,
            structure: false,
        }),
    );
    assert!(
        matches!(session.block_boundary_exit(), Some((id, Direction::Forward)) if id.to_string() == "table-blocks")
    );
    assert_eq!(session.selection.focus.story, StoryId::Body);
    assert_eq!(session.selection.focus.paragraph_id, after_id);
    assert_eq!(session.selection.focus.offset, 0);

    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::UpArrow {
            candidate: None,
            extend: false,
            structure: false,
        }),
    );
    assert_eq!(session.selection.focus.paragraph_id.to_string(), "p-b1");
}

#[test]
fn cell_display_math_backspace_deletes_only_the_cell_object() {
    let (document, table_id, row_id, cell_id, paragraph_id) = table_document_for_session();
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("table document must open: {error}"));
    let story = StoryId::TableCell {
        table_id: table_id.clone(),
        row_id: row_id.clone(),
        cell_id: cell_id.clone(),
    };
    let position = Pos {
        story,
        paragraph_id,
        offset: 3,
        affinity: Affinity::Downstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        }))
        .unwrap_or_else(|error| panic!("cell selection must work: {error}"));
    session
        .insert_display_math(false)
        .unwrap_or_else(|error| panic!("cell display math must insert: {error}"));
    let body_len_before = session.document().body.len();
    session
        .run(Command::EditorKey(EditorKey::Backspace))
        .unwrap_or_else(|error| panic!("cell equation backspace must succeed: {error}"));
    assert_eq!(
        session.document().body.len(),
        body_len_before,
        "deleting a cell equation must not remove body blocks"
    );
    let cell_blocks = caret_structure::block_list_by_table_cell(
        &session.document.body,
        &[],
        &table_id,
        &row_id,
        &cell_id,
    )
    .unwrap_or_else(|| panic!("cell blocks must resolve"));
    assert!(
        !cell_blocks
            .iter()
            .any(|block| matches!(block, Block::Equation(_))),
        "cell equation must be removed"
    );
    assert!(
        cell_blocks
            .iter()
            .any(|block| matches!(block, Block::Paragraph(_))),
        "empty cell must keep a fallback paragraph"
    );
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("cell equation deletion undo must succeed: {error}"));
    let cell_blocks = caret_structure::block_list_by_table_cell(
        &session.document.body,
        &[],
        &table_id,
        &row_id,
        &cell_id,
    )
    .unwrap_or_else(|| panic!("cell blocks must resolve after undo"));
    assert!(
        cell_blocks
            .iter()
            .any(|block| matches!(block, Block::Equation(_)))
    );
    session
        .run(Command::Redo)
        .unwrap_or_else(|error| panic!("cell equation deletion redo must succeed: {error}"));
    assert_eq!(session.document().body.len(), body_len_before);
}

#[test]
fn cell_align_enter_inserts_a_row_inside_the_cell() {
    let (document, table_id, row_id, cell_id, paragraph_id) = table_document_for_session();
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("table document must open: {error}"));
    let story = StoryId::TableCell {
        table_id: table_id.clone(),
        row_id: row_id.clone(),
        cell_id: cell_id.clone(),
    };
    let position = Pos {
        story,
        paragraph_id,
        offset: 3,
        affinity: Affinity::Downstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        }))
        .unwrap_or_else(|error| panic!("cell selection must work: {error}"));
    let body_len_before = session.document().body.len();
    session
        .insert_display_math(true)
        .unwrap_or_else(|error| panic!("cell align must insert: {error}"));
    session
        .run(Command::InsertText("x".to_owned()))
        .unwrap_or_else(|error| panic!("typing in cell align must succeed: {error}"));
    session
        .run(Command::EditorKey(EditorKey::Enter))
        .unwrap_or_else(|error| panic!("cell align enter must insert a row: {error}"));
    assert_eq!(session.document().body.len(), body_len_before);
    let cell_blocks = caret_structure::block_list_by_table_cell(
        &session.document.body,
        &[],
        &table_id,
        &row_id,
        &cell_id,
    )
    .unwrap_or_else(|| panic!("cell blocks must resolve"));
    let align = cell_blocks
        .iter()
        .find_map(|block| match block {
            Block::Align(align) => Some(align),
            _ => None,
        })
        .unwrap_or_else(|| panic!("cell align must remain"));
    assert_eq!(align.rows.len(), 2, "cell align Enter must add one row");
}

#[test]
fn table_structure_keys_are_ignored_while_context_owns_input() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("session creation failed: {error}"));
    run_ok(&mut session, Command::EditorKey(EditorKey::Backslash));
    assert!(session.command_line.is_some());
    let body_before = session.document().body.clone();
    run_ok(&mut session, Command::EditorKey(EditorKey::InsertTable));
    assert_eq!(session.document().body, body_before);
    run_ok(&mut session, Command::EditorKey(EditorKey::Escape));
    assert!(!session.command_line.is_some());

    run_ok(&mut session, Command::InsertInlineMath("x".to_owned()));
    run_ok(&mut session, Command::EnterMath(Direction::Backward));
    assert!(session.math_edit.is_some());
    let body_before = session.document().body.clone();
    run_ok(&mut session, Command::EditorKey(EditorKey::InsertTable));
    run_ok(&mut session, Command::EditorKey(EditorKey::ShiftTab));
    assert_eq!(session.document().body, body_before);
}

#[test]
fn table_cell_display_math_insertion_uses_the_cell_container() {
    let (document, table_id, row_id, cell_id, paragraph_id) = table_document_for_session();
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("table document must open: {error}"));
    let story = StoryId::TableCell {
        table_id: table_id.clone(),
        row_id: row_id.clone(),
        cell_id: cell_id.clone(),
    };
    let position = Pos {
        story,
        paragraph_id,
        offset: 3,
        affinity: Affinity::Downstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        }))
        .unwrap_or_else(|error| panic!("cell caret must be valid: {error}"));
    session
        .insert_display_math(false)
        .unwrap_or_else(|error| panic!("cell display math must insert: {error}"));
    let cell_blocks = caret_structure::block_list_by_table_cell(
        &session.document.body,
        &[],
        &table_id,
        &row_id,
        &cell_id,
    )
    .unwrap_or_else(|| panic!("cell blocks must resolve"));
    assert!(
        cell_blocks
            .iter()
            .any(|block| matches!(block, Block::Equation(_))),
        "display equation must live inside the cell"
    );
    session
        .run(Command::InsertText("x".to_owned()))
        .unwrap_or_else(|error| panic!("typing in cell equation must succeed: {error}"));
    session
        .run(Command::EditorKey(EditorKey::Escape))
        .unwrap_or_else(|error| panic!("cell equation exit must succeed: {error}"));
    assert!(
        matches!(session.selection.focus.story, StoryId::TableCell { .. }),
        "cell equation exit focus: {:?}",
        session.selection.focus
    );
    let body_blocks_before = session.document().body.len();
    session
        .run(Command::InsertText("y".to_owned()))
        .unwrap_or_else(|error| panic!("typing after cell equation exit must succeed: {error}"));
    assert!(matches!(
        session.selection.focus.story,
        StoryId::TableCell { .. }
    ));
    assert_eq!(
        session.document().body.len(),
        body_blocks_before,
        "cell equation exit must not create body blocks"
    );
    for _ in 0..3 {
        if !caret_structure::block_list_by_table_cell(
            &session.document.body,
            &[],
            &table_id,
            &row_id,
            &cell_id,
        )
        .unwrap_or_default()
        .iter()
        .any(|block| matches!(block, Block::Equation(_)))
        {
            break;
        }
        session
            .run(Command::Undo)
            .unwrap_or_else(|error| panic!("cell display math undo must succeed: {error}"));
    }
    assert!(
        !caret_structure::block_list_by_table_cell(
            &session.document.body,
            &[],
            &table_id,
            &row_id,
            &cell_id,
        )
        .unwrap_or_default()
        .iter()
        .any(|block| matches!(block, Block::Equation(_)))
    );
}

fn table_from_session(session: &Session) -> &Table {
    session
        .document
        .body
        .iter()
        .find_map(|block| match block {
            Block::Table(table) => Some(table),
            _ => None,
        })
        .unwrap_or_else(|| panic!("document must contain a table"))
}

#[test]
fn insert_table_command_creates_default_grid_and_undoes_once() {
    let mut document = Document::blank();
    let paragraph_id = match &mut document.body[0] {
        Block::Paragraph(paragraph) => {
            paragraph.inlines = vec![text_flow(Run {
                text: "x".to_owned(),
                language: None,
                props: Default::default(),
                extra: Default::default(),
            })];
            paragraph.id.clone()
        }
        _ => panic!("blank document starts with a paragraph"),
    };
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("blank session must open: {error}"));
    let position = Pos {
        story: StoryId::Body,
        paragraph_id,
        offset: 1,
        affinity: Affinity::Downstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        }))
        .unwrap_or_else(|error| panic!("caret must be valid: {error}"));
    session
        .run(Command::InsertTable)
        .unwrap_or_else(|error| panic!("insert table must succeed: {error}"));
    let table = table_from_session(&session);
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.rows[0].cells.len(), 2);
    for row in &table.rows {
        for cell in &row.cells {
            assert_eq!(cell.blocks.len(), 1);
        }
    }
    let focus = &session.selection.focus;
    assert!(matches!(focus.story, StoryId::TableCell { .. }));
    assert_eq!(
        session.story_for_paragraph(&focus.paragraph_id),
        Some(focus.story.clone())
    );
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("insert table undo must succeed: {error}"));
    assert!(
        !session
            .document
            .body
            .iter()
            .any(|block| matches!(block, Block::Table(_)))
    );
}

#[test]
fn backspace_in_the_first_cell_of_an_empty_table_deletes_it_and_restores_focus_on_undo()
-> Result<(), EditError> {
    for table_only in [false, true] {
        let mut document = Document::blank();
        let previous = Block::Paragraph(paragraph_with("before"));
        document.body = vec![previous.clone()];
        let mut session = Session::new(document)?;
        session.run(Command::InsertTable)?;
        if table_only {
            let mut document = session.document().clone();
            document
                .body
                .retain(|block| matches!(block, Block::Table(_)));
            session = Session::new(document)?;
        }
        let original = session.document().clone();
        let first_cell = session.selection().clone();
        let removed = session.run(Command::EditorKey(EditorKey::Backspace))?;
        assert!(removed.document_changed);
        assert!(
            session
                .document()
                .body
                .iter()
                .all(|block| !matches!(block, Block::Table(_)))
        );
        assert_eq!(session.selection().focus.story, StoryId::Body);
        if !table_only {
            assert_eq!(session.document().body, [previous]);
            assert_eq!(session.selection().focus.offset, "before".len());
        }
        let after = session.document().clone();
        let after_selection = session.selection().clone();

        session.run(Command::Undo)?;
        assert_eq!(session.document(), &original);
        assert_eq!(session.selection(), &first_cell);
        session.run(Command::Redo)?;
        assert_eq!(session.document(), &after);
        assert_eq!(session.selection(), &after_selection);
    }
    Ok(())
}

#[test]
fn backspace_at_cell_start_visits_the_previous_cell_without_editing_the_table()
-> Result<(), EditError> {
    let (mut session, ..) = two_by_two_table_session();
    let original = session.document().clone();
    let generation = session.document_generation();
    let mut first = session.selection().focus.clone();
    first.offset = 0;
    session.set_selection(Some(Selection {
        anchor: first.clone(),
        focus: first,
    }))?;
    let first_cell_backspace = session.run(Command::EditorKey(EditorKey::Backspace))?;
    assert!(!first_cell_backspace.document_changed);
    assert_eq!(session.document(), &original);
    for (tabs, target_column) in [(1, 0), (2, 1)] {
        let target_cell = table_from_session(&session).rows[0].cells[target_column]
            .id
            .clone();
        for _ in 0..tabs {
            session.run(Command::EditorKey(EditorKey::Tab))?;
        }
        let moved = session.run(Command::EditorKey(EditorKey::Backspace))?;
        assert!(moved.selection_changed && !moved.document_changed);
        assert_eq!(session.selection().focus.offset, 2);
        assert!(
            matches!(&session.selection().focus.story, StoryId::TableCell { cell_id, .. } if cell_id == &target_cell)
        );
        assert_eq!(session.document(), &original);
        assert_eq!(session.document_generation(), generation);
        assert!(!session.can_undo());
    }
    Ok(())
}

#[test]
fn backspace_in_the_first_cell_checks_content_in_other_cells() -> Result<(), EditError> {
    let mut session = Session::new(Document::blank())?;
    session.run(Command::InsertTable)?;
    session.run(Command::EditorKey(EditorKey::Tab))?;
    session.run(Command::InsertText("x".to_owned()))?;
    session.run(Command::EditorKey(EditorKey::ShiftTab))?;
    let before = session.document().clone();

    let effect = session.run(Command::EditorKey(EditorKey::Backspace))?;
    assert!(!effect.document_changed);
    assert_eq!(session.document(), &before);

    session.run(Command::EditorKey(EditorKey::Tab))?;
    session.run(Command::MoveCaret(Direction::Forward))?;
    session.run(Command::EditorKey(EditorKey::Backspace))?;
    session.run(Command::EditorKey(EditorKey::ShiftTab))?;
    let effect = session.run(Command::EditorKey(EditorKey::Backspace))?;
    assert!(effect.document_changed);
    assert!(
        session
            .document()
            .body
            .iter()
            .all(|block| !matches!(block, Block::Table(_)))
    );
    Ok(())
}

#[test]
fn backspace_preserves_a_table_with_persisted_nontext_content() -> Result<(), EditError> {
    let mut formatted = Paragraph::empty(NodeId::generate());
    formatted.language = Some("en".to_owned());
    let mut extended = Paragraph::empty(NodeId::generate());
    extended
        .extra
        .insert("custom".to_owned(), serde_json::json!(true));
    let page_break = Block::ExplicitBreak(caret_doc::ExplicitBreak {
        kind: "page".to_owned(),
        extra: Default::default(),
    });
    let mut aligned_cell = cell_with(vec![Block::Paragraph(Paragraph::empty(NodeId::generate()))]);
    aligned_cell.alignment = Some(caret_doc::BlockAlignment::Right);
    for protected_cell in [
        cell_with(vec![Block::Paragraph(formatted)]),
        cell_with(vec![Block::Paragraph(extended)]),
        cell_with(vec![page_break]),
        aligned_cell,
    ] {
        let (mut document, ..) =
            table_only_document(vec![Block::Paragraph(Paragraph::empty(NodeId::generate()))]);
        let Block::Table(table) = &mut document.body[0] else {
            return Err(EditError::InvalidPosition);
        };
        table.rows[0].cells.push(protected_cell);
        let mut session = Session::new(document.clone())?;
        let before = session.selection().clone();
        let effect = session.run(Command::EditorKey(EditorKey::Backspace))?;
        assert!(!effect.document_changed && !effect.selection_changed);
        assert_eq!(session.document(), &document);
        assert_eq!(session.selection(), &before);
    }
    Ok(())
}

#[test]
fn backspace_keeps_its_position_when_the_previous_cell_has_no_caret() -> Result<(), EditError> {
    let (mut document, ..) =
        table_only_document(vec![Block::ExplicitBreak(caret_doc::ExplicitBreak {
            kind: "page".to_owned(),
            extra: Default::default(),
        })]);
    let Block::Table(table) = &mut document.body[0] else {
        return Err(EditError::InvalidPosition);
    };
    let second = cell_with(vec![Block::Paragraph(paragraph_with("cell"))]);
    let second_id = second.id.clone();
    table.rows[0].cells.push(second);
    let mut session = Session::new(document.clone())?;
    assert_eq!(
        session.focused_table_cell().map(|cell| cell.cell_id),
        Some(second_id)
    );
    let before = session.selection().clone();
    let effect = session.run(Command::EditorKey(EditorKey::Backspace))?;
    assert!(!effect.document_changed && !effect.selection_changed);
    assert_eq!(session.document(), &document);
    assert_eq!(session.selection(), &before);
    Ok(())
}

#[test]
fn table_tab_and_shift_tab_move_between_cells_and_grow_the_last_row() {
    let mut document = Document::blank();
    let mut session = Session::new(document.clone())
        .unwrap_or_else(|error| panic!("blank session must open: {error}"));
    let _ = &mut document;
    let position = session.selection.focus.clone();
    session
        .set_selection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        }))
        .unwrap_or_else(|error| panic!("caret must be valid: {error}"));
    session
        .run(Command::InsertTable)
        .unwrap_or_else(|error| panic!("insert table must succeed: {error}"));
    let before = session.selection.focus.clone();
    let generation = session.document_generation();
    let effect = session
        .run(Command::EditorKey(EditorKey::Tab))
        .unwrap_or_else(|error| panic!("tab must succeed: {error}"));
    assert!(effect.selection_changed);
    assert_eq!(session.document_generation(), generation);
    assert_ne!(session.selection.focus.paragraph_id, before.paragraph_id);
    session
        .run(Command::EditorKey(EditorKey::ShiftTab))
        .unwrap_or_else(|error| panic!("shift-tab must succeed: {error}"));
    assert_eq!(session.document_generation(), generation);
    assert_eq!(session.selection.focus.paragraph_id, before.paragraph_id);

    // 移动到最后一个单元格后，Tab 增加一行并落到新行的首格。
    for _ in 0..4 {
        session
            .run(Command::EditorKey(EditorKey::Tab))
            .unwrap_or_else(|error| panic!("tab must succeed: {error}"));
    }
    let table = table_from_session(&session);
    assert_eq!(table.rows.len(), 3);
    assert_eq!(session.document_generation(), generation + 1);
}

#[test]
fn table_tab_and_backspace_use_the_block_boundary_owner_cell_without_editing()
-> Result<(), EditError> {
    let equation_id = NodeId::generate();
    let caret_math::ParsedMath::Tree(math_tree) =
        caret_math::parse("x", caret_math::MathInputKind::Equation)
            .map_err(|error| EditError::InvalidMath(error.to_string()))?
    else {
        return Err(EditError::InvalidPosition);
    };
    let equation = Block::Equation(caret_doc::Equation {
        id: equation_id.clone(),
        math_tree,
        extra: Default::default(),
    });
    let first = cell_with(vec![Block::Paragraph(paragraph_with("first"))]);
    let second = cell_with(vec![equation, Block::Paragraph(paragraph_with("second"))]);
    let title = paragraph_with("third");
    let title_id = title.id.clone();
    let third = cell_with(vec![Block::Environment(BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: Default::default(),
        title: Some(title),
        children: vec![Block::Paragraph(paragraph_with("body"))],
        alignment: None,
        extra: Default::default(),
    })]);
    let table = Table {
        id: NodeId::generate(),
        alignment_ranges: Vec::new(),
        rows: vec![TableRow {
            id: NodeId::generate(),
            cells: vec![first, second, third],
        }],
    };
    let table_id = table.id.clone();
    let mut document = Document::blank();
    document.body = vec![
        Block::Table(table),
        Block::Paragraph(paragraph_with("outside")),
    ];
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("table document must open: {error}"));

    assert_eq!(
        session.focused_table_cell().map(|cell| cell.cell_index),
        Some(0)
    );
    let before = session.document().clone();
    let generation = session.document_generation();
    let effect = session.run(Command::EditorKey(EditorKey::Tab))?;
    assert!(effect.selection_changed);
    assert!(!effect.document_changed);
    assert_eq!(
        session.block_boundary_exit(),
        Some((equation_id.clone(), Direction::Backward))
    );
    assert_eq!(
        session.focused_table_cell().map(|cell| cell.cell_index),
        Some(1)
    );
    let effect = session.run(Command::EditorKey(EditorKey::Tab))?;
    assert!(effect.selection_changed);
    assert!(!effect.document_changed);
    assert_eq!(session.document(), &before);
    assert_eq!(session.document_generation(), generation);
    assert_eq!(
        session.focused_table_cell().map(|cell| cell.cell_index),
        Some(2)
    );

    assert_eq!(session.selection().focus.paragraph_id, title_id);
    assert!(
        session
            .run(Command::EditorKey(EditorKey::Backspace))?
            .selection_changed
    );
    assert_eq!(
        session.focused_table_cell().map(|cell| cell.cell_index),
        Some(1)
    );
    session.run(Command::EditorKey(EditorKey::Tab))?;
    session.run(Command::EditorKey(EditorKey::ShiftTab))?;
    assert_eq!(session.document(), &before);
    assert_eq!(session.document_generation(), generation);
    assert_eq!(
        session.focused_table_cell().map(|cell| cell.cell_index),
        Some(1)
    );
    session.run(Command::EditorKey(EditorKey::ShiftTab))?;
    for key in [EditorKey::ShiftTab, EditorKey::Backspace] {
        session.run(Command::EditorKey(EditorKey::Tab))?;
        assert_eq!(
            session.block_boundary_exit(),
            Some((equation_id.clone(), Direction::Backward))
        );
        let effect = session.run(Command::EditorKey(key))?;
        assert!(effect.selection_changed);
        assert_eq!(
            session.focused_table_cell().map(|cell| cell.cell_index),
            Some(0)
        );
    }
    assert_eq!(session.document(), &before);
    assert_eq!(session.document_generation(), generation);

    // 表格块本身的边界属于外层容器，借用的段落位置不能伪装成单元格焦点。
    session.park_at_block_edge(table_id, Direction::Forward)?;
    assert_eq!(session.focused_table_cell(), None);
    let table_before = session.document().body[0].clone();
    let generation = session.document_generation();
    session.run(Command::EditorKey(EditorKey::Tab))?;
    assert_eq!(session.document().body[0], table_before);
    assert_eq!(session.document_generation(), generation + 1);
    assert_eq!(session.focused_table_cell(), None);
    Ok(())
}

#[test]
fn equivalent_text_flow_shapes_keep_grapheme_navigation_and_edit_semantics_after_cdoc_roundtrip() {
    use caret_doc::{CdocFile, FlowContent, InlineEnvironment, InlineEnvironmentKind, open};

    fn run(text: &str) -> Run {
        Run {
            text: text.to_owned(),
            language: None,
            props: Default::default(),
            extra: Default::default(),
        }
    }

    fn text_flow(runs: Vec<Run>) -> ParagraphContent {
        ParagraphContent::Text(TextFlow {
            runs,
            extra: Default::default(),
        })
    }

    fn paragraph(inlines: Vec<ParagraphContent>) -> Document {
        let mut paragraph = Paragraph::empty(NodeId::generate());
        paragraph.inlines = inlines;
        Document {
            body: vec![Block::Paragraph(paragraph)],
            ..Document::blank()
        }
    }

    fn roundtrip_document(document: &Document) -> Document {
        let bytes = CdocFile::new(document.clone())
            .and_then(|file| file.to_bytes())
            .unwrap_or_else(|error| panic!("cdoc encoding failed: {error}"));
        let opened = open(&bytes).unwrap_or_else(|error| panic!("cdoc opening failed: {error}"));
        let caret_doc::OpenedDocument::Editable(file) = opened else {
            panic!("known text document must open for editing");
        };
        file.document().clone()
    }

    fn set_caret(session: &mut Session, paragraph_id: &NodeId, offset: usize) {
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
            .unwrap_or_else(|error| panic!("setting caret at {offset} failed: {error}"));
    }

    let mut bold_run = run("a");
    bold_run
        .props
        .insert("underline".to_owned(), serde_json::json!(true));
    let mut bold_right = run("b");
    bold_right
        .props
        .insert("underline".to_owned(), serde_json::json!(true));
    let mut language_empty = run("");
    language_empty.language = Some("fr".to_owned());
    language_empty
        .extra
        .insert("vendorTag".to_owned(), serde_json::json!("keep"));
    let wrapped = InlineEnvironment {
        id: NodeId::generate(),
        kind: InlineEnvironmentKind::Bold,
        definition_id: None,
        props: Default::default(),
        children: vec![text_flow(vec![run("a"), run("b")])],
        extra: Default::default(),
    };
    let explicit_environment_document = paragraph(vec![FlowContent::Environment(wrapped)]);
    assert_eq!(
        roundtrip_document(&explicit_environment_document),
        explicit_environment_document,
        "opening must preserve the explicit InlineEnvironment and its identity"
    );

    let cases = [
        (
            "single TextFlow and Run",
            paragraph(vec![text_flow(vec![run("ab")])]),
            "ab",
            vec![0, 1, 2],
        ),
        (
            "adjacent same-property Runs and default empty Run",
            paragraph(vec![text_flow(vec![
                bold_run,
                run(""),
                bold_right,
                run(""),
            ])]),
            "ab",
            vec![0, 1, 2],
        ),
        (
            "adjacent TextFlows and metadata-bearing empty Run",
            paragraph(vec![
                text_flow(vec![run("a"), language_empty]),
                text_flow(vec![run("b")]),
            ]),
            "ab",
            vec![0, 1, 2],
        ),
        (
            "combining grapheme split across Runs",
            paragraph(vec![text_flow(vec![run("e"), run("\u{301}")])]),
            "e\u{301}",
            vec![0, "e\u{301}".len()],
        ),
        (
            "combining grapheme split across adjacent TextFlows",
            paragraph(vec![
                text_flow(vec![run("e")]),
                text_flow(vec![run("\u{301}")]),
            ]),
            "e\u{301}",
            vec![0, "e\u{301}".len()],
        ),
    ];

    for (shape, input_document, expected_text, boundaries) in cases {
        let decoded_document = roundtrip_document(&input_document);
        assert_eq!(
            decoded_document, input_document,
            "{shape}: opening rewrote the tree"
        );
        let paragraph_id = match &decoded_document.body[0] {
            Block::Paragraph(paragraph) => paragraph.id.clone(),
            _ => panic!("{shape}: expected a paragraph"),
        };
        let mut session = Session::new(decoded_document)
            .unwrap_or_else(|error| panic!("{shape}: session creation failed: {error}"));

        set_caret(&mut session, &paragraph_id, boundaries[0]);
        for expected in boundaries.iter().copied().skip(1) {
            session
                .run(Command::MoveCaret(Direction::Forward))
                .unwrap_or_else(|error| panic!("{shape}: forward movement failed: {error}"));
            assert_eq!(
                session.selection().focus.offset,
                expected,
                "{shape}: forward stop"
            );
        }
        for expected in boundaries.iter().rev().copied().skip(1) {
            session
                .run(Command::MoveCaret(Direction::Backward))
                .unwrap_or_else(|error| panic!("{shape}: backward movement failed: {error}"));
            assert_eq!(
                session.selection().focus.offset,
                expected,
                "{shape}: backward stop"
            );
        }

        let Some(&end) = boundaries.last() else {
            panic!("{shape}: expected an end boundary");
        };
        let reverse_selection = Selection {
            anchor: Pos {
                story: StoryId::Body,
                paragraph_id: paragraph_id.clone(),
                offset: end,
                affinity: Affinity::Upstream,
            },
            focus: Pos {
                story: StoryId::Body,
                paragraph_id: paragraph_id.clone(),
                offset: 0,
                affinity: Affinity::Downstream,
            },
        };
        session
            .run(Command::SetSelection(Some(reverse_selection.clone())))
            .unwrap_or_else(|error| panic!("{shape}: setting reverse selection failed: {error}"));
        assert_eq!(
            session.selection(),
            &reverse_selection,
            "{shape}: selection direction"
        );

        let insertion_offset = boundaries.get(1).copied().unwrap_or(end);
        set_caret(&mut session, &paragraph_id, insertion_offset);
        session
            .run(Command::InsertText("X".to_owned()))
            .unwrap_or_else(|error| panic!("{shape}: insertion failed: {error}"));
        let inserted = format!(
            "{}X{}",
            &expected_text[..insertion_offset],
            &expected_text[insertion_offset..]
        );
        assert_eq!(
            paragraph_text(&session, 0),
            inserted,
            "{shape}: inserted text"
        );
        session
            .run(Command::Delete(Direction::Backward))
            .unwrap_or_else(|error| panic!("{shape}: deleting inserted text failed: {error}"));
        assert_eq!(
            paragraph_text(&session, 0),
            expected_text,
            "{shape}: delete result"
        );
        session
            .run(Command::Undo)
            .unwrap_or_else(|error| panic!("{shape}: undo failed: {error}"));
        assert_eq!(
            paragraph_text(&session, 0),
            inserted,
            "{shape}: undo result"
        );
        session
            .run(Command::Redo)
            .unwrap_or_else(|error| panic!("{shape}: redo failed: {error}"));
        assert_eq!(
            paragraph_text(&session, 0),
            expected_text,
            "{shape}: redo result"
        );

        set_caret(&mut session, &paragraph_id, end);
        let before_grapheme_delete_document = session.document().clone();
        let before_grapheme_delete_selection = session.selection().clone();
        session
            .run(Command::Delete(Direction::Backward))
            .unwrap_or_else(|error| panic!("{shape}: deleting prior grapheme failed: {error}"));
        let after_grapheme_delete_document = session.document().clone();
        let after_grapheme_delete_selection = session.selection().clone();
        let without_last_grapheme = &expected_text[..boundaries[boundaries.len() - 2]];
        assert_eq!(
            paragraph_text(&session, 0),
            without_last_grapheme,
            "{shape}: backward deletion must remove one grapheme"
        );
        session
            .run(Command::Undo)
            .unwrap_or_else(|error| panic!("{shape}: undoing grapheme deletion failed: {error}"));
        assert_eq!(
            session.document(),
            &before_grapheme_delete_document,
            "{shape}: undo restores the exact pre-delete tree"
        );
        assert_eq!(
            session.selection(),
            &before_grapheme_delete_selection,
            "{shape}: undo restores selection and affinity"
        );
        assert_eq!(
            paragraph_text(&session, 0),
            expected_text,
            "{shape}: restored text"
        );
        session
            .run(Command::Redo)
            .unwrap_or_else(|error| panic!("{shape}: redoing grapheme deletion failed: {error}"));
        assert_eq!(
            session.document(),
            &after_grapheme_delete_document,
            "{shape}: redo restores its committed tree"
        );
        assert_eq!(
            session.selection(),
            &after_grapheme_delete_selection,
            "{shape}: redo restores selection and affinity"
        );

        let reopened_document = roundtrip_document(session.document());
        let mut reopened = Session::new(reopened_document)
            .unwrap_or_else(|error| panic!("{shape}: reopened session failed: {error}"));
        assert_eq!(
            paragraph_text(&reopened, 0),
            without_last_grapheme,
            "{shape}: semantic text after save and reopen"
        );
        let reopened_id = reopened.selection().focus.paragraph_id.clone();
        set_caret(&mut reopened, &reopened_id, 0);
        assert_eq!(
            reopened.selection().focus.offset,
            0,
            "{shape}: reopened caret starts on a valid UTF-8 boundary"
        );
        for expected in boundaries
            .iter()
            .copied()
            .take(boundaries.len() - 1)
            .skip(1)
        {
            reopened
                .run(Command::MoveCaret(Direction::Forward))
                .unwrap_or_else(|error| {
                    panic!("{shape}: reopened forward movement failed: {error}")
                });
            assert_eq!(
                reopened.selection().focus.offset,
                expected,
                "{shape}: reopened forward stop"
            );
        }
    }

    let mut underlined_left = run("a");
    underlined_left
        .props
        .insert("underline".to_owned(), serde_json::json!(true));
    let mut underlined_right = run("b");
    underlined_right
        .props
        .insert("underline".to_owned(), serde_json::json!(true));
    let document = paragraph(vec![text_flow(vec![
        underlined_left,
        run(""),
        underlined_right,
    ])]);
    let paragraph_id = match &document.body[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => panic!("underline boundary case requires a paragraph"),
    };
    let mut session = Session::new(roundtrip_document(&document))
        .unwrap_or_else(|error| panic!("underline boundary session failed: {error}"));
    set_caret(&mut session, &paragraph_id, 1);
    let view = session
        .current_environment_view()
        .unwrap_or_else(|error| panic!("underline environment lookup failed: {error}"));
    let underline = view
        .innermost_inline()
        .unwrap_or_else(|| panic!("continuous underline property range is missing"));
    assert_eq!(underline.kind, EnvironmentKind::Underline);
    assert_eq!(underline.source, EnvironmentSource::RunProperty);
    let range = underline
        .inline_range
        .as_ref()
        .unwrap_or_else(|| panic!("underline property range is missing"));
    assert_eq!((range.start_utf8, range.end_utf8), (0, 2));

    let before_input_document = session.document().clone();
    let before_input_selection = session.selection().clone();
    session
        .run(Command::InsertText("X".to_owned()))
        .unwrap_or_else(|error| panic!("typing into continuous underline failed: {error}"));
    assert_eq!(paragraph_text(&session, 0), "aXb");
    let Block::Paragraph(inserted_paragraph) = &session.document().body[0] else {
        panic!("underline edit must keep a paragraph");
    };
    let inserted_run = inserted_paragraph
        .inlines
        .iter()
        .filter_map(|content| match content {
            ParagraphContent::Text(flow) => Some(&flow.runs),
            _ => None,
        })
        .flatten()
        .find(|run| run.text.contains('X'))
        .unwrap_or_else(|| panic!("inserted X must remain in a text Run"));
    assert_eq!(
        inserted_run.props.get("underline"),
        Some(&serde_json::json!(true)),
        "typed text inherits underline across the empty Run"
    );
    let after_input_document = session.document().clone();
    let after_input_selection = session.selection().clone();
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("undoing underlined input failed: {error}"));
    assert_eq!(session.document(), &before_input_document);
    assert_eq!(session.selection(), &before_input_selection);
    session
        .run(Command::Redo)
        .unwrap_or_else(|error| panic!("redoing underlined input failed: {error}"));
    assert_eq!(session.document(), &after_input_document);
    assert_eq!(session.selection(), &after_input_selection);
}

#[test]
fn table_tab_adds_a_row_from_a_block_edge_and_restores_the_edge_on_undo() -> Result<(), EditError> {
    let equation_id = NodeId::generate();
    let caret_math::ParsedMath::Tree(math_tree) =
        caret_math::parse("x", caret_math::MathInputKind::Equation)
            .map_err(|error| EditError::InvalidMath(error.to_string()))?
    else {
        return Err(EditError::InvalidPosition);
    };
    let (document, _, _, _) = table_only_document(vec![
        Block::Equation(caret_doc::Equation {
            id: equation_id.clone(),
            math_tree,
            extra: Default::default(),
        }),
        Block::Paragraph(paragraph_with("cell")),
    ]);
    let document_before = document.clone();
    let mut session = Session::new(document)?;
    session.park_at_block_edge(equation_id.clone(), Direction::Backward)?;
    let generation = session.document_generation();
    let effect = session.run(Command::EditorKey(EditorKey::Tab))?;
    assert!(effect.document_changed && effect.selection_changed);
    assert_eq!(session.document_generation(), generation + 1);
    assert_eq!(table_from_session(&session).rows.len(), 2);
    assert_eq!(
        session.focused_table_cell().map(|cell| cell.row_index),
        Some(1)
    );
    assert!(session.block_boundary_exit().is_none());
    let target = session.selection().focus.clone();

    session.run(Command::Undo)?;
    assert_eq!(session.document(), &document_before);
    assert_eq!(
        session.block_boundary_exit(),
        Some((equation_id, Direction::Backward))
    );
    session.run(Command::Redo)?;
    assert_eq!(table_from_session(&session).rows.len(), 2);
    assert_eq!(session.selection().focus, target);
    assert!(session.block_boundary_exit().is_none());
    Ok(())
}

#[test]
fn table_row_and_column_commands_are_atomic_and_undoable() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session must open: {error}"));
    session
        .run(Command::InsertTable)
        .unwrap_or_else(|error| panic!("insert table must succeed: {error}"));

    session
        .run(Command::TableInsertRow(crate::editing::Direction::Forward))
        .unwrap_or_else(|error| panic!("insert row must succeed: {error}"));
    assert_eq!(table_from_session(&session).rows.len(), 3);
    session
        .run(Command::TableDeleteRow)
        .unwrap_or_else(|error| panic!("delete row must succeed: {error}"));
    assert_eq!(table_from_session(&session).rows.len(), 2);

    session
        .run(Command::TableInsertColumn(
            crate::editing::Direction::Forward,
        ))
        .unwrap_or_else(|error| panic!("insert column must succeed: {error}"));
    assert_eq!(table_from_session(&session).rows[0].cells.len(), 3);
    session
        .run(Command::TableDeleteColumn)
        .unwrap_or_else(|error| panic!("delete column must succeed: {error}"));
    assert_eq!(table_from_session(&session).rows[0].cells.len(), 2);

    for _ in 0..4 {
        session
            .run(Command::Undo)
            .unwrap_or_else(|error| panic!("table command undo must succeed: {error}"));
    }
    assert_eq!(table_from_session(&session).rows.len(), 2);
    assert_eq!(table_from_session(&session).rows[0].cells.len(), 2);
}

#[test]
fn section_body_into_title_merge_keeps_environment_view_resolvable() {
    use caret_doc::{BlockEnvironment, BlockEnvironmentKind};
    let title_id = NodeId::generate();
    let body_id = NodeId::generate();
    let environment_id = NodeId::generate();
    let mut title = Paragraph::empty(title_id.clone());
    title.inlines = vec![text_flow(Run {
        text: "Heading".to_owned(),
        language: None,
        props: Default::default(),
        extra: Default::default(),
    })];
    let mut body = Paragraph::empty(body_id.clone());
    body.inlines = vec![text_flow(Run {
        text: "body".to_owned(),
        language: None,
        props: Default::default(),
        extra: Default::default(),
    })];
    let mut document = Document::blank();
    document.body = vec![
        Block::Paragraph(Paragraph::empty(NodeId::generate())),
        Block::Environment(BlockEnvironment {
            id: environment_id,
            kind: BlockEnvironmentKind::Section,
            definition_id: None,
            props: Default::default(),
            title: Some(title),
            children: vec![Block::Paragraph(body)],
            alignment: None,
            extra: Default::default(),
        }),
    ];
    let mut session = Session::new(document)
        .unwrap_or_else(|error| panic!("section document must open: {error}"));
    let position = Pos {
        story: StoryId::Body,
        paragraph_id: body_id,
        offset: 0,
        affinity: Affinity::Downstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        }))
        .unwrap_or_else(|error| panic!("body caret must be valid: {error}"));
    session
        .run(Command::Delete(crate::editing::Direction::Backward))
        .unwrap_or_else(|error| panic!("title merge must succeed: {error}"));
    let focus = session.selection.focus.clone();
    assert!(
        session.paragraph_index.contains_key(&focus.paragraph_id),
        "merged focus paragraph must stay indexed: {focus:?}"
    );
    session
        .current_environment_view()
        .unwrap_or_else(|error| panic!("environment view must resolve after merge: {error}"));
}

#[test]
fn section_creation_then_enter_keeps_environment_view_resolvable() {
    use caret_doc::InlineEnvironmentKind;
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session must open: {error}"));
    session
        .run(Command::InsertText("Heading".to_owned()))
        .unwrap_or_else(|error| panic!("heading text must insert: {error}"));
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line must begin: {error}"));
    session
        .run(Command::TypeCommandLine("section".to_owned()))
        .unwrap_or_else(|error| panic!("command line must type: {error}"));
    session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("command line must accept: {error}"));
    session
        .run(Command::EditorKey(EditorKey::Enter))
        .unwrap_or_else(|error| panic!("enter must succeed: {error}"));
    let focus = session.selection.focus.clone();
    assert!(
        session.paragraph_index.contains_key(&focus.paragraph_id),
        "focus paragraph must be indexed: {focus:?}"
    );
    session
        .current_environment_view()
        .unwrap_or_else(|error| panic!("environment view must resolve: {error}"));
    let _ = InlineEnvironmentKind::Bold;
}

#[test]
fn table_cell_math_insertion_edits_inside_the_cell() {
    let (document, table_id, row_id, cell_id, paragraph_id) = table_document_for_session();
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("table document must open: {error}"));
    let story = StoryId::TableCell {
        table_id: table_id.clone(),
        row_id: row_id.clone(),
        cell_id: cell_id.clone(),
    };
    let position = Pos {
        story,
        paragraph_id: paragraph_id.clone(),
        offset: 3,
        affinity: Affinity::Downstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        }))
        .unwrap_or_else(|error| panic!("cell caret must be valid: {error}"));
    session
        .run(Command::InsertInlineMath("x".to_owned()))
        .unwrap_or_else(|error| panic!("cell inline math must insert: {error}"));
    let cell_blocks = caret_structure::block_list_by_table_cell(
        &session.document.body,
        &[],
        &table_id,
        &row_id,
        &cell_id,
    )
    .unwrap_or_else(|| panic!("cell blocks must resolve"));
    assert!(cell_blocks.iter().any(|block| {
        match block {
            Block::Paragraph(paragraph) => paragraph
                .inlines
                .iter()
                .any(|node| matches!(node, ParagraphContent::Math(_))),
            _ => false,
        }
    }));
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("cell inline math undo must succeed: {error}"));

    session
        .insert_display_math(true)
        .unwrap_or_else(|error| panic!("cell align must insert: {error}"));
    let cell_blocks = caret_structure::block_list_by_table_cell(
        &session.document.body,
        &[],
        &table_id,
        &row_id,
        &cell_id,
    )
    .unwrap_or_else(|| panic!("cell blocks must resolve"));
    assert!(
        cell_blocks
            .iter()
            .any(|block| matches!(block, Block::Align(_))),
        "align block must live inside the cell"
    );
}

#[test]
fn table_column_limit_failure_keeps_document_and_generation_unchanged() {
    let cells = (0..63)
        .map(|_| TableCell {
            id: NodeId::generate(),
            alignment: None,
            blocks: vec![Block::Paragraph(Paragraph::empty(NodeId::generate()))],
        })
        .collect::<Vec<_>>();
    let row = TableRow {
        id: NodeId::generate(),
        cells,
    };
    let table = Table {
        id: NodeId::generate(),
        alignment_ranges: Vec::new(),
        rows: vec![row],
    };
    let table_id = table.id.clone();
    let row_id = table.rows[0].id.clone();
    let cell_id = table.rows[0].cells[0].id.clone();
    let paragraph_id = match &table.rows[0].cells[0].blocks[0] {
        Block::Paragraph(paragraph) => paragraph.id.clone(),
        _ => panic!("cell fixture must hold a paragraph"),
    };
    let mut document = Document::blank();
    document.body.push(Block::Table(table));
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("table document must open: {error}"));
    let position = Pos {
        story: StoryId::TableCell {
            table_id: table_id.clone(),
            row_id,
            cell_id,
        },
        paragraph_id,
        offset: 0,
        affinity: Affinity::Downstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        }))
        .unwrap_or_else(|error| panic!("cell caret must be valid: {error}"));
    let before = session.document().clone();
    let generation = session.document_generation();
    assert!(matches!(
        session.run(Command::TableInsertColumn(
            crate::editing::Direction::Forward
        )),
        Err(EditError::InvalidDocument(_))
    ));
    assert_eq!(session.document(), &before);
    assert_eq!(session.document_generation(), generation);
    assert!(!session.can_undo());
}

fn paragraph_with(text: &str) -> Paragraph {
    let mut paragraph = Paragraph::empty(NodeId::generate());
    paragraph.inlines = vec![text_flow(Run {
        text: text.to_owned(),
        language: None,
        props: Default::default(),
        extra: Default::default(),
    })];
    paragraph
}

fn cell_with(blocks: Vec<Block>) -> TableCell {
    TableCell {
        alignment: None,
        id: NodeId::generate(),
        blocks,
    }
}

fn table_only_document(cell_blocks: Vec<Block>) -> (Document, NodeId, NodeId, NodeId) {
    let cell = cell_with(cell_blocks);
    let row = TableRow {
        id: NodeId::generate(),
        cells: vec![cell.clone()],
    };
    let table = Table {
        id: NodeId::generate(),
        alignment_ranges: Vec::new(),
        rows: vec![row.clone()],
    };
    let table_id = table.id.clone();
    let row_id = row.id.clone();
    let cell_id = cell.id.clone();
    let mut document = Document::blank();
    document.body = vec![Block::Table(table)];
    (document, table_id, row_id, cell_id)
}

#[test]
fn table_only_document_opens_and_accepts_typing() {
    let (document, table_id, row_id, cell_id) =
        table_only_document(vec![Block::Paragraph(paragraph_with("cell"))]);
    let mut session = Session::new(document)
        .unwrap_or_else(|error| panic!("table-only document must open: {error}"));
    assert!(matches!(
        session.selection.focus.story,
        StoryId::TableCell { .. }
    ));
    session
        .run(Command::InsertText("X".to_owned()))
        .unwrap_or_else(|error| panic!("typing in table-only document must succeed: {error}"));
    let cell_blocks = caret_structure::block_list_by_table_cell(
        &session.document.body,
        &[],
        &table_id,
        &row_id,
        &cell_id,
    )
    .unwrap_or_else(|| panic!("cell blocks must resolve"));
    assert_eq!(cell_blocks.len(), 1);
}

#[test]
fn table_structure_navigation_does_not_touch_history_or_generation() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("blank session must open: {error}"));
    session
        .run(Command::InsertTable)
        .unwrap_or_else(|error| panic!("insert table must succeed: {error}"));
    let generation = session.document_generation();
    let effect = session
        .run(Command::MoveStructure(crate::editing::Direction::Forward))
        .unwrap_or_else(|error| panic!("cell structure move must succeed: {error}"));
    assert!(effect.selection_changed);
    assert!(!effect.document_changed);
    assert_eq!(session.document_generation(), generation);
    // 结构移动没有制造历史步：一次 Undo 仍应撤销插入表格。
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("undo must succeed: {error}"));
    assert!(
        !session
            .document
            .body
            .iter()
            .any(|block| matches!(block, Block::Table(_)))
    );
}

#[test]
fn table_vertical_boundary_parks_before_a_noneditable_neighbour() {
    let (mut document, table_id, ..) =
        table_only_document(vec![Block::Paragraph(paragraph_with("cell"))]);
    document
        .body
        .push(Block::ExplicitBreak(caret_doc::ExplicitBreak {
            kind: "page".to_owned(),
            extra: Default::default(),
        }));
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("table document must open: {error}"));
    let generation = session.document_generation();
    session
        .run(Command::EditorKey(EditorKey::DownArrow {
            candidate: None,
            extend: false,
            structure: true,
        }))
        .unwrap_or_else(|error| panic!("structure down must park: {error}"));
    assert_eq!(
        session.block_boundary_exit(),
        Some((table_id, Direction::Forward))
    );
    assert_eq!(session.document_generation(), generation);
}

#[test]
fn copy_preserves_a_table_covered_by_surrounding_paragraph_endpoints() {
    let (mut document, ..) = table_only_document(vec![Block::Paragraph(paragraph_with("cell"))]);
    let first = paragraph_with("first");
    let second = paragraph_with("second");
    let trailing = paragraph_with("trailing");
    let after_opaque = paragraph_with("after opaque");
    let first_id = first.id.clone();
    let second_id = second.id.clone();
    let trailing_id = trailing.id.clone();
    let after_opaque_id = after_opaque.id.clone();
    document.body = vec![
        Block::Paragraph(first),
        Block::Paragraph(second),
        document.body[0].clone(),
        Block::Paragraph(trailing),
        Block::Opaque(caret_doc::OpaqueNode {
            raw: serde_json::json!({"type":"foreignBlock"}),
        }),
        Block::Paragraph(after_opaque),
    ];
    let mut session =
        Session::new(document).unwrap_or_else(|error| panic!("table document must open: {error}"));
    let position = |paragraph_id: &NodeId, offset: usize| Pos {
        story: StoryId::Body,
        paragraph_id: paragraph_id.clone(),
        offset,
        affinity: Affinity::Downstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: position(&first_id, 0),
            focus: position(&second_id, 1),
        }))
        .unwrap_or_else(|error| panic!("selection before table must be valid: {error}"));
    let copied = session
        .copy_clipboard_fragment()
        .unwrap_or_else(|error| panic!("copy before table must succeed: {error}"))
        .unwrap_or_else(|| panic!("copy must produce a fragment"));
    assert_eq!(copied.fragment.blocks.len(), 2);
    assert!(matches!(
        copied.fragment.blocks.as_slice(),
        [Block::Paragraph(_), Block::Paragraph(_)]
    ));

    session
        .set_selection(Some(Selection {
            anchor: position(&first_id, 0),
            focus: position(&trailing_id, 0),
        }))
        .unwrap_or_else(|error| panic!("spanning selection must be valid: {error}"));
    let copied = session
        .copy_clipboard_fragment()
        .unwrap_or_else(|error| panic!("spanning table copy should succeed: {error}"))
        .unwrap_or_else(|| panic!("spanning table range should produce a fragment"));
    assert_eq!(
        copied.fragment.shape,
        caret_doc::ClipboardFragmentShape::Blocks
    );
    assert!(matches!(
        copied.fragment.blocks.as_slice(),
        [Block::Paragraph(_), Block::Paragraph(_), Block::Table(_)]
    ));
    assert_eq!(copied.plain_text, "first\nsecond\ncell");

    session
        .set_selection(Some(Selection {
            anchor: position(&first_id, 0),
            focus: position(&after_opaque_id, 0),
        }))
        .unwrap_or_else(|error| panic!("selection across opaque block must be valid: {error}"));
    assert!(matches!(
        session.copy_clipboard_fragment(),
        Err(EditError::UnsupportedOpaqueContent)
    ));
}

#[test]
fn table_cell_environment_title_split_keeps_cell_story() {
    use caret_doc::{BlockEnvironment, BlockEnvironmentKind};
    let title = paragraph_with("Title");
    let title_id = title.id.clone();
    let environment_id = NodeId::generate();
    let environment = BlockEnvironment {
        id: environment_id.clone(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: Default::default(),
        title: Some(title),
        children: vec![Block::Paragraph(paragraph_with("body"))],
        alignment: None,
        extra: Default::default(),
    };
    let (document, ..) = table_only_document(vec![Block::Environment(environment)]);
    let mut session = Session::new(document)
        .unwrap_or_else(|error| panic!("cell environment document must open: {error}"));
    let position = Pos {
        story: StoryId::EnvironmentTitle(environment_id),
        paragraph_id: title_id,
        offset: 5,
        affinity: Affinity::Downstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        }))
        .unwrap_or_else(|error| panic!("cell title caret must be valid: {error}"));
    session
        .run(Command::InsertParagraphBreak)
        .unwrap_or_else(|error| panic!("cell title split must succeed: {error}"));
    assert!(
        matches!(session.selection.focus.story, StoryId::TableCell { .. }),
        "split focus must inherit the cell story"
    );
    session
        .run(Command::InsertText("X".to_owned()))
        .unwrap_or_else(|error| panic!("typing after cell title split must succeed: {error}"));
}

#[test]
fn table_cell_inline_math_can_enter_math_edit() {
    let inline = serde_json::json!({"type":"paragraph","id":"cell-paragraph","inlines":[
        {"type":"text","runs":[{"text":"x","props":{}}]},
        {"type":"inlineMath","id":"inline-1","mathTree":{
            "schemaVersion": caret_doc::MATH_TREE_SCHEMA_VERSION,
            "root": {"id":"math-root","content": []}
        }}
    ]});
    let paragraph: Paragraph = serde_json::from_value(inline)
        .unwrap_or_else(|error| panic!("inline math paragraph must parse: {error}"));
    let (document, ..) = table_only_document(vec![Block::Paragraph(paragraph.clone())]);
    let mut session = Session::new(document)
        .unwrap_or_else(|error| panic!("cell inline math document must open: {error}"));
    let position = Pos {
        story: session.selection.focus.story.clone(),
        paragraph_id: paragraph.id.clone(),
        offset: 4,
        affinity: Affinity::Upstream,
    };
    session
        .set_selection(Some(Selection {
            anchor: position.clone(),
            focus: position,
        }))
        .unwrap_or_else(|error| panic!("cell inline math caret must be valid: {error}"));
    session
        .run(Command::EnterMath(crate::editing::Direction::Backward))
        .unwrap_or_else(|error| panic!("cell inline math must enter edit: {error}"));
    session
        .run(Command::EditorKey(EditorKey::Escape))
        .unwrap_or_else(|error| panic!("cell inline math must exit edit: {error}"));
}

#[test]
fn table_command_inside_cell_is_unavailable_without_error() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("session must open: {error}"));
    session
        .run(Command::InsertTable)
        .unwrap_or_else(|error| panic!("table must insert: {error}"));
    let generation = session.document_generation();
    session
        .run(Command::BeginCommandLine)
        .unwrap_or_else(|error| panic!("command line must start: {error}"));
    session
        .run(Command::TypeCommandLine("table".to_owned()))
        .unwrap_or_else(|error| panic!("table query must type: {error}"));
    session
        .run(Command::AcceptCommandLine)
        .unwrap_or_else(|error| panic!("unavailable table command must not error: {error}"));
    assert_eq!(session.document_generation(), generation);
}

#[test]
fn table_insertion_key_inside_cell_is_ignored_without_document_change() {
    let mut session = Session::new(Document::blank())
        .unwrap_or_else(|error| panic!("session must open: {error}"));
    session
        .run(Command::InsertTable)
        .unwrap_or_else(|error| panic!("table must insert: {error}"));
    let before = session.document().clone();
    let generation = session.document_generation();
    assert!(
        session
            .run(Command::EditorKey(EditorKey::InsertTable))
            .is_ok(),
        "unavailable table insertion key must be a no-op, not a QML error"
    );
    assert_eq!(session.document(), &before);
    assert_eq!(session.document_generation(), generation);
}

#[test]
fn table_block_edges_share_selection_deletion_and_undo() {
    let (mut session, table_id, ..) = two_by_two_table_session();
    let document = session.document().clone();
    let generation = session.document_generation();

    run_ok(&mut session, Command::EditorKey(EditorKey::Escape));
    assert_eq!(
        session.block_boundary_exit(),
        Some((table_id.clone(), Direction::Forward))
    );
    assert_eq!(session.document_generation(), generation);

    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::LeftArrow {
            candidate: None,
            extend: true,
        }),
    );
    assert!(matches!(
        session.structure_selection_range(),
        Some((
            DocumentRangeEndpoint::BlockEdge { block_id: anchor, side: Direction::Forward },
            DocumentRangeEndpoint::BlockEdge { block_id: focus, side: Direction::Backward },
        )) if anchor == &table_id && focus == &table_id
    ));

    run_ok(&mut session, Command::EditorKey(EditorKey::Backspace));
    assert!(
        !session
            .document()
            .body
            .iter()
            .any(|block| matches!(block, Block::Table(_)))
    );
    run_ok(&mut session, Command::Undo);
    assert_eq!(session.document(), &document);
}

#[test]
fn selecting_a_formula_in_a_cell_deletes_only_that_block() -> Result<(), EditError> {
    let outside_id = NodeId::generate();
    let inside_id = NodeId::generate();
    let equation = |id: NodeId| {
        let caret_math::ParsedMath::Tree(math_tree) =
            caret_math::parse("x", caret_math::MathInputKind::Equation)
                .map_err(|error| EditError::InvalidMath(error.to_string()))?
        else {
            return Err(EditError::InvalidPosition);
        };
        Ok(Block::Equation(caret_doc::Equation {
            id,
            math_tree,
            extra: Default::default(),
        }))
    };
    for formula_only in [false, true] {
        let mut blocks = vec![equation(inside_id.clone())?];
        if !formula_only {
            blocks.push(Block::Paragraph(paragraph_with("cell")));
        }
        let (mut document, table_id, ..) = table_only_document(blocks);
        let Block::Table(table) = &mut document.body[0] else {
            return Err(EditError::InvalidPosition);
        };
        table.rows[0]
            .cells
            .push(cell_with(vec![Block::Paragraph(paragraph_with("next"))]));
        document.body.insert(0, equation(outside_id.clone())?);
        document
            .body
            .insert(1, Block::Paragraph(paragraph_with("outside")));
        let mut session = Session::new(document.clone())?;
        session.park_at_block_edge(inside_id.clone(), Direction::Backward)?;
        let right = |extend| {
            Command::EditorKey(EditorKey::RightArrow {
                candidate: None,
                extend,
            })
        };
        run_ok(&mut session, right(false));
        assert!(matches!(session.math_edit().map(|edit| &edit.target),
            Some(MathEditTarget::Block { block_id, .. }) if block_id == &inside_id));
        assert_eq!(
            session.focused_table_cell().map(|cell| cell.cell_index),
            Some(0)
        );
        run_ok(&mut session, Command::EditorKey(EditorKey::Escape));
        assert_eq!(
            session.block_boundary_exit(),
            Some((inside_id.clone(), Direction::Forward))
        );
        if formula_only {
            run_ok(
                &mut session,
                Command::EditorKey(EditorKey::DownArrow {
                    candidate: None,
                    extend: false,
                    structure: false,
                }),
            );
            assert_eq!(
                session.block_boundary_exit(),
                Some((table_id, Direction::Forward))
            );
            session.park_at_block_edge(inside_id.clone(), Direction::Forward)?;
        }
        run_ok(&mut session, right(false));
        assert_eq!(
            session.focused_table_cell().map(|cell| cell.cell_index),
            Some(usize::from(formula_only))
        );
        assert!(session.block_boundary_exit().is_none());

        session.park_at_block_edge(inside_id.clone(), Direction::Backward)?;
        run_ok(&mut session, right(true));
        assert_eq!(
            session.selected_atomic_blocks(),
            std::slice::from_ref(&inside_id)
        );
        run_ok(&mut session, Command::EditorKey(EditorKey::Backspace));
        assert_eq!(session.document.body[0], document.body[0]);
        let Block::Table(table) = &session.document.body[2] else {
            return Err(EditError::InvalidPosition);
        };
        let [Block::Paragraph(paragraph)] = table.rows[0].cells[0].blocks.as_slice() else {
            return Err(EditError::InvalidPosition);
        };
        assert_eq!(
            TextMap::new(paragraph)?.text,
            if formula_only { "" } else { "cell" }
        );
        let deleted = session.document().clone();
        run_ok(&mut session, Command::Undo);
        assert_eq!(session.document(), &document);
        run_ok(&mut session, Command::Redo);
        assert_eq!(session.document(), &deleted);
        run_ok(&mut session, Command::Undo);
        session.park_at_block_edge(inside_id.clone(), Direction::Backward)?;
        run_ok(&mut session, right(true));
        run_ok(&mut session, Command::InsertText("replacement".into()));
        assert_eq!(session.document.body[1], document.body[1]);
        let Block::Table(table) = &session.document.body[2] else {
            return Err(EditError::InvalidPosition);
        };
        let [Block::Paragraph(paragraph)] = table.rows[0].cells[0].blocks.as_slice() else {
            return Err(EditError::InvalidPosition);
        };
        let expected = if formula_only {
            "replacement"
        } else {
            "replacementcell"
        };
        assert_eq!(TextMap::new(paragraph)?.text, expected);
        assert_eq!(
            session.focused_table_cell().map(|cell| cell.cell_index),
            Some(0)
        );
        run_ok(&mut session, Command::Undo);
        assert_eq!(session.document(), &document);
    }
    Ok(())
}

#[test]
fn stale_horizontal_candidate_preserves_table_focus() -> Result<(), EditError> {
    let (mut session, ..) = two_by_two_table_session();
    let focus = session.selection.focus.clone();
    let document = session.document().clone();
    let result = session.run(Command::EditorKey(EditorKey::RightArrow {
        candidate: Some(crate::NavigationCandidate::Document {
            focus: focus.clone(),
            visual_affinity: VisualAffinity::Downstream,
            generation: crate::NavigationGeneration {
                session_id: NodeId::generate(),
                document_generation: session.document_generation(),
                font_generation: 1,
            },
        }),
        extend: false,
    }));
    assert!(matches!(result, Err(EditError::InvalidPosition)));
    assert_eq!(session.selection.focus, focus);
    assert_eq!(session.document(), &document);
    Ok(())
}

#[test]
fn pending_inline_style_stays_at_its_original_table_position() {
    let (mut session, ..) = two_by_two_table_session();
    run_ok(
        &mut session,
        Command::ToggleInlineFormat(InlineEnvironmentKind::Bold),
    );
    assert!(session.has_pending_inline_style());
    run_ok(&mut session, Command::EditorKey(EditorKey::Tab));
    assert_eq!(
        session.focused_table_cell().map(|cell| cell.cell_index),
        Some(1)
    );
    assert!(!session.has_pending_inline_style());
}

#[test]
fn vertical_navigation_exits_a_nested_formula_through_its_cell_boundaries() -> Result<(), EditError>
{
    let math_id = NodeId::generate();
    let section_id = NodeId::generate();
    let caret_math::ParsedMath::Tree(math_tree) =
        caret_math::parse("x", caret_math::MathInputKind::Equation)
            .map_err(|error| EditError::InvalidMath(error.to_string()))?
    else {
        return Err(EditError::InvalidPosition);
    };
    let title = paragraph_with("title");
    let title_id = title.id.clone();
    let (mut document, table_id, ..) =
        table_only_document(vec![Block::Environment(BlockEnvironment {
            id: section_id.clone(),
            kind: BlockEnvironmentKind::Section,
            definition_id: None,
            props: Default::default(),
            title: Some(title),
            children: vec![Block::Equation(caret_doc::Equation {
                id: math_id.clone(),
                math_tree,
                extra: Default::default(),
            })],
            alignment: None,
            extra: Default::default(),
        })]);
    document
        .body
        .push(Block::Paragraph(paragraph_with("after")));
    let mut session = Session::new(document)?;
    session.park_at_block_edge(math_id.clone(), Direction::Backward)?;
    assert!(!session.block_boundary_uses_vertical_step(Direction::Backward, false));
    run_ok(
        &mut session,
        Command::EditorKey(EditorKey::LeftArrow {
            candidate: None,
            extend: false,
        }),
    );
    assert_eq!(session.selection.focus.paragraph_id, title_id);
    session.park_at_block_edge(math_id, Direction::Forward)?;
    let down = || {
        Command::EditorKey(EditorKey::DownArrow {
            candidate: None,
            extend: false,
            structure: false,
        })
    };
    run_ok(&mut session, down());
    assert_eq!(
        session.block_boundary_exit(),
        Some((section_id, Direction::Forward))
    );
    run_ok(&mut session, down());
    assert_eq!(
        session.block_boundary_exit(),
        Some((table_id, Direction::Forward))
    );
    Ok(())
}
