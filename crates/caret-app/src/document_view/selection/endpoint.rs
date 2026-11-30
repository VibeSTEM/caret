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
fn parse_math_target(target: MathTargetDto) -> Result<MathEditTarget, String> {
    match target.kind.as_str() {
        "inline" => Ok(MathEditTarget::Inline {
            paragraph_id: caret_doc::NodeId::parse(
                target
                    .paragraph_id
                    .ok_or_else(|| "selection.invalid_math_target".to_owned())?,
            )
            .map_err(|_| "selection.invalid_math_target".to_owned())?,
            math_id: caret_doc::NodeId::parse(
                target
                    .math_id
                    .ok_or_else(|| "selection.invalid_math_target".to_owned())?,
            )
            .map_err(|_| "selection.invalid_math_target".to_owned())?,
        }),
        "block" => Ok(MathEditTarget::Block {
            block_id: caret_doc::NodeId::parse(
                target
                    .block_id
                    .ok_or_else(|| "selection.invalid_math_target".to_owned())?,
            )
            .map_err(|_| "selection.invalid_math_target".to_owned())?,
            align: target.align.unwrap_or(false),
        }),
        _ => Err("selection.invalid_math_target".to_owned()),
    }
}

fn parse_endpoint(
    session: &caret_engine::Session,
    preview_session: Option<&caret_engine::Session>,
    dto: PositionDto,
) -> Result<Endpoint, String> {
    match dto.kind.as_deref() {
        Some("blockEdge") => parse_block_edge_endpoint(dto),
        Some("mathTree") => parse_math_tree_endpoint(dto),
        Some("math") => parse_math_text_endpoint(dto),
        _ => parse_body_endpoint(session, preview_session, dto),
    }
}

fn parse_block_edge_endpoint(dto: PositionDto) -> Result<Endpoint, String> {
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
    Ok(Endpoint::BlockEdge(BlockEdgeEndpoint {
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
    }))
}

fn parse_math_tree_endpoint(dto: PositionDto) -> Result<Endpoint, String> {
    let target_dto = dto
        .target
        .ok_or_else(|| "selection.invalid_math_target".to_owned())?;
    let target = parse_math_target(target_dto)?;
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
    Ok(Endpoint::MathTree(MathTreeEndpoint {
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
    }))
}

fn parse_body_endpoint(
    session: &caret_engine::Session,
    preview_session: Option<&caret_engine::Session>,
    dto: PositionDto,
) -> Result<Endpoint, String> {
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
        .or_else(|| preview_session.and_then(|preview| preview.story_for_paragraph(&paragraph_id)))
        .ok_or_else(|| "selection.unknown_paragraph".to_owned())?;
    Ok(Endpoint::Body(BodyEndpoint {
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
    }))
}

fn parse_math_text_endpoint(dto: PositionDto) -> Result<Endpoint, String> {
    let target_dto = dto
        .target
        .ok_or_else(|| "selection.invalid_math_target".to_owned())?;
    let target = parse_math_target(target_dto)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use caret_doc::{Block, Document, NodeId, Paragraph};

    fn blank_session_with_ids() -> Result<(caret_engine::Session, NodeId, NodeId), String> {
        let mut document = Document::blank();
        let body_para = Paragraph::empty(NodeId::generate());
        let body_id = body_para.id.clone();
        document.body = vec![Block::Paragraph(body_para)];
        let preview_para = Paragraph::empty(NodeId::generate());
        let preview_id = preview_para.id.clone();
        let session = caret_engine::Session::new(document).map_err(|e| e.to_string())?;
        Ok((session, body_id, preview_id))
    }

    fn body_endpoint_json(paragraph_id: &NodeId) -> serde_json::Value {
        serde_json::json!({
            "paragraphId": paragraph_id.to_string(),
            "offsetUtf8": "0",
            "affinity": "downstream",
            "visualAffinity": "upstream",
            "sessionId": NodeId::generate().to_string(),
            "documentGeneration": "2",
            "fontGeneration": "3",
            "pageIndex": 0,
            "compositionRevision": "5",
        })
    }

    #[test]
    fn parses_body_and_block_edge_endpoints_and_reports_layout_identity() -> Result<(), String> {
        let (session, body_id, preview_id) = blank_session_with_ids()?;
        let mut preview_doc = Document::blank();
        preview_doc.body = vec![Block::Paragraph(Paragraph::empty(preview_id.clone()))];
        let preview_session = caret_engine::Session::new(preview_doc).map_err(|e| e.to_string())?;

        let block_id = NodeId::generate();
        let payload = serde_json::json!({
            "anchor": body_endpoint_json(&preview_id),
            "focus": {
                "kind": "blockEdge",
                "domainId": "body",
                "blockId": block_id.to_string(),
                "side": "backward",
                "visualAffinity": "downstream",
                "sessionId": "session-1",
                "documentGeneration": "4",
                "fontGeneration": "1",
                "pageIndex": 0,
                "xPt": 12.5,
                "yPt": 24.0,
                "compositionRevision": "7",
            }
        });
        let (anchor, focus) =
            parse_selection(&payload.to_string(), &session, Some(&preview_session))?;
        match anchor {
            Endpoint::Body(endpoint) => {
                assert!(endpoint.has_layout_identity());
                assert_eq!(endpoint.position.paragraph_id, preview_id);
                assert_eq!(endpoint.composition_revision, Some(5));
            }
            _ => return Err("预期 BodyEndpoint".to_owned()),
        }
        match focus {
            Endpoint::BlockEdge(edge) => {
                assert_eq!(edge.block_id, block_id);
                assert_eq!(edge.side, caret_engine::Direction::Backward);
                assert_eq!(edge.composition_revision, Some(7));
            }
            _ => return Err("预期 BlockEdgeEndpoint".to_owned()),
        }

        // 正向 blockEdge 与无 layout identity 的正文端点也应正确解析。
        let forward_payload = serde_json::json!({
            "anchor": {
                "paragraphId": body_id.to_string(),
                "offsetUtf8": "0",
                "affinity": "upstream",
                "visualAffinity": "downstream",
            },
            "focus": {
                "kind": "blockEdge",
                "domainId": "body",
                "blockId": NodeId::generate().to_string(),
                "side": "forward",
                "visualAffinity": "upstream",
                "sessionId": "session-2",
                "documentGeneration": "1",
                "fontGeneration": "1",
                "pageIndex": 0,
                "xPt": 1.0,
                "yPt": 2.0,
            }
        });
        let (anchor, focus) = parse_selection(&forward_payload.to_string(), &session, None)?;
        match anchor {
            Endpoint::Body(endpoint) => assert!(!endpoint.has_layout_identity()),
            _ => return Err("预期无 identity 的 BodyEndpoint".to_owned()),
        }
        match focus {
            Endpoint::BlockEdge(edge) => assert_eq!(edge.side, caret_engine::Direction::Forward),
            _ => return Err("预期正向 BlockEdgeEndpoint".to_owned()),
        }
        Ok(())
    }

    #[test]
    fn parses_math_tree_and_math_text_endpoints_and_rejects_malformed_inputs() -> Result<(), String>
    {
        let (session, body_id, _) = blank_session_with_ids()?;
        let math_id = NodeId::generate();
        let row_id = NodeId::generate();
        let cell_id = NodeId::generate();
        let block_id = NodeId::generate();

        let inline_tree_payload = serde_json::json!({
            "anchor": {
                "kind": "mathTree",
                "target": { "kind": "inline", "paragraphId": body_id.to_string(), "mathId": math_id.to_string() },
                "treeHost": { "kind": "inlineMath", "ownerId": math_id.to_string() },
                "treePath": [
                    { "kind": "operand", "contentIndex": 0, "operandIndex": 1 },
                    { "kind": "environmentChildren", "contentIndex": 2 }
                ],
                "offsetUtf8": "0",
                "affinity": "upstream",
                "visualAffinity": "downstream",
                "pageIndex": 0,
                "documentGeneration": "1",
                "fontGeneration": "1",
                "sessionId": "sess",
                "xPt": 4.0,
                "yPt": 8.0,
                "compositionRevision": "2"
            },
            "focus": {
                "kind": "mathTree",
                "target": { "kind": "block", "blockId": block_id.to_string(), "align": true },
                "treeHost": { "kind": "alignCell", "rowId": row_id.to_string(), "cellId": cell_id.to_string() },
                "treePath": [],
                "offsetUtf8": "1",
                "affinity": "downstream",
                "visualAffinity": "upstream",
                "pageIndex": 0,
                "documentGeneration": "1",
                "fontGeneration": "1",
                "sessionId": "sess",
                "xPt": 5.0,
                "yPt": 9.0
            }
        });
        let (anchor, focus) = parse_selection(&inline_tree_payload.to_string(), &session, None)?;
        assert!(matches!(anchor, Endpoint::MathTree(_)));
        assert!(matches!(focus, Endpoint::MathTree(_)));

        let eq_domain = math_drag_domain_id(
            &MathEditTarget::Block {
                block_id: block_id.clone(),
                align: false,
            },
            42,
        );
        let inline_domain = math_drag_domain_id(
            &MathEditTarget::Inline {
                paragraph_id: body_id.clone(),
                math_id: math_id.clone(),
            },
            7,
        );
        let math_text_payload = serde_json::json!({
            "anchor": {
                "kind": "math",
                "domainId": inline_domain,
                "token": 7,
                "target": { "kind": "inline", "paragraphId": body_id.to_string(), "mathId": math_id.to_string() },
                "orderUtf8": "3",
                "offsetUtf8": "2",
                "path": [
                    { "kind": "content", "index": 0 },
                    { "kind": "environmentChild", "index": 1 },
                    { "kind": "operand", "index": 0 }
                ],
                "affinity": "downstream",
                "visualAffinity": "upstream",
                "pageIndex": 0,
                "documentGeneration": "1",
                "fontGeneration": "1",
                "sessionId": "sess",
                "compositionRevision": "9"
            },
            "focus": {
                "kind": "math",
                "domainId": eq_domain,
                "token": 42,
                "target": { "kind": "block", "blockId": block_id.to_string(), "align": false },
                "alignCell": [1, 2],
                "orderUtf8": "1",
                "offsetUtf8": "1",
                "path": [],
                "affinity": "upstream",
                "visualAffinity": "downstream",
                "pageIndex": 0,
                "documentGeneration": "1",
                "fontGeneration": "1",
                "sessionId": "sess"
            }
        });
        let (text_anchor, text_focus) =
            parse_selection(&math_text_payload.to_string(), &session, None)?;
        assert!(matches!(text_anchor, Endpoint::Math(_)));
        assert!(matches!(text_focus, Endpoint::Math(_)));

        // Equation mathTree 也应校验通过。
        let equation_tree_payload = serde_json::json!({
            "anchor": {
                "kind": "mathTree",
                "target": { "kind": "block", "blockId": block_id.to_string(), "align": false },
                "treeHost": { "kind": "equation", "ownerId": block_id.to_string() },
                "offsetUtf8": "0",
                "affinity": "downstream",
                "visualAffinity": "downstream",
                "pageIndex": 0,
                "documentGeneration": "1",
                "fontGeneration": "1",
                "sessionId": "sess",
                "xPt": 0.0,
                "yPt": 0.0
            },
            "focus": body_endpoint_json(&body_id)
        });
        assert!(parse_selection(&equation_tree_payload.to_string(), &session, None).is_ok());

        // 集中检验各类非法 payload，覆盖全部失败诊断路径与字段缺失闭包。
        let valid_block_edge = serde_json::json!({
            "kind": "blockEdge",
            "domainId": "body",
            "blockId": block_id.to_string(),
            "side": "forward",
            "visualAffinity": "upstream",
            "sessionId": "s",
            "documentGeneration": "1",
            "fontGeneration": "1",
            "pageIndex": 0,
            "xPt": 1.0,
            "yPt": 2.0,
            "compositionRevision": "3",
        });
        let valid_math_tree = serde_json::json!({
            "kind": "mathTree",
            "target": {"kind": "block", "blockId": block_id.to_string(), "align": true},
            "treeHost": {"kind": "alignCell", "rowId": row_id.to_string(), "cellId": cell_id.to_string()},
            "treePath": [
                {"kind": "operand", "contentIndex": 0, "operandIndex": 1},
                {"kind": "environmentChildren", "contentIndex": 1}
            ],
            "offsetUtf8": "0",
            "affinity": "downstream",
            "visualAffinity": "downstream",
            "pageIndex": 0,
            "documentGeneration": "1",
            "fontGeneration": "1",
            "sessionId": "s",
            "xPt": 1.0,
            "yPt": 2.0,
            "compositionRevision": "4",
        });
        let valid_math_text = serde_json::json!({
            "kind": "math",
            "domainId": eq_domain,
            "token": 42,
            "target": {"kind": "block", "blockId": block_id.to_string(), "align": false},
            "alignCell": [0, 1],
            "orderUtf8": "1",
            "offsetUtf8": "1",
            "path": [{"kind": "content", "index": 0}],
            "affinity": "upstream",
            "visualAffinity": "downstream",
            "pageIndex": 0,
            "documentGeneration": "1",
            "fontGeneration": "1",
            "sessionId": "s",
            "compositionRevision": "2",
        });
        let valid_body = body_endpoint_json(&body_id);

        let wrap = |anchor: serde_json::Value| {
            serde_json::json!({"anchor": anchor, "focus": valid_body}).to_string()
        };
        let with_removed = |mut obj: serde_json::Value, key: &str| {
            if let Some(map) = obj.as_object_mut() {
                map.remove(key);
            }
            wrap(obj)
        };
        let with_replaced = |mut obj: serde_json::Value, key: &str, value: serde_json::Value| {
            if let Some(map) = obj.as_object_mut() {
                map.insert(key.to_owned(), value);
            }
            wrap(obj)
        };

        let mut invalid_cases = vec![
            "not json".to_owned(),
            with_removed(valid_body.clone(), "paragraphId"),
            with_replaced(valid_body.clone(), "paragraphId", serde_json::json!("")),
            with_removed(valid_body.clone(), "offsetUtf8"),
            with_replaced(valid_body.clone(), "offsetUtf8", serde_json::json!("NaN")),
            with_replaced(valid_body.clone(), "affinity", serde_json::json!("bad")),
            with_replaced(
                valid_body.clone(),
                "visualAffinity",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_body.clone(),
                "paragraphId",
                serde_json::json!(NodeId::generate().to_string()),
            ),
            with_replaced(
                valid_body.clone(),
                "documentGeneration",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_body.clone(),
                "fontGeneration",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_body.clone(),
                "compositionRevision",
                serde_json::json!("bad"),
            ),
        ];

        for key in [
            "blockId",
            "side",
            "visualAffinity",
            "sessionId",
            "documentGeneration",
            "fontGeneration",
            "pageIndex",
            "xPt",
            "yPt",
        ] {
            invalid_cases.push(with_removed(valid_block_edge.clone(), key));
        }
        invalid_cases.extend([
            with_replaced(
                valid_block_edge.clone(),
                "domainId",
                serde_json::json!("other"),
            ),
            with_replaced(valid_block_edge.clone(), "blockId", serde_json::json!("")),
            with_replaced(
                valid_block_edge.clone(),
                "side",
                serde_json::json!("middle"),
            ),
            with_replaced(
                valid_block_edge.clone(),
                "documentGeneration",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_block_edge.clone(),
                "fontGeneration",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_block_edge.clone(),
                "compositionRevision",
                serde_json::json!("bad"),
            ),
        ]);

        for key in [
            "target",
            "treeHost",
            "offsetUtf8",
            "pageIndex",
            "documentGeneration",
            "fontGeneration",
            "sessionId",
            "xPt",
            "yPt",
        ] {
            invalid_cases.push(with_removed(valid_math_tree.clone(), key));
        }
        invalid_cases.extend([
            with_replaced(valid_math_tree.clone(), "offsetUtf8", serde_json::json!("bad")),
            with_replaced(
                valid_math_tree.clone(),
                "documentGeneration",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_math_tree.clone(),
                "fontGeneration",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_math_tree.clone(),
                "compositionRevision",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_math_tree.clone(),
                "treePath",
                serde_json::json!([{"kind": "operand", "contentIndex": 0}]),
            ),
            with_replaced(
                valid_math_tree.clone(),
                "treePath",
                serde_json::json!([{"kind": "environmentChildren", "contentIndex": 0, "operandIndex": 1}]),
            ),
            with_replaced(
                valid_math_tree.clone(),
                "treePath",
                serde_json::json!([{"kind": "unknown", "contentIndex": 0}]),
            ),
            with_replaced(
                valid_math_tree.clone(),
                "treeHost",
                serde_json::json!({"kind": "equation"}),
            ),
            with_replaced(
                valid_math_tree.clone(),
                "treeHost",
                serde_json::json!({"kind": "alignCell", "cellId": cell_id.to_string()}),
            ),
            with_replaced(
                valid_math_tree.clone(),
                "treeHost",
                serde_json::json!({"kind": "alignCell", "rowId": "", "cellId": cell_id.to_string()}),
            ),
            with_replaced(
                valid_math_tree.clone(),
                "treeHost",
                serde_json::json!({"kind": "alignCell", "rowId": row_id.to_string()}),
            ),
            with_replaced(
                valid_math_tree.clone(),
                "treeHost",
                serde_json::json!({"kind": "alignCell", "rowId": row_id.to_string(), "cellId": ""}),
            ),
            wrap(serde_json::json!({"kind": "mathTree", "target": {"kind": "inline", "mathId": math_id.to_string()}, "treeHost": {"kind": "inlineMath", "ownerId": math_id.to_string()}})),
            wrap(serde_json::json!({"kind": "mathTree", "target": {"kind": "inline", "paragraphId": "", "mathId": math_id.to_string()}, "treeHost": {"kind": "inlineMath", "ownerId": math_id.to_string()}})),
            wrap(serde_json::json!({"kind": "mathTree", "target": {"kind": "inline", "paragraphId": body_id.to_string()}, "treeHost": {"kind": "inlineMath", "ownerId": math_id.to_string()}})),
            wrap(serde_json::json!({"kind": "mathTree", "target": {"kind": "inline", "paragraphId": body_id.to_string(), "mathId": ""}, "treeHost": {"kind": "inlineMath", "ownerId": math_id.to_string()}})),
            wrap(serde_json::json!({"kind": "mathTree", "target": {"kind": "inline", "paragraphId": body_id.to_string(), "mathId": math_id.to_string()}, "treeHost": {"kind": "equation", "ownerId": math_id.to_string()}})),
            wrap(serde_json::json!({"kind": "mathTree", "target": {"kind": "block"}, "treeHost": {"kind": "equation"}})),
            wrap(serde_json::json!({"kind": "mathTree", "target": {"kind": "block", "blockId": ""}, "treeHost": {"kind": "equation"}})),
            wrap(serde_json::json!({"kind": "mathTree", "target": {"kind": "block", "blockId": block_id.to_string(), "align": false}, "treeHost": {"kind": "equation", "ownerId": row_id.to_string()}})),
            wrap(serde_json::json!({"kind": "mathTree", "target": {"kind": "unknown"}})),
        ]);

        for key in [
            "target",
            "token",
            "orderUtf8",
            "offsetUtf8",
            "path",
            "pageIndex",
            "documentGeneration",
            "fontGeneration",
            "sessionId",
            "domainId",
        ] {
            invalid_cases.push(with_removed(valid_math_text.clone(), key));
        }
        invalid_cases.extend([
            with_replaced(
                valid_math_text.clone(),
                "domainId",
                serde_json::json!("wrong"),
            ),
            with_replaced(
                valid_math_text.clone(),
                "orderUtf8",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_math_text.clone(),
                "offsetUtf8",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_math_text.clone(),
                "affinity",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_math_text.clone(),
                "visualAffinity",
                serde_json::json!("bad"),
            ),
            with_replaced(valid_math_text.clone(), "alignCell", serde_json::json!([1])),
            with_replaced(
                valid_math_text.clone(),
                "documentGeneration",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_math_text.clone(),
                "fontGeneration",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_math_text.clone(),
                "compositionRevision",
                serde_json::json!("bad"),
            ),
            with_replaced(
                valid_math_text,
                "path",
                serde_json::json!([{"kind": "bad", "index": 0}]),
            ),
        ]);

        // Inline mathTree 也支持省略 treeHost，以及仅匹配 block/equation 或 mismatch ownerId 的诊断分支。
        let inline_without_host = serde_json::json!({
            "anchor": {
                "kind": "mathTree",
                "target": { "kind": "inline", "paragraphId": body_id.to_string(), "mathId": math_id.to_string() },
                "offsetUtf8": "0",
                "affinity": "downstream",
                "visualAffinity": "downstream",
                "pageIndex": 0,
                "documentGeneration": "1",
                "fontGeneration": "1",
                "sessionId": "sess",
                "xPt": 0.0,
                "yPt": 0.0
            },
            "focus": body_endpoint_json(&body_id)
        });
        assert!(parse_selection(&inline_without_host.to_string(), &session, None).is_ok());
        assert_eq!(
            parse_selection(
                &wrap(serde_json::json!({
                    "kind": "mathTree",
                    "target": {"kind": "inline", "paragraphId": body_id.to_string(), "mathId": math_id.to_string()},
                    "treeHost": {"kind": "inlineMath", "ownerId": body_id.to_string()},
                    "offsetUtf8": "0",
                    "pageIndex": 0,
                    "documentGeneration": "1",
                    "fontGeneration": "1",
                    "sessionId": "s",
                    "xPt": 0.0,
                    "yPt": 0.0
                })),
                &session,
                None
            )
            .err()
            .as_deref(),
            Some("selection.invalid_math_target")
        );
        assert_eq!(
            parse_selection(
                &wrap(serde_json::json!({
                    "kind": "mathTree",
                    "target": {"kind": "block", "blockId": block_id.to_string(), "align": true},
                    "treeHost": {"kind": "equation", "ownerId": block_id.to_string()},
                    "offsetUtf8": "0",
                    "pageIndex": 0,
                    "documentGeneration": "1",
                    "fontGeneration": "1",
                    "sessionId": "s",
                    "xPt": 0.0,
                    "yPt": 0.0
                })),
                &session,
                None
            )
            .err()
            .as_deref(),
            Some("selection.invalid_math_target")
        );

        for payload in invalid_cases {
            let err = parse_selection(&payload, &session, None)
                .err()
                .ok_or_else(|| format!("非法选区荷载不应通过解析：{payload}"))?;
            assert!(
                err.starts_with("selection."),
                "非法荷载应返回 selection.* 诊断码，实际为 {err}: {payload}"
            );
        }
        Ok(())
    }
}
