//! 验证文档文件格式、往返和兼容边界。

use super::{CdocFile, DocumentError, OpenedDocument, PreviewReason, open};
use crate::{
    Align, Block, Document, Equation, MathAlignRow, MathContent, MathFlow, MathTree, NodeId,
    OpaqueNode, ParagraphContent, Run, TextFlow,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn blank_envelope() -> Result<Value, Box<dyn std::error::Error>> {
    let file = CdocFile::new(Document::blank())?;
    Ok(serde_json::from_slice(&file.to_bytes()?)?)
}

#[test]
fn inline_text_template_feature_is_required_and_validated() -> Result<(), Box<dyn std::error::Error>>
{
    let mut envelope = blank_envelope()?;
    envelope["document"]["globalSettings"]["theme"] = json!({
        "formatVersion": 1,
        "namedStyles": {},
        "environmentTemplates": {
            "body-bold": {
                "baseKind": "bold",
                "props": {"enabled": false},
                "variants": {"body-bold/strong": {"enabled": true}}
            }
        },
        "defaultInlineEnvironmentTemplates": {"bold": "body-bold"}
    });
    envelope["document"]["body"] = json!([{
        "type": "paragraph",
        "id": "paragraph",
        "inlines": [{
            "type": "environment",
            "scope": "inline",
            "id": "bold-node",
            "kind": "bold",
            "definitionId": "body-bold/strong",
            "props": {},
            "children": [{"type": "text", "runs": [{"text": "strong"}]}]
        }]
    }]);
    envelope["requiredFeatures"] = json!([
        "caret.env.bold",
        "caret.env.inline-text-templates.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size",
        "caret.theme.snapshot"
    ]);

    let OpenedDocument::Editable(opened) = open(envelope.to_string().as_bytes())? else {
        panic!("declared supported template data should be editable");
    };
    assert!(
        opened
            .required_features()
            .iter()
            .any(|feature| feature == "caret.env.inline-text-templates.v1")
    );

    let mut with_unknown_feature = envelope.clone();
    with_unknown_feature["requiredFeatures"]
        .as_array_mut()
        .ok_or("requiredFeatures should be an array")?
        .push(json!("vendor.future"));
    assert!(matches!(
        open(with_unknown_feature.to_string().as_bytes())?,
        OpenedDocument::SafePreview(_)
    ));
    with_unknown_feature["document"]["globalSettings"]["theme"]["environmentTemplates"]["body-bold"]
        ["unknown"] = json!(true);
    assert!(matches!(
        open(with_unknown_feature.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));

    envelope["requiredFeatures"] = json!([
        "caret.env.bold",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size",
        "caret.theme.snapshot"
    ]);
    let OpenedDocument::SafePreview(preview) = open(envelope.to_string().as_bytes())? else {
        panic!("template semantics without explicit declaration must be read-only");
    };
    assert!(
        preview
            .reasons
            .contains(&PreviewReason::MissingRequiredFeature(
                "caret.env.inline-text-templates.v1".to_owned()
            ))
    );

    Ok(())
}

#[test]
fn block_alignment_requires_its_declared_feature() -> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"][0]["layout"] = json!({"alignment": "right"});
    let mut features = envelope["requiredFeatures"]
        .as_array()
        .ok_or("requiredFeatures should be an array")?
        .clone();
    features.push(json!("caret.block.alignment.v1"));
    features.sort_by(|left, right| left.as_str().cmp(&right.as_str()));
    envelope["requiredFeatures"] = Value::Array(features);

    assert!(matches!(
        open(envelope.to_string().as_bytes())?,
        OpenedDocument::Editable(_)
    ));
    envelope["requiredFeatures"] = Value::Array(
        envelope["requiredFeatures"]
            .as_array()
            .ok_or("requiredFeatures should be an array")?
            .iter()
            .filter(|feature| feature.as_str() != Some("caret.block.alignment.v1"))
            .cloned()
            .collect(),
    );
    let OpenedDocument::SafePreview(preview) = open(envelope.to_string().as_bytes())? else {
        panic!("undeclared block alignment should open as a safe preview");
    };
    assert!(
        preview
            .reasons
            .contains(&PreviewReason::MissingRequiredFeature(
                "caret.block.alignment.v1".to_owned()
            ))
    );
    Ok(())
}

#[test]
fn table_alignment_ranges_require_the_shared_alignment_feature()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "table",
        "id": "table",
        "rows": [{
            "id": "row",
            "cells": [{
                "id": "cell",
                "blocks": [{"type": "paragraph", "id": "paragraph", "inlines": []}]
            }]
        }],
        "alignmentRanges": [{"axis": "row", "start": 0, "end": 1, "alignment": "center"}]
    }]);
    let mut features = envelope["requiredFeatures"]
        .as_array()
        .ok_or("requiredFeatures should be an array")?
        .clone();
    features.extend([json!("caret.table.v1"), json!("caret.block.alignment.v1")]);
    features.sort_by(|left, right| left.as_str().cmp(&right.as_str()));
    envelope["requiredFeatures"] = Value::Array(features);

    assert!(matches!(
        open(envelope.to_string().as_bytes())?,
        OpenedDocument::Editable(_)
    ));
    envelope["requiredFeatures"] = Value::Array(
        envelope["requiredFeatures"]
            .as_array()
            .ok_or("requiredFeatures should be an array")?
            .iter()
            .filter(|feature| feature.as_str() != Some("caret.block.alignment.v1"))
            .cloned()
            .collect(),
    );
    let OpenedDocument::SafePreview(preview) = open(envelope.to_string().as_bytes())? else {
        panic!("undeclared table alignment ranges should enter safe preview");
    };
    assert!(
        preview
            .reasons
            .contains(&PreviewReason::MissingRequiredFeature(
                "caret.block.alignment.v1".to_owned()
            ))
    );
    Ok(())
}

#[test]
fn legacy_inline_template_reference_opens_as_safe_preview() -> Result<(), Box<dyn std::error::Error>>
{
    let mut envelope = blank_envelope()?;
    envelope["document"]["globalSettings"]["theme"] = json!({
        "formatVersion": 1,
        "namedStyles": {},
        "environmentTemplates": {
            "body-bold": {
                "baseKind": "bold",
                "props": {"enabled": false},
                "variants": {"body-bold/strong": {"enabled": true}}
            }
        }
    });
    envelope["document"]["body"] = json!([{
        "type": "paragraph",
        "id": "paragraph",
        "inlines": [{
            "type": "environment",
            "scope": "inline",
            "id": "bold-node",
            "kind": "bold",
            "definitionId": "body-bold/strong",
            "props": {},
            "children": [{"type": "text", "runs": [{"text": "strong"}]}]
        }]
    }]);
    envelope["requiredFeatures"] = json!([
        "caret.env.bold",
        "caret.env.templates",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size",
        "caret.theme.snapshot"
    ]);

    let OpenedDocument::SafePreview(preview) = open(envelope.to_string().as_bytes())? else {
        panic!("legacy template data missing the new capability should be read-only");
    };
    assert!(
        preview
            .reasons
            .contains(&PreviewReason::MissingRequiredFeature(
                "caret.env.inline-text-templates.v1".to_owned()
            ))
    );
    assert!(!preview.can_save());
    assert_eq!(
        preview.to_json_value()?["document"]["body"][0]["inlines"][0]["definitionId"],
        "body-bold/strong"
    );

    envelope["requiredFeatures"]
        .as_array_mut()
        .ok_or("requiredFeatures should be an array")?
        .insert(1, json!("caret.env.inline-text-templates.v1"));
    let declared_feature_result = open(envelope.to_string().as_bytes());
    assert!(
        matches!(
            declared_feature_result,
            Err(DocumentError::InvalidDocument(_))
        ),
        "declaring a schema without its required mapping must be rejected: {declared_feature_result:?}"
    );
    Ok(())
}

#[test]
fn unsupported_theme_or_feature_keeps_unknown_template_schema_in_safe_preview()
-> Result<(), Box<dyn std::error::Error>> {
    for (theme_version, extra_feature) in [(2, None), (1, Some("caret.env.future-style.v1"))] {
        let mut envelope = blank_envelope()?;
        let future_mapping = if theme_version == 2 {
            json!({"future": {"template": "future"}})
        } else {
            json!({"future": "future"})
        };
        envelope["document"]["globalSettings"]["theme"] = json!({
            "formatVersion": theme_version,
            "namedStyles": {},
            "environmentTemplates": {"future": {"baseKind": "future"}},
            "defaultInlineEnvironmentTemplates": future_mapping
        });
        if theme_version != 1 {
            envelope["document"]["body"] = json!([{
                "type": "futureBlock",
                "id": "opaque-future-block",
                "payload": {"preserve": ["all", "fields"]}
            }]);
        }
        if let Some(feature) = extra_feature {
            envelope["requiredFeatures"]
                .as_array_mut()
                .ok_or("requiredFeatures should be an array")?
                .insert(0, json!(feature));
        }

        let OpenedDocument::SafePreview(preview) = open(envelope.to_string().as_bytes())? else {
            panic!("unknown theme/template schema should remain a safe preview");
        };
        assert_eq!(
            preview
                .document()
                .global_settings
                .theme
                .as_ref()
                .and_then(|theme| theme.default_inline_environment_templates.get("future")),
            Some(&future_mapping["future"])
        );
        if theme_version != 1 {
            assert!(
                preview
                    .reasons
                    .contains(&PreviewReason::UnsupportedThemeVersion(theme_version))
            );
            assert_eq!(
                preview.to_json_value()?["document"]["body"][0]["payload"],
                json!({"preserve": ["all", "fields"]})
            );
            assert!(!preview.can_save());
        } else {
            assert!(
                preview
                    .reasons
                    .contains(&PreviewReason::UnsupportedRequiredFeature(
                        extra_feature.unwrap_or_default().to_owned()
                    ))
            );
        }
    }
    Ok(())
}

#[test]
fn known_theme_snapshot_rejects_undeclared_fields_at_any_version()
-> Result<(), Box<dyn std::error::Error>> {
    for format_version in [1, 2] {
        let mut envelope = blank_envelope()?;
        envelope["document"]["globalSettings"]["theme"] = json!({
            "formatVersion": format_version,
            "namedStyles": {},
            "environmentTemplates": {},
            "vendorMetadata": {"future": true}
        });
        assert!(matches!(
            open(envelope.to_string().as_bytes()),
            Err(DocumentError::InvalidDocument(_))
        ));
    }
    Ok(())
}

#[test]
fn math_tree_round_trip_does_not_persist_tex_projections() -> Result<(), Box<dyn std::error::Error>>
{
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([
        {
            "type": "equation", "id": "equation", "mathTree": {
                "schemaVersion": 3,
                "root": {"id": "root", "content": [
                    {"type": "text", "runs": [{"text": "x"}]}
                ]}
            }
        }
    ]);
    envelope["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.math.syntax.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);

    let document: crate::Document = serde_json::from_value(envelope["document"].clone())?;
    let saved = serde_json::to_value(&document)?;
    assert!(saved["body"][0]["mathTree"].get("source").is_none());
    assert!(
        saved["body"][0]["mathTree"]["root"]
            .get("sourceRange")
            .is_none()
    );
    assert!(
        saved["body"][0]["mathTree"]["root"]["content"][0]
            .get("sourceRange")
            .is_none()
    );
    assert!(
        saved["body"][0]["mathTree"]["root"]["content"][0]
            .get("sourceMap")
            .is_none()
    );
    envelope["document"] = saved.clone();
    envelope["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.math.syntax.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    let OpenedDocument::Editable(opened) = open(envelope.to_string().as_bytes())? else {
        panic!("supported math data should reopen as editable");
    };
    let reopened: Value = serde_json::from_slice(&opened.to_bytes()?)?;
    assert_eq!(reopened["document"], saved);
    Ok(())
}

#[test]
fn math_carriers_decode_and_open_as_typed_documents_preserving_ids_and_values()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    let inline_math_tree = json!({
        "schemaVersion": 3,
        "root": {"id": "inline-root-id", "content": [{
            "type": "environment", "scope": "inline", "id": "inline-env-id",
            "kind": "bold", "children": [{
                "type": "math", "id": "inline-fraction", "kind": "fraction",
                "attributes": {"style": "frac"}, "children": [
                    {"id": "inline-numerator", "content": [{
                        "type": "text", "runs": [
                            {"text": "x", "props": {"underline": true}}
                        ]
                    }]},
                    {"id": "inline-denominator", "content": []}
                ]
            }]
        }]}
    });
    envelope["document"]["body"] = json!([
        {
            "type": "paragraph", "id": "paragraph-id",
            "inlines": [{
                "type": "inlineMath", "id": "inline-math-id",
            "mathTree": inline_math_tree
            }]
        },
        {
            "type": "equation", "id": "equation-id",
            "mathTree": {
                "schemaVersion": 3,
                "root": {"id": "equation-root-id", "content": [
                    {"type": "math", "id": "equation-symbol-id", "kind": "symbol", "text": "y"}
                ]}
            }
        },
        {
            "type": "align", "id": "align-id",
            "rows": [{
                "id": "align-row-id",
                "cells": [{
                    "schemaVersion": 3,
                    "root": {"id": "align-cell-root-id", "content": [
                        {"type": "math", "id": "align-symbol-id", "kind": "symbol", "text": "z"}
                    ]}
                }]
            }]
        }
    ]);
    envelope["requiredFeatures"] = json!([
        "caret.env.bold",
        "caret.math.align",
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.math.inline",
        "caret.math.syntax.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size",
        "caret.text.underline"
    ]);

    let original_body = envelope["document"]["body"].clone();
    let document: crate::Document = serde_json::from_value(envelope["document"].clone())?;
    let [paragraph, equation, align] = document.body.as_slice() else {
        panic!("the three math carriers should decode as their typed document nodes");
    };
    let (Block::Paragraph(paragraph), Block::Equation(equation), Block::Align(align)) =
        (paragraph.as_ref(), equation.as_ref(), align.as_ref())
    else {
        panic!("the three math carriers should decode as their typed document nodes");
    };
    let [ParagraphContent::Math(inline_math)] = paragraph.inlines.as_slice() else {
        panic!("InlineMath should decode as a paragraph math node");
    };
    let [MathContent::Environment(environment)] = inline_math.math_tree.root.content.as_slice()
    else {
        panic!("the inline math environment should decode as a math environment");
    };
    let [MathContent::Math(fraction)] = environment.children.as_slice() else {
        panic!("the inline environment child should decode as a math node");
    };
    let [MathContent::Text(text)] = fraction.children[0].content.as_slice() else {
        panic!("fraction operand text should remain a TextFlow inside MathTree");
    };
    assert_eq!(text.runs[0].props.get("underline"), Some(&json!(true)));
    assert_eq!(inline_math.id.as_str(), "inline-math-id");
    assert_eq!(inline_math.math_tree.root.id.as_str(), "inline-root-id");
    assert_eq!(environment.id.as_str(), "inline-env-id");
    assert_eq!(equation.id.as_str(), "equation-id");
    assert_eq!(equation.math_tree.root.id.as_str(), "equation-root-id");
    assert_eq!(align.id.as_str(), "align-id");
    assert_eq!(align.rows[0].id.as_str(), "align-row-id");
    assert_eq!(
        align.rows[0].cells[0].root.id.as_str(),
        "align-cell-root-id"
    );
    let [MathContent::Math(equation_node)] = equation.math_tree.root.content.as_slice() else {
        panic!("equation content should decode as a math node");
    };
    let [MathContent::Math(align_node)] = align.rows[0].cells[0].root.content.as_slice() else {
        panic!("Align cell content should decode as a math node");
    };
    assert_eq!(equation_node.id.as_str(), "equation-symbol-id");
    assert_eq!(align_node.id.as_str(), "align-symbol-id");
    let saved_document = serde_json::to_value(&document)?;
    for pointer in [
        "/0/id",
        "/0/inlines/0/id",
        "/0/inlines/0/mathTree/root/id",
        "/0/inlines/0/mathTree/root/content/0/id",
        "/0/inlines/0/mathTree/root/content/0/children/0/children/0/content/0/runs/0/props/underline",
        "/1/id",
        "/1/mathTree/root/id",
        "/1/mathTree/root/content/0/id",
        "/2/id",
        "/2/rows/0/id",
        "/2/rows/0/cells/0/root/id",
        "/2/rows/0/cells/0/root/content/0/id",
    ] {
        let saved_pointer = format!("/body{pointer}");
        assert_eq!(
            saved_document.pointer(&saved_pointer),
            original_body.pointer(pointer),
            "known field changed at {saved_pointer}"
        );
    }
    envelope["document"] = saved_document.clone();
    let bytes = serde_json::to_vec(&envelope)?;
    let OpenedDocument::Editable(opened) = open(&bytes)? else {
        panic!("supported math features should open as editable");
    };
    let [reopened_paragraph, reopened_equation, reopened_align] = opened.document().body.as_slice()
    else {
        panic!("reopened math carriers should remain typed document nodes");
    };
    let (
        Block::Paragraph(reopened_paragraph),
        Block::Equation(reopened_equation),
        Block::Align(reopened_align),
    ) = (
        reopened_paragraph.as_ref(),
        reopened_equation.as_ref(),
        reopened_align.as_ref(),
    )
    else {
        panic!("reopened math carriers should remain typed document nodes");
    };
    let [ParagraphContent::Math(reopened_inline_math)] = reopened_paragraph.inlines.as_slice()
    else {
        panic!("reopened InlineMath should remain typed");
    };
    let [MathContent::Environment(reopened_environment)] =
        reopened_inline_math.math_tree.root.content.as_slice()
    else {
        panic!("reopened inline environment should remain typed");
    };
    let [MathContent::Math(reopened_fraction)] = reopened_environment.children.as_slice() else {
        panic!("reopened environment child should remain a typed math node");
    };
    let [MathContent::Text(reopened_text)] = reopened_fraction.children[0].content.as_slice()
    else {
        panic!("reopened operand text should remain a typed TextFlow");
    };
    assert_eq!(
        reopened_text.runs[0].props.get("underline"),
        Some(&json!(true))
    );
    assert_eq!(reopened_inline_math.id.as_str(), "inline-math-id");
    assert_eq!(reopened_equation.id.as_str(), "equation-id");
    assert_eq!(reopened_align.id.as_str(), "align-id");
    let reopened: Value = serde_json::from_slice(&opened.to_bytes()?)?;
    assert_eq!(reopened["document"], saved_document);
    assert_eq!(reopened["document"]["body"][0]["id"], "paragraph-id");
    assert_eq!(
        reopened["document"]["body"][0]["inlines"][0]["id"],
        "inline-math-id"
    );
    assert_eq!(reopened["document"]["body"][1]["id"], "equation-id");
    assert_eq!(reopened["document"]["body"][2]["id"], "align-id");
    assert_eq!(
        reopened["document"]["body"][2]["rows"][0]["id"],
        "align-row-id"
    );
    Ok(())
}

#[test]
fn retired_math_source_fields_and_schema_are_rejected() -> Result<(), Box<dyn std::error::Error>> {
    let cases = [
        (
            json!({"type":"equation","id":"eq","mathTree":{"schemaVersion":2,"source":"x","root":{"id":"root","content":[]}}}),
            "schema",
        ),
        (
            json!({"type":"equation","id":"eq","mathTree":{"schemaVersion":3,"source":"x","root":{"id":"root","content":[]}}}),
            "mathTree.source",
        ),
        (
            json!({"type":"equation","id":"eq","mathTree":{"schemaVersion":3,"root":{"id":"root","sourceRange":{"start":0,"end":1},"content":[]}}}),
            "MathFlow.sourceRange",
        ),
        (
            json!({"type":"equation","id":"eq","mathTree":{"schemaVersion":3,"root":{"id":"root","content":[{"type":"text","runs":[],"sourceMap":[]}]}}}),
            "TextFlow.sourceMap",
        ),
        (
            json!({"type":"equation","id":"eq","mathTree":{"schemaVersion":3,"root":{"id":"root","content":[{"type":"math","id":"x","kind":"symbol","text":"x","sourceRange":{"start":0,"end":1}}]}}}),
            "MathNode.sourceRange",
        ),
        (
            json!({"type":"align","id":"align","source":"x","rows":[{"id":"row","cells":[{"schemaVersion":3,"root":{"id":"root","content":[]}}]}]}),
            "align.source",
        ),
    ];
    for (node, _expected_error) in cases {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([node.clone()]);
        envelope["requiredFeatures"] = json!([
            "caret.math.align",
            "caret.math.content-flow.v2",
            "caret.math.equation",
            "caret.math.syntax.v1",
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ]);
        let Err(DocumentError::InvalidDocument(reason)) = open(envelope.to_string().as_bytes())
        else {
            panic!("retired math encoding should be rejected: {node:?}");
        };
        assert!(!reason.is_empty());
    }

    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{"type":"futureBlock","source":"vendor payload"}]);
    assert!(matches!(
        open(envelope.to_string().as_bytes())?,
        OpenedDocument::SafePreview(_)
    ));

    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type":"paragraph", "id":"p", "inlines":[{
            "type":"environment", "scope":"inline", "kind":"vendor",
            "sourceRange":{"start":0,"end":1}, "children":[{
                "type":"text", "runs":[], "sourceMap":["vendor"]
            }]
        }]
    }]);
    assert!(matches!(
        open(envelope.to_string().as_bytes())?,
        OpenedDocument::SafePreview(_)
    ));
    Ok(())
}

#[test]
fn retired_math_fields_inside_opaque_subtrees_remain_vendor_data()
-> Result<(), Box<dyn std::error::Error>> {
    let opaque_nodes = [json!({
        "type":"math", "id":"vendor", "kind":"future_kind",
        "sourceRange":{"vendor":"keep"},
        "children":[{"id":"operand","sourceRange":{"vendor":"keep"},"content":[
            {"type":"text","runs":[],"sourceMap":{"vendor":"keep"}}
        ]}]
    })];
    for opaque_node in opaque_nodes {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type":"equation", "id":"eq", "mathTree":{
                "schemaVersion":3,
                "root":{"id":"root","content":[opaque_node]}
            }
        }]);
        envelope["requiredFeatures"] = json!([
            "caret.math.content-flow.v2",
            "caret.math.equation",
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ]);
        assert!(matches!(
            open(envelope.to_string().as_bytes())?,
            OpenedDocument::SafePreview(_)
        ));
    }

    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type":"equation", "id":"eq", "mathTree":{
            "schemaVersion":3,
            "root":{"id":"root","content":[
                {"type":"math", "id":"vendor", "kind":"future_kind",
                 "sourceRange":{"vendor":"keep"}},
                {"type":"math", "id":"known", "kind":"symbol", "text":"x",
                 "sourceRange":{"start":0,"end":1}}
            ]}
        }
    }]);
    envelope["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.math.syntax.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason)) if reason.contains("MathNode.sourceRange")
    ));

    for content in [
        json!([
            {"type":"math", "id":"future", "kind":"future_kind"},
            {"type":"math", "id":"bad", "kind":"symbol", "text":"x", "attributes":{"atomClass":"future_atom"}}
        ]),
        json!([
            {"type":"math", "id":"bad", "kind":"symbol", "text":"x", "attributes":{"atomClass":"future_atom"}},
            {"type":"math", "id":"future", "kind":"future_kind"}
        ]),
    ] {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type":"equation", "id":"eq", "mathTree":{
                "schemaVersion":3, "root":{"id":"root","content":content}
            }
        }]);
        envelope["requiredFeatures"] = json!(["caret.math.content-flow.v2", "caret.math.equation"]);
        assert!(matches!(
            open(envelope.to_string().as_bytes()),
            Err(DocumentError::InvalidDocument(reason)) if reason.contains("invalid known math node encoding")
        ));
    }
    Ok(())
}

#[test]
fn known_math_inside_custom_environment_is_scanned_beside_opaque_siblings()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type":"environment", "scope":"block", "kind":"custom", "id":"custom",
        "props":{"displayName":"Container"}, "children":[{
            "type":"equation", "id":"equation", "mathTree":{
                "schemaVersion":3,
                "root":{"id":"root","content":[
                    {"type":"math", "id":"future", "kind":"future_kind",
                     "sourceRange":{"vendor":"preserve"}},
                    {"type":"math", "id":"known", "kind":"symbol", "text":"x",
                     "sourceRange":{"start":0,"end":1}}
                ]}
            }
        }]
    }]);
    envelope["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.math.syntax.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason)) if reason.contains("MathNode.sourceRange")
    ));

    // 即使未知兄弟节点使载体在类型化解码时作为不透明数据保留，仍须从已知块环境内的已知载体推断所需能力。
    envelope["document"]["body"][0]["children"][0]["mathTree"]["root"]["content"][1]
        .as_object_mut()
        .ok_or("known math node should be an object")?
        .remove("sourceRange");
    envelope["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.syntax.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason))
            if reason == "required math capability is missing: caret.math.equation"
    ));
    Ok(())
}

#[test]
fn known_math_carrier_and_node_ids_are_required_even_with_future_content()
-> Result<(), Box<dyn std::error::Error>> {
    let malformed = [
        json!({"type":"math", "kind":"symbol", "text":"x"}),
        json!({"type":"math", "id":7, "kind":"symbol", "text":"x"}),
        json!({"type":"math", "id":"valid", "kind":"symbol", "text":"x"}),
    ];
    for node in malformed {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type":"equation", "id":"equation", "mathTree":{
                "schemaVersion":3, "root":{"id":"root","content":[
                    node,
                    {"type":"math", "id":"future", "kind":"future_kind"}
                ]}
            }
        }]);
        if envelope["document"]["body"][0]["mathTree"]["root"]["content"][0]["id"].is_string() {
            envelope["document"]["body"][0]["mathTree"]["root"]["content"][0]["id"] = json!("");
        }
        envelope["requiredFeatures"] = json!(["caret.math.content-flow.v2", "caret.math.equation"]);
        assert!(matches!(
            open(envelope.to_string().as_bytes()),
            Err(DocumentError::InvalidDocument(reason)) if reason.contains("invalid known math node encoding")
        ));
    }

    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type":"equation", "id":"equation", "mathTree":{
            "schemaVersion":3, "root":{"content":[
                {"type":"math", "id":"future", "kind":"future_kind"}
            ]}
        }
    }]);
    envelope["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.math.syntax.v1"
    ]);
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason)) if reason.contains("invalid known math node encoding")
    ));
    Ok(())
}

#[test]
fn future_math_operands_preserve_opaque_preview_and_scan_known_siblings()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type":"equation", "id":"equation", "mathTree":{
            "schemaVersion":3, "root":{"id":"root","content":[{
                "type":"math", "id":"fraction", "kind":"fraction", "attributes":{"style":"frac"},
                "children":[
                    {"id":"numerator","content":[{"type":"math", "id":"future", "kind":"future_kind"}]},
                    {"id":"denominator","content":[{"type":"math", "id":"known", "kind":"symbol", "text":"x"}]}
                ]
            }]}
        }
    }]);
    envelope["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.math.syntax.v1"
    ]);
    assert!(matches!(
        open(envelope.to_string().as_bytes())?,
        OpenedDocument::SafePreview(_)
    ));

    envelope["document"]["body"][0]["mathTree"]["root"]["content"][0]["children"][1]["content"]
        [0]["sourceRange"] = json!({"start":0,"end":1});
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason)) if reason.contains("MathNode.sourceRange")
    ));
    Ok(())
}

#[test]
fn malformed_known_math_content_cannot_be_hidden_by_future_siblings()
-> Result<(), Box<dyn std::error::Error>> {
    for known in [
        json!({"type":"text"}),
        json!({"type":"text", "runs":[{}]}),
        json!({"type":"text", "runs":[{"text":42}]}),
        json!({"type":"environment", "kind":"bold", "id":"env", "children":[]}),
        json!({"type":"environment", "scope":"block", "kind":"bold", "id":"env", "children":[]}),
        json!({"type":"environment", "scope":"inline", "kind":"bold", "children":[]}),
        json!({"type":"environment", "scope":"inline", "kind":"bold", "id":"env", "props":42, "children":[]}),
    ] {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type":"equation", "id":"equation", "mathTree":{
                "schemaVersion":3, "root":{"id":"root","content":[
                    known,
                    {"type":"math", "id":"future", "kind":"future_kind"}
                ]}
            }
        }]);
        envelope["requiredFeatures"] = json!([
            "caret.math.content-flow.v2",
            "caret.math.equation",
            "caret.math.syntax.v1"
        ]);
        assert!(matches!(
            open(envelope.to_string().as_bytes()),
            Err(DocumentError::InvalidDocument(_))
        ));
    }

    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type":"equation", "id":"equation", "mathTree":{
            "schemaVersion":3, "root":{"id":"root","content":[
                {"type":"math", "id":"duplicate", "kind":"symbol", "text":"x"},
                {"type":"math", "id":"duplicate", "kind":"symbol", "text":"y"},
                {"type":"math", "id":"future", "kind":"future_kind"}
            ]}
        }
    }]);
    envelope["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.math.syntax.v1"
    ]);
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));
    Ok(())
}

#[test]
fn known_plain_text_nodes_reject_unrecognized_projection_fields()
-> Result<(), Box<dyn std::error::Error>> {
    for content in [
        json!({"type":"text", "runs":[], "sourceRange":{"vendor":"extra"}}),
        json!({"type":"text", "runs":[], "sourceMap":{"vendor":"extra"}}),
        json!({"type":"environment", "scope":"inline", "kind":"bold", "id":"bold",
               "sourceRange":{"vendor":"extra"}, "children":[]}),
    ] {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type":"paragraph", "id":"p", "inlines":[content]
        }]);
        assert!(matches!(
            open(envelope.to_string().as_bytes()),
            Err(DocumentError::InvalidDocument(_))
        ));
    }
    Ok(())
}

#[test]
fn unpublished_inline_and_math_text_formats_are_not_migrated()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "paragraph",
        "id": "paragraph",
        "inlines": [{"type": "run", "id": "old-run", "text": "legacy"}]
    }]);
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));

    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "paragraph",
        "id": "paragraph",
        "inlines": [{
            "type": "inlineMath",
            "id": "inline",
            "mathTree": {
                "schemaVersion": 2,
                "root": {"id": "root", "content": [{
                    "type": "math", "id": "text-node", "kind": "text_content", "text": "x"
                }]}
            }
        }]
    }]);
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));
    Ok(())
}

#[test]
fn legacy_string_text_nodes_are_rejected() -> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "paragraph",
        "id": "paragraph",
        "inlines": [{"type": "text", "text": "hello"}]
    }]);

    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));

    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "paragraph",
        "id": "paragraph",
        "inlines": [{"type": "text", "runs": [], "text": "hello"}]
    }]);
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));
    Ok(())
}

#[test]
fn unrecognized_math_projection_fields_are_rejected_on_known_nodes()
-> Result<(), Box<dyn std::error::Error>> {
    for (pointer, key, value) in [
        ("/mathTree", "sourceRange", json!({"vendor": "tree"})),
        ("/mathTree/root", "source", json!("flow")),
        ("/mathTree/root/content/0", "source", json!("text")),
        (
            "/mathTree/root/content/1",
            "sourceMap",
            json!({"vendor": "node"}),
        ),
    ] {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type": "equation", "id": "equation", "mathTree": {
                "schemaVersion": 3,
                "root": {"id": "root-flow", "content": [
                    {"type": "text", "runs": [{"text": "x"}]},
                    {"type": "math", "id": "symbol", "kind": "symbol", "text": "y"}
                ]}
            }
        }]);
        let target = envelope["document"]["body"][0]
            .pointer_mut(pointer)
            .unwrap_or_else(|| panic!("missing math schema object at {pointer}"));
        target[key] = value;
        envelope["requiredFeatures"] = json!([
            "caret.math.content-flow.v2",
            "caret.math.equation",
            "caret.math.syntax.v1",
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ]);
        assert!(matches!(
            open(envelope.to_string().as_bytes()),
            Err(DocumentError::InvalidDocument(_))
        ));
    }
    Ok(())
}

#[test]
fn retained_style_and_media_fields_survive_open_save_reopen()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["globalSettings"]["defaultStyles"] =
        json!({"paragraph": {"lineSpacing": {"kind": "multiple", "percent": 125}}});
    envelope["document"]["globalSettings"]["formatOverrides"] =
        json!({"heading": {"fontWeight": 600}});
    envelope["document"]["globalSettings"]["theme"] = json!({
        "formatVersion": 1,
        "namedStyles": {"body": {"fontFamily": "Caret Test"}},
        "environmentTemplates": {}
    });
    envelope["requiredFeatures"]
        .as_array_mut()
        .ok_or("requiredFeatures should be an array")?
        .push(json!("caret.theme.snapshot"));
    envelope["media"] = json!([{
        "id": "asset-1",
        "mediaType": "image/png",
        "data": "AQID"
    }]);

    let OpenedDocument::Editable(opened) = open(envelope.to_string().as_bytes())? else {
        panic!("known style and media fields should remain editable");
    };
    let saved = opened.to_bytes()?;
    let OpenedDocument::Editable(reopened) = open(&saved)? else {
        panic!("saved document should reopen as editable");
    };
    let round_trip: Value = serde_json::from_slice(&reopened.to_bytes()?)?;

    assert_eq!(
        round_trip["document"]["globalSettings"]["defaultStyles"]["paragraph"]["lineSpacing"]["percent"],
        125
    );
    assert_eq!(
        round_trip["document"]["globalSettings"]["formatOverrides"]["heading"]["fontWeight"],
        600
    );
    assert_eq!(
        round_trip["document"]["globalSettings"]["theme"]["namedStyles"]["body"]["fontFamily"],
        "Caret Test"
    );
    assert_eq!(round_trip["media"][0]["data"], "AQID");
    Ok(())
}

#[test]
fn math_nodes_require_their_declared_capability() -> Result<(), Box<dyn std::error::Error>> {
    let cases = [
        (
            json!({
                "type": "paragraph", "id": "paragraph", "inlines": [{
                    "type": "inlineMath", "id": "inline", "mathTree": {
                        "schemaVersion": 3,
                        "root": {"id": "root-flow", "content": [{"type": "math", "id": "root", "kind": "symbol", "text": "x"}]}
                    }
                }]
            }),
            "caret.math.inline",
        ),
        (
            json!({
                "type": "equation", "id": "equation", "mathTree": {
                    "schemaVersion": 3,
                    "root": {"id": "root-flow", "content": [{"type": "math", "id": "root", "kind": "symbol", "text": "x"}]}
                }
            }),
            "caret.math.equation",
        ),
        (
            json!({
                "type": "align", "id": "align", "rows": [{
                    "id": "row", "cells": [{
                        "schemaVersion": 3,
                        "root": {"id": "root-flow", "content": [{"type": "math", "id": "root", "kind": "symbol", "text": "x"}]}
                    }]
                }]
            }),
            "caret.math.align",
        ),
        (
            json!({
                "type": "equation", "id": "equation", "mathTree": {
                    "schemaVersion": 3,
                    "root": {"id": "root-flow", "content": [{"type": "math", "id": "root", "kind": "symbol", "text": "x"}]}
                }
            }),
            "caret.math.content-flow.v2",
        ),
        (
            json!({
                "type": "equation", "id": "equation", "mathTree": {
                    "schemaVersion": 3,
                    "root": {"id": "root-flow", "content": [{"type": "math", "id": "fraction", "kind": "fraction", "attributes": {"style": "frac"}, "children": [
                        {"id": "numerator", "content": [{"type": "math", "id": "x", "kind": "symbol", "text": "x"}]},
                        {"id": "denominator", "content": [{"type": "math", "id": "y", "kind": "symbol", "text": "y"}]}
                    ]}]}
                }
            }),
            "caret.math.syntax.v1",
        ),
    ];
    for (node, missing_feature) in cases {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([node]);
        envelope["requiredFeatures"] = json!([
            "caret.math.align",
            "caret.math.content-flow.v2",
            "caret.math.equation",
            "caret.math.inline",
            "caret.math.syntax.v1",
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ]);
        let features = envelope["requiredFeatures"]
            .as_array_mut()
            .ok_or("requiredFeatures should be an array")?;
        features.retain(|feature| feature.as_str() != Some(missing_feature));
        features.sort_by_key(|feature| feature.as_str().unwrap_or_default().to_owned());
        let bytes = envelope.to_string();
        let result = open(bytes.as_bytes());
        let Err(DocumentError::InvalidDocument(reason)) = result else {
            panic!("missing math feature should be rejected: {missing_feature}; got {result:?}");
        };
        assert!(
            reason.contains(missing_feature),
            "unexpected error: {reason}"
        );
    }
    Ok(())
}

#[test]
fn opaque_current_math_still_requires_its_carrier_capabilities()
-> Result<(), Box<dyn std::error::Error>> {
    for missing in ["caret.math.inline", "caret.math.content-flow.v2"] {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type": "paragraph", "id": "paragraph", "inlines": [{
                "type": "inlineMath", "id": "inline", "mathTree": {
                    "schemaVersion": 3,
                    "root": {"id": "root", "content": [{
                        "type": "math", "id": "symbol", "kind": "future_symbol", "text": "x",
                        "attributes": {"vendor": "kept"}
                    }]}
                }
            }]
        }]);
        envelope["requiredFeatures"] = json!([
            "caret.math.content-flow.v2",
            "caret.math.inline",
            "caret.math.syntax.v1",
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ]);
        let features = envelope["requiredFeatures"]
            .as_array_mut()
            .ok_or("requiredFeatures should be an array")?;
        features.retain(|feature| feature.as_str() != Some(missing));

        let result = open(envelope.to_string().as_bytes());
        let Err(DocumentError::InvalidDocument(reason)) = result else {
            panic!("opaque current math must reject missing {missing}; got {result:?}");
        };
        assert!(reason.contains(missing), "unexpected error: {reason}");
    }
    Ok(())
}

#[test]
fn math_feature_scan_ignores_payloads_in_opaque_nodes() -> Result<(), Box<dyn std::error::Error>> {
    let payload = json!({
        "type": "equation",
        "mathTree": {"schemaVersion": 3}
    });
    let mut envelope = blank_envelope()?;
    envelope["document"]["vendorPayload"] = payload.clone();
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));

    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "vendorBlock",
        "payload": payload
    }]);
    let OpenedDocument::SafePreview(preview) = open(envelope.to_string().as_bytes())? else {
        panic!("unknown blocks should remain a safe preview");
    };
    assert!(!preview.reasons.iter().any(|reason| matches!(
        reason,
        PreviewReason::MissingRequiredFeature(feature) if feature.starts_with("caret.math.")
    )));

    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "environment", "scope": "inline", "kind": "vendor",
            "children": [payload]
        }]
    }]);
    let OpenedDocument::SafePreview(preview) = open(envelope.to_string().as_bytes())? else {
        panic!("unknown inline environments should remain a safe preview");
    };
    assert!(!preview.reasons.iter().any(|reason| matches!(
        reason,
        PreviewReason::MissingRequiredFeature(feature) if feature.starts_with("caret.math.")
    )));
    Ok(())
}

#[test]
fn empty_and_plain_symbol_math_need_no_syntax_capability() -> Result<(), Box<dyn std::error::Error>>
{
    for content in [
        json!([]),
        json!([{"type": "math", "id": "symbol", "kind": "symbol", "text": "x"}]),
    ] {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type": "paragraph", "id": "paragraph", "inlines": [{
                "type": "inlineMath", "id": "inline", "mathTree": {
                    "schemaVersion": 3,
                    "root": {"id": "root", "content": content}
                }
            }]
        }]);
        envelope["requiredFeatures"] = json!([
            "caret.math.content-flow.v2",
            "caret.math.inline",
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ]);
        let result = open(envelope.to_string().as_bytes())?;
        if let OpenedDocument::SafePreview(preview) = result {
            assert!(!preview.reasons.iter().any(|reason| matches!(
                reason,
                PreviewReason::MissingRequiredFeature(feature)
                    if feature == "caret.math.syntax.v1"
            )));
        }
    }
    Ok(())
}

#[test]
fn opaque_math_still_requires_syntax_for_known_siblings() -> Result<(), Box<dyn std::error::Error>>
{
    let tree = json!({
        "schemaVersion": 3,
        "root": {"id": "root", "content": [{
            "type": "math", "id": "fraction", "kind": "fraction",
            "attributes": {"style": "frac"},
            "children": [
                {"id": "numerator", "content": []},
                {"id": "denominator", "content": []}
            ]
        }, {"type": "futureContent", "payload": {"kind": "future"}}]}
    });
    let math_features = [
        "caret.math.content-flow.v2",
        "caret.math.syntax.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size",
    ];
    let carriers = [
        (
            json!({
                "type": "paragraph", "id": "paragraph", "inlines": [{
                    "type": "inlineMath", "id": "inline", "mathTree": tree
                }]
            }),
            "caret.math.inline",
        ),
        (
            json!({"type": "equation", "id": "equation", "mathTree": tree}),
            "caret.math.equation",
        ),
        (
            json!({"type": "align", "id": "align", "rows": [{
                "id": "row", "cells": [tree]
            }]}),
            "caret.math.align",
        ),
    ];
    for (block, carrier_feature) in carriers {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([block]);
        envelope["requiredFeatures"] = json!(
            math_features
                .iter()
                .copied()
                .chain([carrier_feature])
                .collect::<Vec<_>>()
        );
        let features = envelope["requiredFeatures"]
            .as_array_mut()
            .ok_or("requiredFeatures should be an array")?;
        features.retain(|feature| feature.as_str() != Some("caret.math.syntax.v1"));
        features.sort_by_key(|feature| feature.as_str().unwrap_or_default().to_owned());
        let result = open(envelope.to_string().as_bytes());
        let Err(DocumentError::InvalidDocument(reason)) = result else {
            panic!("known syntax in opaque math must require math.syntax.v1: {result:?}");
        };
        assert!(
            reason.contains("caret.math.syntax.v1"),
            "unexpected error: {reason}"
        );
    }
    Ok(())
}

#[test]
fn raw_syntax_scan_does_not_enter_children_of_unknown_nodes()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "inlineMath", "id": "inline", "mathTree": {
                "schemaVersion": 3,
                "root": {"id": "root", "content": [{
                    "type": "math", "id": "symbol", "kind": "future_symbol", "text": "x",
                    "children": [{"id": "future-flow", "content": [{
                        "type": "math", "id": "fraction", "kind": "fraction",
                        "attributes": {"style": "frac"},
                        "children": [
                            {"id": "num", "content": []},
                            {"id": "den", "content": []}
                        ]
                    }]}]
                }]}
            }
        }]
    }]);
    envelope["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.inline",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    assert!(matches!(
        open(envelope.to_string().as_bytes())?,
        OpenedDocument::SafePreview(_)
    ));
    Ok(())
}

#[test]
fn paragraph_content_flow_requires_an_explicit_capability() -> Result<(), Box<dyn std::error::Error>>
{
    let mut envelope = blank_envelope()?;
    envelope["requiredFeatures"] = json!(["caret.paragraph.layout-settings"]);
    let OpenedDocument::SafePreview(preview) = open(envelope.to_string().as_bytes())? else {
        panic!("content-flow documents without their capability must be preview-only");
    };
    assert!(
        preview
            .reasons
            .contains(&PreviewReason::MissingRequiredFeature(
                "caret.paragraph.content-flow.v1".to_owned()
            ))
    );
    Ok(())
}

#[test]
fn future_math_schema_is_rejected_as_format_error() -> Result<(), Box<dyn std::error::Error>> {
    // 更高 schemaVersion 不做向前兼容：按格式错误拒绝，不再作为 Opaque 进入只读预览。
    fn envelope(body: Value) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([body]);
        envelope["requiredFeatures"] = json!([
            "caret.math.align",
            "caret.math.content-flow.v2",
            "caret.math.equation",
            "caret.math.inline",
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ]);
        Ok(serde_json::to_vec(&envelope)?)
    }

    let rejected = [
        json!({
            "type": "paragraph", "id": "paragraph", "inlines": [{
                "type": "inlineMath", "id": "inline", "mathTree": {
                    "schemaVersion": 4,
                    "root": {"id": "root", "content": []}
                }
            }]
        }),
        json!({
            "type": "equation", "id": "equation", "mathTree": {
                "schemaVersion": 4,
                "root": {"id": "root", "content": []}
            }
        }),
        json!({
            "type": "align", "id": "align", "rows": [{
                "id": "row", "cells": [{
                    "schemaVersion": 4,
                    "root": {"id": "root", "content": []}
                }]
            }]
        }),
    ];
    for node in rejected {
        let Err(DocumentError::InvalidDocument(reason)) = open(&envelope(node)?) else {
            panic!("future math schema must be rejected instead of opening as a preview");
        };
        assert!(
            reason.contains("future math tree schema 4"),
            "unexpected error: {reason}"
        );
    }

    // 与 equation/inlineMath 一致：先报单元格的未来 schema 版本，再报 align.source
    // 退役字段；两种顺序都拒绝，这里固定顺序以免不同载体给出相反的拒绝原因。
    let align_with_source = json!({
        "type": "align", "id": "align", "source": "future source", "rows": [{
            "id": "row", "cells": [{
                "schemaVersion": 4,
                "root": {"id": "root", "content": []}
            }]
        }]
    });
    let Err(DocumentError::InvalidDocument(reason)) = open(&envelope(align_with_source)?) else {
        panic!("future math schema inside a retired align carrier must be rejected");
    };
    assert!(
        reason.contains("future math tree schema 4"),
        "unexpected error: {reason}"
    );
    Ok(())
}

#[test]
fn missing_or_non_integer_math_schema_version_is_rejected() -> Result<(), Box<dyn std::error::Error>>
{
    // 缺失或类型错误的 schemaVersion 不能绕过版本检查，也不再降级为 Opaque 预览。
    let malformed_trees = [
        json!({}),
        json!({"schemaVersion": null, "root": {"id": "root", "content": []}}),
        json!({"schemaVersion": "3", "root": {"id": "root", "content": []}}),
        json!({"schemaVersion": 3.5, "root": {"id": "root", "content": []}}),
    ];
    for tree in malformed_trees {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type": "equation", "id": "equation", "mathTree": tree
        }]);
        envelope["requiredFeatures"] = json!([
            "caret.math.content-flow.v2",
            "caret.math.equation",
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ]);
        let Err(DocumentError::InvalidDocument(reason)) = open(envelope.to_string().as_bytes())
        else {
            panic!("malformed math schema version must be rejected instead of opening");
        };
        assert!(
            reason.contains("math tree schema version is missing or not an integer"),
            "unexpected error: {reason}"
        );
    }
    Ok(())
}

#[test]
fn current_schema_unknown_math_node_types_still_open_as_opaque_preview()
-> Result<(), Box<dyn std::error::Error>> {
    // Opaque 只保留给未知节点类型/结构变体：当前 schemaVersion 下仍进入只读预览。
    let unknown_contents = [
        // 未知 MathContent.type
        json!({"type": "futureContent", "payload": {"kind": "future"}}),
        // 未知 environment scope（`page` 是已定义但未实现的 scope，这里用真正的未知值）
        json!({
            "type": "environment", "scope": "future_scope", "id": "future-scope",
            "kind": "future_scope"
        }),
        // 未知 MathNodeKind
        json!({"type": "math", "id": "future-node", "kind": "future_kind"}),
        // 未知行内环境 kind
        json!({
            "type": "environment", "scope": "inline", "id": "future-environment",
            "kind": "future_style", "children": []
        }),
    ];
    for content in unknown_contents {
        let expected_content = json!([content.clone()]);
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type": "equation", "id": "equation", "mathTree": {
                "schemaVersion": 3,
                "root": {"id": "root", "content": [content]}
            }
        }]);
        envelope["requiredFeatures"] = json!([
            "caret.math.content-flow.v2",
            "caret.math.equation",
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ]);
        let OpenedDocument::SafePreview(preview) = open(envelope.to_string().as_bytes())? else {
            panic!("unknown math node types must remain opaque and read-only");
        };
        assert!(
            preview
                .reasons
                .contains(&PreviewReason::UnsupportedNodeKind)
        );
        assert!(!preview.can_save());
        // 未知节点按 Opaque 原样保留：预览 JSON 的整段内容必须与原始输入一致。
        let preserved = preview.to_json_value()?;
        assert_eq!(
            preserved["document"]["body"][0]["mathTree"]["root"]["content"],
            expected_content
        );
    }

    // Align 单元格中的未知节点同样保留为 Opaque。
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "align", "id": "align", "rows": [{
            "id": "row", "cells": [{
                "schemaVersion": 3,
                "root": {"id": "root", "content": [
                    {"type": "math", "id": "future-node", "kind": "future_kind"}
                ]}
            }]
        }]
    }]);
    envelope["requiredFeatures"] = json!([
        "caret.math.align",
        "caret.math.content-flow.v2",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    let OpenedDocument::SafePreview(preview) = open(envelope.to_string().as_bytes())? else {
        panic!("unknown math node inside an Align cell must remain opaque and read-only");
    };
    assert!(
        preview
            .reasons
            .contains(&PreviewReason::UnsupportedNodeKind)
    );
    Ok(())
}

#[test]
fn align_unknown_cell_still_rejects_duplicate_known_ids() -> Result<(), Box<dyn std::error::Error>>
{
    // 未知节点让 Align 整块转为 Opaque 前，已知节点之间的重复 ID 仍必须拒绝。
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "align", "id": "align", "rows": [{
            "id": "row", "cells": [
                {
                    "schemaVersion": 3,
                    "root": {"id": "duplicate-root", "content": [
                        {"type": "math", "id": "future-node", "kind": "future_kind"}
                    ]}
                },
                {
                    "schemaVersion": 3,
                    "root": {"id": "duplicate-root", "content": []}
                }
            ]
        }]
    }]);
    envelope["requiredFeatures"] = json!([
        "caret.math.align",
        "caret.math.content-flow.v2",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason))
            if reason.contains("invalid known math encoding: align mathTree")
    ));
    Ok(())
}

#[test]
fn recursive_opaque_math_scan_covers_equation_and_align() -> Result<(), Box<dyn std::error::Error>>
{
    let opaque_flow = || MathFlow {
        id: NodeId::generate(),
        content: vec![MathContent::Opaque(OpaqueNode {
            raw: json!({"type": "future_content", "vendor": "preserve"}),
        })],
    };
    let tree = || MathTree {
        schema_version: crate::MATH_TREE_SCHEMA_VERSION,
        root: opaque_flow(),
    };
    let documents = [
        {
            let mut document = Document::blank();
            document.body.push(
                Block::Equation(Equation {
                    id: NodeId::generate(),
                    math_tree: tree(),
                })
                .into(),
            );
            document
        },
        {
            let mut document = Document::blank();
            document.body.push(
                Block::Align(Align {
                    id: NodeId::generate(),
                    rows: vec![MathAlignRow {
                        id: NodeId::generate(),
                        cells: vec![tree()],
                    }],
                })
                .into(),
            );
            document
        },
    ];

    for document in documents {
        assert!(super::contains_opaque_block(&document.body));
    }
    Ok(())
}

#[test]
fn unknown_math_attribute_value_is_rejected_as_invalid_known_node()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "inlineMath", "id": "inline", "mathTree": {
                "schemaVersion": 3,
                "root": {"id": "root-flow", "content": [{
                    "type": "math", "id": "root", "kind": "symbol", "text": "x",
                    "attributes": {"atomClass": "future_atom"}
                }]}
            }
        }]
    }]);
    envelope["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.inline",
        "caret.math.syntax.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));
    Ok(())
}

#[test]
fn incomplete_or_malformed_math_nodes_are_rejected() -> Result<(), Box<dyn std::error::Error>> {
    for root in [
        json!({"id": "root", "kind": "sized_delimiter", "text": "char:(", "attributes": {"atomClass": "open"}, "children": []}),
        json!({"id": "root", "kind": "fraction", "attributes": {"style": "frac"}, "children": []}),
        json!({"id": "root", "kind": "text", "text": "中文", "attributes": {"style": "text"}, "children": []}),
        json!({"id": "root", "kind": "matrix", "attributes": {"style": "equation", "columns": ""}, "children": []}),
        // Matrix 节点的 style 与 columns 都是必填属性；缺任一都必须按格式错误拒绝。
        json!({"id": "root", "kind": "matrix", "attributes": {"columns": ""}, "children": []}),
        json!({"id": "root", "kind": "matrix", "attributes": {"style": "matrix"}, "children": []}),
        json!({"id": "root", "kind": "hline", "children": []}),
    ] {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type": "paragraph", "id": "paragraph", "inlines": [{
                "type": "inlineMath", "id": "inline", "mathTree": {
                    "schemaVersion": 3, "root": root
                }
            }]
        }]);
        envelope["requiredFeatures"] = json!([
            "caret.math.content-flow.v2",
            "caret.math.inline",
            "caret.math.syntax.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ]);
        assert!(matches!(
            open(envelope.to_string().as_bytes()),
            Err(DocumentError::InvalidDocument(reason)) if reason.contains("invalid known math node encoding")
        ));
    }
    Ok(())
}

#[test]
fn default_code_font_family_is_persisted_and_restored() -> Result<(), Box<dyn std::error::Error>> {
    let file = CdocFile::new(Document::blank())?;
    let bytes = file.to_bytes()?;
    let json: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(
        json["document"]["globalSettings"]["defaultCodeFontFamily"],
        "<default>"
    );

    let reopened = open(&bytes)?;
    assert_eq!(
        reopened.document().global_settings.default_code_font_family,
        "<default>"
    );
    Ok(())
}

#[test]
fn underline_property_round_trips_with_its_required_feature()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "paragraph",
        "id": "paragraph",
        "inlines": [{"type": "text", "runs": [{"text": "underlined", "props": {"underline": true}}]}]
    }]);
    envelope["requiredFeatures"] =
        json!(["caret.paragraph.content-flow.v1", "caret.text.underline"]);

    let opened = open(envelope.to_string().as_bytes())?;
    let OpenedDocument::Editable(file) = opened else {
        panic!("supported underline data should be editable");
    };
    let saved: Value = serde_json::from_slice(&file.to_bytes()?)?;
    assert!(
        saved["requiredFeatures"]
            .as_array()
            .is_some_and(|features| features
                .iter()
                .any(|feature| feature == "caret.text.underline"))
    );
    assert_eq!(
        saved["document"]["body"][0]["inlines"][0]["runs"][0]["props"]["underline"],
        json!(true)
    );

    envelope["requiredFeatures"] = json!([]);
    let opened = open(envelope.to_string().as_bytes())?;
    let OpenedDocument::SafePreview(preview) = opened else {
        panic!("unmarked underline property must be read-only");
    };
    assert!(
        preview
            .reasons
            .contains(&PreviewReason::MissingRequiredFeature(
                "caret.text.underline".to_owned()
            ))
    );
    assert!(!preview.can_save());
    Ok(())
}

#[test]
fn malformed_envelope_metadata_is_rejected_before_document_decoding()
-> Result<(), Box<dyn std::error::Error>> {
    assert!(matches!(
        open(b"null"),
        Err(DocumentError::InvalidDocument(_))
    ));
    for value in [Value::Null, json!(42), json!("other")] {
        let mut envelope = blank_envelope()?;
        envelope["format"] = value;
        assert!(matches!(
            open(envelope.to_string().as_bytes()),
            Err(DocumentError::InvalidFormat(_))
        ));
    }
    for value in [json!(0), json!(-1), json!(1.5), json!("1"), json!(u64::MAX)] {
        let mut envelope = blank_envelope()?;
        envelope["version"] = value;
        assert!(matches!(
            open(envelope.to_string().as_bytes()),
            Err(DocumentError::InvalidDocument(_))
        ));
    }
    Ok(())
}

#[test]
fn required_feature_metadata_rejects_non_string_and_empty_identifiers()
-> Result<(), Box<dyn std::error::Error>> {
    for features in [json!("caret.env.bold"), json!([42]), json!([""])] {
        let mut envelope = blank_envelope()?;
        envelope["requiredFeatures"] = features;
        let Err(error) = open(envelope.to_string().as_bytes()) else {
            panic!("malformed required features should not open");
        };
        assert!(matches!(error, DocumentError::InvalidRequiredFeatures(_)));
        assert!(
            error
                .to_string()
                .starts_with("cdoc.invalid_required_features:")
        );
    }
    Ok(())
}

#[test]
fn unsupported_block_environment_kind_is_preserved_in_safe_preview()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([{
        "type": "environment",
        "scope": "block",
        "kind": "future_container",
        "id": "unknown-environment",
        "props": {"displayName": "Extension value"},
        "title": null,
        "children": [{"type": "paragraph", "id": "body", "inlines": []}]
    }]);

    let OpenedDocument::SafePreview(preview) = open(envelope.to_string().as_bytes())? else {
        return Err("unknown environment kinds must use safe preview".into());
    };
    assert!(
        preview
            .reasons
            .contains(&PreviewReason::UnsupportedNodeKind)
    );
    let preserved = preview.to_json_value()?;
    assert_eq!(preserved["document"]["body"][0]["kind"], "future_container");
    assert_eq!(
        preserved["document"]["body"][0]["props"]["displayName"],
        "Extension value"
    );
    assert!(!preview.can_save());
    Ok(())
}

#[test]
fn media_metadata_requires_unique_nonempty_ids_and_a_media_type()
-> Result<(), Box<dyn std::error::Error>> {
    let valid = json!({"id": "asset", "mediaType": "image/png", "data": "AQID"});
    for media in [
        json!([{"id": "", "mediaType": "image/png", "data": "AQID"}]),
        json!([{"id": "asset", "mediaType": "", "data": "AQID"}]),
        json!([valid.clone(), valid]),
    ] {
        let mut envelope = blank_envelope()?;
        envelope["media"] = media;
        let Err(error) = open(envelope.to_string().as_bytes()) else {
            panic!("malformed media metadata should not open");
        };
        assert!(matches!(error, DocumentError::InvalidMedia(_)));
        assert!(error.to_string().starts_with("cdoc.invalid_media:"));
    }
    Ok(())
}

#[test]
fn nested_unknown_content_accumulates_preview_reasons_without_losing_known_structure()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["requiredFeatures"] = json!(["caret.paragraph.content-flow.v1", "vendor.future"]);
    envelope["document"]["globalSettings"]["theme"] = json!({
        "formatVersion": 2,
        "namedStyles": {},
        "environmentTemplates": {}
    });
    envelope["document"]["body"] = json!([{
        "type": "environment", "scope": "block", "kind": "section", "id": "section",
        "title": {
            "id": "title",
            "inlines": [{
                "type": "environment", "scope": "inline", "kind": "bold", "id": "bold",
                "children": [{"type": "futureInline", "payload": {"preserved": true}}]
            }]
        },
        "children": [{"type": "paragraph", "id": "body", "inlines": []}]
    }]);

    let opened = open(envelope.to_string().as_bytes())?;
    assert!(opened.is_read_only());
    assert_eq!(opened.document().body.len(), 1);
    let OpenedDocument::SafePreview(preview) = opened else {
        panic!("unknown content should open as a safe preview");
    };
    assert_eq!(
        preview.reasons,
        [
            PreviewReason::UnsupportedRequiredFeature("vendor.future".to_owned()),
            PreviewReason::UnsupportedNodeKind,
            PreviewReason::UnsupportedThemeVersion(2),
        ]
    );
    let preserved = preview.to_json_value()?;
    assert_eq!(
        preserved["document"]["body"][0]["title"]["inlines"][0]["children"][0]["payload"],
        json!({"preserved": true})
    );
    assert_eq!(
        preserved["document"]["body"][0]["children"][0]["id"],
        "body"
    );
    assert!(!preview.can_save());
    Ok(())
}

#[test]
fn serialization_recalculates_features_for_an_edited_document_without_mutating_it()
-> Result<(), Box<dyn std::error::Error>> {
    let mut file = CdocFile::new(Document::blank())?;
    assert!(
        !file
            .required_features()
            .iter()
            .any(|feature| feature == "caret.text.language-tags")
    );
    file.document_mut().global_settings.default_language = Some("zh-Hans".to_owned());

    let bytes = file.to_bytes()?;
    assert!(
        !file
            .required_features()
            .iter()
            .any(|feature| feature == "caret.text.language-tags")
    );
    let opened = open(&bytes)?;
    assert!(!opened.is_read_only());
    assert_eq!(
        opened
            .document()
            .global_settings
            .default_language
            .as_deref(),
        Some("zh-Hans")
    );
    let OpenedDocument::Editable(reopened) = opened else {
        return Err("known language feature should remain editable".into());
    };
    assert!(
        reopened
            .required_features()
            .iter()
            .any(|feature| feature == "caret.text.language-tags")
    );
    Ok(())
}

#[test]
fn serialization_adds_underline_feature_after_first_edit_and_rejects_unknown_values()
-> Result<(), Box<dyn std::error::Error>> {
    let mut file = CdocFile::new(Document::blank())?;
    let Block::Paragraph(paragraph) = std::sync::Arc::make_mut(&mut file.document_mut().body[0])
    else {
        return Err("blank document should start with a paragraph".into());
    };
    paragraph.inlines.push(ParagraphContent::Text(TextFlow {
        runs: vec![Run {
            text: "text".to_owned(),
            language: None,
            props: BTreeMap::from([("underline".to_owned(), serde_json::json!(true))]),
        }],
    }));

    let bytes = file.to_bytes()?;
    assert!(
        !file
            .required_features()
            .iter()
            .any(|feature| feature == "caret.text.underline"),
        "serializing an edited document must not mutate the open session"
    );
    let json: Value = serde_json::from_slice(&bytes)?;
    assert!(json["requiredFeatures"].as_array().is_some_and(|features| {
        features
            .iter()
            .any(|feature| feature == "caret.text.underline")
    }));
    assert!(!open(&bytes)?.is_read_only());

    let mut invalid = file;
    let Block::Paragraph(paragraph) = std::sync::Arc::make_mut(&mut invalid.document_mut().body[0])
    else {
        return Err("blank document should start with a paragraph".into());
    };
    let ParagraphContent::Text(flow) = &mut paragraph.inlines[0] else {
        return Err("edited paragraph should contain a run".into());
    };
    let run = &mut flow.runs[0];
    run.props
        .insert("underline".to_owned(), serde_json::json!("extended"));
    assert!(matches!(
        invalid.to_bytes(),
        Err(DocumentError::InvalidDocument(_))
    ));
    Ok(())
}

#[test]
fn writing_rejects_incompatible_envelopes_and_preserves_the_document()
-> Result<(), Box<dyn std::error::Error>> {
    let original = CdocFile::new(Document::blank())?;
    let original_bytes = original.to_bytes()?;
    let mut invalid = original.clone();
    invalid.format = "other".to_owned();
    assert_eq!(
        invalid.to_bytes(),
        Err(DocumentError::InvalidFormat("other".to_owned()))
    );
    assert!(serde_json::to_vec(&invalid).is_err());
    assert_eq!(invalid.document(), original.document());

    invalid = original.clone();
    invalid.version = 2;
    assert_eq!(
        invalid.to_bytes(),
        Err(DocumentError::UnsupportedDocumentVersion(2))
    );

    invalid = original.clone();
    invalid.required_features = vec!["vendor.future".to_owned()];
    assert_eq!(invalid.to_bytes(), Err(DocumentError::ReadOnlyPreview));

    invalid = original.clone();
    invalid.required_features = vec!["z".to_owned(), "a".to_owned()];
    assert!(matches!(
        invalid.to_bytes(),
        Err(DocumentError::InvalidRequiredFeatures(_))
    ));
    assert_eq!(original.to_bytes()?, original_bytes);
    Ok(())
}

#[test]
fn raw_and_typed_math_capability_derivation_agree() -> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([
        {
            "type": "paragraph", "id": "paragraph", "inlines": [{
                "type": "inlineMath", "id": "inline",
                "mathTree": {"schemaVersion": 3, "root": {"id": "inline-root", "content": [{
                    "type": "math", "id": "fraction", "kind": "fraction",
                    "attributes": {"style": "frac"},
                    "children": [
                        {"id": "numerator", "content": [{"type": "text", "runs": [{"text": "x"}]}]},
                        {"id": "denominator", "content": []}
                    ]
                }]}}
            }]
        },
        {
            "type": "equation", "id": "equation",
            "mathTree": {"schemaVersion": 3, "root": {"id": "equation-root", "content": [
                {"type": "math", "id": "symbol", "kind": "symbol", "text": "y"},
                {"type": "text", "runs": [{"text": "plain"}]},
                {"type": "softBreak"},
                {"type": "environment", "scope": "inline", "id": "environment", "kind": "bold",
                 "children": [{
                    "type": "math", "id": "delimiter", "kind": "sized_delimiter",
                    "text": "char:(", "attributes": {"size": "big", "atomClass": "open"}
                 }]}
            ]}}
        },
        {
            "type": "align", "id": "align", "rows": [{
                "id": "row", "cells": [
                    {"schemaVersion": 3, "root": {"id": "cell-1", "content": [{
                        "type": "math", "id": "matrix", "kind": "matrix",
                        "attributes": {"style": "matrix", "columns": "c"},
                        "children": [{"id": "matrix-row", "content": [{
                            "type": "math", "id": "matrix-symbol", "kind": "symbol", "text": "z"
                        }]}]
                    }]}},
                    {"schemaVersion": 3, "root": {"id": "cell-2", "content": []}}
                ]
            }]
        }
    ]);
    envelope["requiredFeatures"] = json!([
        "caret.env.bold",
        "caret.math.align",
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.math.inline",
        "caret.math.syntax.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);

    let raw: Vec<&str> = super::math_capabilities::raw_math_capabilities(&envelope)
        .into_iter()
        .collect();
    let OpenedDocument::Editable(file) = open(envelope.to_string().as_bytes())? else {
        return Err("fully typed math carriers should open as editable".into());
    };
    let typed: Vec<&str> = file
        .required_features()
        .iter()
        .filter(|feature| feature.starts_with("caret.math."))
        .map(String::as_str)
        .collect();
    assert_eq!(raw, typed, "raw 与类型推导必须推出同一组数学能力");
    assert_eq!(
        raw,
        [
            "caret.math.align",
            "caret.math.content-flow.v2",
            "caret.math.equation",
            "caret.math.inline",
            "caret.math.syntax.v1",
        ]
    );
    Ok(())
}

#[test]
fn known_math_nodes_reject_non_string_text_before_opaque_preview()
-> Result<(), Box<dyn std::error::Error>> {
    // 已知 kind 的 `text` 类型非法时，即使旁边有未来节点也不能把整棵树转为 Opaque。
    let shape = json!({"type": "math", "id": "node", "kind": "row", "text": 42});
    let base_features = json!([
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    for retired in [false, true] {
        let mut node = shape.clone();
        if retired {
            node.as_object_mut()
                .ok_or("math node shape must be an object")?
                .insert("sourceRange".to_owned(), json!({"start": 0, "end": 1}));
        }
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type": "equation", "id": "equation",
            "mathTree": {"schemaVersion": 3, "root": {"id": "root", "content": [node]}}
        }]);
        envelope["requiredFeatures"] = base_features.clone();
        let result = open(envelope.to_string().as_bytes());
        let Err(DocumentError::InvalidDocument(reason)) = result else {
            return Err(format!(
                "non-string text must keep the legacy decode error (retired={retired}): {result:?}"
            )
            .into());
        };
        assert!(
            reason.contains("invalid known math node encoding")
                || reason.contains("invalid type: integer"),
            "unexpected error: {reason}"
        );
    }
    Ok(())
}

#[test]
fn malformed_operand_flows_are_rejected_before_preview_or_raw_scan()
-> Result<(), Box<dyn std::error::Error>> {
    // 当前 kind 已知时，操作数流无法解码属于格式错误，不能降级为 Opaque 预览。
    let shapes = [
        json!({
            "type": "math", "id": "node", "kind": "row",
            "children": [{"id": "operand", "content": [42]}]
        }),
        json!({
            "type": "math", "id": "node", "kind": "row",
            "children": [{"id": "operand", "content": [{"kind": "row"}]}]
        }),
        json!({
            "type": "math", "id": "node", "kind": "row",
            "children": [{"id": "operand", "content": [{"type": 5, "kind": "row"}]}]
        }),
    ];
    let base_features = json!([
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    for shape in shapes {
        // 即使没有退役字段，已知节点的损坏结构也必须拒绝。
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type": "equation", "id": "equation",
            "mathTree": {"schemaVersion": 3, "root": {"id": "root", "content": [shape.clone()]}}
        }]);
        envelope["requiredFeatures"] = base_features.clone();
        assert!(matches!(
            open(envelope.to_string().as_bytes()),
            Err(DocumentError::InvalidDocument(reason)) if reason.contains("invalid known math node encoding")
        ));

        // 有退役字段时，仍在加载阶段拒绝，错误不允许被只读预览掩盖。
        let mut node = shape.clone();
        node.as_object_mut()
            .ok_or("math node shape must be an object")?
            .insert("sourceRange".to_owned(), json!({"start": 0, "end": 1}));
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type": "equation", "id": "equation",
            "mathTree": {"schemaVersion": 3, "root": {"id": "root", "content": [node]}}
        }]);
        envelope["requiredFeatures"] = base_features.clone();
        assert!(
            matches!(
                open(envelope.to_string().as_bytes()),
                Err(DocumentError::InvalidDocument(_))
            ),
            "raw scan must keep rejecting retired fields on legacy-supported shapes: {shape}"
        );
    }
    Ok(())
}

#[test]
fn raw_capability_scan_keeps_its_legacy_node_boundaries() -> Result<(), Box<dyn std::error::Error>>
{
    fn equation(root_content: Value) -> Result<Value, Box<dyn std::error::Error>> {
        let mut envelope = blank_envelope()?;
        envelope["document"]["body"] = json!([{
            "type": "equation", "id": "equation",
            "mathTree": {"schemaVersion": 3, "root": {"id": "root", "content": root_content}}
        }]);
        // 故意不声明 caret.math.syntax.v1：旧能力扫描是否计入只能在缺失时报错。
        envelope["requiredFeatures"] = json!([
            "caret.math.content-flow.v2",
            "caret.math.equation",
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ]);
        Ok(envelope)
    }

    fn raw_features(envelope: &Value) -> Vec<&str> {
        super::math_capabilities::raw_math_capabilities(envelope)
            .into_iter()
            .collect()
    }

    // raw 能力扫描仍按旧规则不产生语法要求；类型验证器按首个数学项检查槽位，
    // 因 Placeholder 不是 Matrix 合法槽位，即使有未知兄弟也必须拒绝。
    let envelope = equation(json!([
        {"type": "math", "id": "matrix", "kind": "matrix",
         "attributes": {"style": "matrix", "columns": "c"},
         "children": [{"id": "cell", "content": [
             {"type": "math", "id": "placeholder", "kind": "placeholder"},
             {"type": "math", "id": "symbol", "kind": "symbol", "text": "x"}
         ]}]},
        {"type": "futureContent", "payload": {"kind": "future"}}
    ]))?;
    assert_eq!(
        raw_features(&envelope),
        ["caret.math.content-flow.v2", "caret.math.equation"]
    );
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason)) if reason.contains("invalid known math node encoding")
    ));

    // 畸形单元素操作数流在旧能力扫描中按 Row 处理：Matrix 仍可解释，因此要求语法能力。
    let envelope = equation(json!([
        {"type": "math", "id": "matrix", "kind": "matrix",
         "attributes": {"style": "matrix", "columns": "c"},
         "children": [{"id": "cell", "content": [42]}]},
        {"type": "futureContent", "payload": {"kind": "future"}}
    ]))?;
    assert_eq!(
        raw_features(&envelope),
        [
            "caret.math.content-flow.v2",
            "caret.math.equation",
            "caret.math.syntax.v1",
        ]
    );
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason)) if reason.contains("invalid known math node encoding")
    ));

    // 非字符串 text 在旧能力扫描中视为不可解释，不产生语法要求。
    let envelope = equation(json!([
        {"type": "math", "id": "fraction", "kind": "fraction", "text": 42,
         "attributes": {"style": "frac"},
         "children": [{"id": "a", "content": []}, {"id": "b", "content": []}]},
        {"type": "futureContent", "payload": {"kind": "future"}}
    ]))?;
    assert_eq!(
        raw_features(&envelope),
        ["caret.math.content-flow.v2", "caret.math.equation"]
    );
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));
    Ok(())
}

fn table_envelope_body() -> Value {
    json!({
        "type": "table",
        "id": "table-1",
        "rows": [{
            "id": "row-1",
            "cells": [
                {
                    "id": "cell-1",
                    "blocks": [{
                        "type": "paragraph",
                        "id": "paragraph-1",
                        "inlines": [{
                            "type": "text",
                            "runs": [{"text": "cell", "props": {}}]
                        }]
                    }]
                },
                {
                    "id": "cell-2",
                    "blocks": [{
                        "type": "paragraph",
                        "id": "paragraph-2",
                        "inlines": []
                    }]
                }
            ]
        }]
    })
}

#[test]
fn cdoc_preserves_distinct_empty_host_and_text_flow_shapes()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    document.body = serde_json::from_value(serde_json::json!([
        {"type": "paragraph", "id": "text", "inlines": [
            {"type": "text", "runs": [{"text": "e"}, {"text": ""}]},
            {"type": "text", "runs": [{"text": "\u{301}"}, {"text": "", "language": "ja"}]}
        ]},
        {"type": "environment", "scope": "block", "id": "empty-environment", "kind": "custom", "children": []},
        {"type": "equation", "id": "empty-flow", "mathTree": {
            "schemaVersion": crate::MATH_TREE_SCHEMA_VERSION,
            "root": {"id": "empty-root", "content": []}
        }},
        {"type": "equation", "id": "explicit-placeholder", "mathTree": {
            "schemaVersion": crate::MATH_TREE_SCHEMA_VERSION,
            "root": {"id": "placeholder-root", "content": [
                {"type": "math", "id": "placeholder", "kind": "placeholder"}
            ]}
        }},
        {"type": "align", "id": "no-rows", "rows": []},
        {"type": "align", "id": "no-cells", "rows": [{"id": "empty-row", "cells": []}]}
    ]))?;
    let file = CdocFile::new(document.clone())?;
    let OpenedDocument::Editable(reopened) = open(&file.to_bytes()?)? else {
        return Err(
            "valid empty and split host shapes must reopen without a preview downgrade".into(),
        );
    };
    assert_eq!(reopened.document(), &document);
    Ok(())
}

#[test]
fn table_capability_is_declared_and_round_trips_through_cdoc()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    let table: std::sync::Arc<Block> = serde_json::from_value(table_envelope_body())?;
    document.body = vec![
        Block::Paragraph(crate::Paragraph::empty(NodeId::generate())).into(),
        table,
    ];
    let file = CdocFile::new(document)?;
    assert!(
        file.required_features()
            .iter()
            .any(|feature| feature == "caret.table.v1")
    );
    let bytes = file.to_bytes()?;
    let opened = open(&bytes)?;
    let OpenedDocument::Editable(opened_file) = opened else {
        panic!("declared table capability must open as editable");
    };
    assert!(
        matches!(
            opened_file.document().body.as_slice(),
            [paragraph, table] if matches!(paragraph.as_ref(), Block::Paragraph(_)) && matches!(table.as_ref(), Block::Table(_))
        ),
        "table must survive the save/open round trip"
    );
    Ok(())
}

#[test]
fn missing_table_capability_falls_back_to_read_only_preview()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["document"]["body"] = json!([table_envelope_body()]);
    let opened = open(envelope.to_string().as_bytes())?;
    let OpenedDocument::SafePreview(preview) = opened else {
        panic!("undeclared table capability must fall back to safe preview");
    };
    assert!(preview.reasons.iter().any(|reason| matches!(
        reason,
        PreviewReason::MissingRequiredFeature(feature) if feature == "caret.table.v1"
    )));
    Ok(())
}

#[test]
fn table_unknown_fields_are_format_errors_not_opaque_preview()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    let mut table = table_envelope_body();
    table["vendorField"] = json!(true);
    envelope["document"]["body"] = json!([table]);
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));
    Ok(())
}

#[test]
fn known_schema_objects_reject_extra_metadata_at_every_depth()
-> Result<(), Box<dyn std::error::Error>> {
    let mut base = blank_envelope()?;
    base["document"]["body"] = json!([
        {
            "type": "paragraph", "id": "paragraph",
            "layout": {"alignment": "center"},
            "inlines": [
                {"type": "text", "runs": [{"text": "plain", "props": {}}]},
                {"type": "environment", "scope": "inline", "id": "environment",
                 "kind": "bold", "props": {}, "children": []},
                {"type": "inlineMath", "id": "inline-math", "mathTree": {
                    "schemaVersion": 3,
                    "root": {"id": "inline-flow", "content": [
                        {"type": "math", "id": "inline-node", "kind": "symbol", "text": "x"}
                    ]}
                }}
            ]
        },
        {"type": "equation", "id": "equation", "mathTree": {
            "schemaVersion": 3,
            "root": {"id": "equation-flow", "content": []}
        }},
        {"type": "align", "id": "align", "rows": [{"id": "row", "cells": [{
            "schemaVersion": 3,
            "root": {"id": "cell-flow", "content": []}
        }]}]}
        ,
        {"type": "environment", "scope": "block", "id": "section", "kind": "section",
         "children": [{"type": "paragraph", "id": "section-paragraph"}]}
    ]);
    base["document"]["globalSettings"]["theme"] = json!({
        "formatVersion": 1,
        "namedStyles": {},
        "environmentTemplates": {}
    });
    base["media"] = json!([{"id": "asset", "mediaType": "image/png", "data": "AQID"}]);
    base["requiredFeatures"] = json!([
        "caret.block.alignment.v1",
        "caret.env.bold",
        "caret.env.section",
        "caret.math.align",
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.math.inline",
        "caret.math.syntax.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size",
        "caret.theme.snapshot"
    ]);

    // 这些对象均由当前 schema 定义，只有 Opaque 载荷可保留未知字段。
    for pointer in [
        "",
        "/document",
        "/document/body/0",
        "/document/body/0/layout",
        "/document/body/0/inlines/0",
        "/document/body/0/inlines/0/runs/0",
        "/document/body/0/inlines/1",
        "/document/body/0/inlines/2/mathTree",
        "/document/body/0/inlines/2/mathTree/root",
        "/document/body/0/inlines/2/mathTree/root/content/0",
        "/document/body/1/mathTree",
        "/document/body/2",
        "/document/body/2/rows/0",
        "/document/body/2/rows/0/cells/0",
        "/document/body/3",
        "/document/globalSettings/theme",
        "/media/0",
    ] {
        let mut envelope = base.clone();
        let target = envelope
            .pointer_mut(pointer)
            .unwrap_or_else(|| panic!("missing known schema object at {pointer}"));
        target["vendorExtra"] = json!(true);
        let result = open(envelope.to_string().as_bytes());
        assert!(
            matches!(result, Err(DocumentError::InvalidDocument(_))),
            "extra metadata at {pointer} must be rejected atomically, got {result:?}"
        );
    }
    Ok(())
}

#[test]
fn malformed_known_nodes_cannot_hide_in_preview() -> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["requiredFeatures"] = json!(["caret.future.v1"]);
    for body in [
        json!({"id": "missing-type"}),
        json!({"type":"environment", "kind":"custom", "id":"missing-scope"}),
        json!({"type":"paragraph", "id":"paragraph", "inlines":[{"type":42}]}),
        json!({"type":"environment", "scope":"block", "kind":"section", "id":"section",
               "props":{"unknown":true}, "children":[]}),
    ] {
        envelope["document"]["body"] = json!([body]);
        assert!(matches!(
            open(envelope.to_string().as_bytes()),
            Err(DocumentError::InvalidDocument(_))
        ));
    }

    envelope["requiredFeatures"] = json!(["caret.math.content-flow.v2", "caret.math.equation"]);
    for invalid_content in [
        json!({"type":"softBreak", "unknown":true}),
        json!({"type":"paragraph", "id":"not-math", "inlines":[]}),
    ] {
        envelope["document"]["body"] = json!([{
            "type":"equation", "id":"equation", "mathTree":{
                "schemaVersion":3, "root":{"id":"root", "content":[
                    {"type":"futureMath", "payload":{}},
                    invalid_content
                ]}
            }
        }]);
        assert!(matches!(
            open(envelope.to_string().as_bytes()),
            Err(DocumentError::InvalidDocument(_))
        ));
    }
    Ok(())
}

#[test]
fn media_with_unknown_fields_fails_before_an_editable_document_is_created()
-> Result<(), Box<dyn std::error::Error>> {
    let mut envelope = blank_envelope()?;
    envelope["media"] = json!([{
        "id": "asset",
        "mediaType": "image/png",
        "data": "AQID",
        "futureMetadata": true,
    }]);
    assert!(matches!(
        open(envelope.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));
    assert!(serde_json::from_value::<CdocFile>(envelope).is_err());
    Ok(())
}

#[test]
fn underline_false_normalizes_away_and_non_boolean_values_are_rejected()
-> Result<(), Box<dyn std::error::Error>> {
    let mut plain = blank_envelope()?;
    plain["document"]["body"] = json!([{
        "type": "paragraph", "id": "paragraph",
        "inlines": [{"type": "text", "runs": [{"text": "plain", "props": {"underline": false}}]}]
    }]);
    let OpenedDocument::Editable(plain_file) = open(plain.to_string().as_bytes())? else {
        panic!("false underline is a known absent value and should remain editable");
    };
    let plain_saved: Value = serde_json::from_slice(&plain_file.to_bytes()?)?;
    assert!(
        plain_saved["document"]["body"][0]["inlines"][0]["runs"][0]["props"]
            .get("underline")
            .is_none()
    );

    let mut math = blank_envelope()?;
    math["document"]["body"] = json!([{
        "type": "equation", "id": "equation", "mathTree": {
            "schemaVersion": 3,
            "root": {"id": "root", "content": [{
                "type": "math", "id": "fraction", "kind": "fraction",
                "attributes": {"style": "frac"},
                "children": [
                    {"id": "numerator", "content": [{
                        "type": "text", "runs": [{"text": "x", "props": {"underline": false}}]
                    }]},
                    {"id": "denominator", "content": []}
                ]
            }]}
        }
    }]);
    math["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.math.syntax.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    let OpenedDocument::Editable(math_file) = open(math.to_string().as_bytes())? else {
        panic!("false underline in a math TextFlow should remain editable");
    };
    let math_saved: Value = serde_json::from_slice(&math_file.to_bytes()?)?;
    assert!(math_saved["document"]["body"][0]["mathTree"]["root"]["content"][0]["children"][0]["content"][0]["runs"][0]["props"]
        .get("underline")
        .is_none());

    for mut invalid in [plain, math] {
        let props = if invalid["document"]["body"][0]["type"] == "equation" {
            &mut invalid["document"]["body"][0]["mathTree"]["root"]["content"][0]["children"][0]["content"]
                [0]["runs"][0]["props"]
        } else {
            &mut invalid["document"]["body"][0]["inlines"][0]["runs"][0]["props"]
        };
        props["underline"] = json!("sometimes");
        assert!(matches!(
            open(invalid.to_string().as_bytes()),
            Err(DocumentError::InvalidDocument(_))
        ));
    }
    Ok(())
}

#[test]
fn cdoc_v1_compatibility_matrix_matches_spec() -> Result<(), Box<dyn std::error::Error>> {
    // 1. 同版本且全部已知能力与节点 -> Editable
    let base = blank_envelope()?;
    assert!(matches!(
        open(base.to_string().as_bytes())?,
        OpenedDocument::Editable(_)
    ));

    // 2. 同版本 + 未知 requiredFeatures（无未知字段） -> SafePreview
    let mut unknown_feature = base.clone();
    unknown_feature["requiredFeatures"]
        .as_array_mut()
        .ok_or("requiredFeatures should be an array")?
        .push(json!("vendor.future.capability"));
    let OpenedDocument::SafePreview(feature_preview) =
        open(unknown_feature.to_string().as_bytes())?
    else {
        panic!("unknown required feature without unknown fields must open as SafePreview");
    };
    assert!(
        feature_preview
            .reasons
            .contains(&PreviewReason::UnsupportedRequiredFeature(
                "vendor.future.capability".to_owned()
            ))
    );

    // 3. 同版本 + 已知对象未知字段（即使同时声明未知能力） -> Reject
    let mut unknown_field = unknown_feature.clone();
    unknown_field["futureOptionalField"] = json!(true);
    assert!(matches!(
        open(unknown_field.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));

    // 4. 同版本 + 未知顶层块（可隔离） -> SafePreview
    let mut unknown_block = base.clone();
    unknown_block["document"]["body"] = json!([{
        "type": "futureBlock",
        "id": "opaque-block",
        "payload": {"nested": [1, 2, 3]}
    }]);
    let OpenedDocument::SafePreview(block_preview) = open(unknown_block.to_string().as_bytes())?
    else {
        panic!("unknown top-level block should open as SafePreview");
    };
    assert!(
        block_preview
            .reasons
            .contains(&PreviewReason::UnsupportedNodeKind)
    );

    // 5. 同版本 + 已知数学宿主内含未知节点 -> SafePreview
    let mut unknown_math_node = base.clone();
    unknown_math_node["document"]["body"] = json!([{
        "type": "equation",
        "id": "eq-future",
        "mathTree": {
            "schemaVersion": 3,
            "root": {
                "id": "eq-root",
                "content": [{
                    "type": "math",
                    "id": "future-math",
                    "kind": "futureMathKind",
                    "attributes": {},
                    "children": []
                }]
            }
        }
    }]);
    unknown_math_node["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.equation",
        "caret.math.syntax.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    let OpenedDocument::SafePreview(math_preview) = open(unknown_math_node.to_string().as_bytes())?
    else {
        panic!("known math host with unknown math node kind should open as SafePreview");
    };
    assert!(
        math_preview
            .reasons
            .contains(&PreviewReason::UnsupportedNodeKind)
    );

    // 6. 未来文档版本 -> Reject (UnsupportedDocumentVersion)
    let mut future_version = base.clone();
    future_version["version"] = json!(2);
    assert!(matches!(
        open(future_version.to_string().as_bytes()),
        Err(DocumentError::UnsupportedDocumentVersion(2))
    ));

    // 7. 历史/退役数学能力或旧 MathTree 版本 -> Reject
    let mut retired_feature = base.clone();
    retired_feature["requiredFeatures"] = json!([
        "caret.math.content-flow.v1",
        "caret.paragraph.content-flow.v1",
        "caret.paragraph.layout-settings",
        "caret.text.default-font-size"
    ]);
    let retired_result = open(retired_feature.to_string().as_bytes());
    assert!(
        matches!(retired_result, Err(DocumentError::InvalidDocument(_))),
        "unexpected retired feature result: {retired_result:?}"
    );

    let mut old_math_version = unknown_math_node.clone();
    old_math_version["document"]["body"][0]["mathTree"]["schemaVersion"] = json!(2);
    assert!(matches!(
        open(old_math_version.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));

    // 8. 未知主题快照版本 -> SafePreview
    let mut future_theme = base;
    future_theme["document"]["globalSettings"]["theme"] = json!({
        "formatVersion": 99,
        "namedStyles": {},
        "environmentTemplates": {},
        "defaultInlineEnvironmentTemplates": {}
    });
    future_theme["requiredFeatures"]
        .as_array_mut()
        .ok_or("requiredFeatures should be an array")?
        .push(json!("caret.theme.snapshot"));
    let OpenedDocument::SafePreview(theme_preview) = open(future_theme.to_string().as_bytes())?
    else {
        panic!("unknown theme formatVersion should open as SafePreview");
    };
    assert!(
        theme_preview
            .reasons
            .contains(&PreviewReason::UnsupportedThemeVersion(99))
    );

    Ok(())
}

#[test]
fn duplicate_json_members_and_opaque_semantics_are_explicit()
-> Result<(), Box<dyn std::error::Error>> {
    let page_sections = serde_json::to_string(&blank_envelope()?["document"]["pageSections"])?;
    // 当前 Value 反序列化阶段对重复键采用 last-wins 合并；此处固化现状以便未来升级时显式变更。
    let duplicate_version = format!(
        r#"{{
        "format": "caret",
        "version": 99,
        "version": 1,
        "requiredFeatures": [
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ],
        "media": [],
        "document": {{"pageSections": {page_sections}, "body": [], "globalSettings": {{}}}}
    }}"#
    );
    assert!(matches!(
        open(duplicate_version.as_bytes())?,
        OpenedDocument::Editable(_)
    ));

    // Opaque 节点保留 JSON 语义值，不承诺保留原始字节（空白、键顺序、转义）。
    let opaque_raw = format!(
        r#"{{
        "format": "caret",
        "version": 1,
        "requiredFeatures": [
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size"
        ],
        "media": [],
        "document": {{
            "pageSections": {page_sections},
            "body": [{{
                "type": "futureOpaqueBlock",
                "z": "\u0041",
                "a":   1
            }}],
            "globalSettings": {{}}
        }}
    }}"#
    );
    let OpenedDocument::SafePreview(preview) = open(opaque_raw.as_bytes())? else {
        panic!("opaque block should open as SafePreview");
    };
    let expected: Value = json!({
        "type": "futureOpaqueBlock",
        "a": 1,
        "z": "A"
    });
    let serialized = serde_json::to_value(&preview.file.document.body[0])?;
    assert_eq!(serialized, expected);
    Ok(())
}
