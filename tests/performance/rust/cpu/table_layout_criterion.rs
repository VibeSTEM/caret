//! 测量 50×8 表格的布局、对齐编辑和持久化体积。

use caret_doc::{
    Block, BlockAlignment, CdocFile, Document, NodeId, Paragraph, ParagraphContent, Run, Table,
    TableAlignmentAxis, TableCell, TableRow, TextFlow,
};
use caret_engine::{Command, DocumentLayoutService, Session};
use caret_layout::{FontCatalog, ShapingStyle};
use criterion::{BatchSize, Criterion, Throughput, criterion_group, criterion_main};
use std::collections::BTreeMap;
use std::hint::black_box;

const ROW_COUNT: usize = 50;
const COLUMN_COUNT: usize = 8;
const CELL_TEXT: &str = "Caret table cell content wraps inside the measured column.";
const FONT_SIZE_CENTIPOINTS: u16 = 1200;

fn paragraph(text: &str) -> Paragraph {
    Paragraph {
        id: NodeId::generate(),
        language: Some("en-US".to_owned()),
        layout: None,
        inlines: vec![ParagraphContent::Text(TextFlow {
            runs: vec![Run {
                text: text.to_owned(),
                language: None,
                props: BTreeMap::new(),
            }],
        })],
        mark_style: BTreeMap::new(),
        props: BTreeMap::new(),
    }
}

fn table_document(rows: usize, columns: usize) -> Document {
    let rows = (0..rows)
        .map(|row_index| TableRow {
            id: NodeId::generate(),
            cells: (0..columns)
                .map(|column_index| TableCell {
                    id: NodeId::generate(),
                    alignment: None,
                    blocks: vec![
                        Block::Paragraph(paragraph(&format!(
                            "{CELL_TEXT} r{row_index} c{column_index}"
                        )))
                        .into(),
                    ],
                })
                .collect(),
        })
        .collect();
    let mut document = Document::blank();
    document.body = vec![
        Block::Table(Table {
            id: NodeId::generate(),
            alignment_ranges: Vec::new(),
            rows,
        })
        .into(),
    ];
    document
}

fn benchmark_table_layout(criterion: &mut Criterion) {
    let document = table_document(ROW_COUNT, COLUMN_COUNT);
    report_column_alignment_size(&document);
    let cell_count = ROW_COUNT * COLUMN_COUNT;
    let mut group = criterion.benchmark_group("rust/table_layout");
    group.throughput(Throughput::Elements(cell_count as u64));
    group.bench_function("fifty_by_eight_full_layout", |bencher| {
        bencher.iter_batched(
            || {
                (
                    DocumentLayoutService::new(),
                    FontCatalog::system().unwrap_or_else(|error| panic!("font catalog: {error}")),
                )
            },
            |(mut service, mut catalog)| {
                let snapshot = service
                    .layout(
                        &document,
                        1,
                        &mut catalog,
                        &ShapingStyle::new(FONT_SIZE_CENTIPOINTS),
                    )
                    .unwrap_or_else(|error| panic!("table layout failed: {error}"));
                black_box(snapshot.pages.len());
            },
            BatchSize::LargeInput,
        );
    });
    group.finish();

    let mut group = criterion.benchmark_group("rust/table_alignment");
    group.bench_function("change_first_cell", |bencher| {
        bencher.iter_batched_ref(
            || Session::new(document.clone()).unwrap_or_else(|error| panic!("session: {error}")),
            |session| {
                black_box(
                    session
                        .run(Command::SetAlignment(BlockAlignment::Right))
                        .unwrap_or_else(|error| panic!("cell alignment: {error}")),
                );
            },
            BatchSize::PerIteration,
        );
    });
    group.bench_function("change_first_column_range", |bencher| {
        bencher.iter_batched_ref(
            || Session::new(document.clone()).unwrap_or_else(|error| panic!("session: {error}")),
            |session| {
                black_box(
                    session
                        .run(Command::SetTableRangeAlignment {
                            axis: TableAlignmentAxis::Column,
                            range: 0..1,
                            alignment: BlockAlignment::Right,
                        })
                        .unwrap_or_else(|error| panic!("column alignment: {error}")),
                );
            },
            BatchSize::PerIteration,
        );
    });

    let mut service = DocumentLayoutService::new();
    let mut catalog = FontCatalog::system().unwrap_or_else(|error| panic!("font catalog: {error}"));
    let mut session = Session::new(document).unwrap_or_else(|error| panic!("session: {error}"));
    let style = ShapingStyle::new(FONT_SIZE_CENTIPOINTS);
    let previous = service
        .layout_session(&session, &mut catalog, &style)
        .unwrap_or_else(|error| panic!("initial table layout: {error}"));
    session
        .run(Command::SetAlignment(BlockAlignment::Right))
        .unwrap_or_else(|error| panic!("cell alignment: {error}"));

    group.bench_function("relayout_without_reuse", |bencher| {
        bencher.iter(|| {
            let snapshot = service
                .layout_session(&session, &mut catalog, &style)
                .unwrap_or_else(|error| panic!("table relayout: {error}"));
            black_box(snapshot.pages.len());
        });
    });
    group.bench_function("relayout_with_reuse", |bencher| {
        bencher.iter(|| {
            let snapshot = service
                .layout_session_reusing_all_paragraphs(&session, &previous, &mut catalog, &style)
                .unwrap_or_else(|error| panic!("incremental table relayout: {error}"));
            black_box(snapshot.pages.len());
        });
    });
    group.finish();
}

fn report_column_alignment_size(document: &Document) {
    let mut explicit_cells = document.clone();
    let Block::Table(table) = std::sync::Arc::make_mut(&mut explicit_cells.body[0]) else {
        panic!("fixture must contain one table");
    };
    for row in &mut table.rows {
        row.cells[0].alignment = Some(BlockAlignment::Right);
    }
    let mut ranged = Session::new(document.clone())
        .unwrap_or_else(|error| panic!("range size fixture: {error}"));
    ranged
        .run(Command::SetTableRangeAlignment {
            axis: TableAlignmentAxis::Column,
            range: 0..1,
            alignment: BlockAlignment::Right,
        })
        .unwrap_or_else(|error| panic!("column alignment: {error}"));

    let cdoc_size = |document: Document| {
        let file = CdocFile::new(document).unwrap_or_else(|error| panic!("valid CDOC: {error}"));
        file.to_bytes()
            .unwrap_or_else(|error| panic!("CDOC bytes: {error}"))
            .len()
    };
    eprintln!(
        "saved CDOC bytes (unstyled / explicit cells / column range): {} / {} / {}",
        cdoc_size(document.clone()),
        cdoc_size(explicit_cells),
        cdoc_size(ranged.document().clone()),
    );
}

criterion_group!(benches, benchmark_table_layout);
criterion_main!(benches);
