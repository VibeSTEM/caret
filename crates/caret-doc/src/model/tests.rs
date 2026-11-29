//! 验证文档模型、结构约束和默认值。

use super::math::math_node_attributes_supported;
use super::{
    Align, Block, Document, DocumentFontTarget, DocumentSettings, Equation, InlineEnvironment,
    InlineEnvironmentKind, MATH_ACCENTS, MATH_ATOM_CLASSES, MATH_DELIMITER_SIZES,
    MATH_DELIMITER_VALUES, MATH_MATRIX_STYLES, MATH_TREE_SCHEMA_VERSION, MAX_MATH_TREE_DEPTH,
    MAX_MATH_TREE_PAYLOAD_BYTES, MathAlignRow, MathAtomClass, MathContent, MathDelimiterSize,
    MathFlow, MathNode, MathNodeKind, MathTree, NodeId, OpaqueNode, ParagraphLineSpacing, Run,
    TextFlow, is_valid_language_tag,
};
use std::collections::BTreeMap;

#[test]
fn math_node_kinds_share_optional_placeholder_operand_slots() {
    assert_eq!(MathNodeKind::Radical.optional_placeholder_operands(), &[0]);
    assert_eq!(MathNodeKind::Limit.optional_placeholder_operands(), &[0]);
    assert_eq!(MathNodeKind::Sum.optional_placeholder_operands(), &[0, 1]);
    assert_eq!(
        MathNodeKind::Product.optional_placeholder_operands(),
        &[0, 1]
    );
    assert_eq!(
        MathNodeKind::Integral.optional_placeholder_operands(),
        &[0, 1]
    );
    assert_eq!(
        MathNodeKind::OverUnder.optional_placeholder_operands(),
        &[1, 2]
    );
    assert!(
        MathNodeKind::Fraction
            .optional_placeholder_operands()
            .is_empty()
    );
}

#[test]
fn shared_math_format_values_are_the_values_accepted_by_document_validation() {
    for class in MATH_ATOM_CLASSES {
        assert_eq!(MathAtomClass::parse(class.as_str()), Some(*class));
        let attributes = BTreeMap::from([("atomClass".to_owned(), class.as_str().to_owned())]);
        assert!(math_node_attributes_supported(
            MathNodeKind::Symbol,
            Some("x"),
            &attributes
        ));
    }

    for accent in MATH_ACCENTS {
        let attributes = BTreeMap::from([("accent".to_owned(), accent.value.to_owned())]);
        assert!(math_node_attributes_supported(
            MathNodeKind::Accent,
            None,
            &attributes
        ));
    }

    for style in MATH_MATRIX_STYLES {
        let attributes = BTreeMap::from([
            ("style".to_owned(), style.name.to_owned()),
            ("columns".to_owned(), String::new()),
        ]);
        assert!(math_node_attributes_supported(
            MathNodeKind::Matrix,
            None,
            &attributes
        ));
    }

    for delimiter in MATH_DELIMITER_VALUES {
        assert!(super::is_valid_math_delimiter(delimiter));
        let attributes = BTreeMap::from([
            ("size".to_owned(), "big".to_owned()),
            ("atomClass".to_owned(), "ord".to_owned()),
        ]);
        assert!(math_node_attributes_supported(
            MathNodeKind::SizedDelimiter,
            Some(delimiter),
            &attributes
        ));
    }

    for size in MATH_DELIMITER_SIZES {
        assert_eq!(MathDelimiterSize::parse(size.name), Some(size));
    }
    assert!(MathDelimiterSize::parse("Biggg").is_none());
}

#[test]
fn document_validation_rejects_empty_font_names_and_malformed_script_keys() {
    let mut document = Document::blank();
    document.global_settings = DocumentSettings {
        default_font_family: Some("  ".to_owned()),
        ..DocumentSettings::default()
    };
    assert!(document.validate().is_err());

    document.global_settings = DocumentSettings {
        script_font_families: BTreeMap::from([("Cyrillic".to_owned(), "Font".to_owned())]),
        ..DocumentSettings::default()
    };
    assert!(document.validate().is_err());

    document.global_settings = DocumentSettings {
        script_font_families: BTreeMap::from([
            ("Cyrl".to_owned(), "Font A".to_owned()),
            ("cyrl".to_owned(), "Font B".to_owned()),
        ]),
        ..DocumentSettings::default()
    };
    assert!(document.validate().is_err());
}

#[test]
fn document_validation_retains_well_formed_unknown_script_keys() {
    let mut document = Document::blank();
    document.global_settings = DocumentSettings {
        script_font_families: BTreeMap::from([("Qaaa".to_owned(), "Future Font".to_owned())]),
        ..DocumentSettings::default()
    };

    assert!(document.validate().is_ok());
}

#[test]
fn font_targets_match_case_insensitively_and_updates_canonicalize_keys() {
    let mut settings = DocumentSettings {
        script_font_families: BTreeMap::from([("cyrl".to_owned(), "Old Font".to_owned())]),
        language_script_font_families: BTreeMap::from([(
            "cYRL".to_owned(),
            BTreeMap::from([("SR-latn-rs".to_owned(), "Serbian Font".to_owned())]),
        )]),
        ..DocumentSettings::default()
    };

    assert_eq!(
        settings.font_family(&DocumentFontTarget::Script("Cyrl".to_owned())),
        Some("Old Font")
    );
    assert_eq!(
        settings.font_family(&DocumentFontTarget::ScriptLanguage {
            script: "CYRL".to_owned(),
            language: "sr-Latn-RS".to_owned(),
        }),
        Some("Serbian Font")
    );

    assert!(
        settings
            .set_font_family(
                &DocumentFontTarget::Script("CYRL".to_owned()),
                Some("New Font".to_owned()),
            )
            .is_ok()
    );
    assert!(
        settings
            .set_font_family(
                &DocumentFontTarget::ScriptLanguage {
                    script: "cyrl".to_owned(),
                    language: "SR-latn-RS".to_owned(),
                },
                Some("Updated Serbian Font".to_owned()),
            )
            .is_ok()
    );

    assert_eq!(settings.script_font_families.len(), 1);
    assert!(settings.script_font_families.contains_key("Cyrl"));
    assert_eq!(settings.language_script_font_families.len(), 1);
    assert!(settings.language_script_font_families.contains_key("Cyrl"));
    assert_eq!(
        settings.language_script_font_families["Cyrl"]
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["sr-latn-rs"]
    );
    assert!(
        Document {
            global_settings: settings,
            ..Document::blank()
        }
        .validate()
        .is_ok()
    );
}

#[test]
fn font_target_language_validation_matches_document_language_validation() {
    assert!(is_valid_language_tag("en-US"));
    assert!(is_valid_language_tag("x-private"));
    assert!(is_valid_language_tag("i-klingon"));
    assert!(!is_valid_language_tag("en-a"));

    let mut settings = DocumentSettings::default();
    let before = settings.clone();
    let result = settings.set_font_family(
        &DocumentFontTarget::ScriptLanguage {
            script: "Latn".to_owned(),
            language: "en-a".to_owned(),
        },
        Some("Example Font".to_owned()),
    );
    assert!(result.is_err());
    assert_eq!(settings, before);
}

#[test]
fn legacy_latin_script_mapping_remains_the_effective_latin_target() {
    let mut settings = DocumentSettings {
        default_font_family: Some("Document Default".to_owned()),
        script_font_families: BTreeMap::from([("Latn".to_owned(), "Legacy Latin".to_owned())]),
        ..DocumentSettings::default()
    };
    let target = DocumentFontTarget::Script("Latn".to_owned());

    assert_eq!(settings.font_family(&target), Some("Legacy Latin"));
    assert!(
        settings
            .set_font_family(&target, Some("Updated Latin".to_owned()))
            .is_ok()
    );
    assert_eq!(settings.font_family(&target), Some("Updated Latin"));
    assert!(!settings.script_font_families.contains_key("Latn"));
    assert_eq!(
        settings.default_font_family.as_deref(),
        Some("Updated Latin")
    );
    assert!(settings.set_font_family(&target, None).is_ok());
    assert_eq!(settings.font_family(&target), None);
}

#[test]
fn missing_global_text_and_paragraph_settings_use_bundled_defaults()
-> Result<(), Box<dyn std::error::Error>> {
    let settings: DocumentSettings = serde_json::from_str("{}")?;
    let default = super::ParagraphLayoutStyle::default();

    assert_eq!(settings.paragraph_layout, default);
    assert_eq!(settings.default_font_size_centipoints, 1200);
    assert_eq!(
        settings.default_math_font_family.as_deref(),
        Some(super::DEFAULT_FONT_FAMILY)
    );
    assert_eq!(settings.paragraph_layout.space_before_centipoints, 0);
    assert_eq!(settings.paragraph_layout.space_after_centipoints, 800);
    assert!(settings.paragraph_layout.widow_orphan_control);
    assert_eq!(
        settings.default_code_font_family,
        super::DEFAULT_FONT_FAMILY
    );
    Ok(())
}

#[test]
fn font_role_default_markers_are_valid_and_empty_family_is_rejected() {
    let mut document = Document::blank();
    assert_eq!(
        document.global_settings.default_code_font_family,
        super::DEFAULT_FONT_FAMILY
    );
    assert!(document.validate().is_ok());

    document.global_settings.default_code_font_family = "Noto Sans Mono".to_owned();
    assert!(document.validate().is_ok());
    assert!(
        document
            .required_features()
            .iter()
            .any(|feature| feature == "caret.font.family-preferences")
    );

    document.global_settings.default_code_font_family = "  ".to_owned();
    assert!(matches!(
        document.validate(),
        Err(super::ModelError::InvalidDocument(reason))
            if reason.contains("defaultCodeFontFamily")
    ));
}

#[test]
fn documents_declare_paragraph_layout_semantics() {
    let document = Document::blank();
    assert!(
        document
            .required_features()
            .iter()
            .any(|feature| feature == "caret.paragraph.layout-settings")
    );
    assert!(
        document
            .required_features()
            .iter()
            .any(|feature| feature == "caret.text.default-font-size")
    );
}

#[test]
fn block_alignment_has_stable_wire_names_and_requires_the_feature()
-> Result<(), Box<dyn std::error::Error>> {
    use super::{
        BlockAlignment, BlockEnvironment, BlockEnvironmentKind, Paragraph,
        ParagraphLayoutOverrides, Table, TableAlignmentAxis, TableAlignmentRange, TableCell,
        TableRow,
    };

    let mut document = Document::blank();
    let Block::Paragraph(mut paragraph) = document.body.remove(0) else {
        unreachable!();
    };
    paragraph.layout = Some(ParagraphLayoutOverrides {
        alignment: Some(BlockAlignment::Left),
        ..ParagraphLayoutOverrides::default()
    });
    document.body = vec![Block::Environment(BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Section,
        definition_id: None,
        props: BTreeMap::new(),
        alignment: Some(BlockAlignment::Center),
        title: None,
        children: vec![Block::Table(Table {
            id: NodeId::generate(),
            alignment_ranges: vec![TableAlignmentRange {
                axis: TableAlignmentAxis::Column,
                start: 0,
                end: 1,
                alignment: BlockAlignment::Center,
            }],
            rows: vec![TableRow {
                id: NodeId::generate(),
                cells: vec![TableCell {
                    id: NodeId::generate(),
                    alignment: Some(BlockAlignment::Right),
                    blocks: vec![Block::Paragraph(Paragraph::empty(NodeId::generate()))],
                }],
            }],
        })],
        extra: BTreeMap::new(),
    })];
    // 段落对齐放在表格单元格中，确保所有受支持的对齐归属都经过检查。
    let Block::Environment(environment) = &mut document.body[0] else {
        unreachable!();
    };
    let Block::Table(table) = &mut environment.children[0] else {
        unreachable!();
    };
    table.rows[0].cells[0].blocks[0] = Block::Paragraph(paragraph);
    let features = document.required_features();
    assert!(
        features
            .iter()
            .any(|feature| feature == "caret.block.alignment.v1")
    );

    let encoded = serde_json::to_value(&document)?;
    assert_eq!(encoded["body"][0]["alignment"], "center");
    assert_eq!(
        encoded["body"][0]["children"][0]["alignmentRanges"],
        serde_json::json!([{
            "axis": "column", "start": 0, "end": 1, "alignment": "center"
        }])
    );
    assert_eq!(
        encoded["body"][0]["children"][0]["rows"][0]["cells"][0]["alignment"],
        "right"
    );
    assert_eq!(
        encoded["body"][0]["children"][0]["rows"][0]["cells"][0]["blocks"][0]["layout"]["alignment"],
        "left"
    );

    let decoded: Document = serde_json::from_value(encoded.clone())?;
    assert_eq!(decoded, document);
    assert!(serde_json::from_value::<BlockAlignment>(serde_json::json!("alignmentPoints")).is_ok());
    assert!(
        serde_json::from_value::<BlockAlignment>(serde_json::json!("alignmentpoints")).is_err()
    );
    assert_eq!(
        serde_json::from_value::<Document>(encoded.clone())?,
        document
    );
    assert!(
        document
            .required_features()
            .iter()
            .any(|feature| feature == "caret.block.alignment.v1")
    );

    // Missing alignment stays absent on write, preserving the legacy wire shape.
    let legacy: Block = serde_json::from_value(serde_json::json!({
        "type": "environment", "scope": "block", "id": "legacy-env",
        "kind": "section", "children": []
    }))?;
    let legacy_wire = serde_json::to_value(legacy)?;
    assert!(legacy_wire.get("alignment").is_none());
    Ok(())
}

#[test]
fn alignment_points_is_rejected_on_adjustable_non_align_owners() {
    use super::{
        BlockAlignment, BlockEnvironment, BlockEnvironmentKind, ParagraphLayoutOverrides, Table,
        TableAlignmentAxis, TableAlignmentRange, TableCell, TableRow,
    };
    let mut document = Document::blank();
    let Block::Paragraph(paragraph) = document.body.remove(0) else {
        unreachable!();
    };
    for block in [
        Block::Paragraph(super::Paragraph {
            layout: Some(ParagraphLayoutOverrides {
                alignment: Some(BlockAlignment::AlignmentPoints),
                ..ParagraphLayoutOverrides::default()
            }),
            ..paragraph.clone()
        }),
        Block::Environment(BlockEnvironment {
            id: NodeId::generate(),
            kind: BlockEnvironmentKind::Section,
            definition_id: None,
            props: BTreeMap::new(),
            alignment: Some(BlockAlignment::AlignmentPoints),
            title: None,
            children: vec![Block::Paragraph(paragraph.clone())],
            extra: BTreeMap::new(),
        }),
        Block::Table(Table {
            id: NodeId::generate(),
            alignment_ranges: vec![TableAlignmentRange {
                axis: TableAlignmentAxis::Row,
                start: 0,
                end: 1,
                alignment: BlockAlignment::AlignmentPoints,
            }],
            rows: vec![TableRow {
                id: NodeId::generate(),
                cells: vec![TableCell {
                    id: NodeId::generate(),
                    alignment: Some(BlockAlignment::AlignmentPoints),
                    blocks: vec![Block::Paragraph(paragraph.clone())],
                }],
            }],
        }),
    ] {
        document.body = vec![block];
        assert!(document.validate().is_err());
    }

    document.body = vec![Block::Environment(BlockEnvironment {
        id: NodeId::generate(),
        kind: BlockEnvironmentKind::Alignment,
        definition_id: None,
        props: BTreeMap::new(),
        alignment: Some(BlockAlignment::AlignmentPoints),
        title: None,
        children: vec![Block::Paragraph(paragraph)],
        extra: BTreeMap::new(),
    })];
    assert!(document.validate().is_ok());
    assert!(
        document
            .required_features()
            .iter()
            .any(|feature| feature == "caret.block.alignment.v1")
    );
}

#[test]
fn table_alignment_ranges_are_compact_validated_and_backward_compatible()
-> Result<(), Box<dyn std::error::Error>> {
    use super::{
        Block, BlockAlignment, Paragraph, Table, TableAlignmentAxis, TableAlignmentRange,
        TableCell, TableRow,
    };

    let table = Table {
        id: NodeId::generate(),
        alignment_ranges: Vec::new(),
        rows: (0..2)
            .map(|_| TableRow {
                id: NodeId::generate(),
                cells: (0..2)
                    .map(|_| TableCell {
                        id: NodeId::generate(),
                        alignment: None,
                        blocks: vec![Block::Paragraph(Paragraph::empty(NodeId::generate()))],
                    })
                    .collect(),
            })
            .collect(),
    };
    let crossing_ranges = [
        TableAlignmentRange {
            axis: TableAlignmentAxis::Row,
            start: 0,
            end: 1,
            alignment: BlockAlignment::Center,
        },
        TableAlignmentRange {
            axis: TableAlignmentAxis::Row,
            start: 1,
            end: 2,
            alignment: BlockAlignment::Right,
        },
        TableAlignmentRange {
            axis: TableAlignmentAxis::Column,
            start: 0,
            end: 2,
            alignment: BlockAlignment::Left,
        },
    ];
    table.validate_alignment_ranges(&crossing_ranges)?;
    assert!(
        table
            .validate_alignment_ranges(&[
                crossing_ranges[0],
                TableAlignmentRange {
                    axis: TableAlignmentAxis::Row,
                    start: 0,
                    end: 2,
                    alignment: BlockAlignment::Right,
                },
            ])
            .is_err()
    );
    assert!(
        table
            .validate_alignment_ranges(&[TableAlignmentRange {
                axis: TableAlignmentAxis::Column,
                start: 1,
                end: 3,
                alignment: BlockAlignment::Right,
            }])
            .is_err()
    );

    let mut document = Document::blank();
    document.body = vec![Block::Table(table.clone())];
    let old_shape = serde_json::to_value(&document)?;
    let old_table = &old_shape["body"][0];
    assert!(old_table.get("alignmentRanges").is_none());
    assert_eq!(serde_json::from_value::<Document>(old_shape)?, document);

    let mut ranged_table = table.clone();
    ranged_table.alignment_ranges = crossing_ranges.to_vec();
    document.body = vec![Block::Table(ranged_table)];
    assert!(
        document
            .required_features()
            .iter()
            .any(|feature| feature == "caret.block.alignment.v1")
    );
    let wire = serde_json::to_value(&document)?;
    assert_eq!(
        wire["body"][0]["alignmentRanges"].as_array().map(Vec::len),
        Some(3)
    );
    assert_eq!(serde_json::from_value::<Document>(wire.clone())?, document);

    let mut unknown = wire;
    unknown["body"][0]["alignmentRanges"][0]["surprise"] = serde_json::json!(true);
    assert!(serde_json::from_value::<Document>(unknown).is_err());
    Ok(())
}

#[test]
fn alignment_block_and_inline_alignment_use_layout_metadata()
-> Result<(), Box<dyn std::error::Error>> {
    use super::{BlockAlignment, BlockEnvironmentKind, ParagraphContent};

    let document_with_body = |body| -> Result<Document, serde_json::Error> {
        let mut document = Document::blank();
        document.body = serde_json::from_value(body)?;
        Ok(document)
    };

    let block_document = document_with_body(serde_json::json!([{
        "type": "environment", "scope": "block", "kind": "alignment",
        "id": "alignment-block", "alignment": "center",
        "children": [{"type": "paragraph", "id": "block-paragraph", "inlines": []}]
    }]))?;
    block_document.validate()?;
    let Block::Environment(block) = &block_document.body[0] else {
        panic!("Alignment must decode as a block environment");
    };
    assert_eq!(block.kind, BlockEnvironmentKind::Alignment);
    assert_eq!(
        serde_json::to_value(&block_document.body)?[0]["kind"],
        "alignment"
    );
    assert!(
        block_document
            .required_features()
            .iter()
            .any(|feature| feature == "caret.block.alignment.v1")
    );

    let inline_document = document_with_body(serde_json::json!([{
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "environment", "scope": "inline", "kind": "alignment",
            "id": "alignment-span", "props": {"alignment": "right"},
            "children": [{"type": "text", "runs": [{"text": "right aligned"}]}]
        }]
    }]))?;
    inline_document.validate()?;
    let Block::Paragraph(paragraph) = &inline_document.body[0] else {
        panic!("expected paragraph containing an inline Alignment");
    };
    let ParagraphContent::Environment(environment) = &paragraph.inlines[0] else {
        panic!("expected inline Alignment environment");
    };
    assert_eq!(environment.alignment(), Some(BlockAlignment::Right));
    assert_eq!(
        environment.kind.required_feature(),
        "caret.block.alignment.v1"
    );
    assert!(
        inline_document
            .required_features()
            .iter()
            .any(|feature| feature == "caret.block.alignment.v1")
    );
    assert!(
        !inline_document
            .required_features()
            .iter()
            .any(|feature| feature == "caret.env.inline-text-templates.v1")
    );

    for malformed in [
        serde_json::json!({"alignment": "invalid"}),
        serde_json::json!({"alignment": "alignmentPoints"}),
        serde_json::json!({"alignment": {"left": null}}),
        serde_json::json!({"alignment": "left", "fontFamily": "serif"}),
    ] {
        let invalid = serde_json::json!([{"type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "environment", "scope": "inline", "kind": "alignment",
            "id": "alignment-span", "props": malformed,
            "children": [{"type": "text", "runs": [{"text": "text"}]}]
        }]}]);
        assert!(document_with_body(invalid).is_ok_and(|document| { document.validate().is_err() }));
    }

    let mut nested = serde_json::to_value(&inline_document.body)?;
    nested[0]["inlines"][0]["children"] = serde_json::json!([{
        "type": "environment", "scope": "inline", "kind": "alignment",
        "id": "nested-alignment", "props": {"alignment": "center"},
        "children": [{"type": "text", "runs": [{"text": "nested"}]}]
    }]);
    assert!(document_with_body(nested).is_ok_and(|document| document.validate().is_err()));

    let math_alignment = serde_json::json!([{"type": "paragraph", "id": "paragraph", "inlines": [{
        "type": "inlineMath", "id": "inline-math", "mathTree": {
            "schemaVersion": MATH_TREE_SCHEMA_VERSION,
            "root": {"id": "root", "content": [{
                "type": "environment", "scope": "inline", "kind": "alignment",
                "id": "math-alignment", "props": {"alignment": "center"},
                "children": [{"type": "text", "runs": [{"text": "math"}]}]
            }]}
        }
    }]}]);
    assert!(document_with_body(math_alignment).is_err());

    Ok(())
}

#[test]
fn math_content_flow_declares_its_required_feature() -> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    document.body = serde_json::from_value(serde_json::json!([{
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "inlineMath", "id": "inline", "mathTree": {
                "schemaVersion": MATH_TREE_SCHEMA_VERSION,
                "root": {"id": "root", "content": [{
                    "type": "math", "id": "fraction", "kind": "fraction",
                    "attributes": {"style": "frac"},
                    "children": [
                        {"id": "numerator", "content": [{
                            "type": "text", "runs": [{"text": "x"}]
                        }]},
                        {"id": "denominator", "content": []}
                    ]
                }]}
            }
        }]
    }]))?;
    document.validate()?;

    assert!(
        document
            .required_features()
            .iter()
            .any(|feature| feature == "caret.math.content-flow.v2")
    );
    Ok(())
}

#[test]
fn inline_math_root_text_flow_must_be_promoted_to_paragraph()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    document.body = serde_json::from_value(serde_json::json!([{
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "inlineMath", "id": "inline", "mathTree": {
                "schemaVersion": MATH_TREE_SCHEMA_VERSION,
                "root": {"id": "root", "content": [{
                    "type": "text", "runs": [{"text": "x"}]
                }]}
            }
        }]
    }]))?;
    assert!(matches!(
        document.validate(),
        Err(super::ModelError::InvalidDocument(message))
            if message.contains("promoted to Paragraph")
    ));

    document.body = serde_json::from_value(serde_json::json!([{
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "inlineMath", "id": "inline", "mathTree": {
                "schemaVersion": MATH_TREE_SCHEMA_VERSION,
                "root": {"id": "root", "content": [{
                    "type": "math", "id": "transparent-row", "kind": "row",
                    "children": [{"id": "row-flow", "content": [{
                        "type": "text", "runs": [{"text": "x"}]
                    }]}]
                }]}
            }
        }]
    }]))?;
    assert!(matches!(
        document.validate(),
        Err(super::ModelError::InvalidDocument(message))
            if message.contains("promoted to Paragraph")
    ));

    document.body = serde_json::from_value(serde_json::json!([{
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "inlineMath", "id": "inline", "mathTree": {
                "schemaVersion": MATH_TREE_SCHEMA_VERSION,
                "root": {"id": "root", "content": [{
                    "type": "environment", "scope": "inline", "id": "bold",
                    "kind": "bold", "children": [{
                        "type": "text", "runs": [{"text": "x"}]
                    }]
                }]}
            }
        }]
    }]))?;
    assert!(matches!(
        document.validate(),
        Err(super::ModelError::InvalidDocument(message))
            if message.contains("promoted to Paragraph")
    ));

    document.body = serde_json::from_value(serde_json::json!([{
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "inlineMath", "id": "inline", "mathTree": {
                "schemaVersion": MATH_TREE_SCHEMA_VERSION,
                "root": {"id": "root", "content": [{
                    "type": "math", "id": "fraction", "kind": "fraction",
                    "attributes": {"style": "frac"},
                    "children": [{
                        "id": "numerator", "content": [{
                            "type": "text", "runs": [{"text": "x"}]
                        }]
                    }, {"id": "denominator", "content": []}]
                }]}
            }
        }]
    }]))?;
    assert!(document.validate().is_ok());
    Ok(())
}

#[test]
fn known_node_types_in_wrong_content_containers_are_rejected() {
    assert!(
        serde_json::from_value::<Block>(serde_json::json!({
            "type": "softBreak"
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<super::ParagraphContent>(serde_json::json!({
            "type": "paragraph", "id": "paragraph", "inlines": []
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<super::MathContent>(serde_json::json!({
            "type": "equation", "id": "equation", "mathTree": {
                "schemaVersion": MATH_TREE_SCHEMA_VERSION,
                "root": {"id": "root", "content": []}
            }
        }))
        .is_err()
    );

    let unknown = serde_json::from_value::<super::ParagraphContent>(serde_json::json!({
        "type": "vendorFutureNode", "payload": {"opaque": true}
    }))
    .unwrap_or_else(|error| panic!("unknown node type should remain opaque: {error}"));
    assert!(matches!(unknown, super::ParagraphContent::Opaque(_)));

    assert!(
        serde_json::from_value::<Block>(serde_json::json!({
            "type": "environment", "scope": "inline", "kind": "bold",
            "id": "wrong-scope", "children": []
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<super::ParagraphContent>(serde_json::json!({
            "type": "environment", "scope": "block", "kind": "section",
            "id": "wrong-scope", "children": []
        }))
        .is_err()
    );
    let scoped_unknown = serde_json::from_value::<super::ParagraphContent>(serde_json::json!({
        "type": "environment", "scope": "inline", "kind": "custom",
        "id": "scoped-unknown", "children": []
    }))
    .unwrap_or_else(|error| panic!("unknown inline kind should remain opaque: {error}"));
    assert!(matches!(scoped_unknown, super::ParagraphContent::Opaque(_)));
}

#[test]
fn opaque_inline_math_still_checks_transparent_root_text_flows() {
    let inline = |root_content| {
        serde_json::json!({
            "type": "inlineMath", "id": "inline", "mathTree": {
                "schemaVersion": MATH_TREE_SCHEMA_VERSION,
                "root": {"id": "root", "content": root_content}
            }
        })
    };
    let text = serde_json::json!({"type": "text", "runs": [{"text": "x"}]});
    let future = serde_json::json!({"type": "futureNode", "payload": {"opaque": true}});
    let cases = [
        vec![text.clone(), future.clone()],
        vec![serde_json::json!({
            "type": "math", "id": "row", "kind": "row",
            "children": [{"id": "row-flow", "content": [text.clone(), future.clone()]}]
        })],
        vec![serde_json::json!({
            "type": "environment", "scope": "inline", "kind": "bold", "id": "bold",
            "children": [text.clone(), future.clone()]
        })],
    ];
    for root_content in cases {
        assert!(serde_json::from_value::<super::ParagraphContent>(inline(root_content)).is_err());
    }

    // 已知透明根中的未知子树仍保留为不透明内容。
    let opaque =
        serde_json::from_value::<super::ParagraphContent>(inline(vec![serde_json::json!({
            "type": "math", "id": "row", "kind": "row",
            "children": [{"id": "row-flow", "content": [future]}]
        })]))
        .unwrap_or_else(|error| panic!("unknown root descendant should remain opaque: {error}"));
    assert!(matches!(opaque, super::ParagraphContent::Opaque(_)));

    let opaque = serde_json::from_value::<super::ParagraphContent>(inline(vec![
        serde_json::json!({"type": "math", "id": "empty-row", "kind": "row"}),
        future.clone(),
    ]))
    .unwrap_or_else(|error| panic!("empty transparent Row should remain valid: {error}"));
    assert!(matches!(opaque, super::ParagraphContent::Opaque(_)));

    let opaque =
        serde_json::from_value::<super::ParagraphContent>(inline(vec![serde_json::json!({
            "type": "environment", "scope": "inline", "kind": "bold", "id": "bold",
            "children": [future]
        })]))
        .unwrap_or_else(|error| {
            panic!("unknown environment descendant should remain opaque: {error}")
        });
    assert!(matches!(opaque, super::ParagraphContent::Opaque(_)));
}

#[test]
fn custom_default_font_size_declares_its_required_capability() {
    let mut document = Document::blank();
    document.global_settings.default_font_size_centipoints = 1450;
    assert!(
        document
            .required_features()
            .iter()
            .any(|feature| feature == "caret.text.default-font-size")
    );
}

#[test]
fn invalid_paragraph_line_spacing_is_rejected() {
    let mut document = Document::blank();
    document.global_settings.paragraph_layout.line_spacing =
        super::ParagraphLineSpacing::Multiple {
            percent: 0,
            extra: BTreeMap::new(),
        };
    assert!(document.validate().is_err());

    let mut document = Document::blank();
    if let Some(super::Block::Paragraph(paragraph)) = document.body.first_mut() {
        paragraph.layout = Some(super::ParagraphLayoutOverrides {
            line_spacing: Some(super::ParagraphLineSpacing::Exactly {
                centipoints: 0,
                extra: BTreeMap::new(),
            }),
            ..super::ParagraphLayoutOverrides::default()
        });
    }
    assert!(document.validate().is_err());
}

#[test]
fn paragraph_layout_rejects_unknown_optional_fields() -> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    if let Some(Block::Paragraph(paragraph)) = document.body.first_mut() {
        paragraph.layout = Some(super::ParagraphLayoutOverrides::default());
    }
    let encoded = serde_json::to_value(document)?;
    for (pointer, key, value) in [
        (
            "/globalSettings/paragraphLayout",
            "futureProfileValue",
            serde_json::json!({"enabled": true}),
        ),
        (
            "/globalSettings/paragraphLayout/lineSpacing",
            "futureLineSpacingValue",
            serde_json::json!("kept"),
        ),
        (
            "/body/0/layout",
            "futureParagraphValue",
            serde_json::json!(42),
        ),
    ] {
        let mut invalid = encoded.clone();
        invalid
            .pointer_mut(pointer)
            .unwrap_or_else(|| panic!("missing layout object at {pointer}"))[key] = value;
        assert!(
            serde_json::from_value::<Document>(invalid).is_err(),
            "unknown layout field {key} at {pointer} must be rejected"
        );
    }
    Ok(())
}

#[test]
fn line_spacing_fields_serialize_as_camel_case() -> Result<(), Box<dyn std::error::Error>> {
    let encoded = serde_json::to_value(super::ParagraphLineSpacing::AtLeast {
        min_centipoints: 1200,
        extra: BTreeMap::new(),
    })?;

    assert_eq!(encoded["kind"], "atLeast");
    assert_eq!(encoded["minCentipoints"], 1200);
    Ok(())
}

#[test]
fn known_environment_fields_with_wrong_types_are_rejected_instead_of_becoming_opaque() {
    for scope in ["block", "inline"] {
        let kind = if scope == "block" { "section" } else { "bold" };
        let valid = serde_json::json!({
            "type": "environment", "scope": scope, "kind": kind, "id": "environment"
        });
        for (field, value) in [
            ("id", serde_json::json!(42)),
            ("definitionId", serde_json::json!([])),
            ("props", serde_json::json!([])),
            ("children", serde_json::json!({})),
        ] {
            let mut invalid = valid.clone();
            invalid[field] = value;
            if scope == "block" {
                assert!(serde_json::from_value::<Block>(invalid).is_err());
            } else {
                assert!(serde_json::from_value::<super::ParagraphContent>(invalid).is_err());
            }
        }
    }
}

#[test]
fn unknown_inline_environment_kinds_remain_opaque_and_round_trip()
-> Result<(), Box<dyn std::error::Error>> {
    let raw = serde_json::json!({
        "type": "environment", "scope": "inline", "kind": "future_style",
        "id": "future", "children": [{"type": "text", "runs": [{"text": "kept"}]}]
    });
    let node: super::ParagraphContent = serde_json::from_value(raw.clone())?;
    assert_eq!(serde_json::to_value(node)?, raw);
    Ok(())
}

#[test]
fn recognized_nodes_reject_non_object_or_malformed_content() {
    for invalid in [serde_json::json!(null), serde_json::json!([])] {
        assert!(serde_json::from_value::<Block>(invalid.clone()).is_err());
        assert!(serde_json::from_value::<super::ParagraphContent>(invalid).is_err());
    }
    assert!(
        serde_json::from_value::<Block>(serde_json::json!({
            "type": "paragraph", "id": "paragraph", "inlines": false
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<Block>(serde_json::json!({
            "type": "explicitBreak", "kind": 42
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<super::ParagraphContent>(serde_json::json!({
            "type": "text", "runs": [{"text": 42}]
        }))
        .is_err()
    );
}

#[test]
fn node_ids_preserve_valid_values_and_reject_invalid_input()
-> Result<(), Box<dyn std::error::Error>> {
    let id = super::NodeId::parse("节点-123".to_owned())?;
    assert_eq!(id.as_str(), "节点-123");
    assert_eq!(id.to_string(), "节点-123");
    assert!(super::NodeId::parse("x".repeat(128)).is_ok());
    for invalid in [String::new(), "x".repeat(129), "bad\nvalue".to_owned()] {
        let error = super::NodeId::parse(invalid.clone());
        assert_eq!(error, Err(super::ModelError::InvalidNodeId(invalid)));
    }
    Ok(())
}

#[test]
fn document_language_and_font_overrides_validate_each_level() {
    let mut document = Document::blank();
    for tag in [
        "en-US",
        "zh-Hant-TW",
        "i-klingon",
        "x-private",
        "en-u-ca-gregory",
    ] {
        document.global_settings.default_language = Some(tag.to_owned());
        assert!(document.validate().is_ok(), "valid language {tag}");
    }
    for tag in ["a", "en--US", "en-u", "x", "sl-rozaj-ROZAJ", "en-u-ca-u-nu"] {
        document.global_settings.default_language = Some(tag.to_owned());
        assert_eq!(
            document.validate(),
            Err(super::ModelError::InvalidLanguageTag(tag.to_owned()))
        );
    }
    document.global_settings.default_language = None;
    document.global_settings.language_script_font_families = BTreeMap::from([(
        "Cyrl".to_owned(),
        BTreeMap::from([
            ("sr".to_owned(), "Serbian Font".to_owned()),
            ("SR".to_owned(), "Other Font".to_owned()),
        ]),
    )]);
    assert!(
        matches!(document.validate(), Err(super::ModelError::InvalidDocument(reason)) if reason.contains("duplicate BCP 47"))
    );

    document
        .global_settings
        .language_script_font_families
        .clear();
    document.global_settings.default_cjk_font_family = Some(" ".to_owned());
    assert!(
        matches!(document.validate(), Err(super::ModelError::InvalidDocument(reason)) if reason.contains("defaultCjkFontFamily"))
    );
    document.global_settings.default_cjk_font_family = None;
    document.global_settings.default_math_font_family = Some("".to_owned());
    assert!(
        matches!(document.validate(), Err(super::ModelError::InvalidDocument(reason)) if reason.contains("defaultMathFontFamily"))
    );
    document.global_settings.default_math_font_family = None;
    document.global_settings.default_font_size_centipoints = 0;
    assert!(
        matches!(document.validate(), Err(super::ModelError::InvalidDocument(reason)) if reason.contains("font size"))
    );
}

#[test]
fn nested_environment_features_cover_format_language_and_template_dependencies()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    document.global_settings.default_cjk_font_family = Some("CJK Font".to_owned());
    document.body = vec![serde_json::from_value(serde_json::json!({
        "type": "environment", "scope": "block", "kind": "section", "id": "section",
        "definitionId": "chapter",
        "title": {"id": "title", "inlines": [{
            "type": "environment", "scope": "inline", "kind": "bold", "id": "bold",
            "props": {"enabled": false}, "children": [{
                "type": "environment", "scope": "inline", "kind": "font", "id": "font",
                "props": {"fontFamily": "CJK Font"},
                "children": [{"type": "text", "runs": [{"text": "标题", "language": "zh-Hans"}]}]
            }]
        }]},
        "children": [{
            "type": "environment", "scope": "block", "kind": "custom", "id": "custom",
            "props": {"displayName": "Example"},
            "children": [{"type": "paragraph", "id": "paragraph", "inlines": [{
                "type": "environment", "scope": "inline", "kind": "italic", "id": "italic",
                "children": [{"type": "text", "runs": [{"text": "body"}]}]
            }]}]
        }]
    }))?];
    document.validate()?;
    let features = document.required_features();
    assert_eq!(
        features.iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "caret.env.bold",
            "caret.env.custom",
            "caret.env.explicit-format-state",
            "caret.env.font",
            "caret.env.italic",
            "caret.env.section",
            "caret.env.templates",
            "caret.font.family-preferences",
            "caret.paragraph.content-flow.v1",
            "caret.paragraph.layout-settings",
            "caret.text.default-font-size",
            "caret.text.language-tags",
        ]
    );
    Ok(())
}

#[test]
fn math_validation_rejects_duplicate_ids_in_the_persistent_tree()
-> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    document.body = serde_json::from_value(serde_json::json!([{
        "type": "paragraph", "id": "paragraph", "inlines": [{
                "type": "inlineMath", "id": "inline", "mathTree": {
                    "schemaVersion": MATH_TREE_SCHEMA_VERSION,
                    "root": {"id": "root", "content": [{
                        "type": "math", "id": "symbol", "kind": "symbol", "text": "甲"
                    }]}
                }
        }]
    }]))?;
    assert!(document.validate().is_ok());

    document.body = serde_json::from_value(serde_json::json!([
        {"type": "equation", "id": "equation", "mathTree": {
            "schemaVersion": MATH_TREE_SCHEMA_VERSION,
            "root": {"id": "same", "content": [
                {"type": "math", "id": "same", "kind": "symbol", "text": "x"}
            ]}
        }}
    ]))?;
    assert!(document.validate().is_err());
    Ok(())
}

#[test]
fn align_validation_rejects_ids_shared_across_rows_and_cells() {
    fn as_flow(node: MathNode) -> MathFlow {
        MathFlow {
            id: NodeId::generate(),
            content: vec![MathContent::Math(node)],
            extra: BTreeMap::new(),
        }
    }
    fn tree(root_id: NodeId) -> MathTree {
        MathTree {
            schema_version: MATH_TREE_SCHEMA_VERSION,
            root: as_flow(MathNode {
                id: root_id,
                kind: MathNodeKind::Symbol,
                text: Some("x".into()),
                attributes: BTreeMap::from([("atomClass".into(), "ord".into())]),
                children: Vec::new(),
                extra: BTreeMap::new(),
            }),
            extra: BTreeMap::new(),
        }
    }

    let shared_id = NodeId::generate();
    let mut align = Align {
        id: NodeId::generate(),
        rows: vec![MathAlignRow {
            id: NodeId::generate(),
            cells: vec![tree(shared_id.clone()), tree(shared_id)],
            extra: BTreeMap::new(),
        }],
        extra: BTreeMap::new(),
    };
    assert!(align.validate().is_err());

    let MathContent::Math(root) = &mut align.rows[0].cells[1].root.content[0] else {
        panic!("cell root should contain a math node");
    };
    root.id = NodeId::generate();
    assert!(align.validate().is_ok());
}

#[test]
fn math_validation_enforces_tree_payload_and_shape_limits() {
    fn as_flow(node: MathNode) -> MathFlow {
        MathFlow {
            id: NodeId::generate(),
            content: vec![MathContent::Math(node)],
            extra: BTreeMap::new(),
        }
    }
    fn tree_with_depth(depth: usize) -> MathTree {
        let mut root = MathNode {
            id: NodeId::generate(),
            kind: MathNodeKind::Group,
            text: None,
            attributes: BTreeMap::new(),
            children: Vec::new(),
            extra: BTreeMap::new(),
        };
        for _ in 1..depth {
            root = MathNode {
                id: NodeId::generate(),
                kind: MathNodeKind::Group,
                text: None,
                attributes: BTreeMap::new(),
                children: vec![as_flow(root)],
                extra: BTreeMap::new(),
            };
        }
        MathTree {
            schema_version: MATH_TREE_SCHEMA_VERSION,
            root: as_flow(root),
            extra: BTreeMap::new(),
        }
    }

    let mut document = Document::blank();
    document.body = vec![Block::Equation(Equation {
        id: NodeId::generate(),
        math_tree: tree_with_depth(MAX_MATH_TREE_DEPTH),
        extra: BTreeMap::new(),
    })];
    assert!(document.validate().is_ok());

    let mut too_deep = Document::blank();
    too_deep.body = vec![Block::Equation(Equation {
        id: NodeId::generate(),
        math_tree: tree_with_depth(MAX_MATH_TREE_DEPTH + 1),
        extra: BTreeMap::new(),
    })];
    assert!(too_deep.validate().is_err());

    let too_long = MathTree {
        schema_version: MATH_TREE_SCHEMA_VERSION,
        root: MathFlow {
            id: NodeId::generate(),
            content: vec![MathContent::Text(TextFlow {
                runs: vec![Run {
                    text: "x".repeat(MAX_MATH_TREE_PAYLOAD_BYTES + 1),
                    language: None,
                    props: BTreeMap::new(),
                    extra: BTreeMap::new(),
                }],
                extra: BTreeMap::new(),
            })],
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    };
    assert!(too_long.validate().is_err());

    let mut oversized_columns = Document::blank();
    let tree = MathTree {
        schema_version: MATH_TREE_SCHEMA_VERSION,
        root: as_flow(MathNode {
            id: NodeId::generate(),
            kind: MathNodeKind::Matrix,
            text: None,
            attributes: BTreeMap::from([
                ("style".to_owned(), "aligned".to_owned()),
                (
                    "columns".to_owned(),
                    "l".repeat(MAX_MATH_TREE_PAYLOAD_BYTES + 1),
                ),
            ]),
            children: vec![as_flow(MathNode {
                id: NodeId::generate(),
                kind: MathNodeKind::Row,
                text: None,
                attributes: BTreeMap::new(),
                children: Vec::new(),
                extra: BTreeMap::new(),
            })],
            extra: BTreeMap::new(),
        }),
        extra: BTreeMap::new(),
    };
    oversized_columns.body = vec![Block::Equation(Equation {
        id: NodeId::generate(),
        math_tree: tree,
        extra: BTreeMap::new(),
    })];
    assert!(oversized_columns.validate().is_err());
}

#[test]
fn math_inline_environments_obey_math_depth_limit() {
    fn document_with_environment_depth(environment_depth: usize) -> Document {
        let mut content = MathContent::Text(TextFlow {
            runs: vec![Run {
                text: "x".to_owned(),
                language: None,
                props: BTreeMap::new(),
                extra: BTreeMap::new(),
            }],
            extra: BTreeMap::new(),
        });
        for _ in 0..environment_depth {
            content = MathContent::Environment(InlineEnvironment {
                id: NodeId::generate(),
                kind: InlineEnvironmentKind::Bold,
                definition_id: None,
                props: BTreeMap::new(),
                children: vec![content],
                extra: BTreeMap::new(),
            });
        }
        let tree = MathTree {
            schema_version: MATH_TREE_SCHEMA_VERSION,
            root: MathFlow {
                id: NodeId::generate(),
                content: vec![content],
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        };
        let mut document = Document::blank();
        document.body = vec![Block::Equation(Equation {
            id: NodeId::generate(),
            math_tree: tree,
            extra: BTreeMap::new(),
        })];
        document
    }

    assert!(
        document_with_environment_depth(MAX_MATH_TREE_DEPTH - 1)
            .validate()
            .is_ok()
    );
    assert_eq!(
        document_with_environment_depth(MAX_MATH_TREE_DEPTH).validate(),
        Err(super::ModelError::NestingLimit)
    );

    for leaf in [
        MathContent::Text(TextFlow::default()),
        MathContent::SoftBreak(super::SoftBreak::default()),
        MathContent::Opaque(OpaqueNode {
            raw: serde_json::json!({"type": "future"}),
        }),
        MathContent::Environment(InlineEnvironment {
            id: NodeId::generate(),
            kind: InlineEnvironmentKind::Bold,
            definition_id: None,
            props: BTreeMap::new(),
            children: Vec::new(),
            extra: BTreeMap::new(),
        }),
    ] {
        let mut deepest_flow = MathFlow {
            id: NodeId::generate(),
            content: vec![leaf],
            extra: BTreeMap::new(),
        };
        for _ in 0..MAX_MATH_TREE_DEPTH {
            deepest_flow = MathFlow {
                id: NodeId::generate(),
                content: vec![MathContent::Math(MathNode {
                    id: NodeId::generate(),
                    kind: super::MathNodeKind::Group,
                    text: None,
                    attributes: BTreeMap::new(),
                    children: vec![deepest_flow],
                    extra: BTreeMap::new(),
                })],
                extra: BTreeMap::new(),
            };
        }
        let mut document = Document::blank();
        document.body = vec![Block::Equation(Equation {
            id: NodeId::generate(),
            math_tree: MathTree {
                schema_version: MATH_TREE_SCHEMA_VERSION,
                root: deepest_flow,
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        })];
        assert_eq!(document.validate(), Err(super::ModelError::NestingLimit));
    }
}

#[test]
fn math_text_runs_count_toward_the_tree_node_limit() {
    let tree = MathTree {
        schema_version: MATH_TREE_SCHEMA_VERSION,
        root: MathFlow {
            id: NodeId::generate(),
            content: vec![MathContent::Text(TextFlow {
                runs: vec![
                    Run {
                        text: String::new(),
                        language: None,
                        props: BTreeMap::new(),
                        extra: BTreeMap::new(),
                    };
                    super::MAX_MATH_TREE_NODES
                ],
                extra: BTreeMap::new(),
            })],
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    };
    assert!(tree.validate().is_err());
}

#[test]
fn custom_environment_names_are_optional_and_validated_by_unicode_character_count() {
    let mut document = Document::blank();
    let Block::Paragraph(paragraph) = document.body.remove(0) else {
        unreachable!();
    };
    document
        .body
        .push(Block::Environment(super::BlockEnvironment {
            id: super::NodeId::generate(),
            kind: super::BlockEnvironmentKind::Custom,
            definition_id: None,
            props: BTreeMap::from([(
                "displayName".to_owned(),
                serde_json::Value::String("自定义环境".to_owned()),
            )]),
            title: None,
            children: vec![Block::Paragraph(paragraph)],
            alignment: None,
            extra: BTreeMap::new(),
        }));
    assert!(document.validate().is_ok());

    let Block::Environment(environment) = &mut document.body[0] else {
        unreachable!();
    };
    environment.props.insert(
        "displayName".to_owned(),
        serde_json::Value::String("字".repeat(128)),
    );
    assert!(document.validate().is_ok());
    let Block::Environment(environment) = &mut document.body[0] else {
        unreachable!();
    };
    environment.props.insert(
        "displayName".to_owned(),
        serde_json::Value::String("字".repeat(129)),
    );
    assert!(document.validate().is_err());
}

#[test]
fn custom_environment_display_name_rejects_empty_and_non_text_values() {
    for value in [serde_json::json!("  "), serde_json::json!(42)] {
        let mut document = Document::blank();
        let Block::Paragraph(paragraph) = document.body.remove(0) else {
            unreachable!();
        };
        document
            .body
            .push(Block::Environment(super::BlockEnvironment {
                id: super::NodeId::generate(),
                kind: super::BlockEnvironmentKind::Custom,
                definition_id: None,
                props: BTreeMap::from([("displayName".to_owned(), value)]),
                title: None,
                children: vec![Block::Paragraph(paragraph)],
                alignment: None,
                extra: BTreeMap::new(),
            }));
        assert!(document.validate().is_err());
    }
}

#[test]
fn inline_format_values_and_nesting_are_validated() -> Result<(), Box<dyn std::error::Error>> {
    for (kind, props) in [
        ("bold", serde_json::json!({"enabled": "yes"})),
        ("italic", serde_json::json!({"enabled": 1})),
        ("font", serde_json::json!({"fontFamily": 42})),
    ] {
        let mut document = Document::blank();
        let Some(Block::Paragraph(paragraph)) = document.body.first_mut() else {
            return Err("blank paragraph is missing".into());
        };
        paragraph
            .inlines
            .push(serde_json::from_value(serde_json::json!({
                "type": "environment", "scope": "inline", "kind": kind,
                "id": "inline", "props": props, "children": []
            }))?);
        assert!(matches!(
            document.validate(),
            Err(super::ModelError::InvalidDocument(_))
        ));
    }

    let mut inline = super::ParagraphContent::Text(super::TextFlow {
        runs: vec![super::Run {
            text: "x".to_owned(),
            language: None,
            props: BTreeMap::new(),
            extra: BTreeMap::new(),
        }],
        extra: BTreeMap::new(),
    });
    for _ in 0..65 {
        inline = super::ParagraphContent::Environment(super::InlineEnvironment {
            id: super::NodeId::generate(),
            kind: super::InlineEnvironmentKind::Bold,
            definition_id: None,
            props: BTreeMap::new(),
            children: vec![inline],
            extra: BTreeMap::new(),
        });
    }
    let mut document = Document::blank();
    let Some(Block::Paragraph(paragraph)) = document.body.first_mut() else {
        return Err("blank paragraph is missing".into());
    };
    paragraph.inlines.push(inline);
    assert_eq!(document.validate(), Err(super::ModelError::NestingLimit));
    Ok(())
}

#[test]
fn known_node_properties_accept_only_registered_values() -> Result<(), Box<dyn std::error::Error>> {
    let document_with_body = |body| -> Result<Document, serde_json::Error> {
        let mut value = serde_json::to_value(Document::blank())?;
        value["body"] = serde_json::json!([body]);
        serde_json::from_value(value)
    };

    // 结构索引读取 1 到 9 级，段落标记样式须为空。
    for level in [1, 9] {
        let document = document_with_body(serde_json::json!({
            "type": "paragraph", "id": "paragraph", "props": {"outlineLevel": level}
        }))?;
        assert!(document.validate().is_ok());
    }
    for props in [
        serde_json::json!({"outlineLevel": 0}),
        serde_json::json!({"outlineLevel": 10}),
        serde_json::json!({"outlineLevel": 1.5}),
        serde_json::json!({"vendor": true}),
    ] {
        let document = document_with_body(serde_json::json!({
            "type": "paragraph", "id": "paragraph", "props": props
        }))?;
        assert!(document.validate().is_err());
    }
    let nonempty_mark_style = document_with_body(serde_json::json!({
        "type": "paragraph", "id": "paragraph", "markStyle": {"bold": true}
    }))?;
    assert!(nonempty_mark_style.validate().is_err());

    // serde 入口将 false 归一化为缺省，Run 模型只保留 true。
    let underlined = document_with_body(serde_json::json!({
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "text", "runs": [{"text": "x", "props": {"underline": true}}]
        }]
    }))?;
    assert!(underlined.validate().is_ok());
    let false_underline = document_with_body(serde_json::json!({
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "text", "runs": [{"text": "x", "props": {"underline": false}}]
        }]
    }))?;
    assert!(false_underline.validate().is_ok());
    let normalized: serde_json::Value = serde_json::to_value(false_underline)?;
    assert!(
        normalized["body"][0]["inlines"][0]["runs"][0]["props"]
            .get("underline")
            .is_none()
    );
    let unknown_run_prop = document_with_body(serde_json::json!({
        "type": "paragraph", "id": "paragraph", "inlines": [{
            "type": "text", "runs": [{"text": "x", "props": {"vendor": true}}]
        }]
    }))?;
    assert!(unknown_run_prop.validate().is_err());

    for (kind, props) in [
        ("bold", serde_json::json!({"enabled": true})),
        ("bold", serde_json::json!({"enabled": false})),
        ("italic", serde_json::json!({"enabled": true})),
        ("font", serde_json::json!({"fontFamily": ""})),
        ("font", serde_json::json!({"fontFamily": "Noto Sans"})),
        ("alignment", serde_json::json!({"alignment": "left"})),
        ("alignment", serde_json::json!({"alignment": "center"})),
        ("alignment", serde_json::json!({"alignment": "right"})),
    ] {
        let document = document_with_body(serde_json::json!({
            "type": "paragraph", "id": "paragraph", "inlines": [{
                "type": "environment", "scope": "inline", "kind": kind,
                "id": "inline", "props": props, "children": []
            }]
        }))?;
        assert!(
            document.validate().is_ok(),
            "{kind} props {props} should be accepted"
        );
    }

    for kind in ["", "page"] {
        let document = document_with_body(serde_json::json!({
            "type": "explicitBreak", "kind": kind
        }))?;
        assert!(document.validate().is_ok());
    }
    let unsupported_break = document_with_body(serde_json::json!({
        "type": "explicitBreak", "kind": "column"
    }))?;
    assert!(unsupported_break.validate().is_err());
    assert!(
        document_with_body(serde_json::json!({
            "type": "explicitBreak", "kind": "page", "vendor": true
        }))
        .is_err()
    );

    let custom_environment = |props| {
        document_with_body(serde_json::json!({
            "type": "environment", "scope": "block", "kind": "custom",
            "id": "custom", "props": props,
            "children": [{"type": "paragraph", "id": "paragraph"}]
        }))
    };
    let named_custom = custom_environment(serde_json::json!({"displayName": "Example"}))?;
    assert!(named_custom.validate().is_ok());
    let unnamed_custom = custom_environment(serde_json::json!({}))?;
    assert!(unnamed_custom.validate().is_ok());
    let custom_with_unknown_prop = custom_environment(serde_json::json!({"vendor": true}))?;
    assert!(custom_with_unknown_prop.validate().is_err());

    Ok(())
}

#[test]
fn known_textflow_extras_and_retired_math_source_fields_are_rejected() {
    let mut plain_text = Document::blank();
    let Some(Block::Paragraph(paragraph)) = plain_text.body.first_mut() else {
        panic!("blank document should contain a paragraph");
    };
    paragraph
        .inlines
        .push(super::ParagraphContent::Text(TextFlow {
            runs: Vec::new(),
            extra: BTreeMap::from([(
                "sourceRange".to_owned(),
                serde_json::json!({"vendor": true}),
            )]),
        }));
    assert!(serde_json::to_value(plain_text).is_err());

    let mut math_text = Document::blank();
    math_text.body.push(Block::Equation(Equation {
        id: NodeId::generate(),
        math_tree: MathTree {
            schema_version: MATH_TREE_SCHEMA_VERSION,
            root: MathFlow {
                id: NodeId::generate(),
                content: vec![MathContent::Text(TextFlow {
                    runs: Vec::new(),
                    extra: BTreeMap::from([("sourceMap".to_owned(), serde_json::json!([]))]),
                })],
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    }));
    assert!(matches!(
        math_text.validate(),
        Err(super::ModelError::InvalidDocument(message))
            if message == "retired math source fields are not valid in the current schema"
    ));
}

#[test]
fn known_math_structures_reject_arbitrary_extra_fields() {
    let mut document = Document::blank();
    document.body.push(Block::Equation(Equation {
        id: NodeId::generate(),
        math_tree: MathTree {
            schema_version: MATH_TREE_SCHEMA_VERSION,
            root: MathFlow {
                id: NodeId::generate(),
                content: vec![MathContent::Text(TextFlow {
                    runs: Vec::new(),
                    extra: BTreeMap::new(),
                })],
                extra: BTreeMap::from([("futureFlowField".to_owned(), serde_json::json!(true))]),
            },
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    }));
    assert!(serde_json::to_value(&document).is_err());
    assert!(document.validate().is_err());

    let mut document = Document::blank();
    document.body.push(Block::Equation(Equation {
        id: NodeId::generate(),
        math_tree: MathTree {
            schema_version: MATH_TREE_SCHEMA_VERSION,
            root: MathFlow {
                id: NodeId::generate(),
                content: vec![MathContent::Math(MathNode {
                    id: NodeId::generate(),
                    kind: super::MathNodeKind::Symbol,
                    text: Some("x".to_owned()),
                    attributes: BTreeMap::new(),
                    children: Vec::new(),
                    extra: BTreeMap::from([(
                        "futureNodeField".to_owned(),
                        serde_json::json!(true),
                    )]),
                })],
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::from([("futureTreeField".to_owned(), serde_json::json!(true))]),
        },
        extra: BTreeMap::new(),
    }));
    assert!(serde_json::to_value(document).is_err());
}

#[test]
fn document_validation_rejects_programmatic_extras_on_known_dtos() {
    let unknown = || BTreeMap::from([("vendorField".to_owned(), serde_json::json!(true))]);
    let assert_invalid = |document: Document| assert!(document.validate().is_err());

    let mut document = Document::blank();
    document.extra = unknown();
    assert_invalid(document);

    let mut document = Document::blank();
    document.global_settings.extra = unknown();
    assert_invalid(document);

    let mut document = Document::blank();
    document.global_settings.paragraph_layout.extra = unknown();
    assert_invalid(document);

    let mut document = Document::blank();
    document.global_settings.paragraph_layout.line_spacing =
        ParagraphLineSpacing::Natural { extra: unknown() };
    assert_invalid(document);

    let mut document = Document::blank();
    document.body.push(Block::Align(Align {
        id: NodeId::generate(),
        rows: vec![MathAlignRow {
            id: NodeId::generate(),
            cells: vec![],
            extra: unknown(),
        }],
        extra: BTreeMap::new(),
    }));
    assert_invalid(document);

    let mut document = Document::blank();
    document.page_sections[0].extra = unknown();
    assert_invalid(document);

    let mut document = Document::blank();
    let Some(Block::Paragraph(paragraph)) = document.body.first_mut() else {
        panic!("blank document should contain a paragraph");
    };
    paragraph.extra = unknown();
    assert_invalid(document);

    let mut document = Document::blank();
    let Some(Block::Paragraph(paragraph)) = document.body.first_mut() else {
        panic!("blank document should contain a paragraph");
    };
    paragraph.layout = Some(super::ParagraphLayoutOverrides {
        extra: unknown(),
        ..Default::default()
    });
    assert_invalid(document);

    let mut document = Document::blank();
    let Some(Block::Paragraph(paragraph)) = document.body.first_mut() else {
        panic!("blank document should contain a paragraph");
    };
    paragraph
        .inlines
        .push(super::ParagraphContent::Text(TextFlow {
            runs: vec![Run {
                text: "text".to_owned(),
                language: None,
                props: BTreeMap::new(),
                extra: unknown(),
            }],
            extra: BTreeMap::new(),
        }));
    assert_invalid(document);

    let mut document = Document::blank();
    let Some(Block::Paragraph(paragraph)) = document.body.first_mut() else {
        panic!("blank document should contain a paragraph");
    };
    paragraph
        .inlines
        .push(super::ParagraphContent::Text(TextFlow {
            runs: Vec::new(),
            extra: unknown(),
        }));
    assert_invalid(document);

    let mut document = Document::blank();
    document
        .body
        .push(Block::Environment(super::BlockEnvironment {
            id: NodeId::generate(),
            kind: super::BlockEnvironmentKind::Section,
            definition_id: None,
            props: BTreeMap::new(),
            alignment: None,
            title: None,
            children: vec![],
            extra: unknown(),
        }));
    assert_invalid(document);

    let mut document = Document::blank();
    document
        .body
        .push(Block::ExplicitBreak(super::ExplicitBreak {
            kind: "page".to_owned(),
            extra: unknown(),
        }));
    assert_invalid(document);
}

#[test]
fn theme_extras_are_version_scoped_for_document_validation() {
    let theme = |format_version| super::ThemeSnapshot {
        format_version,
        source_id: None,
        named_styles: BTreeMap::new(),
        environment_templates: BTreeMap::new(),
        default_inline_environment_templates: BTreeMap::new(),
        extra: BTreeMap::from([("vendorField".to_owned(), serde_json::json!(true))]),
    };

    let mut current = Document::blank();
    current.global_settings.theme = Some(theme(crate::CURRENT_THEME_FORMAT_VERSION));
    assert!(current.validate().is_err());
    assert!(current.validate_for_safe_preview().is_err());

    let mut future = Document::blank();
    future.global_settings.theme = Some(theme(crate::CURRENT_THEME_FORMAT_VERSION + 1));
    assert!(future.validate_for_safe_preview().is_ok());
}

#[test]
fn non_current_math_schema_versions_are_rejected_by_typed_paths() {
    // 直接 serde 解码（不经过 .cdoc envelope 的 raw 检查）也必须拒绝不匹配版本，
    // 不做向前兼容；更高版本不得退化为 Opaque。
    let tree_json = |version: u64| {
        serde_json::json!({
            "schemaVersion": version,
            "root": {"id": "root", "content": []}
        })
    };
    let block_json = |version: u64| {
        serde_json::json!({
            "type": "equation", "id": "equation", "mathTree": tree_json(version)
        })
    };
    let current = u64::from(MATH_TREE_SCHEMA_VERSION);
    assert!(serde_json::from_value::<Block>(block_json(current)).is_ok());
    assert!(serde_json::from_value::<Block>(block_json(current + 1)).is_err());
    assert!(serde_json::from_value::<Block>(block_json(current - 1)).is_err());

    // 程序化构造的模型同样由 Document::validate 拒绝未来版本。
    let mut document = Document::blank();
    document.body.push(Block::Equation(Equation {
        id: NodeId::generate(),
        math_tree: MathTree {
            schema_version: MATH_TREE_SCHEMA_VERSION + 1,
            root: MathFlow {
                id: NodeId::generate(),
                content: Vec::new(),
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        },
        extra: BTreeMap::new(),
    }));
    assert!(document.validate().is_err());
}

fn table_block_json() -> serde_json::Value {
    serde_json::json!({
        "type": "table",
        "id": "table-1",
        "rows": [
            {
                "id": "row-1",
                "cells": [
                    {
                        "id": "cell-1",
                        "blocks": [
                            {
                                "type": "paragraph",
                                "id": "paragraph-1",
                                "inlines": [{
                                    "type": "text",
                                    "runs": [{"text": "cell", "props": {}}]
                                }]
                            }
                        ]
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
            },
            {
                "id": "row-2",
                "cells": [
                    {
                        "id": "cell-3",
                        "blocks": [{
                            "type": "paragraph",
                            "id": "paragraph-3",
                            "inlines": []
                        }]
                    },
                    {
                        "id": "cell-4",
                        "blocks": [{
                            "type": "explicitBreak",
                            "kind": "page"
                        }]
                    }
                ]
            }
        ]
    })
}

fn table_with(rows: serde_json::Value) -> Block {
    serde_json::from_value(serde_json::json!({
        "type": "table",
        "id": "table-1",
        "rows": rows
    }))
    .unwrap_or_else(|error| panic!("table test fixture must parse: {error}"))
}

#[test]
fn table_block_round_trips_rows_cells_and_cell_blocks() {
    let value = table_block_json();
    let block: Block = serde_json::from_value(value.clone())
        .unwrap_or_else(|error| panic!("table block must parse: {error}"));
    let Block::Table(table) = &block else {
        panic!("expected a table block");
    };
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.rows[0].cells.len(), 2);
    assert_eq!(
        table.rows[0].cells[0].blocks.len() + table.rows[0].cells[1].blocks.len(),
        2
    );
    let encoded = serde_json::to_value(&block)
        .unwrap_or_else(|error| panic!("table block must serialize: {error}"));
    // 表格自身不引入默认字段；单元格内段落沿用段落序列化默认值。
    assert_eq!(encoded["type"], "table");
    assert!(encoded["rows"].is_array());
    assert!(encoded["rows"][0]["cells"].is_array());
    assert!(encoded["rows"][0]["cells"][0]["blocks"].is_array());
    let reparsed: Block = serde_json::from_value(encoded)
        .unwrap_or_else(|error| panic!("encoded table must parse: {error}"));
    assert_eq!(reparsed, block);
}

#[test]
fn table_known_structures_reject_unknown_fields() {
    let mut table_extra = table_block_json();
    table_extra["vendorField"] = serde_json::json!(true);
    let mut row_extra = table_block_json();
    row_extra["rows"][0]["vendorField"] = serde_json::json!(true);
    let mut cell_extra = table_block_json();
    cell_extra["rows"][0]["cells"][0]["vendorField"] = serde_json::json!(true);
    for value in [table_extra, row_extra, cell_extra] {
        let Some(error) = serde_json::from_value::<Block>(value).err() else {
            panic!("unknown table fields must be rejected");
        };
        assert!(
            error.to_string().contains("unknown fields"),
            "unexpected error: {error}"
        );
    }
}

fn validate_table_body(block: Block) -> Result<(), super::ModelError> {
    let mut document = Document::blank();
    document.body = vec![block];
    document.validate()
}

#[test]
fn table_validation_rejects_empty_and_non_rectangular_rows() {
    let empty = table_with(serde_json::json!([]));
    assert!(validate_table_body(empty).is_err());

    let rag = table_with(serde_json::json!([
        {"id": "row-1", "cells": [
            {"id": "cell-1", "blocks": [{"type": "paragraph", "id": "p-1", "inlines": []}]},
            {"id": "cell-2", "blocks": [{"type": "paragraph", "id": "p-2", "inlines": []}]}
        ]},
        {"id": "row-2", "cells": [
            {"id": "cell-3", "blocks": [{"type": "paragraph", "id": "p-3", "inlines": []}]}
        ]}
    ]));
    assert!(validate_table_body(rag).is_err());
}

#[test]
fn table_validation_rejects_empty_cells_and_duplicate_ids() {
    let empty_cell = table_with(serde_json::json!([
        {"id": "row-1", "cells": [
            {"id": "cell-1", "blocks": []},
            {"id": "cell-2", "blocks": [{"type": "paragraph", "id": "p-1", "inlines": []}]}
        ]}
    ]));
    assert!(validate_table_body(empty_cell).is_err());

    let duplicate = table_with(serde_json::json!([
        {"id": "row-1", "cells": [
            {"id": "cell-1", "blocks": [{"type": "paragraph", "id": "p-1", "inlines": []}]},
            {"id": "cell-1", "blocks": [{"type": "paragraph", "id": "p-2", "inlines": []}]}
        ]}
    ]));
    assert!(validate_table_body(duplicate).is_err());
}

#[test]
fn valid_table_contributes_the_capability_and_validates() {
    let block: Block = serde_json::from_value(table_block_json())
        .unwrap_or_else(|error| panic!("table must parse: {error}"));
    let mut document = Document::blank();
    document.body = vec![block];
    document
        .validate()
        .unwrap_or_else(|error| panic!("valid table must validate: {error}"));
    assert!(
        document
            .required_features()
            .iter()
            .any(|feature| feature == "caret.table.v1")
    );
}
