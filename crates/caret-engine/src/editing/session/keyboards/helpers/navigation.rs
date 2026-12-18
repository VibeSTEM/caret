//! 提交导航 handler 已判定目标的候选，不选择按键状态优先级。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::super::super::Session;
use crate::editing::paragraph_ops::compare_positions;
use crate::editing::{
    Command, Direction, DocumentRangeEndpoint, EditError, Effect, HostCaretKind, HostCaretPosition,
    MathEditBranch, MathTextPosition, NavigationCandidate, NavigationGeneration, NavigationIntent,
    Pos, Selection,
};
use caret_layout::VisualAffinity;

impl Session {
    /// 左右方向键共享分派入口：统一经过空/非空行内宿主三态边界与块边界仲裁。
    pub(in crate::editing::session::keyboards) fn handle_horizontal_arrow(
        &mut self,
        direction: Direction,
        candidate: Option<NavigationCandidate>,
        extend: bool,
    ) -> Result<Effect, EditError> {
        if self.composition.is_some() {
            return Ok(Effect::default());
        }
        self.ensure_math_edit_revision_current()?;
        if self.command_line.is_some() {
            return self.run(Command::MoveCommandLineCursor(direction));
        }
        if let Some(edit) = self.math_edit.as_ref() {
            return match &edit.branch {
                MathEditBranch::Text { .. } => match candidate {
                    Some(NavigationCandidate::MathText {
                        focus,
                        visual_affinity,
                        generation,
                    }) => self.commit_math_text_navigation_candidate(
                        focus,
                        visual_affinity,
                        generation,
                        extend,
                    ),
                    None => {
                        let context = self
                            .math_text_input_context()
                            .ok_or(EditError::InvalidPosition)?;
                        let at_edge = match direction {
                            Direction::Backward => context.focus_utf16 == 0,
                            Direction::Forward => {
                                context.focus_utf16
                                    == context.surrounding_text.encode_utf16().count()
                            }
                        };
                        if !at_edge {
                            return Ok(Effect::default());
                        }
                        if !extend {
                            self.run(Command::MoveCaret(direction))
                        } else {
                            // 文本岛内没有同方向后续：与 Tree 分支一致，离开当前层即转为
                            // 整个公式宿主选区，不在光标处静默丢失已累积的锚点。
                            self.convert_math_host_to_document_selection(direction)
                        }
                    }
                    Some(_) => Err(EditError::InvalidPosition),
                },
                MathEditBranch::Tree { .. } | MathEditBranch::Source => {
                    if let Some(candidate) = candidate {
                        match candidate {
                            NavigationCandidate::Document { generation, .. } => {
                                self.validate_navigation_generation(&generation)?;
                            }
                            NavigationCandidate::BlockEdge { .. }
                            | NavigationCandidate::MathText { .. }
                            | NavigationCandidate::InlineMathRangeEdge { .. }
                            | NavigationCandidate::MathTextHit { .. }
                            | NavigationCandidate::MathTreeHit { .. } => {
                                return Err(EditError::InvalidPosition);
                            }
                        }
                    }
                    match &edit.branch {
                        MathEditBranch::Tree { .. } if extend => {
                            self.extend_math_tree_selection(direction)
                        }
                        MathEditBranch::Tree { .. } => self.run(Command::MoveCaret(direction)),
                        // 源码分支没有本地选区；扩选沿用非扩选的光标移动（已知限制）。
                        MathEditBranch::Source => self.run(Command::MoveCaret(direction)),
                        // 文本分支已由外层处理；FFI 路径不制造 panic，改为可恢复错误。
                        MathEditBranch::Text { .. } => Err(EditError::InvalidPosition),
                    }
                }
            };
        }
        // 结构范围是文档级选区：普通方向键先折叠到范围对应边缘并消费按键，不能沿用
        // 折叠在焦点端的文本光标继续移动一个步长。
        if extend {
            return self.extend_inline_selection(direction, candidate.as_ref());
        }
        if self.has_structure_selection() {
            return self.collapse_structure_selection(direction);
        }
        if let Some(effect) =
            self.step_inline_host_horizontal_boundary(direction, candidate.as_ref())?
        {
            return Ok(effect);
        }
        if let Some(effect) = self.step_table_horizontally(direction, candidate.as_ref())? {
            return Ok(effect);
        }
        if candidate.is_none()
            && matches!(
                self.host_caret_position.as_ref(),
                Some(
                    HostCaretPosition::Before {
                        kind: HostCaretKind::Inline,
                        ..
                    } | HostCaretPosition::After {
                        kind: HostCaretKind::Inline,
                        ..
                    }
                )
            )
        {
            return self.run(Command::MoveCaret(direction));
        }
        match candidate {
            Some(NavigationCandidate::Document {
                focus,
                visual_affinity,
                generation,
            }) => self.commit_document_navigation_candidate(
                focus,
                visual_affinity,
                generation,
                NavigationIntent::Horizontal,
                Some(direction),
                extend,
            ),
            Some(
                NavigationCandidate::BlockEdge { .. }
                | NavigationCandidate::MathText { .. }
                | NavigationCandidate::InlineMathRangeEdge { .. }
                | NavigationCandidate::MathTextHit { .. }
                | NavigationCandidate::MathTreeHit { .. },
            ) => Err(EditError::InvalidPosition),
            None => self.complete_horizontal_document_edge(direction, extend),
        }
    }

    /// 统一处理空 `InlineEnvironment` 与非空行内宿主（`InlineEnvironment` / Run 属性范围）的水平边界进出。
    fn step_inline_host_horizontal_boundary(
        &mut self,
        direction: Direction,
        candidate: Option<&NavigationCandidate>,
    ) -> Result<Option<Effect>, EditError> {
        if self.selection.anchor != self.selection.focus || self.block_boundary_exit().is_some() {
            return Ok(None);
        }
        // 纯视觉亲和性切换候选交由 commit_document_navigation_candidate 处理，避免先翻转逻辑亲和性。
        if let Some(NavigationCandidate::Document {
            focus,
            visual_affinity,
            generation,
        }) = candidate
        {
            self.validate_navigation_generation(generation)?;
            if focus == &self.selection.focus && *visual_affinity != self.selection_visual_affinity
            {
                return Ok(None);
            }
        }
        let logical_direction = match candidate {
            None => direction,
            Some(NavigationCandidate::Document {
                focus, generation, ..
            }) => {
                self.validate_navigation_generation(generation)?;
                let current = self.selection.focus.clone();
                if focus.paragraph_id == current.paragraph_id && focus.story == current.story {
                    if focus.offset > current.offset {
                        Direction::Forward
                    } else if focus.offset < current.offset {
                        Direction::Backward
                    } else {
                        direction
                    }
                } else {
                    match compare_positions(
                        &self.document.body,
                        &self.paragraph_index,
                        &current,
                        focus,
                    ) {
                        Ok(std::cmp::Ordering::Less) => Direction::Forward,
                        Ok(std::cmp::Ordering::Greater) => Direction::Backward,
                        _ => direction,
                    }
                }
            }
            Some(_) => return Ok(None),
        };
        if self.empty_inline_boundary_candidate_matches(logical_direction, candidate)?
            && let Some(effect) = self.move_empty_inline_host_boundary(logical_direction)?
        {
            return Ok(Some(effect));
        }
        if matches!(
            self.host_caret_position.as_ref(),
            Some(HostCaretPosition::Inside {
                kind: HostCaretKind::Inline,
                ..
            })
        ) {
            return Ok(None);
        }
        self.step_nonempty_inline_host_boundary(logical_direction)
    }

    /// Inline 扩展的共享入口：InlineMath adapter 可提供局部树坐标，普通文本与
    /// InlineEnvironment 沿用 TextMap 候选；生成的范围交给共享 Session 仲裁。
    pub(in crate::editing::session::keyboards) fn extend_inline_selection(
        &mut self,
        direction: Direction,
        candidate: Option<&NavigationCandidate>,
    ) -> Result<Effect, EditError> {
        if let Some(effect) = self.step_inline_math_range_adapter(direction, candidate)? {
            return Ok(effect);
        }
        match candidate {
            Some(NavigationCandidate::Document {
                focus,
                visual_affinity,
                generation,
            }) => self.commit_document_navigation_candidate(
                focus.clone(),
                *visual_affinity,
                generation.clone(),
                NavigationIntent::Horizontal,
                Some(direction),
                true,
            ),
            None => self.complete_horizontal_document_edge(direction, true),
            Some(_) => Err(EditError::InvalidPosition),
        }
    }

    /// 验证候选所属的 Session 和文档代际；字体代际由 app 布局服务先行校验。
    pub(in crate::editing::session) fn validate_navigation_generation(
        &self,
        generation: &NavigationGeneration,
    ) -> Result<(), EditError> {
        if &generation.session_id != self.session_id()
            || generation.document_generation != self.document_generation()
        {
            return Err(EditError::InvalidPosition);
        }
        Ok(())
    }

    /// 仅在布局候选停留于当前边界、或跨段前仍需完成空行内宿主进出迁移时返回 `true`。
    pub(in crate::editing::session::keyboards) fn empty_inline_boundary_candidate_matches(
        &mut self,
        direction: Direction,
        candidate: Option<&NavigationCandidate>,
    ) -> Result<bool, EditError> {
        match candidate {
            None => Ok(true),
            Some(NavigationCandidate::Document {
                focus,
                visual_affinity,
                generation,
            }) => {
                self.validate_navigation_generation(generation)?;
                let current_focus = self.selection.focus.clone();
                let current_visual_affinity = self.selection_visual_affinity;
                let map = self.text_map_for(focus)?;
                map.validate_pos(focus)?;
                if focus.paragraph_id != current_focus.paragraph_id
                    || focus.story != current_focus.story
                {
                    let forward = match compare_positions(
                        &self.document.body,
                        &self.paragraph_index,
                        &current_focus,
                        focus,
                    ) {
                        Ok(std::cmp::Ordering::Less) => true,
                        Ok(std::cmp::Ordering::Greater) => false,
                        _ => direction == Direction::Forward,
                    };
                    let host_position = self.host_caret_position.clone();
                    let current_map = self.text_map_for(&current_focus)?;
                    let host_edge = match host_position.as_ref() {
                        Some(position)
                            if position.kind() == HostCaretKind::Inline
                                && current_map.is_empty_inline_environment(
                                    current_focus.offset,
                                    position.host_id(),
                                ) =>
                        {
                            let transition = position.horizontal_transition(forward, true, true);
                            if matches!(
                                transition,
                                crate::editing::HostCaretTransition::MoveOutside
                            ) && current_map
                                .adjacent_empty_inline_environment(
                                    current_focus.offset,
                                    position.host_id(),
                                    forward,
                                )
                                .is_some()
                            {
                                return Ok(true);
                            }
                            Some(transition)
                        }
                        None => current_map
                            .empty_inline_environment_stack_at(
                                current_focus.offset,
                                current_focus.affinity,
                            )
                            .last()
                            .and_then(|span| span.id.clone())
                            .map(|host_id| {
                                let edge = match current_focus.affinity {
                                    crate::editing::Affinity::Upstream => {
                                        HostCaretPosition::<Pos>::Before {
                                            host_id,
                                            kind: HostCaretKind::Inline,
                                        }
                                    }
                                    crate::editing::Affinity::Downstream => {
                                        HostCaretPosition::<Pos>::After {
                                            host_id,
                                            kind: HostCaretKind::Inline,
                                        }
                                    }
                                };
                                edge.horizontal_transition(forward, true, true)
                            }),
                        _ => None,
                    };
                    return Ok(matches!(
                        host_edge,
                        Some(
                            crate::editing::HostCaretTransition::EnterStart
                                | crate::editing::HostCaretTransition::EnterEnd
                                | crate::editing::HostCaretTransition::LeaveBefore
                                | crate::editing::HostCaretTransition::LeaveAfter
                        )
                    ));
                }
                Ok(if focus.offset == current_focus.offset {
                    *visual_affinity == current_visual_affinity
                } else {
                    map.has_empty_inline_environment_between(focus.offset, current_focus.offset)
                })
            }
            Some(_) => Ok(false),
        }
    }

    pub(in crate::editing::session::keyboards) fn step_table_horizontally(
        &mut self,
        direction: Direction,
        candidate: Option<&NavigationCandidate>,
    ) -> Result<Option<Effect>, EditError> {
        if self.table_context().is_none() {
            return Ok(None);
        }
        if let Some(candidate) = candidate {
            let NavigationCandidate::Document {
                focus,
                visual_affinity,
                generation,
            } = candidate
            else {
                return Err(EditError::InvalidPosition);
            };
            self.validate_navigation_generation(generation)?;
            self.text_map_for(focus)?.validate_pos(focus)?;
            if focus.paragraph_id == self.selection.focus.paragraph_id
                && (focus.offset != self.selection.focus.offset
                    || *visual_affinity != self.selection_visual_affinity)
            {
                return Ok(None);
            }
        }
        self.table_arrow_step(
            super::super::super::table::TableArrowAxis::Horizontal,
            direction,
        )
    }

    /// 提交正文候选；锚点根据调用方已选择的扩展状态构造。
    pub(in crate::editing::session::keyboards) fn commit_document_navigation_candidate(
        &mut self,
        focus: Pos,
        visual_affinity: VisualAffinity,
        generation: NavigationGeneration,
        intent: NavigationIntent,
        direction: Option<Direction>,
        extend: bool,
    ) -> Result<Effect, EditError> {
        self.validate_navigation_generation(&generation)?;
        if extend
            && intent == NavigationIntent::Horizontal
            && let Some(direction) = direction
            && self
                .block_boundary_exit()
                .is_some_and(|(_, side)| side != direction)
        {
            self.text_map_for(&focus)?.validate_pos(&focus)?;
            return self.extend_structure_selection(direction);
        }
        let retained_empty_inline_host = if !extend
            && focus.paragraph_id == self.selection.focus.paragraph_id
            && focus.story == self.selection.focus.story
            && focus.offset == self.selection.focus.offset
        {
            let position = self.host_caret_position.clone();
            let map = self.text_map_for(&focus)?;
            position.filter(|position| {
                position.kind() == crate::editing::HostCaretKind::Inline
                    && map.is_empty_inline_environment(focus.offset, position.host_id())
            })
        } else {
            None
        };
        if !extend
            && self.block_boundary_exit().is_none()
            && self.selection.anchor == self.selection.focus
            && focus == self.selection.focus
            && visual_affinity != self.selection_visual_affinity
        {
            let changed = self.selection_visual_affinity != visual_affinity
                || self.selection_anchor_visual_affinity != visual_affinity;
            self.selection_visual_affinity = visual_affinity;
            self.selection_anchor_visual_affinity = visual_affinity;
            return Ok(Effect {
                selection_changed: changed,
                ..Effect::default()
            });
        }
        if extend
            && self.has_structure_selection()
            && let Some(direction) = direction
        {
            // 活动焦点是最近一次扩展落点：正向选区在后端，反向选区在前端。继续扩选
            // 必须从它按一个文档单元前进，否则反向 Shift+Left 会退化成环境内部逐字移动。
            let active = self.current_range_focus_endpoint();
            if matches!(active, DocumentRangeEndpoint::BlockEdge { .. }) {
                // 反向扩选从块外侧边界进入前段文本时，单元边界是段落终点；视觉候选
                // 仍停在标题起点等折叠落点，必须按单元落点继续。正向扩选只在下一个
                // 单元仍是复杂块时强制按单元，保留普通文本候选的精确端点契约。
                let next_is_complex = matches!(
                    self.next_range_focus_step(&active, direction),
                    Ok(Some(DocumentRangeEndpoint::BlockEdge { .. }))
                );
                if direction == Direction::Backward || next_is_complex {
                    return self.extend_structure_selection(direction);
                }
            }
        }
        if extend
            && self.has_structure_selection()
            && self.structure_selection_anchor().is_none()
            && let Some(direction) = direction
        {
            // 锚点是块外侧边界时继续按文档单位扩展，避免丢失已覆盖的块对象。
            return self.extend_structure_selection(direction);
        }
        if extend
            && self.has_structure_selection()
            && self.structure_selection_text_anchor().is_none()
        {
            // 块外侧锚点两侧都没有可映射的文本落点（文档边缘的块）：按候选相对当前
            // 焦点的文档方向继续按单元扩展，避免把已覆盖块对象投影出范围。
            let current_focus = self
                .structure_selection_range()
                .map(|(_, focus)| focus.clone())
                .ok_or(EditError::InvalidPosition)?;
            let inferred = if self
                .compare_range_endpoints(
                    &DocumentRangeEndpoint::Text(focus.clone()),
                    &current_focus,
                )?
                .is_gt()
            {
                Direction::Forward
            } else {
                Direction::Backward
            };
            return self.extend_structure_selection(direction.unwrap_or(inferred));
        }
        let anchor = if extend {
            self.structure_selection_text_anchor()
                .unwrap_or_else(|| self.selection.anchor.clone())
        } else {
            focus.clone()
        };
        let result = self.set_navigation_selection_with_direction(
            Selection {
                anchor,
                focus: focus.clone(),
            },
            visual_affinity,
            intent,
            direction,
        );
        if result.is_ok()
            && let Some(position) = retained_empty_inline_host
            && self.math_edit.is_none()
            && self.selection.focus == focus
            && self
                .host_caret_position
                .as_ref()
                .is_none_or(|current| current == &position)
        {
            self.set_host_caret_position(Some(position));
        }
        result
    }

    /// 提交 MathText 候选并保留树内逻辑锚点与视觉亲和性。
    pub(in crate::editing::session::keyboards) fn commit_math_text_navigation_candidate(
        &mut self,
        focus: MathTextPosition,
        visual_affinity: VisualAffinity,
        generation: NavigationGeneration,
        extend: bool,
    ) -> Result<Effect, EditError> {
        self.validate_navigation_generation(&generation)?;
        let context = self
            .math_text_input_context()
            .ok_or(EditError::InvalidPosition)?;
        let (anchor, anchor_visual_affinity) = if extend {
            (context.anchor, context.anchor_visual_affinity)
        } else {
            (focus.clone(), visual_affinity)
        };
        self.set_math_text_selection_positions_with_visual_affinities(
            anchor,
            focus,
            anchor_visual_affinity,
            visual_affinity,
        )
    }

    /// 提交 Home/End 候选；调用方已处理 composition、命令行和 MathEdit 优先级。
    pub(in crate::editing::session::keyboards) fn commit_math_visual_line_edge_candidate(
        &mut self,
        candidate: Option<NavigationCandidate>,
        extend: bool,
    ) -> Result<Effect, EditError> {
        let branch = &self
            .math_edit
            .as_ref()
            .ok_or(EditError::InvalidPosition)?
            .branch;
        match (branch, candidate) {
            (
                MathEditBranch::Text { .. },
                Some(NavigationCandidate::MathText {
                    focus,
                    visual_affinity,
                    generation,
                }),
            ) => self.commit_math_text_navigation_candidate(
                focus,
                visual_affinity,
                generation,
                extend,
            ),
            (MathEditBranch::Text { .. }, None) => Ok(Effect::default()),
            (MathEditBranch::Text { .. }, Some(_)) => Err(EditError::InvalidPosition),
            (
                MathEditBranch::Tree { .. } | MathEditBranch::Source,
                Some(NavigationCandidate::Document { generation, .. }),
            ) => {
                self.validate_navigation_generation(&generation)?;
                Ok(Effect::default())
            }
            (MathEditBranch::Tree { .. } | MathEditBranch::Source, Some(_)) => {
                Err(EditError::InvalidPosition)
            }
            (MathEditBranch::Tree { .. } | MathEditBranch::Source, None) => Ok(Effect::default()),
        }
    }

    /// 完成正文水平导航的空候选边缘动作；按键 handler 负责调用时机。
    pub(in crate::editing::session) fn complete_horizontal_document_edge(
        &mut self,
        direction: Direction,
        extend: bool,
    ) -> Result<Effect, EditError> {
        if extend {
            // 布局没有给出候选时，扩选仍按共享文档单元前进，跨入相邻 Equation/Align。
            return self.extend_structure_selection(direction);
        }
        if let Some(effect) = self.move_from_block_boundary_stop(direction)? {
            return Ok(effect);
        }
        if self.enter_adjacent_math_if_present(direction)? {
            return Ok(Effect {
                selection_changed: true,
                ..Effect::default()
            });
        }
        if self.park_beside_adjacent_atomic_block(direction, true)? {
            return Ok(Effect {
                selection_changed: true,
                ..Effect::default()
            });
        }
        self.run(Command::ExitBlockEnvironment(direction))
    }

    /// 完成正文视觉列的上下边缘；若相邻块是显示公式，复用同一块邻接入口。
    pub(in crate::editing::session) fn complete_vertical_document_edge(
        &mut self,
        direction: Direction,
        extend: bool,
    ) -> Result<Effect, EditError> {
        if let Some(effect) = self.move_vertically_at_block_boundary(direction, extend)? {
            return Ok(effect);
        }
        if !extend
            && self.selection.anchor == self.selection.focus
            && self.block_boundary_exit().is_none()
            && self.focus_is_inside_table_cell_environment()
            && let Some(effect) = self.exit_block_environment_at_vertical_edge(direction)?
        {
            return Ok(effect);
        }
        if extend && self.block_boundary_exit().is_some() {
            return self.extend_structure_selection(direction);
        }
        // 外侧停靠的前进方向取决于真实视觉行；没有候选即保持原位。
        if self.block_boundary_exit().is_some() {
            return Ok(Effect::default());
        }
        if !extend {
            if self.park_beside_adjacent_atomic_block(direction, false)? {
                return Ok(Effect {
                    selection_changed: true,
                    ..Effect::default()
                });
            }
            return Ok(Effect::default());
        }
        // 块外侧端点（例如选中公式后的焦点）按共享文档单元继续移动。
        if self
            .structure_selection_range()
            .is_some_and(|(_, focus)| matches!(focus, DocumentRangeEndpoint::BlockEdge { .. }))
        {
            return self.extend_structure_selection(direction);
        }
        // 无布局候选的调用方只能在确定的文本首尾跨入相邻原子块。
        let focus = self.selection.focus.clone();
        let at_paragraph_edge = match direction {
            Direction::Backward => focus.offset == 0,
            Direction::Forward => focus.offset == self.text_map_for(&focus)?.text.len(),
        };
        if self.selection.anchor == self.selection.focus
            && at_paragraph_edge
            && self.adjacent_atomic_block(&focus, direction)?.is_some()
        {
            return self.extend_structure_selection(direction);
        }
        Ok(Effect::default())
    }
}
