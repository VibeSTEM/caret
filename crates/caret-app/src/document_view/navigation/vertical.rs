//! 将键盘上下移动映射到相邻视觉行的最近光标位置。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::{
    DocumentViewRuntime, TextNavigationState, commit_text_navigation, dispatch_navigation_key,
    move_math_tree_vertical, move_math_vertical, navigation_generation, vertical_navigation_key,
};
use caret_doc::NodeId;
use caret_engine::{
    Affinity, Command, Direction, DocumentLayoutSnapshot, DocumentRangeEndpoint, HitAffinity,
    MathEditTarget, NavigationCandidate, Pos, VisualAffinity,
};

impl DocumentViewRuntime {
    /// 移动或扩展当前会话的视觉选区，返回更新后的交互状态。
    pub fn move_vertical_caret_json(
        &mut self,
        line_delta: isize,
        extend: bool,
    ) -> Result<String, String> {
        if self.session.command_line().is_some() {
            return dispatch_navigation_key(
                self,
                vertical_navigation_key(line_delta, None, extend),
                "navigation.command_line",
            );
        }
        // InlineMath 在公式内没有垂直候选时先退出 MathEdit，同一次按键还要继续
        // 文档纵向导航；记录进入数学分支前的 Inline 目标，退出后按文档路径重放。
        let inline_math_edit = self
            .session
            .math_edit()
            .is_some_and(|edit| matches!(edit.target, MathEditTarget::Inline { .. }));
        let math_result = if self.session.math_text_input_context().is_some() {
            move_math_vertical(self, line_delta, extend)
        } else if self.session.math_tree_input_context().is_some() {
            move_math_tree_vertical(self, line_delta, extend)
        } else if inline_math_edit {
            // InlineMath 的 Source 分支没有本地垂直选区：直接按公式边界退出，
            // 随后由本函数在同一次按键内继续文档纵向导航。
            Some(dispatch_navigation_key(
                self,
                vertical_navigation_key(line_delta, None, extend),
                "navigation.inline_math_source_exit",
            ))
        } else {
            None
        };
        if let Some(result) = math_result {
            let result = result?;
            if inline_math_edit && self.session.math_edit().is_none() {
                // 公式已在本次按键中退出到 U+FFFC 前/后侧，继续同一方向的文档
                // 纵向导航；此时 math_edit 为 None，递归不会再次进入数学分支。
                return self.move_vertical_caret_json(line_delta, extend);
            }
            return Ok(result);
        }
        let direction = if line_delta < 0 {
            Direction::Backward
        } else {
            Direction::Forward
        };
        if self
            .session
            .block_boundary_uses_vertical_step(direction, extend)
        {
            return dispatch_navigation_key(
                self,
                vertical_navigation_key(line_delta, None, extend),
                "navigation.vertical",
            );
        }
        let boundary = self.session.block_boundary_exit();
        let structure_range = self.session.structure_selection_range();
        let block_focus = structure_range.and_then(|(_, focus)| match focus {
            DocumentRangeEndpoint::BlockEdge { block_id, side } => Some((block_id.clone(), *side)),
            _ => None,
        });
        if let Some((block_id, side)) = block_focus.as_ref().or(boundary.as_ref()) {
            return self.move_vertical_from_block(
                block_id,
                *side,
                boundary.is_some(),
                line_delta,
                extend,
            );
        }
        let (at_vertical_edge, at_line_start) = {
            let focus = self.session.selection().focus.clone();
            let visual_affinity = self.session.selection_visual_affinity();
            let preferred_x = self.preferred_visual_x_pt;
            let snapshot = self.current_snapshot()?;
            let Some(paragraph_index) = snapshot.paragraph_index_by_id(&focus.paragraph_id) else {
                return Err("navigation.unknown_paragraph".to_owned());
            };
            let layout = &snapshot.paragraphs[paragraph_index].layout;
            let Some(cursor) = layout.cursor_at(focus.offset, visual_affinity) else {
                return Err("navigation.invalid_caret".to_owned());
            };
            let at_vertical_edge = layout
                .move_vertical(cursor, line_delta, preferred_x)
                .is_none();
            let at_line_start = at_vertical_edge
                && extend
                && layout
                    .move_to_visual_line_edge(cursor, false)
                    .is_some_and(|start| {
                        if start == cursor {
                            return true;
                        }
                        // 折行和双向文本以实际视觉位置判同行行首。
                        layout
                            .cursor_geometry_with_line(start, 0.0)
                            .zip(layout.cursor_geometry_with_line(cursor, 0.0))
                            .is_some_and(|((start, start_line), (current, current_line))| {
                                start_line == current_line
                                    && (start.x0 - current.x0).abs() <= f64::EPSILON
                            })
                    });
            (at_vertical_edge, at_line_start)
        };
        if at_vertical_edge {
            let focus_before_edge = self.session.selection().focus.clone();
            let candidate = if extend {
                let generation = navigation_generation(self)?;
                self.session
                    .adjacent_atomic_selection_candidate(direction, at_line_start, generation)
                    .map_err(|error| format!("navigation.vertical_edge: {error}"))?
            } else {
                None
            };
            let result = dispatch_navigation_key(
                self,
                vertical_navigation_key(line_delta, candidate, extend),
                "navigation.vertical_edge",
            )?;
            // 宿主边界先于跨行候选提交。焦点已变时，旧视觉候选不能再提交一次。
            if self.session.selection().focus != focus_before_edge {
                self.preferred_visual_x_pt = None;
                return Ok(result);
            }
            if self.session.math_edit().is_some()
                || self.session.block_boundary_exit().is_some()
                || self
                    .session
                    .structure_selection_range()
                    .is_some_and(|(_, focus)| {
                        matches!(focus, DocumentRangeEndpoint::BlockEdge { .. })
                    })
            {
                self.preferred_visual_x_pt = None;
                return Ok(result);
            }
        }
        let current = self.session.selection().clone();
        let selection_anchor = self
            .session
            .structure_selection_anchor()
            .cloned()
            .unwrap_or_else(|| current.anchor.clone());
        let current_visual = self.session.selection_visual_affinity();
        let current_anchor_visual = self.session.selection_anchor_visual_affinity();
        let preferred_visual_x = self.preferred_visual_x_pt;
        let target = vertical_text_target(
            self.current_snapshot()?,
            &current.focus,
            current_visual,
            line_delta,
            preferred_visual_x,
        )?;
        let Some((focus, visual_affinity, preferred_x)) = target else {
            return dispatch_navigation_key(
                self,
                vertical_navigation_key(line_delta, None, extend),
                "navigation.vertical",
            );
        };
        let generation = navigation_generation(self)?;
        commit_text_navigation(
            self,
            selection_anchor,
            focus,
            TextNavigationState {
                current_anchor_visual,
                focus_visual: visual_affinity,
                extend,
                preferred_x: Some(preferred_x),
            },
            |session, _, focus, _, focus_visual| {
                let candidate = Some(NavigationCandidate::Document {
                    focus,
                    visual_affinity: focus_visual,
                    generation: generation.clone(),
                });
                session
                    .run(Command::EditorKey(vertical_navigation_key(
                        line_delta, candidate, extend,
                    )))
                    .map_err(|error| format!("selection.set: {error}"))
            },
        )
    }

    fn move_vertical_from_block(
        &mut self,
        block_id: &NodeId,
        side: Direction,
        at_block_boundary: bool,
        line_delta: isize,
        extend: bool,
    ) -> Result<String, String> {
        let generation = navigation_generation(self)?;
        let focus = self.session.selection().focus.clone();
        let affinity = self.session.selection_visual_affinity();
        let preferred = self.preferred_visual_x_pt;
        let snapshot = self.current_snapshot()?;
        let fallback = snapshot
            .caret_geometry(&focus, affinity)
            .ok_or_else(|| "navigation.invalid_caret".to_owned())?;
        let caret = snapshot.block_boundary_caret(block_id, side, fallback);
        let margin = snapshot.pages[caret.page_index].margin_left_pt as f32;
        // 块外侧停靠的页面列独立于借用的正文光标；后续连续扩选仍沿用同一列。
        let x = if at_block_boundary {
            caret.x_pt as f32
        } else {
            preferred.map_or(caret.x_pt as f32, |x| x + margin)
        };
        let candidate = snapshot.vertical_candidate_from_block(
            caret,
            Some((block_id, side)),
            line_delta,
            x,
            generation,
        );
        let target_margin = match &candidate {
            Some(NavigationCandidate::Document {
                focus,
                visual_affinity,
                ..
            }) => snapshot
                .caret_geometry(focus, *visual_affinity)
                .map(|geometry| snapshot.pages[geometry.page_index].margin_left_pt as f32),
            _ => None,
        };
        if candidate.is_none() && !extend {
            return self.interaction_state_json();
        }
        let result = dispatch_navigation_key(
            self,
            vertical_navigation_key(line_delta, candidate, extend),
            "navigation.vertical",
        )?;
        self.preferred_visual_x_pt = Some(target_margin.map_or(x, |margin| x - margin));
        Ok(result)
    }
}

fn vertical_text_target(
    snapshot: &DocumentLayoutSnapshot,
    focus: &Pos,
    visual_affinity: VisualAffinity,
    line_delta: isize,
    preferred_visual_x: Option<f32>,
) -> Result<Option<(Pos, VisualAffinity, f32)>, String> {
    let paragraph_index = snapshot
        .paragraph_index_by_id(&focus.paragraph_id)
        .ok_or_else(|| "navigation.unknown_paragraph".to_owned())?;
    let paragraph = &snapshot.paragraphs[paragraph_index];
    let cursor = paragraph
        .layout
        .cursor_at(focus.offset, visual_affinity)
        .ok_or_else(|| "navigation.invalid_caret".to_owned())?;
    let moved = paragraph
        .layout
        .move_vertical(cursor, line_delta, preferred_visual_x);
    Ok(moved
        .map(|(cursor, preferred_x)| {
            (
                Pos {
                    offset: cursor.byte_index(),
                    affinity: focus.affinity,
                    ..focus.clone()
                },
                cursor.affinity(),
                preferred_x,
            )
        })
        .or_else(|| {
            let adjacent_index = if line_delta < 0 {
                paragraph_index.checked_sub(1)
            } else {
                paragraph_index.checked_add(1)
            }?;
            let adjacent = snapshot.paragraphs.get(adjacent_index)?;
            let line_index = if line_delta < 0 {
                adjacent.layout.paragraph.lines.len().checked_sub(1)?
            } else {
                0
            };
            let preferred_x = preferred_visual_x
                .unwrap_or_else(|| paragraph.layout.cursor_geometry(cursor, 0.0).x0 as f32);
            let hit = adjacent
                .layout
                .cursor_from_point_on_line(preferred_x, line_index)?;
            let position_affinity = match hit.logical_affinity {
                HitAffinity::Upstream => Affinity::Upstream,
                HitAffinity::Downstream => Affinity::Downstream,
            };
            Some((
                Pos {
                    story: adjacent.story.clone(),
                    paragraph_id: adjacent.id.clone(),
                    offset: hit.cursor.byte_index(),
                    affinity: position_affinity,
                },
                hit.cursor.affinity(),
                preferred_x,
            ))
        }))
}
