//! 定义编辑命令及其稳定命令 ID。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use caret_doc::{
    BlockEnvironmentKind, DocumentFontTarget, InlineEnvironmentKind, NodeId, PageGeometry,
};

use super::{EnvironmentKind, MathTextPosition, Pos, Selection};
use caret_layout::VisualAffinity;
use std::ops::Range;

/// 命令稳定 ID 的单一来源：`Command::id`、候选表、命令行分派与字体选择器共用同一符号，
/// 避免同一 ID 在多个模块各写一份字面量后静默漂移。
pub(crate) mod command_ids {
    pub(crate) const TEXT_SOFT_BREAK: &str = "text.soft_break";
    pub(crate) const TEXT_SPLIT_PARAGRAPH: &str = "text.split_paragraph";
    pub(crate) const TEXT_INSERT_ONE_CHARACTER_WIDTH_SPACE: &str =
        "text.insert.one_character_width_space";
    pub(crate) const TEXT_INSERT_TWO_CHARACTER_WIDTH_SPACE: &str =
        "text.insert.two_character_width_space";
    pub(crate) const INSERT_INLINE_MATH: &str = "insert.inline_math";
    pub(crate) const INSERT_TABLE: &str = "insert.table";
    pub(crate) const TABLE_INSERT_ROW_BEFORE: &str = "table.insert_row_before";
    pub(crate) const TABLE_INSERT_ROW_AFTER: &str = "table.insert_row_after";
    pub(crate) const TABLE_DELETE_ROW: &str = "table.delete_row";
    pub(crate) const TABLE_INSERT_COL_BEFORE: &str = "table.insert_col_before";
    pub(crate) const TABLE_INSERT_COL_AFTER: &str = "table.insert_col_after";
    pub(crate) const TABLE_DELETE_COL: &str = "table.delete_col";
    pub(crate) const TABLE_ALIGNMENT_RANGE_SET: &str = "table.alignment_range.set";
    pub(crate) const INSERT_EQUATION: &str = "insert.equation";
    pub(crate) const INSERT_ALIGN: &str = "insert.align";
    pub(crate) const STRUCT_SECTION_CREATE: &str = "struct.section.create";
    pub(crate) const TEXT_FORMAT_BOLD: &str = "text.format.bold";
    pub(crate) const TEXT_FORMAT_ITALIC: &str = "text.format.italic";
    pub(crate) const TEXT_FORMAT_UNDERLINE: &str = "text.format.underline";
    pub(crate) const TEXT_FORMAT_FONT: &str = "text.format.font";
    pub(crate) const TEXT_FORMAT_FONT_FAMILY: &str = "text.format.font_family";
    pub(crate) const PARAGRAPH_FIRST_LINE_INDENT_SET: &str = "paragraph.first_line_indent.set";
    pub(crate) const BLOCK_ALIGNMENT_LEFT: &str = "block.alignment.left";
    pub(crate) const BLOCK_ALIGNMENT_CENTER: &str = "block.alignment.center";
    pub(crate) const BLOCK_ALIGNMENT_RIGHT: &str = "block.alignment.right";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Backward,
    Forward,
}

/// Delete 物理键来源；行/列删除共用领域动作，但按具体按键归入 backspace/delete handler。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableDeleteBase {
    Backspace,
    Delete,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EditorKey {
    Escape,
    Enter,
    Tab,
    /// Shift+Tab；表格内移动到上一格。
    ShiftTab,
    ShiftEnter,
    Backspace,
    Backslash,
    Dollar,
    Delete,
    ModBackspace,
    ModC,
    ModV,
    ModZ {
        redo: bool,
    },
    ModSpace,
    /// 插入表格（046 起由命令面板/Alt+T 触发）。
    InsertTable,
    TableInsertRow(Direction),
    TableDeleteRow(TableDeleteBase),
    TableInsertColumn(Direction),
    TableDeleteColumn(TableDeleteBase),
    LeftArrow {
        candidate: Option<NavigationCandidate>,
        extend: bool,
    },
    RightArrow {
        candidate: Option<NavigationCandidate>,
        extend: bool,
    },
    UpArrow {
        candidate: Option<NavigationCandidate>,
        extend: bool,
        structure: bool,
    },
    DownArrow {
        candidate: Option<NavigationCandidate>,
        extend: bool,
        structure: bool,
    },
    Home {
        candidate: Option<NavigationCandidate>,
        extend: bool,
    },
    End {
        candidate: Option<NavigationCandidate>,
        extend: bool,
    },
}

/// app 从同代布局快照算出的单次导航候选；不持有页面布局模型。
#[derive(Debug, Clone, PartialEq)]
pub enum NavigationCandidate {
    /// 布局中的真实块外侧停靠，保留宿主身份和方向。
    BlockEdge {
        block_id: NodeId,
        side: Direction,
        generation: NavigationGeneration,
    },
    Document {
        focus: Pos,
        visual_affinity: VisualAffinity,
        generation: NavigationGeneration,
    },
    MathText {
        focus: MathTextPosition,
        visual_affinity: VisualAffinity,
        generation: NavigationGeneration,
    },
    InlineMathRangeEdge {
        body_focus: Option<Pos>,
        body_visual_affinity: Option<VisualAffinity>,
        forward: bool,
        generation: NavigationGeneration,
    },
    MathTextHit {
        hit: crate::PageMathTextHit,
        generation: NavigationGeneration,
    },
    MathTreeHit {
        hit: crate::PageMathStructureHit,
        generation: NavigationGeneration,
    },
}

/// 单次视觉候选来源布局快照的身份与代际。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationGeneration {
    pub session_id: NodeId,
    pub document_generation: u64,
    pub font_generation: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// 将宿主提交的字符按当前 Session 焦点送往命令输入、快捷键前缀或文本编辑。
    TextInput(String),
    InsertText(String),
    InsertOneCharacterWidthSpace,
    InsertTwoCharacterWidthSpace,
    PasteText(String),
    /// 粘贴已解码的 Caret 结构片段；剪贴板 MIME 读写由 app/FFI 层负责。
    PasteClipboardFragment(Box<caret_doc::ClipboardFragment>),
    /// 粘贴外部纯文本；由引擎识别闭合数学片段后按普通文本或公式插入。
    PasteExternalClipboardText(String),
    InsertSoftBreak,
    /// 以 LaTeX 源文本在插入点放入一个原子行内公式。
    InsertInlineMath(String),
    /// 进入光标旁的公式（行内公式或相邻显示公式块）编辑。
    EnterMath(Direction),
    /// 设置当前公式文本岛内的 UTF-8 字节选区；布局与命中仍由宿主适配器提供位置。
    SetMathTextSelection {
        anchor: usize,
        focus: usize,
    },
    InsertParagraphBreak,
    Delete(Direction),
    MoveCaret(Direction),
    MoveStructure(Direction),
    ExitBlockEnvironment(Direction),
    RemoveBlockEnvironmentPreservingContent,
    RemoveInlineEnvironmentPreservingContent(NodeId),
    RemoveRunPropertyPreservingContent(EnvironmentKind),
    ExpandStructureSelection,
    ExitStructure,
    /// 在当前块之后插入默认 2×2 表格并聚焦首个单元格（046 前不暴露 UI）。
    InsertTable,
    TableInsertRow(Direction),
    TableDeleteRow,
    TableInsertColumn(Direction),
    TableDeleteColumn,
    /// 对当前单元格所属表格的零基半开行或列范围设置对齐。
    SetTableRangeAlignment {
        axis: caret_doc::TableAlignmentAxis,
        range: Range<usize>,
        alignment: caret_doc::BlockAlignment,
    },
    CreateBlockEnvironment(BlockEnvironmentKind),
    ToggleInlineFormat(InlineEnvironmentKind),
    ToggleRunUnderline,
    SetInlineFontFamily(String),
    SetParagraphFirstLineIndentChars(u16),
    SetAlignment(caret_doc::BlockAlignment),
    SetDefaultFontFamily(Option<String>),
    SetDocumentFontFamily {
        target: DocumentFontTarget,
        family: Option<String>,
    },
    EditorKey(EditorKey),
    SetSelection(Option<Selection>),
    UpdateComposition {
        id: u64,
        preedit: String,
    },
    CommitComposition {
        id: u64,
        text: String,
    },
    CancelComposition {
        id: u64,
    },
    SetPageGeometry(PageGeometry),
    BeginCommandLine,
    TypeCommandLine(String),
    BackspaceCommandLine,
    MoveCommandLineCursor(Direction),
    MoveCommandLineSelection(Direction),
    SelectCommandLineCandidate(usize),
    TabCommandLine,
    AcceptCommandLine,
    CancelCommandLine,
    Undo,
    Redo,
}

impl Command {
    pub const fn id(&self) -> &'static str {
        match self {
            Self::TextInput(_) => "text.input",
            Self::InsertText(_) => "text.insert",
            Self::InsertOneCharacterWidthSpace => {
                command_ids::TEXT_INSERT_ONE_CHARACTER_WIDTH_SPACE
            }
            Self::InsertTwoCharacterWidthSpace => {
                command_ids::TEXT_INSERT_TWO_CHARACTER_WIDTH_SPACE
            }
            Self::PasteText(_) => "clipboard.paste",
            Self::PasteClipboardFragment(_) => "clipboard.paste_fragment",
            Self::PasteExternalClipboardText(_) => "clipboard.paste_external",
            Self::InsertSoftBreak => command_ids::TEXT_SOFT_BREAK,
            Self::InsertInlineMath(_) => command_ids::INSERT_INLINE_MATH,
            Self::EnterMath(_) => "math.enter",
            Self::SetMathTextSelection { .. } => "math.text_selection.set",
            Self::InsertParagraphBreak => command_ids::TEXT_SPLIT_PARAGRAPH,
            Self::InsertTable => command_ids::INSERT_TABLE,
            Self::TableInsertRow(Direction::Forward) => command_ids::TABLE_INSERT_ROW_AFTER,
            Self::TableInsertRow(Direction::Backward) => command_ids::TABLE_INSERT_ROW_BEFORE,
            Self::TableDeleteRow => command_ids::TABLE_DELETE_ROW,
            Self::TableInsertColumn(Direction::Forward) => command_ids::TABLE_INSERT_COL_AFTER,
            Self::TableInsertColumn(Direction::Backward) => command_ids::TABLE_INSERT_COL_BEFORE,
            Self::TableDeleteColumn => command_ids::TABLE_DELETE_COL,
            Self::SetTableRangeAlignment { .. } => command_ids::TABLE_ALIGNMENT_RANGE_SET,
            Self::Delete(_) => "text.delete",
            Self::MoveCaret(_) => "caret.move",
            Self::MoveStructure(Direction::Forward) => "struct.next",
            Self::MoveStructure(Direction::Backward) => "struct.prev",
            Self::ExitBlockEnvironment(Direction::Forward) => "struct.exit_forward",
            Self::ExitBlockEnvironment(Direction::Backward) => "struct.exit_backward",
            Self::RemoveBlockEnvironmentPreservingContent => "struct.remove_preserving_content",
            Self::RemoveInlineEnvironmentPreservingContent(_) => {
                "text.format.remove_environment_preserving_content"
            }
            Self::RemoveRunPropertyPreservingContent(_) => {
                "text.format.remove_run_property_preserving_content"
            }
            Self::ExpandStructureSelection => "selection.expand_structure",
            Self::ExitStructure => "struct.exit",
            Self::CreateBlockEnvironment(BlockEnvironmentKind::Section) => {
                command_ids::STRUCT_SECTION_CREATE
            }
            Self::CreateBlockEnvironment(BlockEnvironmentKind::Custom) => "struct.custom.create",
            Self::CreateBlockEnvironment(BlockEnvironmentKind::Alignment) => {
                "block.alignment.create"
            }
            Self::ToggleInlineFormat(InlineEnvironmentKind::Bold) => command_ids::TEXT_FORMAT_BOLD,
            Self::ToggleInlineFormat(InlineEnvironmentKind::Italic) => {
                command_ids::TEXT_FORMAT_ITALIC
            }
            Self::ToggleInlineFormat(InlineEnvironmentKind::Font) => command_ids::TEXT_FORMAT_FONT,
            Self::ToggleInlineFormat(InlineEnvironmentKind::Alignment) => "text.format.unsupported",
            Self::ToggleRunUnderline => command_ids::TEXT_FORMAT_UNDERLINE,
            Self::SetInlineFontFamily(_) => command_ids::TEXT_FORMAT_FONT_FAMILY,
            Self::SetParagraphFirstLineIndentChars(_) => {
                command_ids::PARAGRAPH_FIRST_LINE_INDENT_SET
            }
            Self::SetAlignment(caret_doc::BlockAlignment::Left) => {
                command_ids::BLOCK_ALIGNMENT_LEFT
            }
            Self::SetAlignment(caret_doc::BlockAlignment::Center) => {
                command_ids::BLOCK_ALIGNMENT_CENTER
            }
            Self::SetAlignment(caret_doc::BlockAlignment::Right) => {
                command_ids::BLOCK_ALIGNMENT_RIGHT
            }
            Self::SetAlignment(caret_doc::BlockAlignment::AlignmentPoints) => {
                "block.alignment.points"
            }
            Self::SetDefaultFontFamily(_) => "document.default_font_family.set",
            Self::SetDocumentFontFamily { .. } => "document.font_family.set",
            Self::EditorKey(EditorKey::Escape) => "interaction.escape",
            Self::EditorKey(EditorKey::Enter) => "interaction.enter",
            Self::EditorKey(EditorKey::Tab) => "interaction.tab",
            Self::EditorKey(EditorKey::ShiftTab) => "interaction.shift_tab",
            Self::EditorKey(EditorKey::InsertTable) => "interaction.insert_table",
            Self::EditorKey(EditorKey::TableInsertRow(Direction::Backward)) => {
                command_ids::TABLE_INSERT_ROW_BEFORE
            }
            Self::EditorKey(EditorKey::TableInsertRow(Direction::Forward)) => {
                command_ids::TABLE_INSERT_ROW_AFTER
            }
            Self::EditorKey(EditorKey::TableDeleteRow(_)) => command_ids::TABLE_DELETE_ROW,
            Self::EditorKey(EditorKey::TableInsertColumn(Direction::Backward)) => {
                command_ids::TABLE_INSERT_COL_BEFORE
            }
            Self::EditorKey(EditorKey::TableInsertColumn(Direction::Forward)) => {
                command_ids::TABLE_INSERT_COL_AFTER
            }
            Self::EditorKey(EditorKey::TableDeleteColumn(_)) => command_ids::TABLE_DELETE_COL,
            Self::EditorKey(EditorKey::ShiftEnter) => "interaction.shift_enter",
            Self::EditorKey(EditorKey::ModBackspace) => "interaction.mod_backspace",
            Self::EditorKey(EditorKey::LeftArrow { .. }) => "navigation.left",
            Self::EditorKey(EditorKey::RightArrow { .. }) => "navigation.right",
            Self::EditorKey(EditorKey::Backspace) => "text.delete_backward",
            Self::EditorKey(EditorKey::Delete) => "text.delete_forward",
            Self::EditorKey(EditorKey::Backslash) => "cmdline.begin",
            Self::EditorKey(EditorKey::Dollar) => "math.begin_inline",
            Self::EditorKey(EditorKey::ModC) => "clipboard.copy",
            Self::EditorKey(EditorKey::ModV) => "clipboard.paste",
            Self::EditorKey(EditorKey::ModZ { redo: false }) => "history.undo",
            Self::EditorKey(EditorKey::ModZ { redo: true }) => "history.redo",
            Self::EditorKey(EditorKey::ModSpace) => "selection.expand_structure",
            Self::EditorKey(EditorKey::UpArrow {
                structure: true, ..
            }) => "struct.prev",
            Self::EditorKey(EditorKey::DownArrow {
                structure: true, ..
            }) => "struct.next",
            Self::EditorKey(EditorKey::UpArrow { .. }) => "navigation.up",
            Self::EditorKey(EditorKey::DownArrow { .. }) => "navigation.down",
            Self::EditorKey(EditorKey::Home { .. }) => "navigation.home",
            Self::EditorKey(EditorKey::End { .. }) => "navigation.end",
            Self::SetSelection(_) => "selection.set",
            Self::UpdateComposition { .. } => "ime.update",
            Self::CommitComposition { .. } => "ime.commit",
            Self::CancelComposition { .. } => "ime.cancel",
            Self::SetPageGeometry(_) => "page.geometry.set",
            Self::BeginCommandLine => "cmdline.begin",
            Self::TypeCommandLine(_) => "cmdline.type",
            Self::BackspaceCommandLine => "cmdline.backspace",
            Self::MoveCommandLineCursor(_) => "cmdline.move_cursor",
            Self::MoveCommandLineSelection(_) => "cmdline.move_selection",
            Self::SelectCommandLineCandidate(_) => "cmdline.select_candidate",
            Self::TabCommandLine => "cmdline.tab",
            Self::AcceptCommandLine => "cmdline.accept",
            Self::CancelCommandLine => "cmdline.cancel",
            Self::Undo => "history.undo",
            Self::Redo => "history.redo",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editing::StoryId;
    use caret_doc::{
        BlockAlignment, ClipboardFragment, ClipboardFragmentShape, PaperSize, TableAlignmentAxis,
    };

    #[test]
    fn command_ids_match_stable_protocol_identifiers_across_all_variants() {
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
        let dummy_fragment = Box::new(ClipboardFragment {
            shape: ClipboardFragmentShape::Inline,
            start_clipped: false,
            end_clipped: false,
            blocks: Vec::new(),
        });

        let cases = [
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
        ];

        for (command, expected_id) in cases {
            assert_eq!(command.id(), expected_id);
        }
    }
}
