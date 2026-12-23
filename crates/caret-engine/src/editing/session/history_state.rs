//! 封装 Session 历史树、保存标识与输入合并代际。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::history::{self, RestoredHistoryTransition, SessionHistoryEdit};
use caret_doc::Document;
use std::sync::Arc;
use undo::History;

#[derive(Debug)]
pub(super) struct HistoryState {
    edits: History<SessionHistoryEdit>,
    state_id: u64,
    next_state_id: u64,
    estimated_bytes: usize,
    merge_epoch: u64,
}

pub(super) struct HistoryContents {
    edits: History<SessionHistoryEdit>,
    estimated_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HistoryIdentity {
    state_id: u64,
    next_state_id: u64,
    merge_epoch: u64,
}

impl HistoryIdentity {
    pub(super) fn state_id(self) -> u64 {
        self.state_id
    }
}

impl HistoryState {
    pub(super) fn new() -> Self {
        Self {
            edits: history::history(),
            state_id: 0,
            next_state_id: 1,
            estimated_bytes: 0,
            merge_epoch: 0,
        }
    }

    pub(super) fn clone_preserving_history(&self) -> Self {
        Self {
            edits: self.edits.clone(),
            state_id: self.state_id,
            next_state_id: self.next_state_id,
            estimated_bytes: self.estimated_bytes,
            merge_epoch: self.merge_epoch,
        }
    }

    pub(super) fn transaction_clone(&self) -> Self {
        Self {
            edits: history::history(),
            state_id: self.state_id,
            next_state_id: self.next_state_id,
            estimated_bytes: self.estimated_bytes,
            merge_epoch: self.merge_epoch,
        }
    }

    pub(super) fn state_id(&self) -> u64 {
        self.state_id
    }

    pub(super) fn merge_epoch(&self) -> u64 {
        self.merge_epoch
    }

    pub(super) fn identity(&self) -> HistoryIdentity {
        HistoryIdentity {
            state_id: self.state_id,
            next_state_id: self.next_state_id,
            merge_epoch: self.merge_epoch,
        }
    }

    pub(super) fn set_state_id(&mut self, state_id: u64) {
        self.state_id = state_id;
    }

    pub(super) fn set_merge_epoch(&mut self, merge_epoch: u64) {
        self.merge_epoch = merge_epoch;
    }

    pub(super) fn restore_identity(&mut self, identity: HistoryIdentity) {
        self.state_id = identity.state_id;
        self.next_state_id = identity.next_state_id;
        self.merge_epoch = identity.merge_epoch;
    }

    pub(super) fn restore_ids(&mut self, identity: HistoryIdentity) {
        self.state_id = identity.state_id;
        self.next_state_id = identity.next_state_id;
    }

    pub(super) fn can_undo(&self) -> bool {
        self.edits.can_undo()
    }

    pub(super) fn can_redo(&self) -> bool {
        self.edits.can_redo()
    }

    pub(super) fn candidate_restore(
        &self,
        redo: bool,
        document: &mut Arc<Document>,
    ) -> Option<RestoredHistoryTransition> {
        if redo && !self.can_redo() || !redo && !self.can_undo() {
            return None;
        }
        let head = self.edits.head().index;
        let edit_index = if redo { head } else { head.checked_sub(1)? };
        let mut candidate_edit = self.edits.get_entry(edit_index)?.as_ref().clone();
        let transition = if redo {
            undo::Edit::redo(&mut candidate_edit, document)
        } else {
            undo::Edit::undo(&mut candidate_edit, document)
        };
        Some(history::restore_history_transition(transition))
    }

    pub(super) fn commit_restore(
        &mut self,
        redo: bool,
        document: &mut Arc<Document>,
    ) -> Option<RestoredHistoryTransition> {
        let transition = if redo {
            self.edits.redo(document)
        } else {
            self.edits.undo(document)
        }?;
        Some(history::restore_history_transition(transition))
    }

    pub(super) fn record_edit(&mut self, document: &mut Arc<Document>, edit: SessionHistoryEdit) {
        let latest_edit_bytes = edit.estimated_bytes();
        let transition = self.edits.edit(document, edit.clone());
        self.state_id = transition.state_id;
        self.estimated_bytes = history::estimated_history_bytes(&self.edits);
        if self.estimated_bytes > history::history_memory_limit() {
            self.edits.clear();
            self.estimated_bytes = 0;
            if latest_edit_bytes <= history::history_memory_limit() {
                let transition = self.edits.edit(document, edit);
                self.state_id = transition.state_id;
                self.estimated_bytes = history::estimated_history_bytes(&self.edits);
                if self.estimated_bytes > history::history_memory_limit() {
                    self.edits.clear();
                    self.estimated_bytes = 0;
                }
            }
        }
    }

    pub(super) fn advance_merge_epoch(&mut self) {
        if let Some(next) = self.merge_epoch.checked_add(1) {
            self.merge_epoch = next;
        } else {
            self.edits.clear();
            self.estimated_bytes = 0;
            self.merge_epoch = 0;
        }
    }

    pub(super) fn allocate_state_id(&mut self) -> u64 {
        let state_id = self.next_state_id;
        if let Some(next) = state_id.checked_add(1) {
            self.next_state_id = next;
        } else {
            self.edits.clear();
            self.estimated_bytes = 0;
            self.next_state_id = 1;
        }
        state_id
    }

    pub(super) fn take_contents(&mut self) -> HistoryContents {
        HistoryContents {
            edits: std::mem::replace(&mut self.edits, history::history()),
            estimated_bytes: std::mem::replace(&mut self.estimated_bytes, 0),
        }
    }

    pub(super) fn install_contents(&mut self, contents: HistoryContents) {
        self.edits = contents.edits;
        self.estimated_bytes = contents.estimated_bytes;
    }

    pub(super) fn take_contents_from(&mut self, source: &mut Self) {
        self.install_contents(source.take_contents());
    }

    #[cfg(test)]
    pub(super) fn estimated_bytes(&self) -> usize {
        self.estimated_bytes
    }

    #[cfg(test)]
    pub(super) fn has_branches(&self) -> bool {
        self.edits.branches().next().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::super::Session;
    use crate::editing::Command;

    #[test]
    fn cached_history_estimate_matches_uncached_across_merge_undo_and_branch() {
        let mut session = Session::new(caret_doc::Document::blank())
            .unwrap_or_else(|error| panic!("blank session failed: {error}"));
        assert_eq!(session.history.estimated_bytes(), 0);
        for text in ["a", "b", "c"] {
            session
                .run(Command::InsertText(text.to_owned()))
                .unwrap_or_else(|error| panic!("insert failed: {error}"));
            assert_eq!(
                session.history.estimated_bytes(),
                super::history::estimated_history_bytes_uncached(&session.history.edits)
            );
        }
        session
            .run(Command::Undo)
            .unwrap_or_else(|error| panic!("undo failed: {error}"));
        session
            .run(Command::InsertText("x".to_owned()))
            .unwrap_or_else(|error| panic!("branch insert failed: {error}"));
        assert!(session.history.has_branches());
        assert_eq!(
            session.history.estimated_bytes(),
            super::history::estimated_history_bytes_uncached(&session.history.edits)
        );
    }
}
