//! 验证编辑命令及各输入入口的稳定协议标识。

use super::*;
use crate::editing::StoryId;
use caret_doc::{
    BlockAlignment, ClipboardFragment, ClipboardFragmentShape, PaperSize, TableAlignmentAxis,
};

fn assert_command_ids(cases: impl IntoIterator<Item = (Command, &'static str)>) {
    for (command, expected_id) in cases {
        assert_eq!(command.id(), expected_id);
    }
}

#[test]
fn core_command_variants_keep_their_stable_ids() {
    let dummy_fragment = Box::new(ClipboardFragment {
        shape: ClipboardFragmentShape::Inline,
        start_clipped: false,
        end_clipped: false,
        blocks: Vec::new(),
    });

    assert_command_ids([
        (Command::TextInput("a".into()), "text.input"),
        (Command::InsertText("a".into()), "text.insert"),
        (
            Command::InsertOneCharacterWidthSpace,
            "text.insert.one_character_width_space",
        ),
        (
            Command::InsertTwoCharacterWidthSpace,
            "text.insert.two_character_width_space",
        ),
        (Command::PasteText("a".into()), "clipboard.paste"),
        (
            Command::PasteClipboardFragment(dummy_fragment),
            "clipboard.paste_fragment",
        ),
        (
            Command::PasteExternalClipboardText("a".into()),
            "clipboard.paste_external",
        ),
        (Command::InsertSoftBreak, "text.soft_break"),
        (Command::InsertInlineMath("x".into()), "insert.inline_math"),
        (Command::EnterMath(Direction::Forward), "math.enter"),
        (
            Command::SetMathTextSelection {
                anchor: 0,
                focus: 1,
            },
            "math.text_selection.set",
        ),
        (Command::InsertParagraphBreak, "text.split_paragraph"),
        (Command::Delete(Direction::Backward), "text.delete"),
        (Command::MoveCaret(Direction::Forward), "caret.move"),
        (Command::MoveStructure(Direction::Forward), "struct.next"),
        (Command::MoveStructure(Direction::Backward), "struct.prev"),
        (
            Command::ExitBlockEnvironment(Direction::Forward),
            "struct.exit_forward",
        ),
        (
            Command::ExitBlockEnvironment(Direction::Backward),
            "struct.exit_backward",
        ),
        (
            Command::RemoveBlockEnvironmentPreservingContent,
            "struct.remove_preserving_content",
        ),
        (
            Command::RemoveInlineEnvironmentPreservingContent(NodeId::generate()),
            "text.format.remove_environment_preserving_content",
        ),
        (
            Command::RemoveRunPropertyPreservingContent(EnvironmentKind::Bold),
            "text.format.remove_run_property_preserving_content",
        ),
        (
            Command::ExpandStructureSelection,
            "selection.expand_structure",
        ),
        (Command::ExitStructure, "struct.exit"),
        (Command::InsertTable, "insert.table"),
        (
            Command::TableInsertRow(Direction::Backward),
            "table.insert_row_before",
        ),
        (
            Command::TableInsertRow(Direction::Forward),
            "table.insert_row_after",
        ),
        (Command::TableDeleteRow, "table.delete_row"),
        (
            Command::TableInsertColumn(Direction::Backward),
            "table.insert_col_before",
        ),
        (
            Command::TableInsertColumn(Direction::Forward),
            "table.insert_col_after",
        ),
        (Command::TableDeleteColumn, "table.delete_col"),
        (
            Command::SetTableRangeAlignment {
                axis: TableAlignmentAxis::Column,
                range: 0..1,
                alignment: BlockAlignment::Center,
            },
            "table.alignment_range.set",
        ),
        (
            Command::CreateBlockEnvironment(BlockEnvironmentKind::Section),
            "struct.section.create",
        ),
        (
            Command::CreateBlockEnvironment(BlockEnvironmentKind::Custom),
            "struct.custom.create",
        ),
        (
            Command::CreateBlockEnvironment(BlockEnvironmentKind::Alignment),
            "block.alignment.create",
        ),
        (
            Command::ToggleInlineFormat(InlineEnvironmentKind::Bold),
            "text.format.bold",
        ),
        (
            Command::ToggleInlineFormat(InlineEnvironmentKind::Italic),
            "text.format.italic",
        ),
        (
            Command::ToggleInlineFormat(InlineEnvironmentKind::Font),
            "text.format.font",
        ),
        (
            Command::ToggleInlineFormat(InlineEnvironmentKind::Alignment),
            "text.format.unsupported",
        ),
        (Command::ToggleRunUnderline, "text.format.underline"),
        (
            Command::SetInlineFontFamily("Inter".into()),
            "text.format.font_family",
        ),
        (
            Command::SetParagraphFirstLineIndentChars(2),
            "paragraph.first_line_indent.set",
        ),
        (
            Command::SetAlignment(BlockAlignment::Left),
            "block.alignment.left",
        ),
        (
            Command::SetAlignment(BlockAlignment::Center),
            "block.alignment.center",
        ),
        (
            Command::SetAlignment(BlockAlignment::Right),
            "block.alignment.right",
        ),
        (
            Command::SetAlignment(BlockAlignment::AlignmentPoints),
            "block.alignment.points",
        ),
        (
            Command::SetDefaultFontFamily(None),
            "document.default_font_family.set",
        ),
        (
            Command::SetDocumentFontFamily {
                target: DocumentFontTarget::Script("Hans".into()),
                family: None,
            },
            "document.font_family.set",
        ),
    ]);
}

#[test]
fn editor_key_variants_keep_their_stable_ids() {
    let dummy_pos = Pos {
        story: StoryId::Body,
        paragraph_id: NodeId::generate(),
        offset: 0,
        affinity: crate::editing::Affinity::Downstream,
    };
    let dummy_selection = Selection {
        anchor: dummy_pos.clone(),
        focus: dummy_pos,
    };
    assert_command_ids([
        (Command::EditorKey(EditorKey::Escape), "interaction.escape"),
        (Command::EditorKey(EditorKey::Enter), "interaction.enter"),
        (Command::EditorKey(EditorKey::Tab), "interaction.tab"),
        (
            Command::EditorKey(EditorKey::ShiftTab),
            "interaction.shift_tab",
        ),
        (
            Command::EditorKey(EditorKey::InsertTable),
            "interaction.insert_table",
        ),
        (
            Command::EditorKey(EditorKey::TableInsertRow(Direction::Backward)),
            "table.insert_row_before",
        ),
        (
            Command::EditorKey(EditorKey::TableInsertRow(Direction::Forward)),
            "table.insert_row_after",
        ),
        (
            Command::EditorKey(EditorKey::TableDeleteRow(TableDeleteBase::Backspace)),
            "table.delete_row",
        ),
        (
            Command::EditorKey(EditorKey::TableInsertColumn(Direction::Backward)),
            "table.insert_col_before",
        ),
        (
            Command::EditorKey(EditorKey::TableInsertColumn(Direction::Forward)),
            "table.insert_col_after",
        ),
        (
            Command::EditorKey(EditorKey::TableDeleteColumn(TableDeleteBase::Delete)),
            "table.delete_col",
        ),
        (
            Command::EditorKey(EditorKey::ShiftEnter),
            "interaction.shift_enter",
        ),
        (
            Command::EditorKey(EditorKey::ModBackspace),
            "interaction.mod_backspace",
        ),
        (
            Command::EditorKey(EditorKey::LeftArrow {
                candidate: None,
                extend: false,
            }),
            "navigation.left",
        ),
        (
            Command::EditorKey(EditorKey::RightArrow {
                candidate: None,
                extend: true,
            }),
            "navigation.right",
        ),
        (
            Command::EditorKey(EditorKey::Backspace),
            "text.delete_backward",
        ),
        (Command::EditorKey(EditorKey::Delete), "text.delete_forward"),
        (Command::EditorKey(EditorKey::Backslash), "cmdline.begin"),
        (Command::EditorKey(EditorKey::Dollar), "math.begin_inline"),
        (Command::EditorKey(EditorKey::ModC), "clipboard.copy"),
        (Command::EditorKey(EditorKey::ModV), "clipboard.paste"),
        (
            Command::EditorKey(EditorKey::ModZ { redo: false }),
            "history.undo",
        ),
        (
            Command::EditorKey(EditorKey::ModZ { redo: true }),
            "history.redo",
        ),
        (
            Command::EditorKey(EditorKey::ModSpace),
            "selection.expand_structure",
        ),
        (
            Command::EditorKey(EditorKey::UpArrow {
                candidate: None,
                extend: false,
                structure: true,
            }),
            "struct.prev",
        ),
        (
            Command::EditorKey(EditorKey::DownArrow {
                candidate: None,
                extend: false,
                structure: true,
            }),
            "struct.next",
        ),
        (
            Command::EditorKey(EditorKey::UpArrow {
                candidate: None,
                extend: false,
                structure: false,
            }),
            "navigation.up",
        ),
        (
            Command::EditorKey(EditorKey::DownArrow {
                candidate: None,
                extend: false,
                structure: false,
            }),
            "navigation.down",
        ),
        (
            Command::EditorKey(EditorKey::Home {
                candidate: None,
                extend: false,
            }),
            "navigation.home",
        ),
        (
            Command::EditorKey(EditorKey::End {
                candidate: None,
                extend: false,
            }),
            "navigation.end",
        ),
        (
            Command::SetSelection(Some(dummy_selection)),
            "selection.set",
        ),
    ]);
}

#[test]
fn composition_command_line_and_history_variants_keep_their_stable_ids() {
    assert_command_ids([
        (
            Command::UpdateComposition {
                id: 1,
                preedit: "n".into(),
            },
            "ime.update",
        ),
        (
            Command::CommitComposition {
                id: 1,
                text: "你".into(),
            },
            "ime.commit",
        ),
        (Command::CancelComposition { id: 1 }, "ime.cancel"),
        (
            Command::SetPageGeometry(PageGeometry {
                paper_size: PaperSize::A4,
                ..PageGeometry::default()
            }),
            "page.geometry.set",
        ),
        (Command::BeginCommandLine, "cmdline.begin"),
        (Command::TypeCommandLine("x".into()), "cmdline.type"),
        (Command::BackspaceCommandLine, "cmdline.backspace"),
        (
            Command::MoveCommandLineCursor(Direction::Forward),
            "cmdline.move_cursor",
        ),
        (
            Command::MoveCommandLineSelection(Direction::Backward),
            "cmdline.move_selection",
        ),
        (
            Command::SelectCommandLineCandidate(0),
            "cmdline.select_candidate",
        ),
        (Command::TabCommandLine, "cmdline.tab"),
        (Command::AcceptCommandLine, "cmdline.accept"),
        (Command::CancelCommandLine, "cmdline.cancel"),
        (Command::Undo, "history.undo"),
        (Command::Redo, "history.redo"),
    ]);
}
