use caret_app::document_lifecycle::DocumentLifecycleService;
use caret_app::document_recovery::{
    DocumentRecoveryCoordinator, DocumentWriteCompletion, DocumentWriteCompletionDisposition,
    DocumentWriteKind, RecoverySaveCompletion, RecoverySessionBinding,
};
use caret_app::document_session::DocumentSessionService;
use caret_app::document_storage::{DocumentStorage, DocumentStorageError};
use caret_doc::{
    Block, CdocFile, Document, DocumentError, MAX_DOCUMENT_NESTING_DEPTH, NodeId, OpaqueNode,
    OpenedDocument, Paragraph, ParagraphContent, open,
};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

const MINIMAL_FIXTURE: &str = include_str!("../fixtures/document/v1-minimal.cdoc");
static NEXT_TEST_DIRECTORY_ID: AtomicU64 = AtomicU64::new(0);

#[test]
fn current_format_fixture_opens_and_round_trips() {
    let opened = must(open(MINIMAL_FIXTURE.as_bytes()));
    let OpenedDocument::Editable(file) = opened else {
        panic!("fixture should be editable");
    };
    let reopened = must(open(&must(file.to_bytes())));
    assert_eq!(reopened, OpenedDocument::Editable(file));

    let generated = CdocFile::new(Document::blank());
    let generated = must(generated);
    let value: Value = must(serde_json::from_slice(&must(generated.to_bytes())));
    let Some(document) = value.get("document").and_then(Value::as_object) else {
        panic!("serialized file should contain a document object");
    };
    for runtime_field in ["layout", "selection", "imeComposition", "glyphRuns"] {
        assert!(!document.contains_key(runtime_field));
    }
}

#[test]
fn invalid_document_serialization_does_not_mutate_the_model() {
    let mut file = must(CdocFile::new(Document::blank()));
    file.document_mut().page_sections.clear();
    let before = file.clone();

    assert!(matches!(
        file.to_bytes(),
        Err(DocumentError::InvalidDocument(_))
    ));
    assert_eq!(file, before);
}

#[test]
fn nested_environment_tree_round_trips() {
    let mut source: Value = must(serde_json::from_str(&minimal_document(json!([{
        "type": "environment",
        "scope": "block",
        "kind": "section",
        "id": "section-1",
        "definitionId": "outline.section",
        "title": {
            "id": "title-1",
            "inlines": [{"type": "text", "runs": [{"text": "Heading", "props": {}}]}]
        },
        "children": [{
            "type": "environment",
            "scope": "block",
            "kind": "custom",
            "id": "custom-1",
            "props": {"displayName": "Example"},
            "children": [{
                "type": "paragraph",
                "id": "paragraph-1",
                "inlines": [{
                    "type": "environment",
                    "scope": "inline",
                    "kind": "bold",
                    "id": "bold-1",
                    "props": {"enabled": true},
                    "children": [{"type": "text", "runs": [{"text": "text", "props": {}}]}]
                }]
            }]
        }]
    }]))));
    source["document"]["globalSettings"]["theme"] = json!({
        "formatVersion": 1,
        "namedStyles": {},
        "environmentTemplates": {}
    });
    let opened = must(open(source.to_string().as_bytes()));
    let OpenedDocument::Editable(file) = opened else {
        panic!("known nested environments should be editable");
    };
    let reopened = must(open(&must(file.to_bytes())));
    assert_eq!(reopened, OpenedDocument::Editable(file));
}

#[test]
fn deeply_nested_editable_documents_save_and_reopen() {
    let source = minimal_document(json!([nested_custom_block(62)]));
    let OpenedDocument::Editable(file) = must(open(source.as_bytes())) else {
        panic!("62 nested custom environments should be editable");
    };
    let initial_bytes = must(file.to_bytes());
    let directory = test_dir();
    must(fs::create_dir_all(&directory));
    let path = directory.join("deep.cdoc");

    let mut session = must(DocumentSessionService::new_blank());
    let expected_session = session.session_generation();
    let expected_document = session.document_generation();
    let (candidate, snapshot) = must(DocumentSessionService::prepare_open(
        &initial_bytes,
        &path,
        expected_session + 1,
        None,
    ));
    must(session.install_prepared(candidate, snapshot, expected_session, expected_document));
    must(session.view_mut().insert_text_json(" edited".to_owned()));

    let captured = must(session.save_snapshot());
    must(DocumentStorage.save_snapshot(&path, &captured.bytes));
    let OpenedDocument::Editable(stored) = must(DocumentStorage.open_file(&path)) else {
        panic!("the saved nested document should reopen editable");
    };
    let expected = must(open(&captured.bytes));
    assert_eq!(OpenedDocument::Editable(stored.clone()), expected);
    let stored_json = must(serde_json::to_value(&stored));
    assert!(stored_json.to_string().contains(" edited"));

    must(fs::remove_dir_all(directory));
}

fn nested_custom_block(depth: usize) -> Value {
    let mut child = json!({
        "type": "paragraph",
        "id": "deep-paragraph",
        "inlines": [{"type": "text", "runs": [{"text": "leaf", "props": {}}]}]
    });
    for index in (0..depth).rev() {
        child = json!({
            "type": "environment",
            "scope": "block",
            "kind": "custom",
            "id": format!("custom-{index}"),
            "props": {"displayName": "Nested"},
            "children": [child]
        });
    }
    child
}

#[test]
fn document_nesting_boundary_round_trips_and_rejects_the_next_level() {
    let mut document = Document::blank();
    let block = nested_custom_block(MAX_DOCUMENT_NESTING_DEPTH - 1);
    document.body.push(must(serde_json::from_value(block)));
    let file = must(CdocFile::new(document));
    let bytes = must(file.to_bytes());
    let OpenedDocument::Editable(reopened) = must(open(&bytes)) else {
        panic!("the maximum valid document nesting depth should reopen editable");
    };
    assert_eq!(reopened, file);

    let mut over_limit = Document::blank();
    over_limit
        .body
        .push(must(serde_json::from_value(nested_custom_block(
            MAX_DOCUMENT_NESTING_DEPTH,
        ))));
    assert!(matches!(
        CdocFile::new(over_limit),
        Err(DocumentError::InvalidDocument(_))
    ));
}

#[test]
fn nested_opaque_payloads_obey_json_depth_budget_and_preserve_string_delimiters() {
    // envelope、document、body 数组和 opaque block 对象共 4 层；其后每层数组
    // 由夹具显式添加，因此不需要在测试中复制生产深度扫描逻辑。
    for expected_total_depth in [127, 128, 129, 512] {
        let array_depth = expected_total_depth - 4;
        let source = nested_opaque_document(array_depth);
        let OpenedDocument::SafePreview(preview) = must(open(source.as_bytes())) else {
            panic!("unknown nested payload should be retained as a read-only preview");
        };
        if expected_total_depth == 512 {
            let json = must(preview.to_json_value());
            let mut retained = &json["document"]["body"][0]["payload"];
            for _ in 0..array_depth {
                retained = &retained[0];
            }
            assert_eq!(
                retained,
                "escaped \"quote\" with []{} brackets and \\\\ slash"
            );
        }
    }

    let excessive = nested_opaque_document(513 - 4);
    assert!(matches!(
        open(excessive.as_bytes()),
        Err(DocumentError::InvalidJson(_))
    ));

    let directory = test_dir();
    must(fs::create_dir_all(&directory));
    let path = directory.join("previous.cdoc");
    must(fs::write(&path, b"previous valid contents"));
    assert!(
        DocumentStorage
            .save_snapshot(&path, excessive.as_bytes())
            .is_err()
    );
    assert_eq!(must(fs::read(&path)), b"previous valid contents");
    must(fs::remove_dir_all(directory));
}

#[test]
fn cdoc_write_depth_budget_applies_to_default_style_values() {
    let directory = test_dir();
    must(fs::create_dir_all(&directory));
    let path = directory.join("style-depth.cdoc");
    must(fs::write(&path, b"previous valid contents"));

    let mut accepted = must(CdocFile::new(Document::blank()));
    accepted
        .document_mut()
        .global_settings
        .default_styles
        .insert("paragraph".to_owned(), nested_array_value(512 - 4));
    let accepted_bytes = must(accepted.to_bytes());
    must(DocumentStorage.save_file(&path, &accepted));
    assert_eq!(must(fs::read(&path)), accepted_bytes);

    let mut rejected = must(CdocFile::new(Document::blank()));
    rejected
        .document_mut()
        .global_settings
        .default_styles
        .insert("paragraph".to_owned(), nested_array_value(513 - 4));
    assert!(matches!(
        rejected.to_bytes(),
        Err(DocumentError::Serialization(_))
    ));
    assert!(matches!(
        DocumentStorage.save_file(&path, &rejected),
        Err(DocumentStorageError::Document(
            DocumentError::Serialization(_)
        ))
    ));
    assert_eq!(must(fs::read(&path)), accepted_bytes);

    must(fs::remove_dir_all(directory));
}

fn nested_array_value(depth: usize) -> Value {
    let mut value = json!("style value");
    for _ in 0..depth {
        value = json!([value]);
    }
    value
}

fn nested_opaque_document(array_depth: usize) -> String {
    let mut payload = json!("escaped \"quote\" with []{} brackets and \\\\ slash");
    for _ in 0..array_depth {
        payload = json!([payload]);
    }
    minimal_document(json!([{
        "type": "futureBlock",
        "id": "future-depth",
        "payload": payload
    }]))
}

#[test]
fn first_line_indent_round_trips_through_cdoc_storage() {
    let source = minimal_document(json!([{
        "type": "paragraph",
        "id": "p-1",
        "layout": {"firstLineIndentChars": 2},
        "inlines": [{"type": "text", "runs": [{"text": "indented", "props": {}}]}]
    }]));
    let OpenedDocument::Editable(file) = must(open(source.as_bytes())) else {
        panic!("known first-line indent data should be editable");
    };

    let saved = must(file.to_bytes());
    let encoded: Value = must(serde_json::from_slice(&saved));
    assert_eq!(
        encoded["document"]["body"][0]["layout"]["firstLineIndentChars"],
        2
    );

    let OpenedDocument::Editable(reopened) = must(open(&saved)) else {
        panic!("saved first-line indent data should remain editable");
    };
    let reopened_value: Value = must(serde_json::from_slice(&must(reopened.to_bytes())));
    assert_eq!(
        reopened_value["document"]["body"][0]["layout"]["firstLineIndentChars"],
        2
    );
}

#[test]
fn unicode_is_preserved_without_normalization() {
    let source = minimal_document(json!([{
        "type": "paragraph",
        "id": "p-1",
        "inlines": [{"type": "text", "runs": [{"text": "e\u{0301} 👩‍👩‍👧‍👦", "props": {}}]}]
    }]));
    let opened = must(open(source.as_bytes()));
    let OpenedDocument::Editable(file) = opened else {
        panic!("document should be editable");
    };
    let saved = must(String::from_utf8(must(file.to_bytes())));
    assert!(saved.contains("e\\u0301") || saved.contains("é"));
    assert!(saved.contains("👩‍👩‍👧‍👦"));
}

#[test]
fn unknown_fields_on_known_objects_prevent_opening() {
    let mut base: Value = must(serde_json::from_str(MINIMAL_FIXTURE));
    base["media"] = json!([{
        "id": "media-1",
        "mediaType": "image/png",
        "data": "AQID"
    }]);
    assert!(matches!(
        must(open(base.to_string().as_bytes())),
        OpenedDocument::Editable(_)
    ));
    for pointer in [
        "",
        "/document",
        "/document/globalSettings",
        "/document/body/0",
        "/document/body/0/inlines/0/runs/0",
        "/document/pageSections/0",
        "/media/0",
    ] {
        let mut value = base.clone();
        value
            .pointer_mut(pointer)
            .unwrap_or_else(|| panic!("fixture must contain {pointer}"))["futureField"] =
            json!({"revision": 4});
        assert!(
            matches!(
                open(value.to_string().as_bytes()),
                Err(DocumentError::InvalidDocument(_))
            ),
            "unexpected field at {pointer} must reject the document"
        );
    }
}

#[test]
fn unknown_required_feature_opens_as_non_saveable_preview() {
    let mut value: Value = must(serde_json::from_str(MINIMAL_FIXTURE));
    value["requiredFeatures"] = json!(["caret.paragraph.content-flow.v1", "vendor.future-feature"]);
    let opened = must(open(value.to_string().as_bytes()));
    let OpenedDocument::SafePreview(preview) = opened else {
        panic!("unknown required feature must be read-only");
    };
    assert!(!preview.can_save());
    let preview_json = must(preview.to_json_value());
    assert!(
        preview_json["requiredFeatures"]
            .as_array()
            .is_some_and(|features| features.contains(&json!("vendor.future-feature")))
    );
    assert!(matches!(
        preview.reasons.as_slice(),
        [caret_doc::PreviewReason::UnsupportedRequiredFeature(feature)]
            if feature == "vendor.future-feature"
    ));

    let file: CdocFile = must(serde_json::from_value(value));
    assert!(matches!(
        file.to_bytes(),
        Err(DocumentError::ReadOnlyPreview)
    ));
    assert!(serde_json::to_vec(&file).is_err());
    let directory = test_dir();
    must(fs::create_dir_all(&directory));
    let path = directory.join("unsupported.cdoc");
    must(fs::write(&path, b"previous contents"));
    assert!(matches!(
        DocumentStorage.save_file(&path, &file),
        Err(DocumentStorageError::Document(
            DocumentError::ReadOnlyPreview
        ))
    ));
    assert_eq!(must(fs::read(&path)), b"previous contents");
    must(fs::remove_dir_all(directory));
}

#[test]
fn unsupported_theme_snapshot_version_opens_as_non_saveable_preview() {
    for version in [0, 2] {
        let mut value: Value = must(serde_json::from_str(MINIMAL_FIXTURE));
        value["document"]["globalSettings"]["theme"] = json!({
            "formatVersion": version,
            "namedStyles": {},
            "environmentTemplates": {}
        });
        let opened = must(open(value.to_string().as_bytes()));
        let OpenedDocument::SafePreview(preview) = opened else {
            panic!("unsupported theme should be read-only");
        };
        assert!(!preview.can_save());
        assert!(matches!(
            preview.reasons.as_slice(),
            [caret_doc::PreviewReason::UnsupportedThemeVersion(actual)] if *actual == version
        ));
    }
}

#[test]
fn unknown_node_kind_is_preserved_as_opaque_preview_data() {
    let source = minimal_document(json!([{
        "type": "futureBlock",
        "id": "future-1",
        "payload": {"keep": true}
    }]));
    let opened = must(open(source.as_bytes()));
    let OpenedDocument::SafePreview(preview) = opened else {
        panic!("unknown node kind must be read-only");
    };
    assert_eq!(
        must(preview.to_json_value())["document"]["body"][0]["payload"]["keep"],
        true
    );

    let file: CdocFile = must(serde_json::from_str(&source));
    assert!(matches!(
        file.to_bytes(),
        Err(DocumentError::ReadOnlyPreview)
    ));
}

#[test]
fn unknown_inline_environment_remains_at_its_original_position() {
    let source = minimal_document(json!([{
        "type": "paragraph",
        "id": "paragraph-1",
        "inlines": [
            {"type": "text", "runs": [{"text": "before", "props": {}}]},
            {
                "type": "environment",
                "scope": "inline",
                "kind": "futureInline",
                "id": "unknown-inline-1",
                "children": [{"type": "text", "runs": [{"text": "opaque", "props": {}}]}]
            },
            {"type": "text", "runs": [{"text": "after", "props": {}}]}
        ]
    }]));
    let opened = must(open(source.as_bytes()));
    let OpenedDocument::SafePreview(preview) = opened else {
        panic!("unknown inline kind must be read-only");
    };
    let value = must(preview.to_json_value());
    assert_eq!(
        value["document"]["body"][0]["inlines"][1]["id"],
        "unknown-inline-1"
    );
}

#[test]
fn unlocatable_unknown_node_boundary_is_rejected() {
    let source = minimal_document(json!(["unknown node has no typed JSON boundary"]));
    assert!(matches!(
        open(source.as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));
}

#[test]
fn newer_format_version_is_rejected() {
    let mut value: Value = must(serde_json::from_str(MINIMAL_FIXTURE));
    value["version"] = json!(2);
    assert!(matches!(
        open(value.to_string().as_bytes()),
        Err(DocumentError::UnsupportedDocumentVersion(2))
    ));
}

#[test]
fn duplicate_or_unsorted_required_features_are_rejected() {
    for features in [
        json!(["caret.theme.snapshot", "caret.env.bold"]),
        json!(["caret.env.bold", "caret.env.bold"]),
    ] {
        let mut value: Value = must(serde_json::from_str(MINIMAL_FIXTURE));
        value["requiredFeatures"] = features;
        assert!(matches!(
            open(value.to_string().as_bytes()),
            Err(DocumentError::InvalidRequiredFeatures(_))
        ));
    }
}

#[test]
fn direct_run_bold_is_rejected() {
    let source = minimal_document(json!([{
        "type": "paragraph",
        "id": "p-1",
        "inlines": [{"type": "text", "runs": [{"text": "x", "props": {"bold": true}}]}]
    }]));
    assert!(matches!(
        open(source.as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));
}

#[test]
fn duplicate_node_ids_and_multiple_page_sections_are_rejected() {
    let duplicate_id = minimal_document(json!([
        {"type": "paragraph", "id": "p-1", "inlines": []},
        {"type": "paragraph", "id": "p-1", "inlines": []}
    ]));
    assert!(matches!(
        open(duplicate_id.as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));

    let mut multiple_pages: Value = must(serde_json::from_str(MINIMAL_FIXTURE));
    multiple_pages["document"]["pageSections"] = json!([
        {"id": "page-1"},
        {"id": "page-2"}
    ]);
    assert!(matches!(
        open(multiple_pages.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));
}

#[test]
fn opaque_math_carriers_reject_known_ids_duplicated_across_document() {
    let source = |math_id: &str, with_unknown: bool| {
        let mut value: Value = must(serde_json::from_str(&minimal_document(json!([
            {"type": "paragraph", "id": "p", "inlines": []},
            {
                "type": "equation", "id": "eq", "mathTree": {
                    "schemaVersion": 3,
                    "root": {"id": "root", "content": [
                        {"type": "math", "id": math_id, "kind": "symbol", "text": "x"}
                    ]}
                }
            }
        ]))));
        value["requiredFeatures"] = json!([
            "caret.math.content-flow.v2",
            "caret.math.equation",
            "caret.paragraph.content-flow.v1"
        ]);
        if with_unknown {
            let Some(content) =
                value["document"]["body"][1]["mathTree"]["root"]["content"].as_array_mut()
            else {
                panic!("equation content should be an array");
            };
            content.push(json!({"type": "math", "id": "vendor", "kind": "future_kind"}));
        }
        value
    };

    assert!(matches!(
        open(source("unique", false).to_string().as_bytes()),
        Ok(OpenedDocument::Editable(_))
    ));
    assert!(matches!(
        open(source("p", false).to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason))
            if reason == "document.duplicate_node_id: p"
    ));
    assert!(matches!(
        open(source("p", true).to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason))
            if reason == "document.duplicate_node_id: p"
    ));

    let unique_unknown = source("unique", true);
    let OpenedDocument::SafePreview(preview) = must(open(unique_unknown.to_string().as_bytes()))
    else {
        panic!("unknown math content should remain a read-only preview");
    };
    assert_eq!(
        must(preview.to_json_value())["document"]["body"][1],
        unique_unknown["document"]["body"][1]
    );

    let mut inline_math: Value = must(serde_json::from_str(&minimal_document(json!([{
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "inlineMath", "id": "inline", "mathTree": {
                "schemaVersion": 3,
                "root": {"id": "root", "content": [
                    {"type": "math", "id": "page-1", "kind": "symbol", "text": "x"},
                    {"type": "math", "id": "vendor", "kind": "future_kind"}
                ]}
            }
        }]
    }]))));
    inline_math["requiredFeatures"] = json!([
        "caret.math.content-flow.v2",
        "caret.math.inline",
        "caret.paragraph.content-flow.v1"
    ]);
    assert!(matches!(
        open(inline_math.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason))
            if reason == "document.duplicate_node_id: page-1"
    ));

    let mut align: Value = must(serde_json::from_str(&minimal_document(json!([
        {"type": "paragraph", "id": "paragraph", "inlines": []},
        {
            "type": "align", "id": "align", "rows": [{
                "id": "paragraph", "cells": [{
                    "schemaVersion": 3,
                    "root": {"id": "root", "content": [
                        {"type": "math", "id": "known", "kind": "symbol", "text": "x"},
                        {"type": "math", "id": "vendor", "kind": "future_kind"}
                    ]}
                }]
            }]
        }
    ]))));
    align["requiredFeatures"] = json!([
        "caret.math.align",
        "caret.math.content-flow.v2",
        "caret.paragraph.content-flow.v1"
    ]);
    assert!(matches!(
        open(align.to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason))
            if reason == "document.duplicate_node_id: paragraph"
    ));

    let align_with_opaque_cell = |symbol_id: &str| {
        let mut value: Value = must(serde_json::from_str(&minimal_document(json!([
            {"type":"paragraph", "id":"outside", "inlines": []},
            {"type":"align", "id":"align", "rows":[{
                "id":"row", "cells":[{"schemaVersion":3,"root":{"id":"root","content":[
                    {"type":"math", "id":symbol_id, "kind":"symbol", "text":"x"},
                    {"type":"math", "id":"vendor", "kind":"future_kind"}
                ]}}]
            }]}
        ]))));
        value["requiredFeatures"] = json!([
            "caret.math.align",
            "caret.math.content-flow.v2",
            "caret.paragraph.content-flow.v1"
        ]);
        value
    };
    let unique_align = align_with_opaque_cell("unique-symbol");
    let OpenedDocument::SafePreview(preview) = must(open(unique_align.to_string().as_bytes()))
    else {
        panic!("unknown math in an Align cell should remain a safe preview");
    };
    assert_eq!(
        must(preview.to_json_value())["document"]["body"][1],
        unique_align["document"]["body"][1]
    );
    assert!(matches!(
        open(align_with_opaque_cell("outside").to_string().as_bytes()),
        Err(DocumentError::InvalidDocument(reason))
            if reason == "document.duplicate_node_id: outside"
    ));

    let mut document = Document::blank();
    document
        .body
        .push(Block::Opaque(OpaqueNode { raw: json!(42) }).into());
    assert!(document.validate().is_ok());

    let mut future_schema_opaque = Document::blank();
    future_schema_opaque.body.push(
        Block::Opaque(OpaqueNode {
            raw: json!({
                "type": "equation",
                "id": "page-1",
                "mathTree": {"schemaVersion": 999, "root": {"id": "page-1", "content": []}}
            }),
        })
        .into(),
    );
    assert!(future_schema_opaque.validate().is_ok());

    let mut misplaced_known_carrier = Document::blank();
    let mut paragraph = Paragraph::empty(must(NodeId::parse("paragraph")));
    paragraph.inlines.push(ParagraphContent::Opaque(OpaqueNode {
        raw: json!({
            "type": "equation",
            "id": "page-1",
            "mathTree": {"schemaVersion": 3, "root": {"id": "root", "content": []}}
        }),
    }));
    misplaced_known_carrier
        .body
        .push(Block::Paragraph(paragraph).into());
    assert!(misplaced_known_carrier.validate().is_ok());
}

#[test]
fn malformed_media_base64_is_rejected() {
    for data in ["A===", "AB==", "ABJ="] {
        let mut value: Value = must(serde_json::from_str(MINIMAL_FIXTURE));
        value["media"] = json!([{
            "id": "media-1",
            "mediaType": "image/png",
            "data": data
        }]);
        assert!(matches!(
            open(value.to_string().as_bytes()),
            Err(DocumentError::InvalidMedia(_))
        ));
    }

    for data in ["AQ==", "AQI="] {
        let mut value: Value = must(serde_json::from_str(MINIMAL_FIXTURE));
        value["media"] = json!([{
            "id": "media-1",
            "mediaType": "image/png",
            "data": data
        }]);
        assert!(matches!(
            open(value.to_string().as_bytes()),
            Ok(OpenedDocument::Editable(_))
        ));
    }
}

#[test]
fn invalid_language_tag_is_rejected_and_valid_original_case_is_retained() {
    let invalid = minimal_document_with_language("en--US");
    assert!(matches!(
        open(invalid.as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));
    let duplicate_variant = minimal_document_with_language("en-1901-1901");
    assert!(matches!(
        open(duplicate_variant.as_bytes()),
        Err(DocumentError::InvalidDocument(_))
    ));
    let valid = minimal_document_with_language("ZH-hans-cn");
    let opened = must(open(valid.as_bytes()));
    let OpenedDocument::Editable(file) = opened else {
        panic!("document should be editable");
    };
    assert_eq!(
        file.document().global_settings.default_language.as_deref(),
        Some("ZH-hans-cn")
    );
}

#[test]
fn app_storage_saves_and_reopens_document() -> Result<(), Box<dyn std::error::Error>> {
    let directory = test_dir();
    fs::create_dir_all(&directory)?;
    let path = directory.join("sample.cdoc");
    fs::write(&path, b"old document")?;
    let file = CdocFile::new(Document::blank())?;
    let storage = DocumentStorage;
    storage.save_file(&path, &file)?;
    assert_eq!(storage.open_file(&path)?, OpenedDocument::Editable(file));
    fs::remove_dir_all(directory)?;
    Ok(())
}

#[test]
fn document_session_edits_saves_and_reopens_through_public_services()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = test_dir();
    fs::create_dir_all(&directory)?;
    let path = directory.join("edited.cdoc");
    let storage = DocumentStorage;
    let mut session = DocumentSessionService::new_blank()?;

    session.view_mut().insert_text_json("Hello".to_owned())?;
    session.view_mut().split_paragraph_json()?;
    session.view_mut().paste_text_json("你好".to_owned())?;
    let edited: Value = serde_json::from_str(&session.status_json())?;
    assert_eq!(edited["fileName"], "Untitled");
    assert_eq!(edited["dirty"], true);

    let captured = session.save_snapshot()?;
    storage.save_snapshot(&path, &captured.bytes)?;
    assert_eq!(storage.read_file_bytes(&path)?, captured.bytes);
    let mut lifecycle = DocumentLifecycleService::new(captured.session_generation);
    let mut recovery_lease = None;
    let mut recovery_binding_generation = 0;
    let mut recovery_update_gate = None;
    let coordinator = DocumentRecoveryCoordinator;
    let completion = coordinator.document_write_finished(DocumentWriteCompletion {
        session: &mut session,
        lifecycle: &mut lifecycle,
        storage: None,
        binding: RecoverySessionBinding {
            lease: &mut recovery_lease,
            generation: &mut recovery_binding_generation,
            update_gate: &mut recovery_update_gate,
        },
        kind: DocumentWriteKind::Manual,
        save: RecoverySaveCompletion {
            session_generation: captured.session_generation,
            document_revision: captured.document_generation,
            history_state_id: captured.history_state_id,
        },
        path: &path,
        content_digest: &captured.content_digest,
        succeeded: true,
        now: std::time::Duration::ZERO,
    });
    assert_eq!(completion, DocumentWriteCompletionDisposition::Status);
    let stale_failure = coordinator.document_write_finished(DocumentWriteCompletion {
        session: &mut session,
        lifecycle: &mut lifecycle,
        storage: None,
        binding: RecoverySessionBinding {
            lease: &mut recovery_lease,
            generation: &mut recovery_binding_generation,
            update_gate: &mut recovery_update_gate,
        },
        kind: DocumentWriteKind::AutoSave,
        save: RecoverySaveCompletion {
            session_generation: captured.session_generation + 1,
            document_revision: captured.document_generation,
            history_state_id: captured.history_state_id,
        },
        path: Path::new("stale.cdoc"),
        content_digest: "stale",
        succeeded: false,
        now: std::time::Duration::ZERO,
    });
    assert_eq!(stale_failure, DocumentWriteCompletionDisposition::Stale);
    assert_eq!(session.path(), Some(path.as_path()));
    let saved: Value = serde_json::from_str(&session.status_json())?;
    assert_eq!(saved["fileName"], "edited.cdoc");
    assert_eq!(saved["dirty"], false);
    assert_eq!(
        saved["savedGeneration"],
        captured.document_generation.to_string()
    );

    let mut reopened = DocumentSessionService::new_blank()?;
    let expected_session = reopened.session_generation();
    let expected_document = reopened.document_generation();
    let (candidate, snapshot) = DocumentSessionService::prepare_open(
        &storage.read_file_bytes(&path)?,
        &path,
        expected_session + 1,
        None,
    )?;
    let snapshot: Value = serde_json::from_str(&reopened.install_prepared(
        candidate,
        snapshot,
        expected_session,
        expected_document,
    )?)?;
    assert_eq!(snapshot["paragraphs"][0]["text"], "Hello");
    assert_eq!(snapshot["paragraphs"][1]["text"], "你好");
    let reopened_status: Value = serde_json::from_str(&reopened.status_json())?;
    assert_eq!(reopened_status["fileName"], "edited.cdoc");
    assert_eq!(reopened_status["dirty"], false);
    fs::remove_dir_all(directory)?;
    Ok(())
}

#[test]
fn invalid_save_does_not_replace_existing_file() -> Result<(), Box<dyn std::error::Error>> {
    let directory = test_dir();
    fs::create_dir_all(&directory)?;
    let path = directory.join("sample.cdoc");
    fs::write(&path, b"previous valid bytes")?;
    let mut file = CdocFile::new(Document::blank())?;
    file.format = "not-caret".to_owned();
    assert!(matches!(
        DocumentStorage.save_file(&path, &file),
        Err(DocumentStorageError::Document(_))
    ));
    assert_eq!(fs::read(&path)?, b"previous valid bytes");
    fs::remove_dir_all(directory)?;
    Ok(())
}

fn minimal_document(body: Value) -> String {
    json!({
        "format": "caret",
        "version": 1,
        "requiredFeatures": ["caret.paragraph.content-flow.v1"],
        "media": [],
        "document": {
            "globalSettings": {},
            "body": body,
            "pageSections": [{"id": "page-1", "props": {}}]
        }
    })
    .to_string()
}

fn minimal_document_with_language(language: &str) -> String {
    let mut value: Value = must(serde_json::from_str(MINIMAL_FIXTURE));
    value["document"]["globalSettings"]["defaultLanguage"] = json!(language);
    value.to_string()
}

fn test_dir() -> std::path::PathBuf {
    let id = NEXT_TEST_DIRECTORY_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "caret-document-storage-{}-{id}",
        std::process::id()
    ))
}

fn must<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("unexpected error: {error:?}"),
    }
}

#[test]
fn table_document_round_trips_through_cdoc_storage() {
    let table: caret_doc::Block = serde_json::from_value(json!({
        "type": "table",
        "id": "table-1",
        "rows": [{
            "id": "row-1",
            "cells": [
                {"id": "cell-1", "blocks": [
                    {"type": "paragraph", "id": "cell-paragraph-1", "inlines": [
                        {"type": "text", "runs": [{"text": "cell", "props": {}}]},
                        {"type": "inlineMath", "id": "inline-1", "mathTree": {
                            "schemaVersion": caret_doc::MATH_TREE_SCHEMA_VERSION,
                            "root": {"id": "math-root", "content": []}
                        }}
                    ]},
                    {"type": "equation", "id": "equation-1", "mathTree": {
                        "schemaVersion": caret_doc::MATH_TREE_SCHEMA_VERSION,
                        "root": {"id": "equation-root", "content": []}
                    }}
                ]},
                {"id": "cell-2", "blocks": [
                    {"type": "paragraph", "id": "cell-paragraph-2", "inlines": []}
                ]}
            ]
        }]
    }))
    .unwrap_or_else(|error| panic!("table fixture must parse: {error}"));
    let mut document = Document::blank();
    document.body.push(table.into());
    let file = must(CdocFile::new(document));
    let bytes = must(file.to_bytes());
    let reopened = must(open(&bytes));
    let OpenedDocument::Editable(reopened) = reopened else {
        panic!("table document with declared capability must reopen editable");
    };
    assert_eq!(reopened.document(), file.document());
    let Some(caret_doc::Block::Table(table)) = reopened.document().body.last().map(AsRef::as_ref)
    else {
        panic!("table block must survive the round trip");
    };
    assert_eq!(table.rows[0].cells.len(), 2);
    assert_eq!(table.rows[0].cells[0].blocks.len(), 2);
}
