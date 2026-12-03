//! 验证编辑、预编辑与历史回放保持未改动块的共享身份。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use caret_doc::{Block, Document, NodeId, Paragraph};
use caret_engine::{Command, Session};
use std::sync::Arc;

#[test]
fn editing_preedit_and_history_share_unchanged_blocks() -> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::blank();
    let untouched = Arc::new(Block::Paragraph(Paragraph::empty(NodeId::generate())));
    document.body.push(Arc::clone(&untouched));
    let mut session = Session::new(document.clone())?;

    session.run(Command::InsertText("a".to_owned()))?;
    let edited = session.document().clone();
    assert!(!Arc::ptr_eq(&document.body[0], &edited.body[0]));
    assert!(Arc::ptr_eq(&untouched, &edited.body[1]));

    session.run(Command::UpdateComposition {
        id: 1,
        preedit: "ni".to_owned(),
    })?;
    let preview = session.composition_preview(2)?;
    assert_eq!(session.document(), &edited);
    assert!(!Arc::ptr_eq(&preview.document().body[0], &edited.body[0]));
    assert!(Arc::ptr_eq(&untouched, &preview.document().body[1]));
    session.run(Command::CancelComposition { id: 1 })?;

    assert!(session.run(Command::Undo)?.document_changed);
    assert_eq!(session.document(), &document);
    assert!(Arc::ptr_eq(&untouched, &session.document().body[1]));
    assert!(session.run(Command::Redo)?.document_changed);
    assert_eq!(session.document(), &edited);
    assert!(Arc::ptr_eq(&untouched, &session.document().body[1]));
    Ok(())
}
