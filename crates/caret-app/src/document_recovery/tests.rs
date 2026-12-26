//! 恢复 envelope 往返、非法路径与过期清理测试。

use super::{
    CheckedRecoverySave, DocumentRecoveryCoordinator, DocumentRecoveryStorage, PreparedDocument,
    RecoveryKind, RecoverySessionBind, RecoverySessionBinding, RecoverySnapshotIdentity,
    RecoveryUpdateCompletion,
};
use crate::document_lifecycle::DocumentLifecycleService;
use crate::document_session::DocumentSessionService;
use core::mem::DropGuard;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static NEXT_FIXTURE_ID: AtomicU64 = AtomicU64::new(0);

/// 恢复目录夹具的清理守卫。
type RecoveryGuard = DropGuard<PathBuf, fn(PathBuf)>;

/// 创建带唯一后缀的恢复目录夹具；守卫在作用域结束时递归删除该目录。
fn recovery_fixture() -> Result<(PathBuf, RecoveryGuard), std::io::Error> {
    let path = std::env::temp_dir().join(format!(
        "caret-recovery-{}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        NEXT_FIXTURE_ID.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&path)?;
    let guard: RecoveryGuard = DropGuard::new(path.clone(), |path| {
        let _ = fs::remove_dir_all(path);
    });
    Ok((path, guard))
}

#[test]
fn releasing_recovery_lock_allows_access_while_a_duplicate_handle_is_alive()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    for shared in [false, true] {
        let path = root.join(if shared {
            "shared.lock"
        } else {
            "exclusive.lock"
        });
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        let duplicate = file.try_clone()?;
        if shared {
            file.lock_shared()?;
        } else {
            file.lock()?;
        }
        let lease = super::RecoveryFileLock::new(file);
        let contender = fs::OpenOptions::new().read(true).write(true).open(&path)?;
        assert!(matches!(
            contender.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));

        drop(lease);

        contender.try_lock()?;
        contender.unlock()?;
        drop(duplicate);
    }
    Ok(())
}

#[test]
fn stores_local_snapshot_and_external_binary_in_one_atomic_envelope()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let source = PathBuf::from("/documents/draft.cdoc");
    let id = storage.store(
        RecoveryKind::LocalDocument,
        &source,
        Some("abc".to_owned()),
        b"cdoc",
    )?;
    let (envelope, payload) = storage.load(&id)?;
    assert_eq!(envelope.original_path, source.to_string_lossy());
    assert_eq!(payload, b"cdoc");
    let entries = storage.list_entries()?;
    assert_eq!(entries.len(), 1, "fixture={} id={id}", root.display());
    assert_eq!(entries[0].id, id);
    assert_eq!(entries[0].original_path, source.to_string_lossy());
    assert_eq!(entries[0].baseline_digest.as_deref(), Some("abc"));
    let raw = [0, 1, 0xff, 0x80];
    let external = storage.store(RecoveryKind::ExternalVersion, &source, None, &raw)?;
    assert_eq!(storage.load(&external)?.1, raw);
    assert_eq!(storage.list()?.len(), 2);
    let exported = root.join("external-backup.txt");
    storage.export_external(&external, &exported)?;
    assert_eq!(fs::read(&exported)?, raw);
    assert!(storage.export_external(&id, &exported).is_err());
    storage.update(
        &id,
        RecoveryKind::LocalDocument,
        &source,
        Some("def".to_owned()),
        b"latest cdoc",
    )?;
    let (updated, latest) = storage.load(&id)?;
    assert_eq!(updated.baseline_digest.as_deref(), Some("def"));
    assert_eq!(updated.created_unix_seconds, envelope.created_unix_seconds);
    assert!(updated.updated_unix_seconds >= updated.created_unix_seconds);
    assert_eq!(latest, b"latest cdoc");
    Ok(())
}

#[test]
fn recovery_refresh_rejects_a_snapshot_from_an_old_binding_identity()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let source = PathBuf::from("/documents/current.cdoc");
    let id = storage.store(
        RecoveryKind::LocalDocument,
        &source,
        Some("base-a".to_owned()),
        b"current snapshot",
    )?;

    assert!(
        storage
            .update_if_identity_matches(
                &id,
                RecoveryKind::LocalDocument,
                super::RecoverySnapshotIdentity::new(&source, Some("base-a"), 0, 0),
                b"refreshed snapshot",
            )
            .is_ok()
    );
    assert!(matches!(
        storage.update_if_identity_matches(
            &id,
            RecoveryKind::LocalDocument,
            super::RecoverySnapshotIdentity::new(
                Path::new("/documents/old.cdoc"),
                Some("base-a"),
                0,
                0,
            ),
            b"stale snapshot",
        ),
        Err(super::RecoveryError::StaleIdentity)
    ));
    assert!(matches!(
        storage.update_if_identity_matches(
            &id,
            RecoveryKind::LocalDocument,
            super::RecoverySnapshotIdentity::new(&source, Some("base-old"), 0, 0),
            b"stale snapshot",
        ),
        Err(super::RecoveryError::StaleIdentity)
    ));
    assert_eq!(storage.load(&id)?.1, b"refreshed snapshot");
    Ok(())
}

#[test]
fn late_recovery_write_cannot_overwrite_a_newer_binding_generation()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let source = PathBuf::from("/documents/current.cdoc");
    let id = storage.store(
        RecoveryKind::LocalDocument,
        &source,
        Some("baseline".to_owned()),
        b"initial",
    )?;
    let old_generation = storage.bind_session(&id, &source, Some("baseline".to_owned()), 1)?;
    let new_generation = storage.bind_session(&id, &source, Some("baseline".to_owned()), 2)?;
    assert!(new_generation > old_generation);

    storage.update_if_identity_matches(
        &id,
        RecoveryKind::LocalDocument,
        super::RecoverySnapshotIdentity::new(&source, Some("baseline"), new_generation, 2),
        b"new snapshot",
    )?;
    assert!(matches!(
        storage.update_if_identity_matches(
            &id,
            RecoveryKind::LocalDocument,
            super::RecoverySnapshotIdentity::new(&source, Some("baseline"), new_generation, 1),
            b"older revision",
        ),
        Err(super::RecoveryError::StaleSnapshot)
    ));
    assert!(matches!(
        storage.update_if_identity_matches(
            &id,
            RecoveryKind::LocalDocument,
            super::RecoverySnapshotIdentity::new(&source, Some("baseline"), old_generation, 2),
            b"late old snapshot",
        ),
        Err(super::RecoveryError::StaleIdentity)
    ));
    assert_eq!(storage.load(&id)?.1, b"new snapshot");
    assert_eq!(storage.load(&id)?.0.document_revision, 2);
    Ok(())
}

#[test]
fn invalid_id_cannot_escape_recovery_directory() -> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    assert!(storage.load("../outside").is_err());
    assert!(storage.remove("../outside").is_err());
    Ok(())
}

#[test]
fn restoring_a_recovery_item_keeps_source_until_session_fork_succeeds()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let original_path = PathBuf::from("/documents/draft.cdoc");
    let id = storage.store(
        RecoveryKind::LocalDocument,
        &original_path,
        Some("baseline".to_owned()),
        b"recovered document",
    )?;

    let (envelope, payload, source_lease) = storage.load_for_restore(&id)?;
    let (session_id, session_lease) = storage.fork_for_session(&envelope, &payload)?;

    assert_ne!(session_id, id);
    assert!(matches!(storage.load(&id), Err(super::RecoveryError::Busy)));
    assert_eq!(payload, b"recovered document");
    assert_eq!(envelope.original_path, original_path.to_string_lossy());
    assert!(
        storage
            .list_entries()?
            .iter()
            .all(|entry| entry.id != session_id)
    );
    assert!(matches!(
        storage.load(&session_id),
        Err(super::RecoveryError::Busy)
    ));
    assert!(matches!(
        storage.remove(&session_id),
        Err(super::RecoveryError::Busy)
    ));
    storage.update(
        &session_id,
        RecoveryKind::LocalDocument,
        &original_path,
        Some("baseline".to_owned()),
        b"edited recovered document",
    )?;
    assert!(matches!(
        storage.load(&session_id),
        Err(super::RecoveryError::Busy)
    ));
    storage.remove_leased(&source_lease)?;
    assert!(storage.load(&id).is_err());
    drop(session_lease);
    assert_eq!(storage.load(&session_id)?.1, b"edited recovered document");
    Ok(())
}

#[test]
fn failed_restore_preparation_leaves_original_recovery_item_available()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let id = storage.store(
        RecoveryKind::LocalDocument,
        &PathBuf::from("/documents/draft.cdoc"),
        None,
        b"invalid payload",
    )?;

    let (_envelope, payload, lease) = storage
        .load_for_restore(&id)
        .map_err(|error| format!("failed to lease recovery item: {error}"))?;
    assert_eq!(payload, b"invalid payload");
    assert!(
        DocumentSessionService::prepare_recovery(
            &payload,
            "candidate".to_owned(),
            "/documents/draft.cdoc".to_owned(),
            None,
            1,
            None
        )
        .is_err()
    );
    drop(lease);

    assert_eq!(
        storage
            .load(&id)
            .map_err(|error| format!(
                "failed to read recovery item after releasing lease: {error}"
            ))?
            .1,
        b"invalid payload"
    );
    assert!(storage.list_entries()?.iter().any(|entry| entry.id == id));
    Ok(())
}

#[test]
fn coordinator_rolls_back_only_the_new_fork_when_recovery_payload_is_invalid()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let id = storage.store(
        RecoveryKind::LocalDocument,
        &PathBuf::from("/documents/draft.cdoc"),
        None,
        b"invalid payload",
    )?;

    let error = match DocumentRecoveryCoordinator.prepare_recovery(&storage, &id, 0, None) {
        Ok(prepared) => {
            DocumentRecoveryCoordinator.remove_leased_entry(&storage, &prepared.session_lease)?;
            return Err("invalid cdoc payload unexpectedly prepared a session".into());
        }
        Err(error) => error,
    };

    assert!(!error.is_empty());
    assert_eq!(storage.list_entries()?.len(), 1);
    assert_eq!(storage.load(&id)?.1, b"invalid payload");
    Ok(())
}

#[test]
fn prepared_recovery_cancel_stale_and_install_keep_recovery_lifecycle_owned_by_app()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let mut source_session = DocumentSessionService::new_blank()?;
    let source_snapshot = source_session.save_snapshot()?;
    let source_id = storage.store(
        RecoveryKind::LocalDocument,
        Path::new("/documents/draft.cdoc"),
        Some(source_snapshot.content_digest),
        &source_snapshot.bytes,
    )?;

    let mut current = DocumentSessionService::new_blank()?;
    current.view_mut().insert_text_json("active".to_owned())?;
    let mut lifecycle = DocumentLifecycleService::new(current.session_generation());
    lifecycle.set_recovery_enabled(true);
    lifecycle.resume_recovery_revision(current.document_generation(), Duration::ZERO);
    let old_deadline = lifecycle
        .next_deadline(Duration::ZERO)
        .ok_or("expected recovery deadline")?;
    let mut lease = None;
    let mut binding_generation = 0;
    let mut update_gate = None;

    let prepare = |session: &DocumentSessionService| -> Result<PreparedDocument, String> {
        let (expected_session_generation, expected_document_generation) =
            (session.session_generation(), session.document_generation());
        let recovery = DocumentRecoveryCoordinator.prepare_recovery(
            &storage,
            &source_id,
            expected_session_generation,
            None,
        )?;
        Ok(PreparedDocument::recovered(
            recovery,
            storage.clone(),
            expected_session_generation,
            expected_document_generation,
        ))
    };

    prepare(&current)?.cancel();
    assert_eq!(storage.list_entries()?.len(), 1);
    assert_eq!(storage.load(&source_id)?.1, source_snapshot.bytes);

    let stale = prepare(&current)?;
    current.view_mut().insert_text_json(" changed".to_owned())?;
    let error = stale.install(
        &mut current,
        &mut lifecycle,
        RecoverySessionBinding {
            lease: &mut lease,
            generation: &mut binding_generation,
            update_gate: &mut update_gate,
        },
    );
    assert_eq!(error, Err("document.open_stale_session".to_owned()));
    assert_eq!(lifecycle.next_deadline(Duration::ZERO), Some(old_deadline));
    assert_eq!(storage.list_entries()?.len(), 1);
    assert_eq!(storage.load(&source_id)?.1, source_snapshot.bytes);

    let prepared = prepare(&current)?;
    let installed_generation = current.session_generation() + 1;
    prepared.install(
        &mut current,
        &mut lifecycle,
        RecoverySessionBinding {
            lease: &mut lease,
            generation: &mut binding_generation,
            update_gate: &mut update_gate,
        },
    )?;
    assert_eq!(current.session_generation(), installed_generation);
    assert!(current.recovery_id().is_some());
    assert!(lease.is_some());
    assert_eq!(lifecycle.next_deadline(Duration::ZERO), None);
    assert!(
        lifecycle
            .recovery_deadline_fired(
                old_deadline.session_generation(),
                old_deadline.generation(),
                Duration::from_secs(1),
            )
            .is_none()
    );
    assert_eq!(storage.list_entries()?.len(), 0);
    assert!(storage.load(&source_id).is_err());
    Ok(())
}

#[test]
fn session_recovery_snapshot_is_hidden_until_its_lease_is_released()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let other_instance = DocumentRecoveryStorage::new(root.join("recovery"));
    let (id, lease) = storage.store_for_session(
        &PathBuf::from("/documents/draft.cdoc"),
        Some("baseline".to_owned()),
        b"active snapshot",
    )?;

    assert!(other_instance.list_entries()?.is_empty());
    assert!(matches!(
        other_instance.load(&id),
        Err(super::RecoveryError::Busy)
    ));
    assert!(matches!(
        other_instance.remove(&id),
        Err(super::RecoveryError::Busy)
    ));

    drop(lease);
    assert_eq!(other_instance.load(&id)?.1, b"active snapshot");
    Ok(())
}

#[test]
fn cross_process_lease_child() -> Result<(), Box<dyn std::error::Error>> {
    let Ok(directory) = std::env::var("CARET_RECOVERY_LOCK_TEST_DIRECTORY") else {
        return Ok(());
    };
    let id = std::env::var("CARET_RECOVERY_LOCK_TEST_ID")?;
    let handshake_path = PathBuf::from(std::env::var("CARET_RECOVERY_LOCK_TEST_HANDSHAKE")?);
    let storage = DocumentRecoveryStorage::new(PathBuf::from(directory));
    let _lease = storage.acquire_session_lease(&id)?;
    fs::write(handshake_path.with_extension("ready"), b"ready")?;
    let release_path = handshake_path.with_extension("release");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !release_path.exists() {
        if Instant::now() >= deadline {
            return Err("parent process did not release the recovery lease".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

#[test]
#[cfg_attr(miri, ignore = "Miri 不支持启动该用例所需的子进程")]
fn cross_process_lease_hides_and_protects_an_active_recovery_item()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let directory = root.join("recovery");
    let storage = DocumentRecoveryStorage::new(directory.clone());
    let id = storage.store(
        RecoveryKind::LocalDocument,
        &PathBuf::from("/documents/draft.cdoc"),
        None,
        b"cross-process snapshot",
    )?;
    let handshake_path = root.join("lease-handshake");
    let ready_path = handshake_path.with_extension("ready");
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "document_recovery::tests::cross_process_lease_child",
            "--nocapture",
        ])
        .env("CARET_RECOVERY_LOCK_TEST_DIRECTORY", &directory)
        .env("CARET_RECOVERY_LOCK_TEST_ID", &id)
        .env("CARET_RECOVERY_LOCK_TEST_HANDSHAKE", &handshake_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready_path.exists() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("child process did not acquire the recovery lease".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let other_instance = DocumentRecoveryStorage::new(directory);
    let hidden = other_instance
        .list_entries()?
        .iter()
        .all(|entry| entry.id != id);
    let load_rejected = matches!(other_instance.load(&id), Err(super::RecoveryError::Busy));
    let remove_rejected = matches!(other_instance.remove(&id), Err(super::RecoveryError::Busy));

    fs::write(handshake_path.with_extension("release"), b"release")?;
    let child_status = child.wait()?;
    assert!(child_status.success());
    assert!(hidden);
    assert!(load_rejected);
    assert!(remove_rejected);
    assert_eq!(other_instance.load(&id)?.1, b"cross-process snapshot");
    Ok(())
}

#[test]
fn recovery_operation_lock_rejects_concurrent_load_update_and_remove()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    // 直接准备已提交的条目。Miri 不支持目录 fsync，原子写入由独立往返测试覆盖。
    let storage = DocumentRecoveryStorage::new(root.clone());
    let id = "abcd";
    let envelope = serde_json::json!({
        "schema": super::ENVELOPE_SCHEMA,
        "kind": RecoveryKind::LocalDocument,
        "original_path": "/documents/draft.cdoc",
        "created_unix_seconds": 10,
        "payload_base64": "Y2RvYw=="
    });
    fs::write(
        root.join(format!("{id}.json")),
        serde_json::to_vec(&envelope)?,
    )?;
    let lease = storage.lock_operations()?;

    assert!(matches!(storage.load(id), Err(super::RecoveryError::Busy)));
    assert!(matches!(
        storage.update(
            id,
            RecoveryKind::LocalDocument,
            Path::new("/documents/draft.cdoc"),
            None,
            b"overwritten",
        ),
        Err(super::RecoveryError::Busy)
    ));
    assert!(matches!(
        storage.remove(id),
        Err(super::RecoveryError::Busy)
    ));
    drop(lease);
    assert_eq!(storage.load(id)?.1, b"cdoc");
    Ok(())
}

#[test]
fn expiry_cleanup_skips_entries_while_any_process_holds_the_recovery_lease()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let id = storage.store(
        RecoveryKind::LocalDocument,
        &PathBuf::from("/documents/draft.cdoc"),
        None,
        b"cdoc",
    )?;
    let envelope_path = root.join("recovery").join(format!("{id}.json"));
    let mut envelope: serde_json::Value = serde_json::from_slice(&fs::read(&envelope_path)?)?;
    envelope["created_unix_seconds"] = serde_json::json!(1);
    envelope["updated_unix_seconds"] = serde_json::json!(1);
    fs::write(&envelope_path, serde_json::to_vec(&envelope)?)?;

    let lease = storage.acquire_process_lease()?;
    assert_eq!(storage.purge_expired(u64::MAX)?, 0);
    assert!(envelope_path.exists());
    drop(lease);

    assert_eq!(storage.purge_expired(u64::MAX)?, 1);
    assert!(!envelope_path.exists());
    Ok(())
}

#[test]
fn recovery_coordinator_serializes_binding_revision_and_rejects_expired_updates()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let path = PathBuf::from("/documents/draft.cdoc");
    let id = storage.store(RecoveryKind::LocalDocument, &path, None, b"first")?;
    let coordinator = DocumentRecoveryCoordinator;
    let gate = coordinator.gate(&id, 0)?;

    let update = coordinator.update_snapshot(
        &storage,
        &gate,
        &id,
        RecoverySnapshotIdentity::new(&path, None, 0, 1),
        false,
        b"current",
    );
    assert!(update.error.is_empty());
    assert!(!update.superseded);
    let (_, payload) = storage.load(&id)?;
    assert_eq!(payload, b"current");

    gate.mark_rebind_pending(3);
    let stale = coordinator.update_snapshot(
        &storage,
        &gate,
        &id,
        RecoverySnapshotIdentity::new(&path, None, 0, 2),
        true,
        b"stale",
    );
    assert!(stale.superseded);
    assert_eq!(stale.error, "document.stale_recovery_completion");
    let (_, payload) = storage.load(&id)?;
    assert_eq!(payload, b"current");
    assert!(gate.is_rebind_pending());
    assert_eq!(gate.target_revision(), 3);
    Ok(())
}

#[test]
fn recovery_completion_rejects_replaced_session_and_accepts_failed_rebind()
-> Result<(), Box<dyn std::error::Error>> {
    let coordinator = DocumentRecoveryCoordinator;
    let mut session = DocumentSessionService::new_blank()?;
    let session_generation = session.session_generation();
    assert!(session.set_recovery_id(
        session_generation,
        "completion-test".to_owned(),
        "/documents/draft.cdoc".to_owned(),
        None,
    ));
    let gate = coordinator.gate("completion-test", 0)?;
    let mut lifecycle = DocumentLifecycleService::new(session_generation);
    lifecycle.set_recovery_enabled(true);
    gate.mark_rebind_pending(5);
    let mut runtime_binding_generation = 0;

    assert_eq!(
        coordinator.update_finished(RecoveryUpdateCompletion {
            session: &session,
            lifecycle: &mut lifecycle,
            gate: &gate,
            runtime_binding_generation: &mut runtime_binding_generation,
            session_generation: session_generation.saturating_add(1),
            revision: 4,
            recovery_id: "completion-test",
            recovery_binding_generation: 0,
            worker_binding_generation: 0,
            succeeded: false,
            now: Duration::from_secs(1),
        },),
        Err("document.stale_recovery_completion")
    );
    assert_eq!(runtime_binding_generation, 0);
    assert!(gate.is_rebind_pending());
    assert!(
        coordinator
            .update_finished(RecoveryUpdateCompletion {
                session: &session,
                lifecycle: &mut lifecycle,
                gate: &gate,
                runtime_binding_generation: &mut runtime_binding_generation,
                session_generation,
                revision: 5,
                recovery_id: "completion-test",
                recovery_binding_generation: 0,
                worker_binding_generation: 0,
                succeeded: false,
                now: Duration::from_secs(2),
            },)
            .is_ok()
    );
    assert_eq!(runtime_binding_generation, 0);
    assert!(gate.is_rebind_pending());
    Ok(())
}

#[test]
fn checked_conflict_save_creates_then_reuses_the_session_recovery_item()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let target = root.join("draft.cdoc");
    fs::write(&target, b"local baseline")?;
    let baseline = crate::document_session::content_digest(b"local baseline");
    fs::write(&target, b"external edit")?;
    let document_storage = crate::document_storage::DocumentStorage;
    let recovery_storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let coordinator = DocumentRecoveryCoordinator;

    let first = coordinator.save_checked(
        &document_storage,
        Some(&recovery_storage),
        CheckedRecoverySave {
            target: &target,
            bytes: b"first local snapshot",
            baseline_digest: &baseline,
            recovery_original_path: &target,
            recovery_baseline_digest: Some(&baseline),
            batch: &crate::document_storage::DocumentWriteBatch::default(),
            recovery_id: None,
            binding_generation: 0,
            document_revision: 0,
        },
    );
    assert!(first.conflict);
    assert!(first.replace_allowed);
    assert!(first.recovery_created);
    assert!(first.error.is_none());
    let id = first.recovery_id.ok_or("missing recovery id")?;

    let mut session = DocumentSessionService::new_blank()?;
    let session_generation = session.session_generation();
    let mut lifecycle = DocumentLifecycleService::new(session_generation);
    let mut lease = None;
    let mut binding_generation = 0;
    let mut gate = None;
    coordinator.bind_session(RecoverySessionBind {
        storage: &recovery_storage,
        session: &mut session,
        lifecycle: &mut lifecycle,
        binding: RecoverySessionBinding {
            lease: &mut lease,
            generation: &mut binding_generation,
            update_gate: &mut gate,
        },
        session_generation,
        source_revision: 0,
        expected_binding_generation: 0,
        id: id.clone(),
        original_path: &target,
        baseline_digest: Some(baseline.clone()),
        now: Duration::ZERO,
    })?;
    assert!(lease.is_some());
    assert!(gate.is_some());

    let save_as_target = root.join("save-as.cdoc");
    let save_as_snapshot = caret_doc::CdocFile::new(caret_doc::Document::blank())?.to_bytes()?;
    let batch = crate::document_storage::DocumentWriteBatch::default();
    document_storage.save_snapshot_unconditionally_in_batch(
        &batch,
        &save_as_target,
        &save_as_snapshot,
    )?;
    fs::write(&save_as_target, b"external Save As target edit")?;
    let second = coordinator.save_checked(
        &document_storage,
        Some(&recovery_storage),
        CheckedRecoverySave {
            target: &save_as_target,
            bytes: b"newer local snapshot",
            baseline_digest: &baseline,
            recovery_original_path: &target,
            recovery_baseline_digest: Some(&baseline),
            batch: &batch,
            recovery_id: Some(&id),
            binding_generation,
            document_revision: 1,
        },
    );
    assert!(second.conflict);
    assert!(!second.recovery_created);
    assert_eq!(second.recovery_id.as_deref(), Some(id.as_str()));
    assert!(second.error.is_none());
    assert_eq!(fs::read(&save_as_target)?, b"external Save As target edit");
    drop(lease);
    let (envelope, payload) = recovery_storage.load(&id)?;
    assert_eq!(envelope.original_path, target.to_string_lossy());
    assert_eq!(payload, b"newer local snapshot");
    coordinator.forget_gate(&id);
    Ok(())
}

#[test]
fn scan_entries_reports_corrupt_and_future_schema_without_deleting_them()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let directory = root.join("recovery");
    let storage = DocumentRecoveryStorage::new(directory.clone());

    let healthy_id = storage.store(
        RecoveryKind::LocalDocument,
        &PathBuf::from("/documents/healthy.cdoc"),
        None,
        b"healthy payload",
    )?;
    let active_id = storage.store(
        RecoveryKind::LocalDocument,
        &PathBuf::from("/documents/active.cdoc"),
        None,
        b"active payload",
    )?;
    let _active_lease = storage.acquire_session_lease(&active_id)?;

    let corrupt_id = "00000000000000000000000000000001-00000001-0000000000000001";
    let corrupt_path = directory.join(format!("{corrupt_id}.json"));
    fs::write(&corrupt_path, b"{\"schema\":1,\"kind\":\"local_document\"")?;

    let future_id = "00000000000000000000000000000002-00000001-0000000000000002";
    let future_path = directory.join(format!("{future_id}.json"));
    let future_json = serde_json::json!({
        "schema": 99,
        "kind": "local_document",
        "original_path": "/documents/future.cdoc",
        "baseline_digest": null,
        "created_unix_seconds": 10,
        "updated_unix_seconds": 10,
        "payload_base64": ""
    });
    fs::write(&future_path, serde_json::to_vec(&future_json)?)?;

    let scan = storage.scan_entries()?;
    assert_eq!(scan.entries.len(), 1);
    assert_eq!(scan.entries[0].id, healthy_id);
    assert_eq!(
        scan.issues,
        vec![
            super::RecoveryEntryIssue {
                id: corrupt_id.to_owned(),
                kind: super::RecoveryEntryIssueKind::InvalidEnvelope,
            },
            super::RecoveryEntryIssue {
                id: future_id.to_owned(),
                kind: super::RecoveryEntryIssueKind::UnsupportedSchema(99),
            },
        ]
    );
    assert!(corrupt_path.exists());
    assert!(future_path.exists());
    Ok(())
}

#[test]
fn update_validates_old_envelope_schema_without_discarding_bytes_on_error()
-> Result<(), Box<dyn std::error::Error>> {
    let (root, _cleanup) = recovery_fixture()?;
    let directory = root.join("recovery");
    let storage = DocumentRecoveryStorage::new(directory.clone());

    let wrong_type_id = "00000000000000000000000000000003-00000001-0000000000000003";
    let wrong_type_path = directory.join(format!("{wrong_type_id}.json"));
    let wrong_type_bytes = serde_json::to_vec(&serde_json::json!({
        "schema": 1,
        "kind": "local_document",
        "original_path": "/documents/bad.cdoc",
        "baseline_digest": null,
        "created_unix_seconds": 10,
        "updated_unix_seconds": 10,
        "payload_base64": 12345
    }))?;
    fs::create_dir_all(&directory)?;
    fs::write(&wrong_type_path, &wrong_type_bytes)?;

    let err = storage.update(
        wrong_type_id,
        RecoveryKind::LocalDocument,
        &PathBuf::from("/documents/bad.cdoc"),
        None,
        b"replacement",
    );
    assert!(matches!(err, Err(super::RecoveryError::InvalidEnvelope(_))));
    assert_eq!(fs::read(&wrong_type_path)?, wrong_type_bytes);

    let id = storage.store(
        RecoveryKind::LocalDocument,
        &PathBuf::from("/documents/ok.cdoc"),
        Some("base".to_owned()),
        &vec![b'x'; 64 * 1024],
    )?;
    storage.update(
        &id,
        RecoveryKind::LocalDocument,
        &PathBuf::from("/documents/ok.cdoc"),
        Some("base".to_owned()),
        b"updated payload",
    )?;
    let (envelope, payload) = storage.load(&id)?;
    assert_eq!(envelope.original_path, "/documents/ok.cdoc");
    assert_eq!(envelope.baseline_digest.as_deref(), Some("base"));
    assert_eq!(payload, b"updated payload");
    Ok(())
}
