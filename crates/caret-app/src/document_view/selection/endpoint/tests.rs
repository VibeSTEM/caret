//! 验证正文、块边界和数学选区端点的解析与拒绝行为。

use super::*;
use caret_doc::{Block, Document, NodeId, Paragraph};

fn blank_session_with_ids() -> Result<(caret_engine::Session, NodeId, NodeId), String> {
    let mut document = Document::blank();
    let body_para = Paragraph::empty(NodeId::generate());
    let body_id = body_para.id.clone();
    document.body = vec![Block::Paragraph(body_para).into()];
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
    preview_doc.body = vec![Block::Paragraph(Paragraph::empty(preview_id.clone())).into()];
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
    let (anchor, focus) = parse_selection(&payload.to_string(), &session, Some(&preview_session))?;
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

fn math_endpoint_fixture() -> Result<
    (
        caret_engine::Session,
        NodeId,
        NodeId,
        NodeId,
        NodeId,
        NodeId,
    ),
    String,
> {
    let (session, body_id, _) = blank_session_with_ids()?;
    Ok((
        session,
        body_id,
        NodeId::generate(),
        NodeId::generate(),
        NodeId::generate(),
        NodeId::generate(),
    ))
}

#[test]
fn parses_inline_and_equation_math_tree_endpoints() -> Result<(), String> {
    let (session, body_id, math_id, row_id, cell_id, block_id) = math_endpoint_fixture()?;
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

    Ok(())
}

#[test]
fn parses_math_text_endpoints_for_inline_and_block_targets() -> Result<(), String> {
    let (session, body_id, math_id, _row_id, _cell_id, block_id) = math_endpoint_fixture()?;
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
            "xPt": 0.0,
            "yPt": 0.0,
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
            "sessionId": "sess",
            "xPt": 0.0,
            "yPt": 0.0
        }
    });
    let (text_anchor, text_focus) =
        parse_selection(&math_text_payload.to_string(), &session, None)?;
    assert!(matches!(text_anchor, Endpoint::Math(_)));
    assert!(matches!(text_focus, Endpoint::Math(_)));

    Ok(())
}

#[test]
fn rejects_malformed_endpoint_payloads_with_selection_diagnostics() -> Result<(), String> {
    let (session, body_id, math_id, row_id, cell_id, block_id) = math_endpoint_fixture()?;
    let eq_domain = math_drag_domain_id(
        &MathEditTarget::Block {
            block_id: block_id.clone(),
            align: false,
        },
        42,
    );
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
        "xPt": 1.0,
        "yPt": 2.0,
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

#[test]
fn rejects_missing_or_non_finite_coordinates_for_math_and_block_edge_endpoints()
-> Result<(), String> {
    let (session, body_id, math_id, block_id, row_id, cell_id) = math_endpoint_fixture()?;
    let domain_id = math_drag_domain_id(
        &MathEditTarget::Inline {
            paragraph_id: body_id.clone(),
            math_id: math_id.clone(),
        },
        7,
    );
    let math_endpoint = |x_pt: serde_json::Value, y_pt: serde_json::Value| {
        let mut obj = serde_json::json!({
            "kind": "math",
            "domainId": domain_id,
            "pageIndex": 0,
            "documentGeneration": "1",
            "fontGeneration": "1",
            "sessionId": "session-1",
            "token": 7,
            "target": {"kind": "inline", "paragraphId": body_id.to_string(), "mathId": math_id.to_string()},
            "path": [],
            "offsetUtf8": "0",
            "orderUtf8": "0",
            "affinity": "downstream",
            "visualAffinity": "downstream",
        });
        if !x_pt.is_null() {
            obj["xPt"] = x_pt;
        }
        if !y_pt.is_null() {
            obj["yPt"] = y_pt;
        }
        obj
    };
    let math_tree_endpoint = |x_pt: serde_json::Value, y_pt: serde_json::Value| {
        let mut obj = serde_json::json!({
            "kind": "mathTree",
            "target": {"kind": "block", "blockId": block_id.to_string(), "align": true},
            "treeHost": {"kind": "alignCell", "rowId": row_id.to_string(), "cellId": cell_id.to_string()},
            "path": [],
            "offsetUtf8": "0",
            "affinity": "downstream",
            "visualAffinity": "downstream",
            "pageIndex": 0,
            "documentGeneration": "1",
            "fontGeneration": "1",
            "sessionId": "session-1",
        });
        if !x_pt.is_null() {
            obj["xPt"] = x_pt;
        }
        if !y_pt.is_null() {
            obj["yPt"] = y_pt;
        }
        obj
    };
    let block_edge_endpoint = |x_pt: serde_json::Value, y_pt: serde_json::Value| {
        let mut obj = serde_json::json!({
            "kind": "blockEdge",
            "domainId": "body",
            "blockId": block_id.to_string(),
            "side": "backward",
            "visualAffinity": "downstream",
            "sessionId": "session-1",
            "documentGeneration": "1",
            "fontGeneration": "1",
            "pageIndex": 0,
        });
        if !x_pt.is_null() {
            obj["xPt"] = x_pt;
        }
        if !y_pt.is_null() {
            obj["yPt"] = y_pt;
        }
        obj
    };
    let bad_coords = [
        (serde_json::Value::Null, serde_json::json!(1.0)),
        (serde_json::json!(1.0), serde_json::Value::Null),
    ];
    for (x, y) in bad_coords {
        for (label, endpoint, expected) in [
            (
                "math",
                math_endpoint(x.clone(), y.clone()),
                "selection.invalid_pointer_hit",
            ),
            (
                "mathTree",
                math_tree_endpoint(x.clone(), y.clone()),
                "selection.invalid_pointer_hit",
            ),
            (
                "blockEdge",
                block_edge_endpoint(x.clone(), y.clone()),
                "selection.invalid_block_edge",
            ),
        ] {
            let payload = serde_json::json!({"anchor": endpoint, "focus": endpoint}).to_string();
            assert_eq!(
                parse_selection(&payload, &session, None).err().as_deref(),
                Some(expected),
                "{label} endpoint should reject missing coordinate: {payload}"
            );
        }
    }
    // 直接验证 helper 拒绝 NaN 与 ±Inf（serde_json 不会产出非有限 JSON 数字）。
    assert_eq!(
        require_finite_coordinate(Some(f64::NAN), "selection.invalid_pointer_hit"),
        Err("selection.invalid_pointer_hit".to_owned())
    );
    assert_eq!(
        require_finite_coordinate(Some(f64::INFINITY), "selection.invalid_pointer_hit"),
        Err("selection.invalid_pointer_hit".to_owned())
    );
    assert_eq!(
        require_finite_coordinate(Some(f64::NEG_INFINITY), "selection.invalid_block_edge"),
        Err("selection.invalid_block_edge".to_owned())
    );
    assert_eq!(
        require_finite_coordinate(Some(12.5), "selection.invalid_pointer_hit"),
        Ok(12.5)
    );
    Ok(())
}
