//! 恢复条目、冲突快照与恢复会话的 FFI 持久化边界。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::{
    DocumentRuntime, DocumentWriteBatch, bridge, json_result, register_prepared_document,
    status_error, status_ok,
};
use caret_app::document_recovery::DocumentRecoveryCoordinator;
pub(crate) use caret_app::document_recovery::RecoveryUpdateGate;
use caret_app::document_recovery::{
    DocumentWriteCompletion, DocumentWriteCompletionDisposition, DocumentWriteKind,
    RecoverySaveCompletion, RecoverySessionBinding,
};
use caret_app::document_storage::DocumentStorage;
use std::path::Path;
#[cfg(test)]
use std::sync::Mutex;

pub(super) const RECOVERY_COORDINATOR: DocumentRecoveryCoordinator = DocumentRecoveryCoordinator;

#[cfg(test)]
pub(crate) static RECOVERY_TEST_CONFIGURATION: Mutex<()> = Mutex::new(());

#[cfg(test)]
fn existing_recovery_update_gate(id: &str) -> Result<std::sync::Arc<RecoveryUpdateGate>, String> {
    RECOVERY_COORDINATOR.existing_gate(id)
}

pub(super) fn configured_recovery_storage()
-> Result<caret_app::document_recovery::DocumentRecoveryStorage, String> {
    RECOVERY_COORDINATOR.configured_startup_storage()
}

/// 将写入结果交由应用层仲裁，再把有类型的结果投影为 FFI 返回值。
pub(super) struct DocumentWriteResult<'a> {
    pub(super) kind: DocumentWriteKind,
    pub(super) session_generation: u64,
    pub(super) document_revision: u64,
    pub(super) history_state_id: u64,
    pub(super) path: &'a str,
    pub(super) content_digest: &'a str,
    pub(super) succeeded: bool,
}

pub(super) fn document_write_finished(
    runtime: &mut DocumentRuntime,
    result: DocumentWriteResult<'_>,
) -> bridge::JsonResult {
    let DocumentWriteResult {
        kind,
        session_generation,
        document_revision,
        history_state_id,
        path,
        content_digest,
        succeeded,
    } = result;
    let now = runtime.monotonic_origin.elapsed();
    let storage = configured_recovery_storage().ok();
    let disposition = match &mut runtime.runtime {
        Ok(session) => RECOVERY_COORDINATOR.document_write_finished(DocumentWriteCompletion {
            session,
            lifecycle: &mut runtime.lifecycle,
            storage: storage.as_ref(),
            binding: RecoverySessionBinding {
                lease: &mut runtime.recovery_lease,
                generation: &mut runtime.recovery_binding_generation,
                update_gate: &mut runtime.recovery_update_gate,
            },
            kind,
            save: RecoverySaveCompletion {
                session_generation,
                document_revision,
                history_state_id,
            },
            path: Path::new(path),
            content_digest,
            succeeded,
            now,
        }),
        Err(error) => return json_result(Err(error.clone())),
    };
    match disposition {
        DocumentWriteCompletionDisposition::Stale => {
            json_result(Err("document.stale_save_completion".to_owned()))
        }
        DocumentWriteCompletionDisposition::Deadline(deadline) => {
            super::autosave::lifecycle_deadline_result(deadline)
        }
        DocumentWriteCompletionDisposition::Status => super::document_status_json(runtime),
    }
}

/// 由宿主注入 AppLocalDataLocation；恢复策略仍由 Rust 存储服务管理。
pub(crate) fn configure_document_recovery(root: String) -> bridge::FfiStatus {
    let directory = Path::new(&root).join("recovery");
    RECOVERY_COORDINATOR
        .configure_startup_storage(directory)
        .map_or_else(status_error, |_| status_ok())
}

/// 返回恢复条目的轻量元数据，不读取正文负载。
pub(crate) fn recovery_entries_json() -> bridge::JsonResult {
    let entries = match RECOVERY_COORDINATOR.scan_startup_entries() {
        Ok(entries) => entries,
        Err(error) => return json_result(Err(error)),
    };
    let values: Vec<_> = entries
        .into_iter()
        .map(|entry| {
            serde_json::json!({
                "id": entry.id,
                "kind": match entry.kind {
                    caret_app::document_recovery::RecoveryKind::LocalDocument => "local_document",
                    caret_app::document_recovery::RecoveryKind::ExternalVersion => "external_version",
                },
                "originalPath": entry.original_path,
                "baselineDigest": entry.baseline_digest,
                "createdUnixSeconds": entry.created_unix_seconds,
                "updatedUnixSeconds": entry.updated_unix_seconds,
            })
        })
        .collect();
    json_result(Ok(serde_json::Value::Array(values).to_string()))
}

/// 在 worker 中将备份的外部原始字节导出到用户明确选择的路径。
pub(crate) fn export_recovery(id: String, path: String) -> bridge::FfiStatus {
    let storage = match configured_recovery_storage() {
        Ok(storage) => storage,
        Err(error) => return status_error(error),
    };
    storage
        .export_external(&id, Path::new(&path))
        .err()
        .map_or_else(status_ok, |error| status_error(error.to_string()))
}

/// 丢弃用户明确选择的本地恢复项。
pub(crate) fn discard_recovery(id: String) -> bridge::FfiStatus {
    let storage = match configured_recovery_storage() {
        Ok(storage) => storage,
        Err(error) => return status_error(error),
    };
    match storage.remove(&id) {
        Ok(()) => {
            RECOVERY_COORDINATOR.forget_gate(&id);
            status_ok()
        }
        Err(error) => status_error(error.to_string()),
    }
}

/// 用户在关闭确认中选择丢弃文档时，先删除恢复项再解除会话绑定。
pub(crate) fn discard_document_recovery(runtime: &mut DocumentRuntime) -> bridge::FfiStatus {
    let session = match &mut runtime.runtime {
        Ok(session) => session,
        Err(error) => return status_error(error),
    };
    if session.recovery_id().is_none() {
        return status_ok();
    }
    let storage = match configured_recovery_storage() {
        Ok(storage) => storage,
        Err(error) => return status_error(error),
    };
    RECOVERY_COORDINATOR
        .cleanup_bound_session(
            &storage,
            session,
            &mut runtime.lifecycle,
            &mut RecoverySessionBinding {
                lease: &mut runtime.recovery_lease,
                generation: &mut runtime.recovery_binding_generation,
                update_gate: &mut runtime.recovery_update_gate,
            },
        )
        .map_or_else(|error| status_error(error.to_string()), |_| status_ok())
}

/// 在后台将恢复会话的最新 `.cdoc` 字节更新至原恢复项。
#[cfg(test)]
pub(crate) fn update_recovery_document(
    id: String,
    original_path: String,
    baseline_digest: String,
    binding_generation: u64,
    document_generation: u64,
    bytes: Vec<u8>,
) -> String {
    update_recovery_document_with_binding(
        id,
        original_path,
        baseline_digest,
        binding_generation,
        document_generation,
        false,
        bytes,
    )
    .status
    .code
}

/// 后台按 ID gate 串行执行必要的重绑与快照更新，结果携带可安装的持久化代际。
pub(crate) fn update_recovery_document_for_snapshot(
    id: String,
    original_path: String,
    baseline_digest: String,
    binding_generation: u64,
    document_generation: u64,
    rebind_pending: bool,
    bytes: Vec<u8>,
) -> bridge::RecoveryUpdateResult {
    update_recovery_document_with_binding(
        id,
        original_path,
        baseline_digest,
        binding_generation,
        document_generation,
        rebind_pending,
        bytes,
    )
}

fn update_recovery_document_with_binding(
    id: String,
    original_path: String,
    baseline_digest: String,
    captured_binding_generation: u64,
    document_generation: u64,
    rebind_requested: bool,
    bytes: Vec<u8>,
) -> bridge::RecoveryUpdateResult {
    let fail = |binding_generation, error: String| bridge::RecoveryUpdateResult {
        binding_generation,
        superseded: false,
        status: if error.is_empty() {
            status_ok()
        } else {
            status_error(error)
        },
    };
    let gate = match RECOVERY_COORDINATOR.existing_gate(&id) {
        Ok(gate) => gate,
        Err(error) => return fail(captured_binding_generation, error),
    };
    let storage = match configured_recovery_storage() {
        Ok(storage) => storage,
        Err(error) => return fail(captured_binding_generation, error),
    };
    let outcome = RECOVERY_COORDINATOR.update_snapshot(
        &storage,
        &gate,
        &id,
        caret_app::document_recovery::RecoverySnapshotIdentity::new(
            Path::new(&original_path),
            (!baseline_digest.is_empty()).then_some(baseline_digest.as_str()),
            captured_binding_generation,
            document_generation,
        ),
        rebind_requested,
        &bytes,
    );
    bridge::RecoveryUpdateResult {
        binding_generation: outcome.binding_generation,
        superseded: outcome.superseded,
        status: if outcome.error.is_empty() {
            status_ok()
        } else {
            status_error(outcome.error)
        },
    }
}

/// 在 worker 中准备本地恢复文档；安装后仍为未命名、dirty 会话。
pub(crate) fn prepare_recovery_document(
    id: String,
    expected_session_generation: u64,
    expected_document_generation: u64,
    layout_threads: u32,
) -> bridge::DocumentOpenResult {
    let result = (|| {
        let storage = configured_recovery_storage()?;
        let prepared_recovery = RECOVERY_COORDINATOR.prepare_recovery(
            &storage,
            &id,
            expected_session_generation,
            (layout_threads != 0).then_some(layout_threads as usize),
        )?;
        let prepared = caret_app::document_recovery::PreparedDocument::recovered(
            prepared_recovery,
            storage,
            expected_session_generation,
            expected_document_generation,
        );
        register_prepared_document(prepared)
    })();
    match result {
        Ok((ticket, snapshot_json)) => bridge::DocumentOpenResult {
            ticket,
            snapshot_json,
            status: super::status_ok(),
        },
        Err(error) => bridge::DocumentOpenResult {
            ticket: 0,
            snapshot_json: String::new(),
            status: status_error(error),
        },
    }
}

/// 在 Rust 持有的串行批次中条件保存，仅在成功后推进基线。
pub(crate) fn write_document_file_checked_in_batch(
    batch: &DocumentWriteBatch,
    path: String,
    bytes: Vec<u8>,
    baseline_digest: String,
    recovery_binding: bridge::DocumentSaveRecoveryBinding,
    document_generation: u64,
) -> bridge::DocumentWriteResult {
    let target = Path::new(&path);
    let recovery_original_path = if recovery_binding.original_path.is_empty() {
        target
    } else {
        Path::new(&recovery_binding.original_path)
    };
    let recovery_baseline_digest = (!recovery_binding.baseline_digest.is_empty())
        .then_some(recovery_binding.baseline_digest.as_str());
    let recovery_storage = configured_recovery_storage().ok();
    let outcome = RECOVERY_COORDINATOR.save_checked(
        &DocumentStorage,
        recovery_storage.as_ref(),
        caret_app::document_recovery::CheckedRecoverySave {
            target,
            bytes: &bytes,
            baseline_digest: &baseline_digest,
            recovery_original_path,
            recovery_baseline_digest,
            batch: &batch.storage,
            recovery_id: (!recovery_binding.id.is_empty()).then_some(recovery_binding.id.as_str()),
            binding_generation: recovery_binding.generation,
            document_revision: document_generation,
        },
    );
    finish_write_document_result(path, baseline_digest, recovery_binding, outcome)
}

/// 使用内部受信载荷在 Rust 持有的串行批次中条件保存，跳过重复 `open(bytes)` 与摘要重算。
pub(crate) fn write_document_trusted_checked_in_batch(
    batch: &DocumentWriteBatch,
    path: String,
    payload: &super::TrustedSavePayload,
    baseline_digest: String,
    recovery_binding: bridge::DocumentSaveRecoveryBinding,
    document_generation: u64,
) -> bridge::DocumentWriteResult {
    let Some(trusted_payload) = payload.0.as_ref() else {
        return bridge::DocumentWriteResult {
            conflict: false,
            replace_allowed: false,
            recovery_binding,
            recovery_created: false,
            status: status_error("document.invalid_trusted_snapshot"),
        };
    };
    let target = Path::new(&path);
    let recovery_original_path = if recovery_binding.original_path.is_empty() {
        target
    } else {
        Path::new(&recovery_binding.original_path)
    };
    let recovery_baseline_digest = (!recovery_binding.baseline_digest.is_empty())
        .then_some(recovery_binding.baseline_digest.as_str());
    let recovery_storage = configured_recovery_storage().ok();
    let outcome = RECOVERY_COORDINATOR.save_checked_trusted(
        &DocumentStorage,
        recovery_storage.as_ref(),
        caret_app::document_recovery::CheckedTrustedRecoverySave {
            target,
            payload: trusted_payload,
            baseline_digest: &baseline_digest,
            recovery_original_path,
            recovery_baseline_digest,
            batch: &batch.storage,
            recovery_id: (!recovery_binding.id.is_empty()).then_some(recovery_binding.id.as_str()),
            binding_generation: recovery_binding.generation,
            document_revision: document_generation,
        },
    );
    finish_write_document_result(path, baseline_digest, recovery_binding, outcome)
}

fn finish_write_document_result(
    path: String,
    baseline_digest: String,
    mut recovery_binding: bridge::DocumentSaveRecoveryBinding,
    outcome: caret_app::document_recovery::CheckedRecoverySaveOutcome,
) -> bridge::DocumentWriteResult {
    let recovery_id = outcome.recovery_id.unwrap_or_default();
    if outcome.recovery_created && !recovery_id.is_empty() {
        recovery_binding.original_path = path;
        recovery_binding.baseline_digest = baseline_digest;
    }
    recovery_binding.id = recovery_id;
    bridge::DocumentWriteResult {
        conflict: outcome.conflict,
        replace_allowed: outcome.replace_allowed,
        recovery_binding,
        recovery_created: outcome.recovery_created,
        status: outcome.error.map_or_else(status_ok, status_error),
    }
}

/// 显式 Save As 仍可覆盖目标；成功后把本次实际内容登记为批次基线。
pub(crate) fn write_document_file_in_batch(
    batch: &DocumentWriteBatch,
    path: String,
    bytes: Vec<u8>,
) -> bridge::FfiStatus {
    DocumentStorage
        .save_snapshot_unconditionally_in_batch(&batch.storage, Path::new(&path), &bytes)
        .err()
        .map_or_else(status_ok, |error| status_error(error.to_string()))
}

/// 使用内部受信载荷执行显式 Save As 覆盖，复用预计算摘要更新批次基线。
pub(crate) fn write_document_trusted_in_batch(
    batch: &DocumentWriteBatch,
    path: String,
    payload: &super::TrustedSavePayload,
) -> bridge::FfiStatus {
    let Some(trusted_payload) = payload.0.as_ref() else {
        return status_error("document.invalid_trusted_snapshot");
    };
    DocumentStorage
        .save_trusted_snapshot_unconditionally_in_batch(
            &batch.storage,
            Path::new(&path),
            trusted_payload,
        )
        .err()
        .map_or_else(status_ok, |error| status_error(error.to_string()))
}

/// 只释放尚未绑定的新租约，不删除可供恢复的条目。
pub(crate) fn cancel_pending_recovery_lease(id: String) {
    RECOVERY_COORDINATOR.cancel_pending_lease(&id);
}

/// 将写前冲突生成的恢复副本绑定至当前会话，后续编辑可更新同一条目。
pub(crate) fn set_document_recovery_id(
    runtime: &mut DocumentRuntime,
    session_generation: u64,
    source_revision: u64,
    expected_binding_generation: u64,
    id: String,
    original_path: String,
    baseline_digest: String,
) -> bridge::FfiStatus {
    let baseline_digest = (!baseline_digest.is_empty()).then_some(baseline_digest);
    let storage = match configured_recovery_storage() {
        Ok(storage) => storage,
        Err(error) => return status_error(error),
    };
    let session = match &mut runtime.runtime {
        Ok(session) => session,
        Err(error) => return status_error(error),
    };
    RECOVERY_COORDINATOR
        .bind_session(caret_app::document_recovery::RecoverySessionBind {
            storage: &storage,
            session,
            lifecycle: &mut runtime.lifecycle,
            binding: caret_app::document_recovery::RecoverySessionBinding {
                lease: &mut runtime.recovery_lease,
                generation: &mut runtime.recovery_binding_generation,
                update_gate: &mut runtime.recovery_update_gate,
            },
            session_generation,
            source_revision,
            expected_binding_generation,
            id,
            original_path: Path::new(&original_path),
            baseline_digest: baseline_digest.clone(),
            now: runtime.monotonic_origin.elapsed(),
        })
        .map_or_else(status_error, |_| status_ok())
}

/// 用户确认替换冲突版本前，先把当前外部原始字节存入恢复区再原子写回。
pub(crate) fn write_document_file_replace_external(
    batch: &DocumentWriteBatch,
    path: String,
    bytes: Vec<u8>,
) -> bridge::FfiStatus {
    let target = Path::new(&path);
    let storage = configured_recovery_storage().ok();
    RECOVERY_COORDINATOR
        .replace_external(
            &DocumentStorage,
            &batch.storage,
            storage.as_ref(),
            target,
            &bytes,
        )
        .err()
        .map_or_else(status_ok, status_error)
}

/// 使用内部受信载荷覆盖外部冲突文件，先备份外部原始字节。
pub(crate) fn write_document_trusted_replace_external(
    batch: &DocumentWriteBatch,
    path: String,
    payload: &super::TrustedSavePayload,
) -> bridge::FfiStatus {
    let Some(trusted_payload) = payload.0.as_ref() else {
        return status_error("document.invalid_trusted_snapshot");
    };
    let target = Path::new(&path);
    let storage = configured_recovery_storage().ok();
    RECOVERY_COORDINATOR
        .replace_external_trusted(
            &DocumentStorage,
            &batch.storage,
            storage.as_ref(),
            target,
            trusted_payload,
        )
        .err()
        .map_or_else(status_ok, status_error)
}

/// 保存成功后推进对应会话的保存点，并按需移除恢复副本。
pub(crate) fn mark_document_saved_json(
    runtime: &mut DocumentRuntime,
    session_generation: u64,
    document_generation: u64,
    history_state_id: u64,
    path: String,
    content_digest: String,
) -> bridge::JsonResult {
    document_write_finished(
        runtime,
        DocumentWriteResult {
            kind: DocumentWriteKind::Manual,
            session_generation,
            document_revision: document_generation,
            history_state_id,
            path: &path,
            content_digest: &content_digest,
            succeeded: true,
        },
    )
}

#[cfg(test)]
mod tests;
