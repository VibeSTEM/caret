//! 将文本编辑命令应用到 Rust 会话并更新布局。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::DocumentViewRuntime;
use caret_engine::{
    Command, Direction, DocumentLayoutDeltaView, EditorKey, Effect, TableDeleteBase,
};
use std::sync::Arc;

impl DocumentViewRuntime {
    /// 按 Session 效果统一更新交互状态并选择布局或交互快照。
    pub(super) fn publish_editor_effect_json(
        &mut self,
        effect: Effect,
        error_context: &str,
    ) -> Result<String, String> {
        if let Some(action) = effect.clipboard_action {
            let mut state: serde_json::Value =
                serde_json::from_str(&self.interaction_state_json()?)
                    .map_err(|error| format!("{error_context}: {error}"))?;
            state["clipboardAction"] = serde_json::json!(match action {
                caret_engine::ClipboardAction::Copy => "copy",
                caret_engine::ClipboardAction::Paste => "paste",
            });
            return Ok(state.to_string());
        }
        if effect.composition_changed {
            self.clear_composition_state();
            return self.layout_snapshot_json_after_composition_cancel();
        }
        if effect.selection_changed || effect.reuse_shaped_paragraphs {
            self.preferred_visual_x_pt = None;
        }
        if effect.document_changed {
            self.relayout_reusing_shaped_paragraphs()?;
            self.layout_snapshot_json()
        } else {
            self.interaction_state_json()
        }
    }

    /// 将 Qt 编辑器按键意图交给 Session 裁决，并按结果发布布局或交互快照。
    pub fn handle_editor_key_json(&mut self, key: &str) -> Result<String, String> {
        let key = match key {
            "escape" => EditorKey::Escape,
            "enter" => EditorKey::Enter,
            "tab" => EditorKey::Tab,
            "shift-tab" => EditorKey::ShiftTab,
            "insert-table" => EditorKey::InsertTable,
            "table-insert-row-before" => EditorKey::TableInsertRow(Direction::Backward),
            "table-insert-row-after" => EditorKey::TableInsertRow(Direction::Forward),
            "table-delete-row-backspace" => EditorKey::TableDeleteRow(TableDeleteBase::Backspace),
            "table-delete-row-delete" => EditorKey::TableDeleteRow(TableDeleteBase::Delete),
            "table-insert-col-before" => EditorKey::TableInsertColumn(Direction::Backward),
            "table-insert-col-after" => EditorKey::TableInsertColumn(Direction::Forward),
            "table-delete-column-backspace" => {
                EditorKey::TableDeleteColumn(TableDeleteBase::Backspace)
            }
            "table-delete-column-delete" => EditorKey::TableDeleteColumn(TableDeleteBase::Delete),
            "shift-enter" => EditorKey::ShiftEnter,
            "backspace" => EditorKey::Backspace,
            "delete" => EditorKey::Delete,
            "backslash" => EditorKey::Backslash,
            "dollar" => EditorKey::Dollar,
            "mod-c" => EditorKey::ModC,
            "mod-v" => EditorKey::ModV,
            "mod-z" => EditorKey::ModZ { redo: false },
            "mod-shift-z" => EditorKey::ModZ { redo: true },
            "expand-structure" => EditorKey::ModSpace,
            "structure-previous" => EditorKey::UpArrow {
                candidate: None,
                extend: false,
                structure: true,
            },
            "structure-next" => EditorKey::DownArrow {
                candidate: None,
                extend: false,
                structure: true,
            },
            "mod-backspace" => EditorKey::ModBackspace,
            _ => return Err("interaction.unknown_editor_key".to_owned()),
        };
        let error_context = Command::EditorKey(key.clone()).id();
        let layout = &self.layout;
        let effect = self
            .session
            .run_editor_key_with_font_choices_lazy(key, || {
                (
                    layout.font_family_names(),
                    font_target_choices(layout.font_script_choices()),
                )
            })
            .map_err(|error| format!("{error_context}: {error}"))?;
        self.publish_editor_effect_json(effect, "interaction.editor_key")
    }

    /// 更新 Rust 命令查询；只有确认可执行候选时才生成文档布局快照。
    pub fn command_line_command_json(
        &mut self,
        action: &str,
        text: String,
    ) -> Result<String, String> {
        let command = match action {
            "begin" => Command::BeginCommandLine,
            "type" => Command::TypeCommandLine(text),
            "backspace" => Command::BackspaceCommandLine,
            "cursor-left" => Command::MoveCommandLineCursor(Direction::Backward),
            "cursor-right" => Command::MoveCommandLineCursor(Direction::Forward),
            "previous" => Command::MoveCommandLineSelection(Direction::Backward),
            "next" => Command::MoveCommandLineSelection(Direction::Forward),
            "select" => Command::SelectCommandLineCandidate(
                text.parse()
                    .map_err(|_| "cmdline.invalid_candidate_index")?,
            ),
            "cancel" => Command::CancelCommandLine,
            "tab" => Command::TabCommandLine,
            "accept" => Command::AcceptCommandLine,
            _ => return Err("cmdline.unknown_action".to_owned()),
        };
        let layout = &self.layout;
        let effect = self
            .session
            .run_command_line_with_font_choices_lazy(command, || {
                (
                    layout.font_family_names(),
                    font_target_choices(layout.font_script_choices()),
                )
            })
            .map_err(|error| format!("cmdline.{action}: {error}"))?;
        self.publish_editor_effect_json(effect, &format!("cmdline.{action}"))
    }

    /// 在 Rust Session 中撤销最近一次可撤销编辑并发布更新后的布局。
    pub fn undo_json(&mut self) -> Result<String, String> {
        self.restore_history_json(false)
    }

    /// 在 Rust Session 中重做最近一次可重做编辑并发布更新后的布局。
    pub fn redo_json(&mut self) -> Result<String, String> {
        self.restore_history_json(true)
    }

    fn restore_history_json(&mut self, redo: bool) -> Result<String, String> {
        let command = if redo { Command::Redo } else { Command::Undo };
        let context = if redo { "history.redo" } else { "history.undo" };
        let effect = self
            .session
            .run(command)
            .map_err(|error| format!("{context}: {error}"))?;
        self.preferred_visual_x_pt = None;
        if effect.reuse_shaped_paragraphs && effect.changed_paragraph_id.is_none() {
            self.relayout_reusing_shaped_paragraphs()?;
            return self.layout_snapshot_json();
        }
        let previous = self.last_snapshot.take();

        let (Some(previous), Some(paragraph_id)) = (previous, effect.changed_paragraph_id) else {
            self.last_snapshot = None;
            return self.layout_snapshot_json();
        };
        let base_generation = previous.document_generation;
        let updated = self
            .layout
            .layout_session_reusing(&self.session, &previous, &paragraph_id)
            .map_err(|error| error.to_string())?;
        let page_start_index = caret_engine::DocumentLayoutDeltaView::first_affected_page_index(
            &previous,
            &updated,
            &paragraph_id,
        );
        self.last_snapshot = Some(Arc::new(updated));
        match page_start_index {
            Some(page_start_index) => self.layout_snapshot_json_with_delta(Some((
                &paragraph_id,
                page_start_index,
                base_generation,
            ))),
            None => self.layout_snapshot_json(),
        }
    }

    /// 将 Qt 直接输入的文本交给 Rust Session，再返回新布局快照。
    pub fn insert_text_json(&mut self, text: String) -> Result<String, String> {
        self.insert_text_with_response(text, false)
    }

    /// 在 Qt 可复用现有段落映射时发布单段增量，否则发布当前快照的完整投影。
    pub fn insert_text_delta_json(&mut self, text: String) -> Result<String, String> {
        self.insert_text_with_response(text, true)
    }

    fn insert_text_with_response(
        &mut self,
        text: String,
        allow_delta: bool,
    ) -> Result<String, String> {
        self.base_snapshot()?;
        let selection = self.session.selection();
        let math_text_target = self
            .session
            .math_text_input_context()
            .map(|context| context.target);
        let math_edit_active = self.session.math_edit().is_some();
        let command_line_active = self.session.command_line().is_some();
        // 结构选区（含只覆盖 Equation/Align 的范围）会被一次事务替换，不能只复用单段布局。
        let has_structure_selection = self.session.has_structure_selection();
        let (reusable_paragraph_id, reuse_all_paragraphs) = match math_text_target.as_ref() {
            Some(caret_engine::MathEditTarget::Inline { paragraph_id, .. }) => {
                (Some(paragraph_id.clone()), false)
            }
            Some(caret_engine::MathEditTarget::Block { .. }) => (None, true),
            None if !math_edit_active
                && !has_structure_selection
                && self.session.block_boundary_exit().is_none()
                && selection.anchor.paragraph_id == selection.focus.paragraph_id =>
            {
                (Some(selection.focus.paragraph_id.clone()), false)
            }
            None => (None, false),
        };
        let layout = &self.layout;
        let effect = self
            .session
            .run_text_input_with_font_choices_lazy(text, || {
                (
                    layout.font_family_names(),
                    font_target_choices(layout.font_script_choices()),
                )
            })
            .map_err(|error| format!("text.insert: {error}"))?;
        if command_line_active {
            if effect.document_changed || effect.composition_changed {
                return self.publish_editor_effect_json(effect, "text.insert");
            }
            // 原生文本输入入口安装完整布局，命令查询可复用未变化的分页。
            return self.layout_snapshot_json();
        }
        self.preferred_visual_x_pt = None;
        let mut delta = None;
        if let Some(paragraph_id) = reusable_paragraph_id.as_ref() {
            let previous = self
                .last_snapshot
                .as_ref()
                .ok_or_else(|| "layout.snapshot_unavailable".to_owned())?;
            let updated = self
                .layout
                .layout_session_reusing(&self.session, previous, paragraph_id)
                .map_err(|error| error.to_string())?;
            if allow_delta && !math_edit_active {
                delta = DocumentLayoutDeltaView::first_affected_page_index(
                    previous,
                    &updated,
                    paragraph_id,
                )
                .map(|start| (paragraph_id, start, previous.document_generation));
            }
            self.last_snapshot = Some(Arc::new(updated));
        } else if reuse_all_paragraphs {
            let previous = self
                .last_snapshot
                .as_ref()
                .ok_or_else(|| "layout.snapshot_unavailable".to_owned())?;
            let updated = self
                .layout
                .layout_session_reusing_all_paragraphs(&self.session, previous)
                .map_err(|error| error.to_string())?;
            self.last_snapshot = Some(Arc::new(updated));
        } else {
            self.last_snapshot = None;
        }
        self.layout_snapshot_json_with_delta(delta)
    }

    /// 将纯文本剪贴板内容作为一次原子事务插入，换行会拆为段落。
    pub fn paste_text_json(&mut self, text: String) -> Result<String, String> {
        self.run_edit_command(Command::PasteText(text), "clipboard.paste")
    }

    /// 将系统剪贴板的双格式载荷作为一次原子粘贴事务提交。
    ///
    /// 非空 `fragment` 是 Caret 专用片段信封；严格解码失败时整次操作拒绝，不降级为
    /// 纯文本。空 `fragment` 表示外部应用写入的纯文本，由 Rust 识别受支持的公式定界符。
    pub fn paste_clipboard_json(
        &mut self,
        text: String,
        fragment: String,
    ) -> Result<String, String> {
        if fragment.is_empty() {
            return self.run_edit_command(
                Command::PasteExternalClipboardText(text),
                "clipboard.paste_external",
            );
        }
        let fragment = caret_doc::decode_clipboard_fragment_json(&fragment)
            .map_err(|error| format!("clipboard.invalid_fragment: {error}"))?;
        self.run_edit_command(
            Command::PasteClipboardFragment(Box::new(fragment)),
            "clipboard.paste_fragment",
        )
    }

    /// 在 Rust Session 中拆分当前段落并返回新布局。
    pub fn split_paragraph_json(&mut self) -> Result<String, String> {
        self.run_edit_command(Command::InsertParagraphBreak, "text.split_paragraph")
    }

    /// 在当前插入点删除前一个字素；位于段首时与前一段合并。
    pub fn delete_backward_json(&mut self) -> Result<String, String> {
        self.run_edit_command(Command::Delete(Direction::Backward), "text.delete_backward")
    }

    /// 在当前段落内插入软换行，不创建新段落。
    pub fn insert_soft_break_json(&mut self) -> Result<String, String> {
        self.run_edit_command(Command::InsertSoftBreak, "text.soft_break")
    }

    fn run_edit_command(
        &mut self,
        command: Command,
        error_context: &str,
    ) -> Result<String, String> {
        let selection = self.session.selection();
        let math_edit_active = self.session.math_edit().is_some();
        // 结构选区可能只覆盖公式块而没有块环境；此时命令会跨块替换节点，只能发布完整快照。
        let has_structure_selection = self.session.has_structure_selection();
        let reusable_paragraph_id = (!math_edit_active
            && !has_structure_selection
            && selection.anchor.paragraph_id == selection.focus.paragraph_id)
            .then(|| selection.focus.paragraph_id.clone());
        let delete_is_paragraph_local = matches!(&command, Command::Delete(Direction::Backward))
            && reusable_paragraph_id.is_some()
            && (selection.anchor.offset != selection.focus.offset || selection.focus.offset > 0);
        let can_reuse_layout = matches!(
            &command,
            Command::InsertParagraphBreak | Command::InsertSoftBreak
        ) || matches!(&command, Command::PasteText(_))
            && reusable_paragraph_id.is_some()
            || delete_is_paragraph_local;
        if can_reuse_layout {
            self.base_snapshot()?;
        }
        // 剪贴板命令保留引擎的稳定 clipboard.* 错误码，供 native 映射用户文案。
        let preserve_clipboard_error = error_context.starts_with("clipboard.");
        let effect = self.session.run(command).map_err(|error| {
            let message = error.to_string();
            if preserve_clipboard_error && message.starts_with("clipboard.") {
                message
            } else {
                format!("{error_context}: {message}")
            }
        })?;
        if effect.composition_changed {
            self.clear_composition_state();
        }
        self.preferred_visual_x_pt = None;
        let mut delete_delta = None;
        if can_reuse_layout && let Some(paragraph_id) = reusable_paragraph_id.as_ref() {
            let previous = self
                .last_snapshot
                .as_ref()
                .ok_or_else(|| "layout.snapshot_unavailable".to_owned())?;
            let base_generation = previous.document_generation;
            let updated = self
                .layout
                .layout_session_reusing(&self.session, previous, paragraph_id)
                .map_err(|error| error.to_string())?;
            if delete_is_paragraph_local {
                delete_delta = DocumentLayoutDeltaView::first_affected_page_index(
                    previous,
                    &updated,
                    paragraph_id,
                )
                .map(|start| (paragraph_id, start, base_generation));
            }
            self.last_snapshot = Some(Arc::new(updated));
        }
        self.layout_snapshot_json_with_delta(delete_delta)
    }
}

fn font_target_choices(
    scripts: Vec<(String, String)>,
) -> Vec<(String, caret_doc::DocumentFontTarget)> {
    let mut scripts = scripts;
    scripts.sort_by_key(|(tag, _)| (tag != "Latn", tag.clone()));
    scripts
        .into_iter()
        .map(|(tag, name)| {
            (
                format!("{tag} · {name}"),
                caret_doc::DocumentFontTarget::Script(tag),
            )
        })
        .collect()
}

#[cfg(test)]
mod history_layout_tests {
    use super::super::DocumentViewRuntime;
    use caret_doc::{Block, Document, Equation, MathFlow, MathTree, NodeId, Paragraph};
    use caret_engine::{Direction, DocumentRangeEndpoint, StructureSelection, VisualAffinity};
    use std::sync::Arc;

    #[test]
    fn undo_redo_block_range_reuses_unchanged_paragraph_shapes() {
        let mut document = Document::blank();
        let mut blocks: Vec<_> = (0..64)
            .map(|index| {
                let mut paragraph = Paragraph::empty(NodeId::generate());
                paragraph.inlines = vec![caret_doc::ParagraphContent::Text(caret_doc::TextFlow {
                    runs: vec![caret_doc::Run {
                        text: format!("paragraph {index} with enough text to shape"),
                        language: None,
                        props: Default::default(),
                    }],
                })];
                Block::Paragraph(paragraph)
            })
            .collect();
        let retained_id = match &blocks[5] {
            Block::Paragraph(paragraph) => paragraph.id.clone(),
            _ => unreachable!(),
        };
        let equation_id = NodeId::generate();
        blocks.insert(
            32,
            Block::Equation(Equation {
                id: equation_id.clone(),
                math_tree: MathTree {
                    schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                    root: MathFlow {
                        id: NodeId::generate(),
                        content: Vec::new(),
                    },
                },
            }),
        );
        document.body = blocks.into_iter().map(Arc::new).collect();
        let mut runtime = DocumentViewRuntime::new(document)
            .unwrap_or_else(|error| panic!("valid document runtime should open: {error}"));
        runtime
            .layout_snapshot_json()
            .unwrap_or_else(|error| panic!("initial layout should succeed: {error}"));
        let initial_layout = Arc::clone(
            &runtime
                .last_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.paragraph_by_id(&retained_id))
                .unwrap_or_else(|| panic!("retained paragraph should be laid out"))
                .layout,
        );

        runtime
            .session_mut_for_test()
            .set_pointer_structure_selection(
                StructureSelection {
                    anchor: DocumentRangeEndpoint::BlockEdge {
                        block_id: equation_id.clone(),
                        side: Direction::Backward,
                    },
                    focus: DocumentRangeEndpoint::BlockEdge {
                        block_id: equation_id.clone(),
                        side: Direction::Forward,
                    },
                },
                VisualAffinity::Downstream,
                VisualAffinity::Downstream,
            )
            .unwrap_or_else(|error| panic!("equation selection should succeed: {error}"));
        runtime
            .handle_editor_key_json("backspace")
            .unwrap_or_else(|error| panic!("equation deletion should succeed: {error}"));
        assert!(
            runtime
                .last_snapshot
                .as_ref()
                .is_some_and(|snapshot| !snapshot.math_blocks.contains_key(&equation_id))
        );

        runtime
            .undo_json()
            .unwrap_or_else(|error| panic!("structural undo should succeed: {error}"));
        let restored = runtime
            .last_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.paragraph_by_id(&retained_id))
            .unwrap_or_else(|| panic!("retained paragraph should remain laid out"));
        assert!(Arc::ptr_eq(&initial_layout, &restored.layout));
        assert!(
            runtime
                .last_snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.math_blocks.contains_key(&equation_id))
        );

        let after_undo_layout = Arc::clone(&restored.layout);
        runtime
            .redo_json()
            .unwrap_or_else(|error| panic!("structural redo should succeed: {error}"));
        let redone = runtime
            .last_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.paragraph_by_id(&retained_id))
            .unwrap_or_else(|| panic!("retained paragraph should remain laid out"));
        assert!(Arc::ptr_eq(&after_undo_layout, &redone.layout));
        assert!(
            runtime
                .last_snapshot
                .as_ref()
                .is_some_and(|snapshot| !snapshot.math_blocks.contains_key(&equation_id))
        );
    }
}
