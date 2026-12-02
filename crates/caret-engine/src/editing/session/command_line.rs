//! 执行命令面板状态迁移，并把可用候选分派给编辑命令。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::super::StoryId;
use super::Session;
use super::math_edit::math_text_split_is_available;
use crate::editing::command::command_ids;
use crate::editing::command_registry::{MATH_INSERT_COMMAND_ID, MATH_SPLIT_INLINE_COMMAND_ID};
use crate::editing::text_map::TextMap;
use crate::editing::{
    Command, CommandCandidate, CommandLine, CommandLineMode, Direction, EditError, Effect,
};
use caret_doc::BlockEnvironmentKind;

impl Session {
    /// 接受 `\\font` 时打开由布局字体目录填充的字体族候选模式。
    pub fn run_command_line_with_font_families(
        &mut self,
        command: Command,
        font_families: Vec<String>,
    ) -> Result<Effect, EditError> {
        self.run_command_line_with_font_choices(command, font_families, Vec::new())
    }

    pub fn run_command_line_with_font_choices(
        &mut self,
        command: Command,
        font_families: Vec<String>,
        font_targets: Vec<(String, caret_doc::DocumentFontTarget)>,
    ) -> Result<Effect, EditError> {
        self.run_command_line_with_font_choices_lazy(command, || (font_families, font_targets))
    }

    /// 仅在命令行接受字体候选时构造字体目录，避免普通按键复制完整目录。
    pub fn run_command_line_with_font_choices_lazy(
        &mut self,
        command: Command,
        font_choices: impl FnOnce() -> (Vec<String>, Vec<(String, caret_doc::DocumentFontTarget)>),
    ) -> Result<Effect, EditError> {
        if self.ensure_math_edit_revision_current().is_err() {
            return self.run(command);
        }
        let command_line_action = match &command {
            Command::TypeCommandLine(_) | Command::AcceptCommandLine | Command::TabCommandLine => {
                Some(command.clone())
            }
            Command::TextInput(text) if self.command_line.is_some() => {
                Some(Command::TypeCommandLine(text.clone()))
            }
            Command::EditorKey(crate::editing::EditorKey::Enter) if self.command_line.is_some() => {
                Some(Command::AcceptCommandLine)
            }
            Command::EditorKey(crate::editing::EditorKey::Tab) if self.command_line.is_some() => {
                Some(Command::TabCommandLine)
            }
            _ => None,
        };
        let accepts_candidate = command_line_action.as_ref().is_some_and(|action| {
            *action == Command::AcceptCommandLine
                || matches!(action, Command::TypeCommandLine(text) if text == "\\")
        });
        let opens_font_picker = self.command_line.as_ref().is_some_and(|line| {
            let command_line_has_query = !line.query.is_empty();
            accepts_candidate
                && line.mode == CommandLineMode::Command
                && line.preedit.is_empty()
                && (!matches!(command_line_action, Some(Command::TypeCommandLine(_)))
                    || command_line_has_query)
                && line
                    .selected_candidate_with(|candidate| {
                        self.command_candidate_available(candidate)
                    })
                    .is_some_and(|candidate| {
                        matches!(
                            candidate.command_id,
                            command_ids::TEXT_FORMAT_FONT | "document.default_font"
                        )
                    })
        });

        if opens_font_picker {
            let (font_families, font_targets) = font_choices();
            if let Some(command_line) = &self.command_line {
                let selected = command_line.selected_candidate_with(|candidate| {
                    self.command_candidate_available(candidate)
                });
                let picker = if selected
                    .as_ref()
                    .is_some_and(|candidate| candidate.command_id == "document.default_font")
                {
                    command_line.default_font_target_picker(font_targets, font_families.clone())
                } else {
                    command_line.font_family_picker(font_families.clone())
                };
                self.set_command_line(Some(picker));
            }
            return Ok(Effect::default());
        }

        self.run(command)
    }

    /// 将输入法预编辑和提交文本路由到字体族查询，不触碰正文会话内容。
    pub fn input_method_command_line(
        &mut self,
        preedit: String,
        commit: String,
        replacement_start: i32,
        replacement_length: i32,
        cursor_utf16: usize,
    ) -> Result<(), EditError> {
        if self
            .command_line
            .as_ref()
            .is_some_and(|line| line.mode == CommandLineMode::Math)
        {
            return Err(EditError::CompositionPending);
        }
        let Some(command_line) = &mut self.command_line else {
            return Ok(());
        };
        let has_replacement =
            !commit.is_empty() || replacement_start != 0 || replacement_length != 0;
        let accepts_commit = matches!(
            command_line.mode,
            CommandLineMode::FontFamily
                | CommandLineMode::DefaultFontFamily
                | CommandLineMode::DefaultFontLanguage
        ) || (command_line.mode == CommandLineMode::Command
            && commit.chars().all(|character| character.is_ascii_graphic()));
        if has_replacement && accepts_commit {
            command_line.replace_from_ime(replacement_start, replacement_length, &commit)?;
        }
        command_line.update_preedit(preedit, cursor_utf16);
        Ok(())
    }

    /// 当前命令查询在编辑上下文中的候选；领域可用性由 Session 统一裁决。
    pub fn command_line_candidates(&self) -> Vec<CommandCandidate> {
        let Some(command_line) = &self.command_line else {
            return Vec::new();
        };
        command_line.candidates_with(|candidate| self.command_candidate_available(candidate))
    }

    fn command_candidate_available(&self, candidate: &CommandCandidate) -> bool {
        if !candidate.available {
            return false;
        }
        match candidate.command_id {
            command_ids::STRUCT_SECTION_CREATE => self.command_line.as_ref().is_some_and(|line| {
                matches!(line.at.story, StoryId::Body | StoryId::TableCell { .. })
                    && self
                        .selection
                        .anchor
                        .same_text_position(&self.selection.focus)
                    && self.paragraph_index.contains_key(&line.at.paragraph_id)
            }),
            command_ids::INSERT_TABLE => self.can_insert_table(),
            command_ids::INSERT_EQUATION => self.can_insert_display_math(false),
            command_ids::INSERT_ALIGN => self.can_insert_display_math(true),
            command_ids::BLOCK_ALIGNMENT_LEFT
            | command_ids::BLOCK_ALIGNMENT_CENTER
            | command_ids::BLOCK_ALIGNMENT_RIGHT => self.can_set_alignment(),
            command_ids::INSERT_INLINE_MATH => self.inline_math_insert_is_available(),
            command_ids::TEXT_FORMAT_BOLD
            | command_ids::TEXT_FORMAT_ITALIC
            | command_ids::TEXT_FORMAT_UNDERLINE => {
                self.command_line
                    .as_ref()
                    .is_some_and(|line| line.mode != CommandLineMode::Math)
                    || self.math_edit_is_text_branch()
            }
            MATH_SPLIT_INLINE_COMMAND_ID => math_text_split_is_available(self),
            _ => true,
        }
    }

    fn inline_math_insert_is_available(&self) -> bool {
        if self.math_edit.is_some()
            || self.composition.is_some()
            || self.selection.anchor != self.selection.focus
        {
            return false;
        }
        let Some(line) = self.command_line.as_ref() else {
            return false;
        };
        if line.mode != CommandLineMode::Command {
            return false;
        }
        let Ok(paragraph) = self.paragraph_for(&line.at) else {
            return false;
        };
        let Ok(map) = TextMap::new(paragraph) else {
            return false;
        };
        if map.validate_pos(&line.at).is_err() {
            return false;
        }
        let Ok(projection) = caret_math::parse_projection("", caret_math::MathInputKind::Inline)
        else {
            return false;
        };
        let (projected, _) = projection.into_parts();
        let caret_math::ProjectedMath::Tree(math_tree) = projected else {
            return false;
        };
        let mut paragraph = paragraph.clone();
        if TextMap::new(&paragraph)
            .and_then(|map| {
                map.insert_atomic(
                    &mut paragraph,
                    line.at.offset,
                    line.at.affinity,
                    caret_doc::ParagraphContent::Math(caret_doc::InlineMath {
                        id: caret_doc::NodeId::generate(),
                        math_tree,
                        extra: Default::default(),
                    }),
                )
            })
            .is_err()
        {
            return false;
        }
        let mut document = self.document.as_ref().clone();
        let Some(location) = self.paragraph_index.get(&line.at.paragraph_id) else {
            return false;
        };
        let Some(destination) =
            super::super::paragraph_ops::paragraph_at_location_mut(&mut document.body, location)
        else {
            return false;
        };
        *destination = paragraph;
        caret_doc::CdocFile::new(document).is_ok()
    }

    pub(super) fn run_command_line(&mut self, command: Command) -> Result<Effect, EditError> {
        if command == Command::CancelCommandLine {
            let had_preedit = self
                .command_line
                .as_ref()
                .is_some_and(|line| !line.preedit.is_empty());
            self.clear_command_line();
            return Ok(Effect {
                composition_changed: had_preedit,
                ..Effect::default()
            });
        }
        if self
            .command_line
            .as_ref()
            .is_some_and(|line| !line.preedit.is_empty())
        {
            return Ok(Effect::default());
        }
        match command {
            Command::BeginCommandLine => {
                if self.composition.is_some() {
                    return Ok(Effect::default());
                }
                let at = self.selection.focus.clone();
                self.set_command_line(Some(if self.math_edit.is_some() {
                    CommandLine::math(at)
                } else {
                    CommandLine::new(at)
                }));
            }
            Command::TypeCommandLine(text) => {
                let repeats_prefix = self.command_line.as_ref().is_none_or(|line| {
                    line.mode == CommandLineMode::Command
                        || (line.mode == CommandLineMode::Math && self.math_edit_is_text_branch())
                });
                if text == "\\" && repeats_prefix {
                    return self.repeat_command_line_prefix();
                }
                if let Some(command_line) = &mut self.command_line {
                    command_line.push_text(&text);
                }
            }
            Command::BackspaceCommandLine => {
                if let Some(command_line) = &mut self.command_line
                    && !command_line.backspace()
                    && command_line.query.is_empty()
                {
                    self.clear_command_line();
                }
            }
            Command::MoveCommandLineCursor(direction) => {
                if let Some(command_line) = &mut self.command_line {
                    let forward = direction == Direction::Forward;
                    match command_line.mode {
                        CommandLineMode::DefaultFontTarget if forward => {
                            if let Some(candidate) =
                                command_line.candidates().get(command_line.selected)
                                && candidate.command_id == "document.default_font.target"
                                && let Some(target) = command_line.target_for_candidate(candidate)
                                && let caret_doc::DocumentFontTarget::Script(script) = target
                            {
                                *command_line = command_line.default_font_scope_picker(script);
                            }
                        }
                        CommandLineMode::DefaultFontScope if forward => {
                            if let Some(candidate) =
                                command_line.candidates().get(command_line.selected)
                            {
                                match candidate.command_id {
                                    "document.default_font.script" => {
                                        if let Some(target) =
                                            command_line.target_for_candidate(candidate)
                                        {
                                            command_line.enter_font_target(target);
                                        }
                                    }
                                    "document.default_font.script_language_scope" => {
                                        *command_line = command_line.default_font_language_picker();
                                    }
                                    _ => {}
                                }
                            }
                        }
                        CommandLineMode::DefaultFontLanguage if forward => {
                            if let Some(candidate) =
                                command_line.candidates().get(command_line.selected)
                                && candidate.command_id == "document.default_font.language"
                                && let Some(target) = command_line.target_for_candidate(candidate)
                            {
                                command_line.enter_font_target(target);
                            }
                        }
                        CommandLineMode::DefaultFontFamily
                            if !forward && command_line.cursor == 0 =>
                        {
                            if matches!(
                                command_line.selected_default_font_target(),
                                Some(caret_doc::DocumentFontTarget::ScriptLanguage { .. })
                            ) {
                                command_line.return_to_default_font_language();
                            } else {
                                command_line.return_to_default_font_scope();
                            }
                        }
                        CommandLineMode::DefaultFontLanguage
                        | CommandLineMode::DefaultFontScope
                            if !forward && command_line.cursor == 0 =>
                        {
                            command_line.return_to_default_font_targets();
                        }
                        _ => command_line.move_cursor(forward),
                    }
                }
            }
            Command::MoveCommandLineSelection(direction) => {
                if let Some(mut command_line) = self.command_line.clone() {
                    command_line
                        .move_selection_with(direction == Direction::Forward, |candidate| {
                            self.command_candidate_available(candidate)
                        });
                    self.set_command_line(Some(command_line));
                }
            }
            Command::SelectCommandLineCandidate(index) => {
                let candidate_count = self.command_line_candidates().len();
                if let Some(command_line) = &mut self.command_line
                    && index < candidate_count
                {
                    command_line.selected = index;
                }
            }
            Command::TabCommandLine => {
                let Some(command_line) = self.command_line.clone() else {
                    return Ok(Effect::default());
                };
                if command_line.is_font_picker() {
                    return self.accept_command_line(false);
                }
                if command_line.query.is_empty() {
                    self.clear_command_line();
                    return match self.run(Command::InsertText("\\".to_owned())) {
                        Ok(effect) => Ok(effect),
                        Err(error) => {
                            self.set_command_line(Some(command_line));
                            Err(error)
                        }
                    };
                }
                if let Some(candidate) = command_line.selected_candidate_with(|candidate| {
                    self.command_candidate_available(candidate)
                }) && let Some(alias) = candidate.alias.strip_prefix('\\')
                    && let Some(current) = &mut self.command_line
                {
                    current.query = alias.to_owned();
                    current.cursor = current.query.len();
                    current.selected = 0;
                }
            }
            Command::CancelCommandLine => unreachable!("command cancellation returned above"),
            Command::AcceptCommandLine => return self.accept_command_line(false),
            _ => unreachable!("only command-line commands are handled here"),
        }
        Ok(Effect::default())
    }

    fn repeat_command_line_prefix(&mut self) -> Result<Effect, EditError> {
        let Some(command_line) = self.command_line.clone() else {
            return Ok(Effect::default());
        };
        if command_line.query.is_empty() {
            self.clear_command_line();
            return match self.run(Command::InsertText("\\".to_owned())) {
                Ok(effect) => Ok(effect),
                Err(error) => {
                    self.set_command_line(Some(command_line));
                    Err(error)
                }
            };
        }
        let effect = self.accept_command_line(true)?;
        Ok(effect)
    }

    fn accept_command_line(&mut self, continue_after: bool) -> Result<Effect, EditError> {
        let Some(command_line) = self.command_line.clone() else {
            return Ok(Effect::default());
        };
        let Some(candidate) = command_line
            .selected_candidate_with(|candidate| self.command_candidate_available(candidate))
        else {
            return Ok(Effect::default());
        };
        if !command_line.preedit.is_empty() {
            return Ok(Effect::default());
        }
        if !candidate.available {
            return Ok(Effect::default());
        }
        if command_line.mode == CommandLineMode::DefaultFontTarget {
            if candidate.command_id == "command_line.close_font_picker" {
                self.clear_command_line();
                return Ok(Effect::default());
            }
            if candidate.command_id == "document.default_font.target"
                && let Some(caret_doc::DocumentFontTarget::Script(script)) =
                    command_line.target_for_candidate(&candidate)
            {
                let mut next = command_line;
                next = next.default_font_scope_picker(script);
                self.set_command_line(Some(next));
            }
            return Ok(Effect::default());
        }
        if command_line.mode == CommandLineMode::DefaultFontScope {
            if candidate.command_id == "command_line.close_font_picker" {
                self.clear_command_line();
                return Ok(Effect::default());
            }
            let mut next = command_line;
            match candidate.command_id {
                "document.default_font.script" => {
                    if let Some(target) = next.target_for_candidate(&candidate) {
                        next.enter_font_target(target);
                    }
                }
                "document.default_font.script_language_scope" => {
                    next = next.default_font_language_picker();
                }
                _ => {}
            }
            self.set_command_line(Some(next));
            return Ok(Effect::default());
        }
        if command_line.mode == CommandLineMode::DefaultFontLanguage {
            if candidate.command_id == "command_line.close_font_picker" {
                self.clear_command_line();
                return Ok(Effect::default());
            }
            if candidate.command_id == "document.default_font.language"
                && let Some(target) = command_line.target_for_candidate(&candidate)
            {
                let mut next = command_line;
                next.enter_font_target(target);
                self.set_command_line(Some(next));
            }
            return Ok(Effect::default());
        }
        if command_line.mode == CommandLineMode::DefaultFontFamily {
            if candidate.command_id == "command_line.close_font_picker" {
                self.clear_command_line();
                return Ok(Effect::default());
            }
            if candidate.command_id == "document.default_font.family"
                && let (Some(target), Some(family)) = (
                    command_line.selected_default_font_target(),
                    candidate.value.clone(),
                )
            {
                let mut next = command_line;
                let effect = self.run(Command::SetDocumentFontFamily {
                    target,
                    family: Some(family),
                })?;
                next.return_to_default_font_targets();
                self.set_command_line(Some(next));
                return Ok(effect);
            }
            return Ok(Effect::default());
        }
        self.clear_command_line();
        let effect = match candidate.command_id {
            command_ids::TEXT_SOFT_BREAK => self.run(Command::InsertSoftBreak),
            command_ids::TEXT_SPLIT_PARAGRAPH => self.run(Command::InsertParagraphBreak),
            command_ids::TEXT_INSERT_ONE_CHARACTER_WIDTH_SPACE => {
                self.run(Command::InsertOneCharacterWidthSpace)
            }
            command_ids::TEXT_INSERT_TWO_CHARACTER_WIDTH_SPACE => {
                self.run(Command::InsertTwoCharacterWidthSpace)
            }
            command_ids::TEXT_FORMAT_BOLD => self.run(Command::ToggleInlineFormat(
                caret_doc::InlineEnvironmentKind::Bold,
            )),
            command_ids::TEXT_FORMAT_ITALIC => self.run(Command::ToggleInlineFormat(
                caret_doc::InlineEnvironmentKind::Italic,
            )),
            command_ids::TEXT_FORMAT_UNDERLINE => self.run(Command::ToggleRunUnderline),
            command_ids::TEXT_FORMAT_FONT_FAMILY => candidate
                .value
                .map(|family| self.run(Command::SetInlineFontFamily(family)))
                .unwrap_or_else(|| Ok(Effect::default())),
            command_ids::PARAGRAPH_FIRST_LINE_INDENT_SET => {
                self.run(Command::SetParagraphFirstLineIndentChars(2))
            }
            command_ids::BLOCK_ALIGNMENT_LEFT => {
                self.run(Command::SetAlignment(caret_doc::BlockAlignment::Left))
            }
            command_ids::BLOCK_ALIGNMENT_CENTER => {
                self.run(Command::SetAlignment(caret_doc::BlockAlignment::Center))
            }
            command_ids::BLOCK_ALIGNMENT_RIGHT => {
                self.run(Command::SetAlignment(caret_doc::BlockAlignment::Right))
            }
            command_ids::STRUCT_SECTION_CREATE => self.run(Command::CreateBlockEnvironment(
                BlockEnvironmentKind::Section,
            )),
            command_ids::INSERT_INLINE_MATH => self.begin_inline_math(),
            command_ids::INSERT_TABLE => self.insert_table(),
            command_ids::INSERT_EQUATION => self.insert_display_math(false),
            command_ids::INSERT_ALIGN => self.insert_display_math(true),
            id if id == MATH_INSERT_COMMAND_ID => match candidate.value.clone() {
                Some(template) if self.math_edit.is_some() => self.math_insert_template(&template),
                _ => return Ok(Effect::default()),
            },
            MATH_SPLIT_INLINE_COMMAND_ID => self.math_text_enter_math(""),
            _ => return Ok(Effect::default()),
        };
        let effect = match effect {
            Ok(effect) => effect,
            Err(error) => {
                self.set_command_line(Some(command_line));
                return Err(error);
            }
        };
        if continue_after {
            let at = self.selection.focus.clone();
            self.set_command_line(Some(if self.math_edit.is_some() {
                CommandLine::math(at)
            } else {
                CommandLine::new(at)
            }));
        }
        Ok(effect)
    }
}
