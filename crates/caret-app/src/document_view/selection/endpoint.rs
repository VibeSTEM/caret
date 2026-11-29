//! 负责选区端点 wire DTO 解析与命中身份校验。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::{BlockEdgeEndpoint, MathTreeEndpoint, math_drag_domain_id, math_hit_stop_json};
use caret_engine::{
    Affinity, DocumentLayoutSnapshot, MathEditTarget, MathPositionAffinity, MathSequencePath,
    MathTextFlowPathStep, MathTextPosition, MathTreePosition, PageMathTextDragStop, Pos, Selection,
    VisualAffinity,
};

/// 命中端点共用此校验，避免会话或排版代际交叉使用。
pub(super) fn layout_identity_matches(
    snapshot: &DocumentLayoutSnapshot,
    session_id: Option<&str>,
    document_generation: u64,
    font_generation: u64,
) -> bool {
    document_generation == snapshot.document_generation
        && font_generation == snapshot.font_generation
        && session_id == snapshot.session_id.as_ref().map(|id| id.as_str())
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PositionDto {
    kind: Option<String>,
    domain_id: Option<String>,
    x_pt: Option<f64>,
    y_pt: Option<f64>,
    page_index: Option<usize>,
    paragraph_id: Option<String>,
    offset_utf8: Option<String>,
    order_utf8: Option<String>,
    affinity: Option<String>,
    visual_affinity: Option<String>,
    document_generation: Option<String>,
    font_generation: Option<String>,
    session_id: Option<String>,
    token: Option<u64>,
    composition_revision: Option<String>,
    target: Option<MathTargetDto>,
    block_id: Option<String>,
    side: Option<String>,
    tree_host: Option<MathTreeHostDto>,
    align_cell: Option<Vec<usize>>,
    path: Option<Vec<MathPathStepDto>>,
    tree_path: Option<Vec<MathTreePathStepDto>>,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct MathTargetDto {
    kind: String,
    paragraph_id: Option<String>,
    math_id: Option<String>,
    block_id: Option<String>,
    align: Option<bool>,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct MathTreeHostDto {
    kind: String,
    owner_id: Option<String>,
    row_id: Option<String>,
    cell_id: Option<String>,
}
#[derive(serde::Deserialize)]
struct MathPathStepDto {
    kind: String,
    index: usize,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct MathTreePathStepDto {
    kind: String,
    content_index: usize,
    operand_index: Option<usize>,
}
#[derive(serde::Deserialize)]
struct SelectionDto {
    anchor: PositionDto,
    focus: PositionDto,
}
#[derive(Clone)]
pub(super) struct MathEndpoint {
    pub(super) domain_id: String,
    pub(super) page_index: usize,
    pub(super) document_generation: u64,
    pub(super) font_generation: u64,
    pub(super) session_id: String,
    pub(super) token: u64,
    pub(super) target: MathEditTarget,
    pub(super) position: MathTextPosition,
    pub(super) order_utf8: usize,
    pub(super) visual_affinity: VisualAffinity,
    pub(super) x_pt: f64,
    pub(super) y_pt: f64,
    pub(super) composition_revision: Option<u64>,
}
impl MathEndpoint {
    pub(super) fn matches_layout(&self, snapshot: &DocumentLayoutSnapshot) -> bool {
        layout_identity_matches(
            snapshot,
            Some(&self.session_id),
            self.document_generation,
            self.font_generation,
        )
    }

    pub(super) fn hit(
        &self,
        snapshot: &DocumentLayoutSnapshot,
    ) -> Option<caret_engine::PageMathTextHit> {
        snapshot.math_text_drag_hit(
            self.page_index,
            self.token,
            &self.target,
            &self.position,
            self.order_utf8,
            self.visual_affinity,
        )
    }

    pub(super) fn committed_drag_stop(
        &self,
        snapshot: &DocumentLayoutSnapshot,
    ) -> Option<PageMathTextDragStop> {
        let caret = snapshot.math_text_caret_geometry(
            &self.target,
            &self.position,
            self.visual_affinity,
        )?;
        snapshot
            .math_text_drag_stops(caret.page_index)
            .into_iter()
            .find(|stop| {
                stop.target == self.target
                    && stop.position == self.position
                    && stop.visual_affinity == self.visual_affinity
            })
    }

    pub(super) fn committed_anchor_json(
        &self,
        snapshot: &DocumentLayoutSnapshot,
    ) -> Option<serde_json::Value> {
        let stop = self.committed_drag_stop(snapshot)?;
        Some(math_hit_stop_json(
            snapshot,
            stop.caret.page_index,
            &stop,
            &math_drag_domain_id(&stop.target, stop.token),
            None,
        ))
    }
}
#[derive(Clone)]
pub(super) struct BodyEndpoint {
    pub(super) position: Pos,
    pub(super) visual_affinity: VisualAffinity,
    pub(super) session_id: Option<String>,
    pub(super) document_generation: Option<u64>,
    pub(super) font_generation: Option<u64>,
    pub(super) page_index: Option<usize>,
    pub(super) composition_revision: Option<u64>,
}
impl BodyEndpoint {
    pub(super) fn has_layout_identity(&self) -> bool {
        self.session_id.is_some()
            || self.document_generation.is_some()
            || self.font_generation.is_some()
    }

    pub(super) fn matches_layout(&self, snapshot: &DocumentLayoutSnapshot) -> bool {
        self.document_generation
            .zip(self.font_generation)
            .is_some_and(|(document_generation, font_generation)| {
                layout_identity_matches(
                    snapshot,
                    self.session_id.as_deref(),
                    document_generation,
                    font_generation,
                )
            })
            && self.page_index.is_some_and(|page_index| {
                snapshot
                    .caret_geometry(&self.position, self.visual_affinity)
                    .is_some_and(|caret| caret.page_index == page_index)
            })
    }

    pub(super) fn map_composition_endpoint(
        &self,
        snapshot: &DocumentLayoutSnapshot,
        composition_range: Option<&caret_engine::CompositionRange>,
        replaced_selection: &Selection,
        preedit_len: usize,
    ) -> Option<Self> {
        let mut position = self.position.clone();
        if let Some(caret_engine::CompositionRange::Paragraph(range)) = composition_range
            && position.paragraph_id == range.anchor.paragraph_id
            && range.anchor.paragraph_id == range.focus.paragraph_id
            && replaced_selection.anchor.paragraph_id == replaced_selection.focus.paragraph_id
            && replaced_selection.anchor.paragraph_id == position.paragraph_id
        {
            let original_start = replaced_selection
                .anchor
                .offset
                .min(replaced_selection.focus.offset);
            let original_end = replaced_selection
                .anchor
                .offset
                .max(replaced_selection.focus.offset);
            let preview_start = original_start;
            let preview_end = preview_start.checked_add(preedit_len)?;
            position.offset = if position.offset <= preview_start {
                position.offset
            } else if position.offset >= preview_end {
                original_end.checked_add(position.offset - preview_end)?
            } else if position.affinity == Affinity::Upstream {
                original_start
            } else {
                original_end
            };
        }
        let caret = snapshot.caret_geometry(&position, self.visual_affinity)?;
        Some(Self {
            position,
            visual_affinity: self.visual_affinity,
            session_id: snapshot.session_id.as_ref().map(ToString::to_string),
            document_generation: Some(snapshot.document_generation),
            font_generation: Some(snapshot.font_generation),
            page_index: Some(caret.page_index),
            composition_revision: None,
        })
    }
}
#[derive(Clone)]
pub(super) enum Endpoint {
    Body(BodyEndpoint),
    BlockEdge(BlockEdgeEndpoint),
    Math(MathEndpoint),
    MathTree(MathTreeEndpoint),
}

fn parse_affinity(value: Option<String>) -> Result<Affinity, String> {
    match value.as_deref() {
        Some("upstream") => Ok(Affinity::Upstream),
        Some("downstream") => Ok(Affinity::Downstream),
        _ => Err("selection.invalid_affinity".to_owned()),
    }
}
fn parse_math_affinity(value: Option<String>) -> Result<MathPositionAffinity, String> {
    match value.as_deref() {
        Some("upstream") => Ok(MathPositionAffinity::Upstream),
        Some("downstream") => Ok(MathPositionAffinity::Downstream),
        _ => Err("selection.invalid_affinity".to_owned()),
    }
}
fn parse_visual_affinity(value: Option<String>) -> Result<VisualAffinity, String> {
    match value.as_deref() {
        Some("upstream") => Ok(VisualAffinity::Upstream),
        Some("downstream") => Ok(VisualAffinity::Downstream),
        _ => Err("selection.invalid_visual_affinity".to_owned()),
    }
}
fn parse_endpoint(
    session: &caret_engine::Session,
    preview_session: Option<&caret_engine::Session>,
    dto: PositionDto,
) -> Result<Endpoint, String> {
    if dto.kind.as_deref() == Some("blockEdge") {
        if dto.domain_id.as_deref() != Some("body") {
            return Err("selection.invalid_pointer_domain".to_owned());
        }
        let block_id = caret_doc::NodeId::parse(
            dto.block_id
                .ok_or_else(|| "selection.invalid_block_edge".to_owned())?,
        )
        .map_err(|_| "selection.invalid_block_edge".to_owned())?;
        let side = match dto.side.as_deref() {
            Some("backward") => caret_engine::Direction::Backward,
            Some("forward") => caret_engine::Direction::Forward,
            _ => return Err("selection.invalid_block_edge".to_owned()),
        };
        dto.y_pt
            .ok_or_else(|| "selection.invalid_block_edge".to_owned())?;
        return Ok(Endpoint::BlockEdge(BlockEdgeEndpoint {
            block_id,
            side,
            visual_affinity: parse_visual_affinity(dto.visual_affinity)?,
            session_id: dto
                .session_id
                .ok_or_else(|| "selection.missing_session_id".to_owned())?,
            document_generation: dto
                .document_generation
                .ok_or_else(|| "selection.invalid_generation".to_owned())?
                .parse::<u64>()
                .map_err(|_| "selection.invalid_generation".to_owned())?,
            font_generation: dto
                .font_generation
                .ok_or_else(|| "selection.invalid_generation".to_owned())?
                .parse::<u64>()
                .map_err(|_| "selection.invalid_generation".to_owned())?,
            page_index: dto
                .page_index
                .ok_or_else(|| "selection.invalid_page_index".to_owned())?,
            x_pt: dto
                .x_pt
                .ok_or_else(|| "selection.invalid_block_edge".to_owned())?,
            y_pt: dto
                .y_pt
                .ok_or_else(|| "selection.invalid_block_edge".to_owned())?,
            composition_revision: dto
                .composition_revision
                .map(|value| {
                    value
                        .parse::<u64>()
                        .map_err(|_| "selection.invalid_composition_revision".to_owned())
                })
                .transpose()?,
        }));
    }
    if dto.kind.as_deref() == Some("mathTree") {
        let target_dto = dto
            .target
            .ok_or_else(|| "selection.invalid_math_target".to_owned())?;
        let target = match target_dto.kind.as_str() {
            "inline" => MathEditTarget::Inline {
                paragraph_id: caret_doc::NodeId::parse(
                    target_dto
                        .paragraph_id
                        .ok_or_else(|| "selection.invalid_math_target".to_owned())?,
                )
                .map_err(|_| "selection.invalid_math_target".to_owned())?,
                math_id: caret_doc::NodeId::parse(
                    target_dto
                        .math_id
                        .ok_or_else(|| "selection.invalid_math_target".to_owned())?,
                )
                .map_err(|_| "selection.invalid_math_target".to_owned())?,
            },
            "block" => MathEditTarget::Block {
                block_id: caret_doc::NodeId::parse(
                    target_dto
                        .block_id
                        .ok_or_else(|| "selection.invalid_math_target".to_owned())?,
                )
                .map_err(|_| "selection.invalid_math_target".to_owned())?,
                align: target_dto.align.unwrap_or(false),
            },
            _ => return Err("selection.invalid_math_target".to_owned()),
        };
        let host = match &target {
            MathEditTarget::Inline { math_id, .. } => {
                if dto.tree_host.as_ref().is_some_and(|host| {
                    host.kind != "inlineMath" || host.owner_id.as_deref() != Some(math_id.as_str())
                }) {
                    return Err("selection.invalid_math_target".to_owned());
                }
                caret_engine::MathPositionHost::InlineMath {
                    owner_id: math_id.clone(),
                }
            }
            MathEditTarget::Block {
                block_id,
                align: false,
            } => {
                let host = dto
                    .tree_host
                    .ok_or_else(|| "selection.invalid_math_target".to_owned())?;
                if host.kind != "equation" || host.owner_id.as_deref() != Some(block_id.as_str()) {
                    return Err("selection.invalid_math_target".to_owned());
                }
                caret_engine::MathPositionHost::Equation {
                    owner_id: block_id.clone(),
                }
            }
            MathEditTarget::Block { align: true, .. } => {
                let host = dto
                    .tree_host
                    .ok_or_else(|| "selection.invalid_math_target".to_owned())?;
                if host.kind != "alignCell" {
                    return Err("selection.invalid_math_target".to_owned());
                }
                caret_engine::MathPositionHost::AlignCell {
                    row_id: caret_doc::NodeId::parse(
                        host.row_id
                            .ok_or_else(|| "selection.invalid_math_target".to_owned())?,
                    )
                    .map_err(|_| "selection.invalid_math_target".to_owned())?,
                    cell_id: caret_doc::NodeId::parse(
                        host.cell_id
                            .ok_or_else(|| "selection.invalid_math_target".to_owned())?,
                    )
                    .map_err(|_| "selection.invalid_math_target".to_owned())?,
                }
            }
        };
        let path = dto
            .tree_path
            .unwrap_or_default()
            .into_iter()
            .map(|step| match step.kind.as_str() {
                "operand" => Ok(caret_engine::MathSequenceStep::Operand {
                    content_index: step.content_index,
                    operand_index: step
                        .operand_index
                        .ok_or_else(|| "selection.invalid_math_path".to_owned())?,
                }),
                "environmentChildren" if step.operand_index.is_none() => {
                    Ok(caret_engine::MathSequenceStep::EnvironmentChildren {
                        content_index: step.content_index,
                    })
                }
                _ => Err("selection.invalid_math_path".to_owned()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let offset = dto
            .offset_utf8
            .ok_or_else(|| "selection.invalid_math_offset".to_owned())?
            .parse::<usize>()
            .map_err(|_| "selection.invalid_math_offset".to_owned())?;
        let position = MathTreePosition {
            host,
            path: MathSequencePath::new(path),
            offset,
            affinity: parse_math_affinity(dto.affinity)?,
        };
        let page_index = dto
            .page_index
            .ok_or_else(|| "selection.invalid_page_index".to_owned())?;
        let document_generation = dto
            .document_generation
            .ok_or_else(|| "selection.invalid_generation".to_owned())?
            .parse::<u64>()
            .map_err(|_| "selection.invalid_generation".to_owned())?;
        let font_generation = dto
            .font_generation
            .ok_or_else(|| "selection.invalid_generation".to_owned())?
            .parse::<u64>()
            .map_err(|_| "selection.invalid_generation".to_owned())?;
        let session_id = dto
            .session_id
            .ok_or_else(|| "selection.missing_session_id".to_owned())?;
        return Ok(Endpoint::MathTree(MathTreeEndpoint {
            page_index,
            document_generation,
            font_generation,
            session_id,
            target,
            position,
            visual_affinity: parse_visual_affinity(dto.visual_affinity)?,
            x_pt: dto
                .x_pt
                .ok_or_else(|| "selection.invalid_pointer_hit".to_owned())?,
            y_pt: dto
                .y_pt
                .ok_or_else(|| "selection.invalid_pointer_hit".to_owned())?,
            composition_revision: dto
                .composition_revision
                .map(|value| {
                    value
                        .parse::<u64>()
                        .map_err(|_| "selection.invalid_composition_revision".to_owned())
                })
                .transpose()?,
        }));
    }
    if dto.kind.as_deref() != Some("math") {
        let paragraph_id = caret_doc::NodeId::parse(
            dto.paragraph_id
                .ok_or_else(|| "selection.invalid_paragraph_id".to_owned())?,
        )
        .map_err(|error| format!("selection.invalid_paragraph_id: {error}"))?;
        let offset = dto
            .offset_utf8
            .ok_or_else(|| "selection.invalid_utf8_offset".to_owned())?
            .parse::<usize>()
            .map_err(|_| "selection.invalid_utf8_offset".to_owned())?;
        let affinity = parse_affinity(dto.affinity)?;
        let visual_affinity = parse_visual_affinity(dto.visual_affinity)?;
        let story = session
            .story_for_paragraph(&paragraph_id)
            .or_else(|| {
                preview_session.and_then(|preview| preview.story_for_paragraph(&paragraph_id))
            })
            .ok_or_else(|| "selection.unknown_paragraph".to_owned())?;
        return Ok(Endpoint::Body(BodyEndpoint {
            position: Pos {
                story,
                paragraph_id,
                offset,
                affinity,
            },
            visual_affinity,
            session_id: dto.session_id,
            document_generation: dto
                .document_generation
                .map(|value| {
                    value
                        .parse::<u64>()
                        .map_err(|_| "selection.invalid_generation".to_owned())
                })
                .transpose()?,
            font_generation: dto
                .font_generation
                .map(|value| {
                    value
                        .parse::<u64>()
                        .map_err(|_| "selection.invalid_generation".to_owned())
                })
                .transpose()?,
            page_index: dto.page_index,
            composition_revision: dto
                .composition_revision
                .map(|value| {
                    value
                        .parse::<u64>()
                        .map_err(|_| "selection.invalid_composition_revision".to_owned())
                })
                .transpose()?,
        }));
    }
    let target_dto = dto
        .target
        .ok_or_else(|| "selection.invalid_math_target".to_owned())?;
    let target = match target_dto.kind.as_str() {
        "inline" => MathEditTarget::Inline {
            paragraph_id: caret_doc::NodeId::parse(
                target_dto
                    .paragraph_id
                    .ok_or_else(|| "selection.invalid_math_target".to_owned())?,
            )
            .map_err(|_| "selection.invalid_math_target".to_owned())?,
            math_id: caret_doc::NodeId::parse(
                target_dto
                    .math_id
                    .ok_or_else(|| "selection.invalid_math_target".to_owned())?,
            )
            .map_err(|_| "selection.invalid_math_target".to_owned())?,
        },
        "block" => MathEditTarget::Block {
            block_id: caret_doc::NodeId::parse(
                target_dto
                    .block_id
                    .ok_or_else(|| "selection.invalid_math_target".to_owned())?,
            )
            .map_err(|_| "selection.invalid_math_target".to_owned())?,
            align: target_dto.align.unwrap_or(false),
        },
        _ => return Err("selection.invalid_math_target".to_owned()),
    };
    let token = dto
        .token
        .ok_or_else(|| "selection.invalid_math_token".to_owned())?;
    let order_utf8 = dto
        .order_utf8
        .ok_or_else(|| "selection.invalid_math_offset".to_owned())?
        .parse::<usize>()
        .map_err(|_| "selection.invalid_math_offset".to_owned())?;
    let offset = dto
        .offset_utf8
        .ok_or_else(|| "selection.invalid_utf8_offset".to_owned())?
        .parse::<usize>()
        .map_err(|_| "selection.invalid_utf8_offset".to_owned())?;
    let path_steps = dto
        .path
        .ok_or_else(|| "selection.invalid_math_path".to_owned())?
        .into_iter()
        .map(|step| match step.kind.as_str() {
            "content" => Ok(MathTextFlowPathStep::Content(step.index)),
            "environmentChild" => Ok(MathTextFlowPathStep::EnvironmentChild(step.index)),
            "operand" => Ok(MathTextFlowPathStep::Operand(step.index)),
            _ => Err("selection.invalid_math_path".to_owned()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let align_cell = dto
        .align_cell
        .map(|indices| {
            let [row, cell] = indices.as_slice() else {
                return Err("selection.invalid_math_path".to_owned());
            };
            Ok((*row, *cell))
        })
        .transpose()?;
    let position = MathTextPosition::new(
        caret_engine::MathTextFlowPath::from_interaction_path(path_steps, align_cell),
        offset,
        parse_math_affinity(dto.affinity)?,
    );
    let visual_affinity = parse_visual_affinity(dto.visual_affinity)?;
    let page_index = dto
        .page_index
        .ok_or_else(|| "selection.invalid_page_index".to_owned())?;
    let document_generation = dto
        .document_generation
        .ok_or_else(|| "selection.invalid_generation".to_owned())?
        .parse::<u64>()
        .map_err(|_| "selection.invalid_generation".to_owned())?;
    let font_generation = dto
        .font_generation
        .ok_or_else(|| "selection.invalid_generation".to_owned())?
        .parse::<u64>()
        .map_err(|_| "selection.invalid_generation".to_owned())?;
    let session_id = dto
        .session_id
        .ok_or_else(|| "selection.missing_session_id".to_owned())?;
    let domain_id = dto
        .domain_id
        .ok_or_else(|| "selection.invalid_math_domain".to_owned())?;
    if domain_id != math_drag_domain_id(&target, token) {
        return Err("selection.invalid_math_domain".to_owned());
    }
    let _ = session;
    Ok(Endpoint::Math(MathEndpoint {
        domain_id,
        page_index,
        document_generation,
        font_generation,
        session_id,
        token,
        target,
        position,
        order_utf8,
        visual_affinity,
        x_pt: dto.x_pt.unwrap_or(0.0),
        y_pt: dto.y_pt.unwrap_or(0.0),
        composition_revision: dto
            .composition_revision
            .map(|value| {
                value
                    .parse::<u64>()
                    .map_err(|_| "selection.invalid_composition_revision".to_owned())
            })
            .transpose()?,
    }))
}

pub(super) fn parse_selection(
    selection_json: &str,
    session: &caret_engine::Session,
    preview_session: Option<&caret_engine::Session>,
) -> Result<(Endpoint, Endpoint), String> {
    let dto: SelectionDto = serde_json::from_str(selection_json)
        .map_err(|error| format!("selection.invalid_payload: {error}"))?;
    let anchor = parse_endpoint(session, preview_session, dto.anchor)?;
    let focus = parse_endpoint(session, preview_session, dto.focus)?;
    Ok((anchor, focus))
}
