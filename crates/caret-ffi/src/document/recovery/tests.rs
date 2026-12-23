//! 验证恢复文件命令的字节保全、会话租约与回滚。

use super::{
    RECOVERY_COORDINATOR, bridge, cancel_pending_recovery_lease, configure_document_recovery,
    configured_recovery_storage, discard_document_recovery, discard_recovery, export_recovery,
    mark_document_saved_json, prepare_recovery_document, recovery_entries_json,
    set_document_recovery_id, update_recovery_document, update_recovery_document_for_snapshot,
    write_document_file_checked_in_batch, write_document_file_replace_external,
};
use crate::document::{
    auto_save_deadline_json, document_revision_changed, document_save_snapshot, insert_text_json,
    new_blank_document_runtime, new_document_write_batch, recovery_update_deadline_fired,
    recovery_update_write_finished, recovery_update_write_finished_with_binding,
};
use caret_app::document_recovery::{DocumentRecoveryStorage, RecoveryKind};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

struct RecoveryTestEnvironment {
    _configuration: std::sync::MutexGuard<'static, ()>,
    root: std::path::PathBuf,
    storage: DocumentRecoveryStorage,
}

impl RecoveryTestEnvironment {
    fn new(label: &str) -> Self {
        static NEXT_TEST_DIRECTORY: AtomicU64 = AtomicU64::new(1);
        let configuration = super::RECOVERY_TEST_CONFIGURATION
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let root = std::env::temp_dir().join(format!(
            "caret-ffi-{label}-{}-{}",
            std::process::id(),
            NEXT_TEST_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        assert!(
            configure_document_recovery(root.to_string_lossy().into_owned())
                .code
                .is_empty()
        );
        assert_eq!(recovery_entries_json().json, "[]");
        let storage = configured_recovery_storage()
            .unwrap_or_else(|error| panic!("recovery storage should be configured: {error}"));
        Self {
            _configuration: configuration,
            root,
            storage,
        }
    }
}

impl Drop for RecoveryTestEnvironment {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn cancelling_an_unclaimed_lease_keeps_the_recovery_entry_available() {
    static NEXT_TEST_DIRECTORY: AtomicU64 = AtomicU64::new(1);
    let root = std::env::temp_dir().join(format!(
        "caret-pending-recovery-lease-{}-{}",
        std::process::id(),
        NEXT_TEST_DIRECTORY.fetch_add(1, Ordering::Relaxed)
    ));
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let stored = storage.store_for_session(Path::new("document.cdoc"), None, b"snapshot");
    assert!(stored.is_ok());
    let Ok((id, lease)) = stored else { return };
    assert!(
        RECOVERY_COORDINATOR
            .register_pending_lease(&storage, lease)
            .is_ok()
    );

    cancel_pending_recovery_lease(id.clone());

    let acquired = storage.acquire_session_lease(&id);
    assert!(acquired.is_ok());
    let Ok(replacement_lease) = acquired else {
        return;
    };
    drop(replacement_lease);
    assert!(storage.remove(&id).is_ok());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn external_replacement_preserves_and_exports_original_bytes() {
    let environment = RecoveryTestEnvironment::new("external-replacement");
    let root = &environment.root;
    let document_path = root.join("document.cdoc");
    let original_external_bytes = b"external document version";
    assert!(std::fs::write(&document_path, original_external_bytes).is_ok());
    let mut runtime = new_blank_document_runtime();
    let snapshot = document_save_snapshot(&mut runtime);
    assert!(snapshot.status.code.is_empty());
    let batch = new_document_write_batch();
    assert!(
        write_document_file_replace_external(
            &batch,
            document_path.to_string_lossy().into_owned(),
            snapshot.bytes.clone(),
        )
        .code
        .is_empty()
    );
    assert_eq!(
        std::fs::read(&document_path).ok(),
        Some(snapshot.bytes.clone())
    );

    let entries = recovery_entries_json().json;
    let parsed_result: Result<serde_json::Value, _> = serde_json::from_str(&entries);
    assert!(parsed_result.is_ok(), "recovery entries should be JSON");
    let parsed = parsed_result.unwrap_or_default();
    assert_eq!(parsed.as_array().map(Vec::len), Some(1));
    let external_id = parsed[0]["id"].as_str().unwrap_or_default().to_owned();
    assert!(
        !external_id.is_empty(),
        "external recovery entry should have an ID"
    );
    assert_eq!(parsed[0]["kind"], "external_version");
    let exported_path = root.join("external-backup.bin");
    assert!(
        export_recovery(
            external_id.clone(),
            exported_path.to_string_lossy().into_owned(),
        )
        .code
        .is_empty()
    );
    assert_eq!(
        std::fs::read(&exported_path).ok(),
        Some(original_external_bytes.to_vec())
    );
    assert!(discard_recovery(external_id).code.is_empty());
}

#[test]
fn saving_a_session_clears_its_recovery_backup() {
    let environment = RecoveryTestEnvironment::new("saved-session-backup");
    let root = &environment.root;
    let document_path = root.join("document.cdoc");
    let mut runtime = new_blank_document_runtime();
    let snapshot = document_save_snapshot(&mut runtime);
    assert!(snapshot.status.code.is_empty());
    let storage_result = configured_recovery_storage();
    assert!(
        storage_result.is_ok(),
        "recovery storage should be configured"
    );
    let Ok(storage) = storage_result else { return };
    let recovery_result = storage.store(
        RecoveryKind::LocalDocument,
        &document_path,
        (!snapshot.baseline_digest.is_empty()).then_some(snapshot.baseline_digest.clone()),
        &snapshot.bytes,
    );
    assert!(
        recovery_result.is_ok(),
        "document recovery should be stored"
    );
    let Ok(recovery_id) = recovery_result else {
        return;
    };
    assert!(RECOVERY_COORDINATOR.gate(&recovery_id, 0).is_ok());
    assert!(
        update_recovery_document(
            recovery_id.clone(),
            document_path.to_string_lossy().into_owned(),
            snapshot.baseline_digest.clone(),
            0,
            snapshot.document_generation,
            snapshot.bytes.clone(),
        )
        .is_empty()
    );
    assert!(auto_save_deadline_json(&runtime).is_empty());
    assert!(
        serde_json::from_str::<serde_json::Value>(&crate::document::insert_text_json(
            &mut runtime,
            "newer revision".to_owned(),
        ))
        .is_ok()
    );
    assert!(
        !set_document_recovery_id(
            &mut runtime,
            snapshot.session_generation.saturating_add(1),
            snapshot.document_generation,
            0,
            recovery_id.clone(),
            document_path.to_string_lossy().into_owned(),
            snapshot.baseline_digest.clone(),
        )
        .code
        .is_empty()
    );
    assert!(auto_save_deadline_json(&runtime).is_empty());
    assert!(
        set_document_recovery_id(
            &mut runtime,
            snapshot.session_generation,
            snapshot.document_generation,
            0,
            recovery_id.clone(),
            document_path.to_string_lossy().into_owned(),
            snapshot.baseline_digest.clone(),
        )
        .code
        .is_empty()
    );
    let deadline = auto_save_deadline_json(&runtime);
    assert!(deadline.contains("\"recovery\":true"), "{deadline}");
    let deadline_result: Result<serde_json::Value, _> = serde_json::from_str(&deadline);
    assert!(deadline_result.is_ok());
    let deadline_value = deadline_result.unwrap_or_default();
    let deadline_generation = deadline_value["generation"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok());
    assert!(deadline_generation.is_some());
    runtime.monotonic_origin = Instant::now() - Duration::from_secs(5);
    let captured = recovery_update_deadline_fired(
        &mut runtime,
        snapshot.session_generation,
        deadline_generation.unwrap_or_default(),
    );
    assert!(captured.status.code.is_empty());
    assert!(!captured.stale_deadline);
    assert_eq!(captured.recovery_id, recovery_id);
    assert_eq!(captured.document_generation, 1);

    let storage_result = configured_recovery_storage();
    assert!(storage_result.is_ok());
    let Ok(storage) = storage_result else { return };
    let replacement_result = storage.store(
        RecoveryKind::LocalDocument,
        &document_path,
        (!snapshot.baseline_digest.is_empty()).then_some(snapshot.baseline_digest.clone()),
        &snapshot.bytes,
    );
    assert!(replacement_result.is_ok());
    let Ok(replacement_id) = replacement_result else {
        return;
    };
    let replacement_expected_binding_generation = runtime.recovery_binding_generation;
    assert!(
        set_document_recovery_id(
            &mut runtime,
            snapshot.session_generation,
            snapshot.document_generation,
            replacement_expected_binding_generation,
            replacement_id.clone(),
            document_path.to_string_lossy().into_owned(),
            snapshot.baseline_digest.clone(),
        )
        .code
        .is_empty()
    );
    assert!(
        !recovery_update_write_finished(
            &mut runtime,
            snapshot.session_generation,
            captured.document_generation,
            recovery_id.clone(),
            captured.recovery_binding_generation,
            true,
        )
        .status
        .code
        .is_empty()
    );
    let replacement_deadline = auto_save_deadline_json(&runtime);
    assert!(
        replacement_deadline.contains("\"recovery\":true"),
        "{replacement_deadline}"
    );
    let rebound_expected_binding_generation = runtime.recovery_binding_generation;
    assert!(
        set_document_recovery_id(
            &mut runtime,
            snapshot.session_generation,
            snapshot.document_generation,
            rebound_expected_binding_generation,
            recovery_id.clone(),
            document_path.to_string_lossy().into_owned(),
            snapshot.baseline_digest.clone(),
        )
        .code
        .is_empty()
    );
    let rebound_deadline = auto_save_deadline_json(&runtime);
    assert!(
        rebound_deadline.contains("\"recovery\":true"),
        "{rebound_deadline}"
    );
    let rebound_deadline_result: Result<serde_json::Value, _> =
        serde_json::from_str(&rebound_deadline);
    assert!(rebound_deadline_result.is_ok());
    let rebound_generation = rebound_deadline_result.unwrap_or_default()["generation"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok());
    assert!(rebound_generation.is_some());
    runtime.monotonic_origin = Instant::now() - Duration::from_secs(10);
    let rebound = recovery_update_deadline_fired(
        &mut runtime,
        snapshot.session_generation,
        rebound_generation.unwrap_or_default(),
    );
    assert!(!rebound.stale_deadline);
    assert_eq!(rebound.recovery_id, recovery_id);
    assert_eq!(rebound.document_generation, captured.document_generation);
    assert_ne!(
        rebound.recovery_binding_generation,
        captured.recovery_binding_generation
    );
    assert!(
        !recovery_update_write_finished(
            &mut runtime,
            snapshot.session_generation,
            captured.document_generation,
            recovery_id.clone(),
            captured.recovery_binding_generation,
            true,
        )
        .status
        .code
        .is_empty()
    );
    let still_scheduled = auto_save_deadline_json(&runtime);
    assert!(still_scheduled.is_empty());
    assert!(
        update_recovery_document(
            recovery_id.clone(),
            document_path.to_string_lossy().into_owned(),
            snapshot.baseline_digest.clone(),
            rebound.recovery_binding_generation,
            rebound.document_generation,
            rebound.bytes.clone(),
        )
        .is_empty()
    );
    assert!(
        recovery_update_write_finished(
            &mut runtime,
            snapshot.session_generation,
            rebound.document_generation,
            recovery_id.clone(),
            rebound.recovery_binding_generation,
            true,
        )
        .status
        .code
        .is_empty()
    );
    let current_snapshot = document_save_snapshot(&mut runtime);
    assert!(current_snapshot.status.code.is_empty());
    let stale_save = mark_document_saved_json(
        &mut runtime,
        current_snapshot.session_generation,
        current_snapshot.document_generation,
        current_snapshot.history_state_id.saturating_sub(1),
        document_path.to_string_lossy().into_owned(),
        current_snapshot.content_digest.clone(),
    );
    let stale_status: serde_json::Value =
        serde_json::from_str(&stale_save.json).unwrap_or_default();
    assert_eq!(stale_status["dirty"], true);
    assert_eq!(stale_status["recoveryId"], recovery_id);
    let remaining_after_stale_save = storage.list().unwrap_or_default();
    assert!(remaining_after_stale_save.contains(&recovery_id));

    let saved = mark_document_saved_json(
        &mut runtime,
        current_snapshot.session_generation,
        current_snapshot.document_generation,
        current_snapshot.history_state_id,
        document_path.to_string_lossy().into_owned(),
        current_snapshot.content_digest,
    );
    assert!(saved.status.code.is_empty());
    let saved_status_result: Result<serde_json::Value, _> = serde_json::from_str(&saved.json);
    assert!(saved_status_result.is_ok(), "saved status should be JSON");
    let saved_status = saved_status_result.unwrap_or_default();
    assert_eq!(
        saved_status["path"],
        document_path.to_string_lossy().as_ref()
    );
    assert_eq!(saved_status["dirty"], false);
    assert!(storage.remove(&replacement_id).is_ok());
    let remaining_result = storage.list();
    assert!(
        remaining_result.is_ok(),
        "recovery storage should remain readable"
    );
    let remaining = remaining_result.unwrap_or_default();
    assert!(!remaining.contains(&recovery_id));
    assert!(!remaining.contains(&replacement_id));

    assert!(discard_document_recovery(&mut runtime).code.is_empty());
}

#[test]
fn recovery_binding_generation_rollover_rebinds_without_stale_writes() {
    let environment = RecoveryTestEnvironment::new("binding-rollover");
    let root = &environment.root;
    let storage = &environment.storage;
    let rollover_path = root.join("rollover.cdoc");
    let mut rollover_runtime = new_blank_document_runtime();
    let rollover_initial = document_save_snapshot(&mut rollover_runtime);
    assert!(rollover_initial.status.code.is_empty());
    let rollover_store = storage.store_for_session(&rollover_path, None, &rollover_initial.bytes);
    assert!(rollover_store.is_ok());
    let Ok((rollover_id, rollover_lease)) = rollover_store else {
        return;
    };
    rollover_runtime.recovery_lease = Some(rollover_lease);
    let rollover_expected_binding_generation = rollover_runtime.recovery_binding_generation;
    assert!(
        set_document_recovery_id(
            &mut rollover_runtime,
            rollover_initial.session_generation,
            rollover_initial.document_generation,
            rollover_expected_binding_generation,
            rollover_id.clone(),
            rollover_path.to_string_lossy().into_owned(),
            String::new(),
        )
        .code
        .is_empty()
    );

    let old_binding_generation = storage
        .bind_session(&rollover_id, &rollover_path, None, u64::MAX - 1)
        .unwrap_or_default();
    rollover_runtime.recovery_binding_generation = old_binding_generation;
    let _ = RECOVERY_COORDINATOR.gate(&rollover_id, old_binding_generation);
    assert!(
        update_recovery_document(
            rollover_id.clone(),
            rollover_path.to_string_lossy().into_owned(),
            String::new(),
            old_binding_generation,
            u64::MAX - 1,
            b"pending pre-wrap payload".to_vec(),
        )
        .is_empty()
    );

    document_revision_changed(&mut rollover_runtime, u64::MAX - 1, 0);
    let new_session_generation = crate::document::document_session_generation(&rollover_runtime);
    assert_ne!(new_session_generation, rollover_initial.session_generation);
    assert!(
        update_recovery_document(
            rollover_id.clone(),
            rollover_path.to_string_lossy().into_owned(),
            String::new(),
            old_binding_generation,
            u64::MAX,
            b"late pre-wrap worker payload".to_vec(),
        )
        .starts_with("document.stale_recovery_completion")
    );

    let rollover_deadline = auto_save_deadline_json(&rollover_runtime);
    let rollover_deadline_result: Result<serde_json::Value, _> =
        serde_json::from_str(&rollover_deadline);
    assert!(rollover_deadline_result.is_ok(), "{rollover_deadline}");
    let rollover_timer_generation = rollover_deadline_result.unwrap_or_default()["generation"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok());
    assert!(rollover_timer_generation.is_some());
    rollover_runtime.monotonic_origin = Instant::now() - Duration::from_secs(5);
    let rollover_snapshot = recovery_update_deadline_fired(
        &mut rollover_runtime,
        new_session_generation,
        rollover_timer_generation.unwrap_or_default(),
    );
    assert!(rollover_snapshot.status.code.is_empty());
    assert_eq!(rollover_snapshot.document_generation, 0);
    assert_eq!(
        rollover_snapshot.recovery_binding_generation,
        old_binding_generation
    );
    assert!(rollover_snapshot.recovery_rebind_pending);
    assert_eq!(rollover_snapshot.recovery_id, rollover_id);
    let rollover_update = update_recovery_document_for_snapshot(
        rollover_id.clone(),
        rollover_path.to_string_lossy().into_owned(),
        String::new(),
        old_binding_generation,
        0,
        rollover_snapshot.recovery_rebind_pending,
        rollover_snapshot.bytes.clone(),
    );
    assert!(
        rollover_update.status.code.is_empty(),
        "{}",
        rollover_update.status.code
    );
    let new_binding_generation = rollover_update.binding_generation;
    assert_ne!(new_binding_generation, old_binding_generation);
    // worker 已写入旧快照，回调到达前用户继续编辑。
    assert!(!insert_text_json(&mut rollover_runtime, "newer".to_owned()).starts_with("error:"));
    let followup = recovery_update_write_finished_with_binding(
        &mut rollover_runtime,
        rollover_snapshot.session_generation,
        rollover_snapshot.document_generation,
        rollover_id.clone(),
        old_binding_generation,
        new_binding_generation,
        true,
    );
    let followup_json: serde_json::Value = serde_json::from_str(&followup.json).unwrap_or_default();
    assert_eq!(followup_json["recovery"], true, "{followup_json}");
    rollover_runtime.monotonic_origin = Instant::now() - Duration::from_secs(20);
    let next_generation = followup_json["generation"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_default();
    let newer_snapshot = recovery_update_deadline_fired(
        &mut rollover_runtime,
        new_session_generation,
        next_generation,
    );
    assert!(
        newer_snapshot.status.code.is_empty(),
        "{}",
        newer_snapshot.status.code
    );
    assert_eq!(newer_snapshot.document_generation, 1);
    assert_eq!(
        newer_snapshot.recovery_binding_generation,
        new_binding_generation
    );
    rollover_runtime.recovery_lease = None;
    let rebound_entry = storage.load(&rollover_id);
    assert!(rebound_entry.is_ok());
    let Ok((rebound_envelope, rebound_payload)) = rebound_entry else {
        return;
    };
    assert_eq!(rebound_envelope.binding_generation, new_binding_generation);
    assert_eq!(rebound_envelope.document_revision, 0);
    assert_eq!(
        rebound_envelope.original_path,
        rollover_path.to_string_lossy()
    );
    assert_eq!(rebound_payload, rollover_snapshot.bytes);
    rollover_runtime.recovery_lease = storage.acquire_session_lease(&rollover_id).ok();
    let newer_update = update_recovery_document_for_snapshot(
        rollover_id.clone(),
        rollover_path.to_string_lossy().into_owned(),
        String::new(),
        newer_snapshot.recovery_binding_generation,
        newer_snapshot.document_generation,
        newer_snapshot.recovery_rebind_pending,
        newer_snapshot.bytes.clone(),
    );
    assert!(
        newer_update.status.code.is_empty(),
        "{}",
        newer_update.status.code
    );

    let queued_gate = rollover_runtime.recovery_update_gate.clone();
    let rollover_saved = mark_document_saved_json(
        &mut rollover_runtime,
        new_session_generation,
        newer_snapshot.document_generation,
        newer_snapshot.history_state_id,
        rollover_path.to_string_lossy().into_owned(),
        newer_snapshot.content_digest,
    );
    assert!(
        rollover_saved.status.code.is_empty(),
        "{}",
        rollover_saved.status.code
    );
    assert!(
        rollover_runtime
            .runtime
            .as_ref()
            .is_ok_and(|session| session.recovery_id().is_none())
    );
    assert!(!storage.list().unwrap_or_default().contains(&rollover_id));
    assert!(super::existing_recovery_update_gate(&rollover_id).is_err());
    let Some(queued_gate) = queued_gate else {
        return;
    };
    let Ok(_held_gate) = queued_gate.lock_operation() else {
        return;
    };
    assert!(
        storage
            .update_if_identity_matches(
                &rollover_id,
                RecoveryKind::LocalDocument,
                caret_app::document_recovery::RecoverySnapshotIdentity::new(
                    &rollover_path,
                    None,
                    new_binding_generation,
                    0,
                ),
                b"queued old snapshot",
            )
            .is_err()
    );
    assert!(
        update_recovery_document(
            rollover_id.clone(),
            rollover_path.to_string_lossy().into_owned(),
            String::new(),
            new_binding_generation,
            0,
            rollover_snapshot.bytes.clone(),
        )
        .contains("recovery.stale_identity")
    );
}

#[test]
fn failed_recovery_rebind_retries_and_blocks_conflicting_writes() {
    let environment = RecoveryTestEnvironment::new("failed-rebind-retry");
    let root = &environment.root;
    let storage = &environment.storage;
    // 重建一个真实恢复 envelope，覆盖回绕重绑失败后的进程内 fail-closed 与重试。
    let retry_path = root.join("retry-wrap.cdoc");
    let mut retry_runtime = new_blank_document_runtime();
    let retry_initial = document_save_snapshot(&mut retry_runtime);
    let retry_stored = storage.store_for_session(&retry_path, None, &retry_initial.bytes);
    assert!(retry_stored.is_ok());
    let Ok((retry_id, retry_lease)) = retry_stored else {
        return;
    };
    retry_runtime.recovery_lease = Some(retry_lease);
    let retry_expected_binding_generation = retry_runtime.recovery_binding_generation;
    assert!(
        set_document_recovery_id(
            &mut retry_runtime,
            retry_initial.session_generation,
            retry_initial.document_generation,
            retry_expected_binding_generation,
            retry_id.clone(),
            retry_path.to_string_lossy().into_owned(),
            String::new(),
        )
        .code
        .is_empty()
    );
    let retry_envelope_path = root.join("recovery").join(format!("{retry_id}.json"));
    let original_envelope = std::fs::read(&retry_envelope_path);
    assert!(original_envelope.is_ok());
    assert!(std::fs::write(&retry_envelope_path, b"invalid envelope").is_ok());
    let gate = retry_runtime
        .recovery_update_gate
        .as_ref()
        .cloned()
        .unwrap_or_else(|| panic!("recovery session owns an update gate"));
    let (gate_held_tx, gate_held_rx) = std::sync::mpsc::channel();
    let (release_gate_tx, release_gate_rx) = std::sync::mpsc::channel();
    let slow_worker = std::thread::spawn(move || {
        let _operation = gate
            .lock_operation()
            .unwrap_or_else(|_| panic!("gate lock available"));
        gate_held_tx
            .send(())
            .unwrap_or_else(|_| panic!("main thread is waiting"));
        release_gate_rx
            .recv()
            .unwrap_or_else(|_| panic!("main thread releases slow worker"));
    });
    gate_held_rx
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_else(|_| panic!("worker holds recovery gate"));
    let (edit_done_tx, edit_done_rx) = std::sync::mpsc::channel();
    let (runtime_tx, runtime_rx) = std::sync::mpsc::channel();
    let edit_thread = std::thread::spawn(move || {
        let mut runtime = retry_runtime;
        document_revision_changed(&mut runtime, u64::MAX - 1, 0);
        edit_done_tx
            .send(())
            .unwrap_or_else(|_| panic!("main thread is waiting"));
        runtime_tx
            .send(runtime)
            .unwrap_or_else(|_| panic!("main thread receives runtime"));
    });
    let edit_completed_while_gate_held = edit_done_rx.recv_timeout(Duration::from_secs(1));
    release_gate_tx
        .send(())
        .unwrap_or_else(|_| panic!("slow worker is waiting"));
    assert!(slow_worker.join().is_ok());
    let mut retry_runtime = runtime_rx
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_else(|_| panic!("edit thread returns runtime"));
    assert!(edit_thread.join().is_ok());
    assert!(
        edit_completed_while_gate_held.is_ok(),
        "revision change waited for recovery worker gate"
    );
    let start = std::sync::Arc::new(std::sync::Barrier::new(2));
    let worker_start = start.clone();
    let worker_id = retry_id.clone();
    let worker_path = retry_path.to_string_lossy().into_owned();
    let old_binding_generation = retry_runtime.recovery_binding_generation;
    let old_worker = std::thread::spawn(move || {
        worker_start.wait();
        update_recovery_document(
            worker_id,
            worker_path,
            String::new(),
            old_binding_generation,
            u64::MAX,
            b"racing old worker".to_vec(),
        )
    });
    start.wait();
    let old_worker_result = old_worker.join();
    assert!(old_worker_result.is_ok());
    assert!(!old_worker_result.unwrap_or_default().is_empty());
    let failed_envelope = storage.load(&retry_id);
    assert!(failed_envelope.is_err());
    let failed_rebind_deadline = auto_save_deadline_json(&retry_runtime);
    let failed_rebind_deadline_json: serde_json::Value =
        serde_json::from_str(&failed_rebind_deadline).unwrap_or_default();
    let failed_rebind_generation = failed_rebind_deadline_json["generation"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok());
    let failed_rebind_session_generation = failed_rebind_deadline_json["sessionGeneration"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok());
    assert!(
        failed_rebind_generation.is_some(),
        "{failed_rebind_deadline}"
    );
    assert!(
        failed_rebind_session_generation.is_some(),
        "{failed_rebind_deadline}"
    );
    retry_runtime.monotonic_origin = Instant::now() - Duration::from_secs(40);
    let failed_retry_snapshot = recovery_update_deadline_fired(
        &mut retry_runtime,
        failed_rebind_session_generation.unwrap_or_default(),
        failed_rebind_generation.unwrap_or_default(),
    );
    assert!(failed_retry_snapshot.status.code.is_empty());
    assert!(failed_retry_snapshot.recovery_rebind_pending);
    let failed_worker_result = update_recovery_document_for_snapshot(
        retry_id.clone(),
        retry_path.to_string_lossy().into_owned(),
        String::new(),
        failed_retry_snapshot.recovery_binding_generation,
        failed_retry_snapshot.document_generation,
        failed_retry_snapshot.recovery_rebind_pending,
        failed_retry_snapshot.bytes.clone(),
    );
    assert!(!failed_worker_result.superseded);
    assert!(!failed_worker_result.status.code.is_empty());
    let no_deadline = recovery_update_write_finished_with_binding(
        &mut retry_runtime,
        failed_retry_snapshot.session_generation,
        failed_retry_snapshot.document_generation,
        retry_id.clone(),
        failed_retry_snapshot.recovery_binding_generation,
        failed_worker_result.binding_generation,
        false,
    );
    assert!(no_deadline.status.code.is_empty());
    assert_eq!(no_deadline.json, "null");
    assert!(auto_save_deadline_json(&retry_runtime).is_empty());
    assert!(std::fs::write(&retry_envelope_path, original_envelope.unwrap_or_default(),).is_ok());
    assert!(!insert_text_json(&mut retry_runtime, "retry edit".to_owned()).starts_with("error:"));
    let retry_deadline = auto_save_deadline_json(&retry_runtime);
    assert!(
        retry_deadline.contains("\"recovery\":true"),
        "{retry_deadline}"
    );
    let retry_deadline_value: serde_json::Value =
        serde_json::from_str(&retry_deadline).unwrap_or_default();
    let retry_deadline_generation = retry_deadline_value["generation"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok());
    let retry_deadline_session = retry_deadline_value["sessionGeneration"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok());
    assert!(retry_deadline_generation.is_some());
    assert!(retry_deadline_session.is_some());
    retry_runtime.monotonic_origin = Instant::now() - Duration::from_secs(60);
    assert!(auto_save_deadline_json(&retry_runtime).contains("\"delayMs\":0"));
    let retry_snapshot = recovery_update_deadline_fired(
        &mut retry_runtime,
        retry_deadline_session.unwrap_or_default(),
        retry_deadline_generation.unwrap_or_default(),
    );
    assert!(
        retry_snapshot.status.code.is_empty(),
        "{}",
        retry_snapshot.status.code
    );
    assert!(
        retry_snapshot.recovery_rebind_pending,
        "snapshot={}, stale={}, pending={}, target={}, deadline={}",
        retry_snapshot.recovery_rebind_pending,
        retry_snapshot.stale_deadline,
        retry_runtime
            .recovery_update_gate
            .as_ref()
            .is_some_and(|gate| gate.is_rebind_pending()),
        retry_runtime
            .recovery_update_gate
            .as_ref()
            .map_or(u64::MAX, |gate| gate.target_revision()),
        retry_deadline,
    );
    // 快照排队后、worker 取得 gate 前发生编辑，旧快照必须被拒绝并重新排期。
    assert!(!insert_text_json(&mut retry_runtime, "newer edit".to_owned()).starts_with("error:"));
    let stale_worker = update_recovery_document_for_snapshot(
        retry_id.clone(),
        retry_path.to_string_lossy().into_owned(),
        String::new(),
        retry_snapshot.recovery_binding_generation,
        retry_snapshot.document_generation,
        retry_snapshot.recovery_rebind_pending,
        retry_snapshot.bytes.clone(),
    );
    assert!(stale_worker.superseded);
    assert!(!stale_worker.status.code.is_empty());
    let rescheduled = recovery_update_write_finished_with_binding(
        &mut retry_runtime,
        retry_snapshot.session_generation,
        retry_snapshot.document_generation,
        retry_id.clone(),
        retry_snapshot.recovery_binding_generation,
        stale_worker.binding_generation,
        false,
    );
    let deadline: serde_json::Value = serde_json::from_str(&rescheduled.json).unwrap_or_default();
    let session = deadline["sessionGeneration"]
        .as_str()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("session generation"));
    let generation = deadline["generation"]
        .as_str()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("deadline generation"));
    retry_runtime.monotonic_origin = Instant::now() - Duration::from_secs(80);
    let retry_snapshot = recovery_update_deadline_fired(&mut retry_runtime, session, generation);
    assert_eq!(retry_snapshot.document_generation, 2);
    let retry_worker_result = update_recovery_document_for_snapshot(
        retry_id.clone(),
        retry_path.to_string_lossy().into_owned(),
        String::new(),
        retry_snapshot.recovery_binding_generation,
        retry_snapshot.document_generation,
        retry_snapshot.recovery_rebind_pending,
        retry_snapshot.bytes.clone(),
    );
    assert!(
        retry_worker_result.status.code.is_empty(),
        "{}",
        retry_worker_result.status.code
    );
    assert!(
        recovery_update_write_finished_with_binding(
            &mut retry_runtime,
            retry_snapshot.session_generation,
            retry_snapshot.document_generation,
            retry_id.clone(),
            retry_snapshot.recovery_binding_generation,
            retry_worker_result.binding_generation,
            true,
        )
        .status
        .code
        .is_empty()
    );
    retry_runtime.recovery_lease = None;
    let retried_envelope = storage.load(&retry_id);
    assert!(retried_envelope.is_ok(), "{retried_envelope:?}");
    let Ok((retried_identity, retried_payload)) = retried_envelope else {
        return;
    };
    assert_eq!(retried_identity.document_revision, 2);
    assert_ne!(
        retried_identity.binding_generation,
        retry_initial.recovery_binding_generation
    );
    assert_eq!(retried_payload, retry_snapshot.bytes);
    assert!(storage.remove(&retry_id).is_ok());

    // 外部冲突保存复用同一 ID gate，不能绕过失败重绑屏障覆盖旧恢复 envelope。
    let conflict_path = root.join("conflict-wrap.cdoc");
    let original_disk = b"baseline document";
    assert!(std::fs::write(&conflict_path, original_disk).is_ok());
    let mut conflict_runtime = new_blank_document_runtime();
    let conflict_snapshot = document_save_snapshot(&mut conflict_runtime);
    let baseline_digest = caret_app::document_session::content_digest(original_disk);
    let conflict_stored = storage.store_for_session(
        &conflict_path,
        Some(baseline_digest.clone()),
        &conflict_snapshot.bytes,
    );
    assert!(conflict_stored.is_ok());
    let Ok((conflict_id, conflict_lease)) = conflict_stored else {
        return;
    };
    conflict_runtime.recovery_lease = Some(conflict_lease);
    let conflict_expected_binding = conflict_runtime.recovery_binding_generation;
    assert!(
        set_document_recovery_id(
            &mut conflict_runtime,
            conflict_snapshot.session_generation,
            conflict_snapshot.document_generation,
            conflict_expected_binding,
            conflict_id.clone(),
            conflict_path.to_string_lossy().into_owned(),
            baseline_digest.clone(),
        )
        .code
        .is_empty()
    );
    let conflict_envelope_path = root.join("recovery").join(format!("{conflict_id}.json"));
    let mut conflict_envelope: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&conflict_envelope_path).unwrap_or_default())
            .unwrap_or_default();
    conflict_envelope["binding_generation"] = serde_json::json!(u64::MAX);
    assert!(
        std::fs::write(
            &conflict_envelope_path,
            serde_json::to_vec(&conflict_envelope).unwrap_or_default(),
        )
        .is_ok()
    );
    conflict_runtime.recovery_binding_generation = u64::MAX;
    assert!(
        set_document_recovery_id(
            &mut conflict_runtime,
            conflict_snapshot.session_generation,
            conflict_snapshot.document_generation,
            u64::MAX,
            conflict_id.clone(),
            conflict_path.to_string_lossy().into_owned(),
            baseline_digest.clone(),
        )
        .code
        .is_empty()
    );
    let before_conflict_write = std::fs::read(&conflict_envelope_path).unwrap_or_default();
    assert!(std::fs::write(&conflict_path, b"external replacement").is_ok());
    document_revision_changed(&mut conflict_runtime, u64::MAX - 1, 0);
    let conflict_batch = new_document_write_batch();
    let rejected_conflict = write_document_file_checked_in_batch(
        &conflict_batch,
        conflict_path.to_string_lossy().into_owned(),
        b"stale document snapshot".to_vec(),
        baseline_digest.clone(),
        bridge::DocumentSaveRecoveryBinding {
            id: conflict_id.clone(),
            original_path: conflict_path.to_string_lossy().into_owned(),
            baseline_digest,
            generation: u64::MAX,
        },
        0,
    );
    assert!(!rejected_conflict.status.code.is_empty());
    assert_eq!(
        std::fs::read(&conflict_envelope_path).ok(),
        Some(before_conflict_write),
    );
    conflict_runtime.recovery_lease = None;
    assert!(storage.remove(&conflict_id).is_ok());

    assert!(
        !prepare_recovery_document("missing-entry".to_owned(), 0, 0, 0)
            .status
            .code
            .is_empty()
    );
    cancel_pending_recovery_lease("missing-entry".to_owned());
}

#[test]
fn trusted_save_ffi_entries_reject_empty_payload_and_write_valid_snapshots() {
    use super::{
        write_document_trusted_checked_in_batch, write_document_trusted_in_batch,
        write_document_trusted_replace_external,
    };

    let root = std::env::temp_dir().join(format!("caret-ffi-trusted-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::create_dir_all(&root);
    let path = root.join("document.cdoc");
    let path_str = path.to_string_lossy().into_owned();
    let batch = new_document_write_batch();
    let empty_payload = crate::document::TrustedSavePayload(None);

    let binding = bridge::DocumentSaveRecoveryBinding {
        id: "rec-id".to_owned(),
        original_path: path_str.clone(),
        baseline_digest: "base".to_owned(),
        generation: 1,
    };
    let checked_err = write_document_trusted_checked_in_batch(
        &batch,
        path_str.clone(),
        &empty_payload,
        "base".to_owned(),
        binding,
        1,
    );
    assert_eq!(checked_err.status.code, "document.invalid_trusted_snapshot");
    assert!(!checked_err.conflict);
    assert!(!checked_err.replace_allowed);
    assert!(!checked_err.recovery_created);
    assert_eq!(checked_err.recovery_binding.id, "rec-id");

    let save_as_err = write_document_trusted_in_batch(&batch, path_str.clone(), &empty_payload);
    assert_eq!(save_as_err.code, "document.invalid_trusted_snapshot");

    let replace_err =
        write_document_trusted_replace_external(&batch, path_str.clone(), &empty_payload);
    assert_eq!(replace_err.code, "document.invalid_trusted_snapshot");
    assert!(!path.exists());

    // 有效受信快照可经 Save As 与 checked 路径正常落盘并检测外部冲突。
    let mut runtime = crate::document::new_blank_document_runtime();
    let first = crate::document::document_save_trusted_snapshot(&mut runtime);
    assert!(first.status.code.is_empty());
    let first_digest = first.content_digest.clone();
    assert!(
        write_document_trusted_in_batch(&batch, path_str.clone(), &first.trusted_payload)
            .code
            .is_empty()
    );
    assert!(path.exists());

    let _ = insert_text_json(&mut runtime, "edited".to_owned());
    let second = crate::document::document_save_trusted_snapshot(&mut runtime);
    assert!(second.status.code.is_empty());
    assert_ne!(second.content_digest, first_digest);
    let ok = write_document_trusted_checked_in_batch(
        &batch,
        path_str.clone(),
        &second.trusted_payload,
        first_digest,
        bridge::DocumentSaveRecoveryBinding {
            id: String::new(),
            original_path: String::new(),
            baseline_digest: String::new(),
            generation: 0,
        },
        second.document_generation,
    );
    assert!(ok.status.code.is_empty());
    assert!(!ok.conflict);

    let _ = std::fs::remove_dir_all(root);
}
