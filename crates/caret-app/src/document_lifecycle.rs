//! 协调单文档的自动保存与恢复快照刷新策略。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use crate::autosave::{AutoSaveDeadline, AutoSavePolicy};
use crate::document_recovery::RecoveryUpdateGate;
use crate::document_session::DocumentSessionService;
use crate::document_view::DocumentViewRuntime;
use std::time::Duration;

mod auto_save_preference;
use auto_save_preference::AutoSavePathRequest;
pub use auto_save_preference::{AutoSavePreferenceIntent, AutoSavePreferenceOutcome};

/// 需要由宿主单次唤醒的文档生命周期任务。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentLifecycleDeadline {
    /// 将当前文档快照写入用户文件。
    AutoSave(AutoSaveDeadline),
    /// 将当前文档快照刷新到恢复存储。
    RecoveryUpdate(AutoSaveDeadline),
}

impl DocumentLifecycleDeadline {
    /// 返回此任务所绑定的会话代际。
    pub const fn session_generation(self) -> u64 {
        match self {
            Self::AutoSave(deadline) | Self::RecoveryUpdate(deadline) => {
                deadline.session_generation
            }
        }
    }

    /// 返回此任务的策略代际。
    pub const fn generation(self) -> u64 {
        match self {
            Self::AutoSave(deadline) | Self::RecoveryUpdate(deadline) => deadline.generation,
        }
    }

    /// 返回距任务执行时间的剩余时长。
    pub const fn delay(self) -> Duration {
        match self {
            Self::AutoSave(deadline) | Self::RecoveryUpdate(deadline) => deadline.delay,
        }
    }

    /// 指示任务是否刷新恢复副本。
    pub const fn is_recovery_update(self) -> bool {
        matches!(self, Self::RecoveryUpdate(_))
    }
}

/// 应用层协调两个文档保存策略；宿主只负责按返回 deadline 唤醒和执行 I/O。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentLifecycleService {
    auto_save: AutoSavePolicy,
    recovery_update: AutoSavePolicy,
    math_source_draft_pending: bool,
    auto_save_path: Option<AutoSavePathRequest>,
    auto_save_path_generation: u64,
}

impl DocumentLifecycleService {
    /// 为新文档会话创建关闭状态的生命周期服务。
    pub const fn new(session_generation: u64) -> Self {
        Self {
            auto_save: AutoSavePolicy::new(session_generation),
            recovery_update: AutoSavePolicy::new(session_generation),
            math_source_draft_pending: false,
            auto_save_path: None,
            auto_save_path_generation: 0,
        }
    }

    /// 文档会话替换时使两个策略的旧唤醒同时失效。
    pub fn set_session(&mut self, session_generation: u64, has_recovery: bool) {
        self.set_session_generation(session_generation, has_recovery);
        self.math_source_draft_pending = false;
    }

    /// 文档修订代际回绕时重置异步身份，同时保留当前源码草稿状态。
    pub fn set_session_generation(&mut self, session_generation: u64, has_recovery: bool) {
        self.auto_save_path = None;
        self.auto_save.set_session_generation(session_generation);
        self.recovery_update
            .set_session_generation(session_generation);
        self.recovery_update.set_enabled(has_recovery);
    }

    /// 切换用户自动保存设置，并在需要时安排当前 dirty revision。
    pub fn set_auto_save_enabled(
        &mut self,
        enabled: bool,
        dirty_revision: Option<u64>,
        now: Duration,
    ) {
        let changed = self.auto_save.set_enabled(enabled);
        if enabled
            && changed
            && let Some(revision) = dirty_revision
        {
            let _ = self.auto_save.resume_dirty_revision(revision, now);
        }
    }

    /// 记录文档修改，并仅在当前会话绑定恢复项时刷新恢复策略。
    pub fn edited(&mut self, revision: u64, has_recovery: bool, now: Duration) {
        let _ = self.auto_save.edited(revision, now);
        if has_recovery {
            let _ = self.recovery_update.edited(revision, now);
        }
    }

    /// 执行一条编辑命令，并根据命令后的会话状态推进保存与恢复策略。
    ///
    /// 时间源只在文档修订改变后、命令已返回时读取；命令返回错误但确已改变文档时仍会排期。
    pub fn run_edit_command<T>(
        &mut self,
        session: &mut DocumentSessionService,
        recovery_gate: Option<&RecoveryUpdateGate>,
        operation: impl FnOnce(&mut DocumentViewRuntime) -> Result<T, String>,
        now: impl FnOnce() -> Duration,
    ) -> Result<T, String> {
        let before_revision = session.document_generation();
        let before_draft_pending = session.has_uncommitted_math_source_draft();
        let result = operation(session.view_mut());
        let after_revision = session.document_generation();
        if after_revision != before_revision {
            self.edit_command_revision_changed(
                session,
                recovery_gate,
                before_revision,
                after_revision,
                now,
            );
        }
        let pending = session.has_uncommitted_math_source_draft();
        if pending != before_draft_pending {
            self.set_math_source_draft_pending(pending, session.is_dirty());
        }
        result
    }

    /// 处理编辑命令完成后的修订事件；可用于验证代际回绕边界。
    pub fn edit_command_revision_changed(
        &mut self,
        session: &mut DocumentSessionService,
        recovery_gate: Option<&RecoveryUpdateGate>,
        before_revision: u64,
        after_revision: u64,
        now: impl FnOnce() -> Duration,
    ) {
        let has_recovery = session.recovery_id().is_some();
        if after_revision < before_revision {
            let next_session_generation = session.advance_session_generation();
            let session_generation =
                next_session_generation.unwrap_or(session.session_generation());
            self.set_session_generation(session_generation, has_recovery);
            if has_recovery && let Some(gate) = recovery_gate {
                gate.mark_rebind_pending(after_revision);
            }
        } else if has_recovery && let Some(gate) = recovery_gate {
            gate.advance_pending_revision(after_revision);
        }
        self.edited(after_revision, has_recovery, now());
    }

    /// 草稿期间隐藏 deadline 并使旧 timer 身份失效；底层排期保留到草稿结束。
    pub fn set_math_source_draft_pending(&mut self, pending: bool, document_dirty: bool) {
        if self.math_source_draft_pending == pending {
            return;
        }
        self.math_source_draft_pending = pending;
        self.auto_save.invalidate_deadline_callbacks();
        self.recovery_update.invalidate_deadline_callbacks();
        if !pending && !document_dirty {
            self.auto_save.cancel_deadline();
        }
        // 即使撤销回保存点，恢复副本仍可能需要写入该修订。
    }

    /// 选择最早的唤醒；时间相同则优先保存用户文件。
    pub fn next_deadline(&self, now: Duration) -> Option<DocumentLifecycleDeadline> {
        if self.math_source_draft_pending {
            return None;
        }
        match (
            self.auto_save.deadline(now),
            self.recovery_update.deadline(now),
        ) {
            (Some(auto_save), Some(recovery)) if recovery.delay < auto_save.delay => {
                Some(DocumentLifecycleDeadline::RecoveryUpdate(recovery))
            }
            (Some(auto_save), _) => Some(DocumentLifecycleDeadline::AutoSave(auto_save)),
            (None, Some(recovery)) => Some(DocumentLifecycleDeadline::RecoveryUpdate(recovery)),
            (None, None) => None,
        }
    }

    /// 校验并消费 AutoSave 唤醒，返回应捕获的文档 revision。
    pub fn auto_save_deadline_fired(
        &mut self,
        session_generation: u64,
        generation: u64,
        now: Duration,
    ) -> Option<u64> {
        if self.math_source_draft_pending {
            return None;
        }
        self.auto_save
            .deadline_fired(session_generation, generation, now)
    }

    /// 校验并消费恢复快照唤醒，返回应捕获的文档 revision。
    pub fn recovery_deadline_fired(
        &mut self,
        session_generation: u64,
        generation: u64,
        now: Duration,
    ) -> Option<u64> {
        if self.math_source_draft_pending {
            return None;
        }
        self.recovery_update
            .deadline_fired(session_generation, generation, now)
    }

    /// 报告 AutoSave 写入结果并返回可能的新 deadline。
    pub fn auto_save_finished(
        &mut self,
        revision: u64,
        succeeded: bool,
        now: Duration,
    ) -> Option<DocumentLifecycleDeadline> {
        let _ = self.auto_save.save_finished(revision, succeeded, now);
        self.next_deadline(now)
    }

    /// 报告恢复快照写入结果并返回可能的新 deadline。
    pub fn recovery_update_finished(
        &mut self,
        revision: u64,
        succeeded: bool,
        now: Duration,
    ) -> Option<DocumentLifecycleDeadline> {
        let _ = self.recovery_update.save_finished(revision, succeeded, now);
        self.next_deadline(now)
    }

    /// 旧恢复快照完成后，为期间产生的新修订恢复唤醒。
    pub fn resume_recovery_revision(&mut self, revision: u64, now: Duration) {
        let _ = self.recovery_update.resume_dirty_revision(revision, now);
    }

    /// 手动保存覆盖待执行的 AutoSave revision 时取消重复写入。
    pub fn manually_saved(&mut self, revision: u64) {
        self.auto_save.manually_saved(revision);
    }

    /// 同步当前恢复绑定状态，避免无恢复项时继续刷新恢复文件。
    pub fn set_recovery_enabled(&mut self, enabled: bool) {
        self.recovery_update.set_enabled(enabled);
    }

    /// 恢复项身份变化时，使旧 ID 的在途完成不能消费新 ID 的排期。
    pub fn recovery_binding_changed(&mut self) {
        self.recovery_update.reset_pending_work();
    }
}

#[cfg(test)]
mod tests;
