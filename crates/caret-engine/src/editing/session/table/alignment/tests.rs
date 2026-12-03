//! 验证表格行列样式范围的编辑、边界变换和历史。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::*;
use crate::editing::Command;
use caret_doc::{Document, TableAlignmentRange};

fn session_with_table(rows: usize, columns: usize) -> Session {
    Session::new(Document {
        body: vec![Block::Table(empty_table(rows, columns)).into()],
        ..Document::blank()
    })
    .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error))
}

fn table_ranges(session: &Session) -> &[TableAlignmentRange] {
    let Block::Table(table) = &*session.document().body[0] else {
        panic!("expected table")
    };
    &table.alignment_ranges
}

fn set_range(
    session: &mut Session,
    axis: TableAlignmentAxis,
    start: usize,
    end: usize,
    alignment: BlockAlignment,
) -> Result<Effect, EditError> {
    session.run(Command::SetTableRangeAlignment {
        axis,
        range: start..end,
        alignment,
    })
}

#[test]
fn explicit_ranges_split_merge_overlap_by_axis_and_undo_redo() {
    let mut session = session_with_table(4, 4);
    set_range(
        &mut session,
        TableAlignmentAxis::Row,
        1,
        4,
        BlockAlignment::Center,
    )
    .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    set_range(
        &mut session,
        TableAlignmentAxis::Row,
        2,
        3,
        BlockAlignment::Left,
    )
    .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    set_range(
        &mut session,
        TableAlignmentAxis::Column,
        0,
        4,
        BlockAlignment::Right,
    )
    .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    assert_eq!(
        table_ranges(&session),
        &[
            TableAlignmentRange {
                axis: TableAlignmentAxis::Row,
                start: 1,
                end: 2,
                alignment: BlockAlignment::Center,
            },
            TableAlignmentRange {
                axis: TableAlignmentAxis::Row,
                start: 2,
                end: 3,
                alignment: BlockAlignment::Left,
            },
            TableAlignmentRange {
                axis: TableAlignmentAxis::Row,
                start: 3,
                end: 4,
                alignment: BlockAlignment::Center,
            },
            TableAlignmentRange {
                axis: TableAlignmentAxis::Column,
                start: 0,
                end: 4,
                alignment: BlockAlignment::Right,
            },
        ]
    );

    let effect = set_range(
        &mut session,
        TableAlignmentAxis::Row,
        1,
        4,
        BlockAlignment::Center,
    )
    .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    assert!(effect.reuse_shaped_paragraphs);
    assert_eq!(
        table_ranges(&session),
        &[
            TableAlignmentRange {
                axis: TableAlignmentAxis::Row,
                start: 1,
                end: 4,
                alignment: BlockAlignment::Center,
            },
            TableAlignmentRange {
                axis: TableAlignmentAxis::Column,
                start: 0,
                end: 4,
                alignment: BlockAlignment::Right,
            },
        ]
    );
    let generation = session.document_generation();
    assert!(
        !set_range(
            &mut session,
            TableAlignmentAxis::Row,
            1,
            4,
            BlockAlignment::Center,
        )
        .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error))
        .document_changed
    );
    assert_eq!(session.document_generation(), generation);

    assert!(
        session
            .run(Command::Undo)
            .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error))
            .reuse_shaped_paragraphs
    );
    assert_eq!(table_ranges(&session)[0].alignment, BlockAlignment::Center);
    assert_eq!(table_ranges(&session)[1].alignment, BlockAlignment::Left);
    assert!(
        session
            .run(Command::Redo)
            .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error))
            .reuse_shaped_paragraphs
    );
    assert_eq!(table_ranges(&session).len(), 2);
}

#[test]
fn row_and_column_insertions_and_deletions_transform_range_boundaries() {
    let mut session = session_with_table(3, 3);
    set_range(
        &mut session,
        TableAlignmentAxis::Row,
        0,
        2,
        BlockAlignment::Center,
    )
    .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    let before_focus = session.selection().focus.clone();
    session
        .run(Command::TableInsertRow(Direction::Forward))
        .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    assert_eq!(table_ranges(&session)[0].start, 0);
    assert_eq!(table_ranges(&session)[0].end, 3);
    session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    assert_eq!(table_ranges(&session)[0].end, 2);
    assert_eq!(session.selection().focus, before_focus);
    session
        .run(Command::Redo)
        .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    assert_eq!(table_ranges(&session)[0].end, 3);
    session
        .run(Command::TableDeleteRow)
        .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    assert_eq!(table_ranges(&session)[0].end, 2);

    let mut column_session = session_with_table(2, 3);
    set_range(
        &mut column_session,
        TableAlignmentAxis::Column,
        0,
        2,
        BlockAlignment::Right,
    )
    .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    column_session
        .run(Command::TableInsertColumn(Direction::Forward))
        .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    assert_eq!(table_ranges(&column_session)[0].end, 3);
    column_session
        .run(Command::Undo)
        .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    assert_eq!(table_ranges(&column_session)[0].end, 2);
    column_session
        .run(Command::Redo)
        .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    assert_eq!(table_ranges(&column_session)[0].end, 3);
}

#[test]
fn insertion_at_start_shifts_range_but_interior_insertion_inherits_it() {
    let initial = [TableAlignmentRange {
        axis: TableAlignmentAxis::Row,
        start: 1,
        end: 3,
        alignment: BlockAlignment::Center,
    }];
    let mut start_table = Table {
        id: NodeId::generate(),
        rows: empty_table(4, 1).rows,
        alignment_ranges: initial.to_vec(),
    };
    adjust_table_alignment_ranges(&mut start_table, TableAlignmentAxis::Row, 1, true);
    assert_eq!(start_table.alignment_ranges[0].start, 2);
    assert_eq!(start_table.alignment_ranges[0].end, 4);
    let mut end_table = Table {
        id: NodeId::generate(),
        rows: empty_table(4, 1).rows,
        alignment_ranges: initial.to_vec(),
    };
    adjust_table_alignment_ranges(&mut end_table, TableAlignmentAxis::Row, 3, true);
    assert_eq!(end_table.alignment_ranges, initial);

    let mut inner_table = Table {
        id: NodeId::generate(),
        rows: empty_table(4, 1).rows,
        alignment_ranges: vec![TableAlignmentRange {
            axis: TableAlignmentAxis::Row,
            start: 0,
            end: 3,
            alignment: BlockAlignment::Center,
        }],
    };
    adjust_table_alignment_ranges(&mut inner_table, TableAlignmentAxis::Row, 1, true);
    assert_eq!(inner_table.alignment_ranges[0].start, 0);
    assert_eq!(inner_table.alignment_ranges[0].end, 4);
}

#[test]
fn invalid_ranges_are_atomic_and_configured_range_prevents_empty_table_backspace() {
    let mut session = session_with_table(2, 2);
    let before = session.document().clone();
    assert!(
        set_range(
            &mut session,
            TableAlignmentAxis::Row,
            0,
            0,
            BlockAlignment::Left,
        )
        .is_err()
    );
    assert!(
        set_range(
            &mut session,
            TableAlignmentAxis::Column,
            0,
            3,
            BlockAlignment::Right,
        )
        .is_err()
    );
    assert_eq!(session.document(), &before);

    let mut session = session_with_table(1, 1);
    set_range(
        &mut session,
        TableAlignmentAxis::Row,
        0,
        1,
        BlockAlignment::Center,
    )
    .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    let effect = session
        .backspace_at_table_cell_start()
        .unwrap_or_else(|error| panic!("table alignment test failed: {:?}", error));
    assert!(effect.is_some());
    assert!(matches!(*session.document().body[0], Block::Table(_)));
    assert_eq!(table_ranges(&session).len(), 1);
}
