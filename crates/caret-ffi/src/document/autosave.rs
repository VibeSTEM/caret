//! 文档 AutoSave deadline、revision 合并与异步写入回报。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::recovery::{DocumentWriteResult, document_write_finished};
use super::{
    DocumentRuntime, bridge, document_save_snapshot, document_save_trusted_snapshot,
    empty_save_snapshot, empty_trusted_save_snapshot, json_result, stale_deadline_snapshot,
    stale_deadline_trusted_snapshot, status_error, status_ok,
};
use crate::settings::SettingsRuntime;
use caret_app::document_lifecycle::{
    AutoSavePreferenceIntent, AutoSavePreferenceOutcome, DocumentLifecycleDeadline,
};
use caret_app::document_recovery::DocumentWriteKind;
use caret_app::document_session::DocumentSessionService;
use std::path::Path;

pub(crate) fn auto_save_preference(
    runtime: &mut DocumentRuntime,
    settings: &mut SettingsRuntime,
    intent: bridge::AutoSavePreferenceIntent,
) -> bridge::AutoSavePreferenceResult {
    let outcome = (|| {
        let session = runtime.runtime.as_ref().map_err(Clone::clone)?;
        let intent = match intent {
            bridge::AutoSavePreferenceIntent::Enable => AutoSavePreferenceIntent::Enable,
            bridge::AutoSavePreferenceIntent::Disable => AutoSavePreferenceIntent::Disable,
            bridge::AutoSavePreferenceIntent::Startup => AutoSavePreferenceIntent::Startup,
            bridge::AutoSavePreferenceIntent::Sync => AutoSavePreferenceIntent::Sync,
            bridge::AutoSavePreferenceIntent::CancelPath => AutoSavePreferenceIntent::CancelPath,
            _ => return Err("autosave.invalid_preference_intent".to_owned()),
        };
        runtime.lifecycle.auto_save_preference(
            session,
            &mut settings.runtime,
            intent,
            runtime.monotonic_origin.elapsed(),
        )
    })();
    preference_result(settings, outcome)
}

pub(crate) fn begin_auto_save_path(runtime: &mut DocumentRuntime) -> u64 {
    runtime.lifecycle.begin_auto_save_path().unwrap_or(0)
}

pub(crate) fn finish_auto_save_path(
    runtime: &mut DocumentRuntime,
    settings: &mut SettingsRuntime,
    attempt: u64,
    path: &str,
) -> bridge::AutoSavePreferenceResult {
    let outcome = (|| {
        let session = runtime.runtime.as_ref().map_err(Clone::clone)?;
        runtime.lifecycle.finish_auto_save_path(
            session,
            &mut settings.runtime,
            attempt,
            (!path.is_empty()).then(|| Path::new(path)),
            runtime.monotonic_origin.elapsed(),
        )
    })();
    preference_result(settings, outcome)
}

pub(crate) fn auto_save_can_flush(runtime: &DocumentRuntime) -> bool {
    runtime
        .runtime
        .as_ref()
        .is_ok_and(|session| runtime.lifecycle.auto_save_can_flush(session))
}

fn preference_result(
    settings: &SettingsRuntime,
    result: Result<AutoSavePreferenceOutcome, String>,
) -> bridge::AutoSavePreferenceResult {
    use AutoSavePreferenceOutcome::{Changed, ChoosePath};
    let changed = result == Ok(Changed);
    let warning = if changed {
        settings.runtime.persistence_warning().unwrap_or_default()
    } else {
        ""
    };
    bridge::AutoSavePreferenceResult {
        needs_path: result == Ok(ChoosePath),
        changed,
        status: result.map_or_else(status_error, |_| status_ok()),
        warning: warning.to_owned(),
    }
}

pub(crate) fn set_document_auto_save_enabled(runtime: &mut DocumentRuntime, enabled: bool) {
    let dirty_revision = runtime
        .runtime
        .as_ref()
        .ok()
        .filter(|session| session.is_dirty())
        .map(DocumentSessionService::document_generation);
    runtime.lifecycle.set_auto_save_enabled(
        enabled,
        dirty_revision,
        runtime.monotonic_origin.elapsed(),
    );
}

/// 返回 Rust 决定的单次唤醒延迟及其会话/deadline generation。
pub(crate) fn auto_save_deadline_json(runtime: &DocumentRuntime) -> String {
    match &runtime.runtime {
        Ok(_session) => {
            let now = runtime.monotonic_origin.elapsed();
            runtime
                .lifecycle
                .next_deadline(now)
                .map(format_lifecycle_deadline)
                .unwrap_or_default()
        }
        Err(_) => String::new(),
    }
}

fn format_lifecycle_deadline(deadline: DocumentLifecycleDeadline) -> String {
    format_deadline(
        caret_app::autosave::AutoSaveDeadline {
            session_generation: deadline.session_generation(),
            generation: deadline.generation(),
            delay: deadline.delay(),
        },
        deadline.is_recovery_update(),
    )
}

pub(super) fn lifecycle_deadline_result(
    deadline: Option<DocumentLifecycleDeadline>,
) -> bridge::JsonResult {
    let payload = deadline
        .map(format_lifecycle_deadline)
        .unwrap_or_else(|| "null".to_owned());
    json_result(Ok(payload))
}

fn format_deadline(deadline: caret_app::autosave::AutoSaveDeadline, recovery: bool) -> String {
    format!(
        "{{\"sessionGeneration\":\"{}\",\"generation\":\"{}\",\"delayMs\":{},\"recovery\":{recovery}}}",
        deadline.session_generation,
        deadline.generation,
        deadline.delay.as_millis().min(u128::from(u64::MAX)) as u64,
    )
}

/// 处理恢复副本刷新唤醒；只捕获快照，不在 GUI 线程执行恢复文件 I/O。
pub(crate) fn recovery_update_deadline_fired(
    runtime: &mut DocumentRuntime,
    session_generation: u64,
    generation: u64,
) -> bridge::DocumentSaveSnapshot {
    let now = runtime.monotonic_origin.elapsed();
    let revision = runtime
        .lifecycle
        .recovery_deadline_fired(session_generation, generation, now);
    let Some(revision) = revision else {
        return stale_deadline_snapshot();
    };
    let snapshot = document_save_snapshot(runtime);
    if snapshot.status.code.is_empty()
        && snapshot.document_generation == revision
        && !snapshot.recovery_id.is_empty()
    {
        snapshot
    } else {
        let _ = runtime
            .lifecycle
            .recovery_update_finished(revision, false, now);
        empty_save_snapshot(if snapshot.status.code.is_empty() {
            status_error("recovery.stale_revision")
        } else {
            snapshot.status
        })
    }
}

/// 报告恢复文件刷新结果；失败不自动重试，后续编辑可再次触发。
#[cfg(test)]
pub(crate) fn recovery_update_write_finished(
    runtime: &mut DocumentRuntime,
    session_generation: u64,
    revision: u64,
    recovery_id: String,
    recovery_binding_generation: u64,
    succeeded: bool,
) -> bridge::JsonResult {
    recovery_update_write_finished_with_binding(
        runtime,
        session_generation,
        revision,
        recovery_id,
        recovery_binding_generation,
        recovery_binding_generation,
        succeeded,
    )
}

pub(crate) fn recovery_update_write_finished_with_binding(
    runtime: &mut DocumentRuntime,
    session_generation: u64,
    revision: u64,
    recovery_id: String,
    recovery_binding_generation: u64,
    worker_binding_generation: u64,
    succeeded: bool,
) -> bridge::JsonResult {
    let Some(gate) = runtime.recovery_update_gate.as_ref() else {
        return json_result(Err("document.stale_recovery_completion".to_owned()));
    };
    let now = runtime.monotonic_origin.elapsed();
    let session = match &runtime.runtime {
        Ok(session) => session,
        Err(error) => return json_result(Err(error.clone())),
    };
    match caret_app::document_recovery::DocumentRecoveryCoordinator.update_finished(
        caret_app::document_recovery::RecoveryUpdateCompletion {
            session,
            lifecycle: &mut runtime.lifecycle,
            gate,
            runtime_binding_generation: &mut runtime.recovery_binding_generation,
            session_generation,
            revision,
            recovery_id: &recovery_id,
            recovery_binding_generation,
            worker_binding_generation,
            succeeded,
            now,
        },
    ) {
        Ok(deadline) => lifecycle_deadline_result(deadline),
        Err(error) => json_result(Err(error.to_owned())),
    }
}

/// 校验 Qt 单次唤醒并在有效时捕获当前文档快照。
pub(crate) fn auto_save_deadline_fired(
    runtime: &mut DocumentRuntime,
    session_generation: u64,
    generation: u64,
) -> bridge::DocumentSaveSnapshot {
    let now = runtime.monotonic_origin.elapsed();
    let revision = runtime
        .lifecycle
        .auto_save_deadline_fired(session_generation, generation, now);
    let Some(revision) = revision else {
        return stale_deadline_snapshot();
    };
    let snapshot = document_save_snapshot(runtime);
    if snapshot.status.code.is_empty() && snapshot.document_generation == revision {
        snapshot
    } else {
        let _ = runtime.lifecycle.auto_save_finished(revision, false, now);
        empty_save_snapshot(if snapshot.status.code.is_empty() {
            status_error("autosave.stale_revision")
        } else {
            snapshot.status
        })
    }
}

/// 校验 Qt 单次唤醒并捕获带不透明受信载荷的自动保存快照。
pub(crate) fn auto_save_deadline_fired_trusted(
    runtime: &mut DocumentRuntime,
    session_generation: u64,
    generation: u64,
) -> bridge::DocumentTrustedSaveSnapshot {
    let now = runtime.monotonic_origin.elapsed();
    let revision = runtime
        .lifecycle
        .auto_save_deadline_fired(session_generation, generation, now);
    let Some(revision) = revision else {
        return stale_deadline_trusted_snapshot();
    };
    let snapshot = document_save_trusted_snapshot(runtime);
    if snapshot.status.code.is_empty() && snapshot.document_generation == revision {
        snapshot
    } else {
        let _ = runtime.lifecycle.auto_save_finished(revision, false, now);
        empty_trusted_save_snapshot(if snapshot.status.code.is_empty() {
            status_error("autosave.stale_revision")
        } else {
            snapshot.status
        })
    }
}

/// 报告 AutoSave 写入结果，成功时只推进该快照对应的保存点。
pub(crate) fn auto_save_write_finished(
    runtime: &mut DocumentRuntime,
    session_generation: u64,
    document_generation: u64,
    history_state_id: u64,
    path: String,
    content_digest: String,
    succeeded: bool,
) -> bridge::JsonResult {
    document_write_finished(
        runtime,
        DocumentWriteResult {
            kind: DocumentWriteKind::AutoSave,
            session_generation,
            document_revision: document_generation,
            history_state_id,
            path: &path,
            content_digest: &content_digest,
            succeeded,
        },
    )
}
