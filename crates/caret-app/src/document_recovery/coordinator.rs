//! 协调文档冲突保存、恢复绑定、租约与后台快照回报。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::{
    DocumentRecoveryStorage, RecoveryEntry, RecoveryError, RecoveryKind, RecoveryProcessLease,
    RecoverySessionLease, RecoverySnapshotIdentity,
};
use crate::document_session::DocumentSessionService;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// 协调同一恢复条目的后台快照更新、绑定代际与待安装租约。
///
/// FFI 只传递此服务返回的快照身份；gate 的串行化和过期裁决由应用层持有。
#[derive(Debug)]
pub struct RecoveryUpdateGate {
    operation: Mutex<()>,
    pending: std::sync::atomic::AtomicBool,
    target_revision: AtomicU64,
    binding_generation: AtomicU64,
}

impl RecoveryUpdateGate {
    fn new(binding_generation: u64) -> Self {
        Self {
            operation: Mutex::new(()),
            pending: std::sync::atomic::AtomicBool::new(false),
            target_revision: AtomicU64::new(0),
            binding_generation: AtomicU64::new(binding_generation),
        }
    }

    /// 当前是否正等待后台重绑恢复项。
    pub fn is_rebind_pending(&self) -> bool {
        self.pending.load(Ordering::Acquire)
    }

    /// 返回当前恢复绑定代际。
    pub fn binding_generation(&self) -> u64 {
        self.binding_generation.load(Ordering::Acquire)
    }

    /// 返回待重绑任务绑定的文档修订。
    pub fn target_revision(&self) -> u64 {
        self.target_revision.load(Ordering::Acquire)
    }

    /// 锁定此条目的串行操作；用于在调用方需要与 worker 原子排序时持锁。
    pub fn lock_operation(&self) -> Result<std::sync::MutexGuard<'_, ()>, String> {
        self.operation
            .lock()
            .map_err(|_| "recovery.update_gate_unavailable".to_owned())
    }

    /// 原子记录因修订代际回绕而等待重新绑定的目标修订。
    pub(crate) fn mark_rebind_pending(&self, revision: u64) {
        self.target_revision.store(revision, Ordering::Relaxed);
        self.pending.store(true, Ordering::Release);
    }

    /// 若 gate 正等待重绑，则推进其目标修订。
    pub(crate) fn advance_pending_revision(&self, revision: u64) {
        if self.is_rebind_pending() {
            self.target_revision.store(revision, Ordering::Release);
        }
    }
}

/// 进程内恢复更新协调器；存储对象仍由应用配置时注入。
#[derive(Debug, Clone, Copy, Default)]
pub struct DocumentRecoveryCoordinator;

#[derive(Default)]
struct StartupRecoveryState {
    storage: Option<DocumentRecoveryStorage>,
    process_lease: Option<RecoveryProcessLease>,
}

fn startup_recovery_state() -> &'static Mutex<StartupRecoveryState> {
    static STATE: OnceLock<Mutex<StartupRecoveryState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(StartupRecoveryState::default()))
}

// 配置与启动扫描由此互斥；状态锁只复制或更新内存状态，不跨文件 I/O 持有。
fn startup_recovery_operation() -> &'static Mutex<()> {
    static OPERATION: OnceLock<Mutex<()>> = OnceLock::new();
    OPERATION.get_or_init(|| Mutex::new(()))
}

/// 已完成恢复 fork、会话构造与持久化绑定的候选会话。
///
/// 来源条目继续持有租约，候选会话安装后接管新条目的租约。
pub struct PreparedRecoveryDocument {
    pub session: DocumentSessionService,
    pub snapshot_json: String,
    pub source_lease: RecoverySessionLease,
    pub session_lease: RecoverySessionLease,
    pub binding_generation: u64,
    pub update_gate: std::sync::Arc<RecoveryUpdateGate>,
}

/// 等待 native ticket 安装或取消的应用层候选会话。
///
/// 恢复候选保留准备时使用的 storage，目录配置切换后仍在原目录清理租约。
pub struct PreparedDocument {
    session: DocumentSessionService,
    snapshot_json: String,
    expected_session_generation: u64,
    expected_document_generation: u64,
    recovery: Option<PreparedRecoveryOwnership>,
}

struct PreparedRecoveryOwnership {
    storage: DocumentRecoveryStorage,
    source_lease: RecoverySessionLease,
    session_lease: RecoverySessionLease,
    binding_generation: u64,
    update_gate: std::sync::Arc<RecoveryUpdateGate>,
}

impl PreparedDocument {
    /// 封装普通打开得到的候选会话。
    pub fn plain(
        session: DocumentSessionService,
        snapshot_json: String,
        expected_session_generation: u64,
        expected_document_generation: u64,
    ) -> Self {
        Self {
            session,
            snapshot_json,
            expected_session_generation,
            expected_document_generation,
            recovery: None,
        }
    }

    /// 封装带来源/候选租约的恢复候选会话。
    pub fn recovered(
        prepared: PreparedRecoveryDocument,
        storage: DocumentRecoveryStorage,
        expected_session_generation: u64,
        expected_document_generation: u64,
    ) -> Self {
        Self {
            session: prepared.session,
            snapshot_json: prepared.snapshot_json,
            expected_session_generation,
            expected_document_generation,
            recovery: Some(PreparedRecoveryOwnership {
                storage,
                source_lease: prepared.source_lease,
                session_lease: prepared.session_lease,
                binding_generation: prepared.binding_generation,
                update_gate: prepared.update_gate,
            }),
        }
    }

    /// 取出预先生成的页面快照，避免复制大文档 JSON。
    pub fn take_snapshot_json(&mut self) -> String {
        std::mem::take(&mut self.snapshot_json)
    }

    /// 取消候选会话并尽力清理候选恢复项；来源项保持可恢复。
    pub fn cancel(self) {
        if let Some(recovery) = self.recovery {
            let _ = Self::remove_candidate(&recovery);
        }
    }

    /// 校验并安装候选会话，应用层负责租约交接和生命周期重置。
    pub fn install(
        self,
        current: &mut DocumentSessionService,
        lifecycle: &mut crate::document_lifecycle::DocumentLifecycleService,
        binding: RecoverySessionBinding<'_>,
    ) -> Result<(), String> {
        let Self {
            session,
            expected_session_generation,
            expected_document_generation,
            recovery,
            ..
        } = self;
        if let Err(error) = current.install_prepared_session(
            session,
            expected_session_generation,
            expected_document_generation,
        ) {
            if let Some(recovery) = recovery {
                let _ = Self::remove_candidate(&recovery);
            }
            return Err(error);
        }

        if let Some(recovery) = recovery {
            let _ = DocumentRecoveryCoordinator
                .remove_leased_entry(&recovery.storage, &recovery.source_lease);
            *binding.lease = Some(recovery.session_lease);
            *binding.generation = recovery.binding_generation;
            *binding.update_gate = Some(recovery.update_gate);
        } else {
            *binding.lease = None;
            *binding.generation = 0;
            *binding.update_gate = None;
        }
        lifecycle.set_session(
            current.session_generation(),
            current.recovery_id().is_some(),
        );
        Ok(())
    }

    fn remove_candidate(recovery: &PreparedRecoveryOwnership) -> Result<(), RecoveryError> {
        DocumentRecoveryCoordinator.remove_leased_entry(&recovery.storage, &recovery.session_lease)
    }
}

/// 一次保存完成回报所绑定的会话、文档修订与历史状态身份。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoverySaveCompletion {
    pub session_generation: u64,
    pub document_revision: u64,
    pub history_state_id: u64,
}

/// 已完成的文档文件写入类型；手动保存会取消被覆盖的待自动保存修订。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentWriteKind {
    Manual,
    AutoSave,
}

/// 保存完成时应用层仲裁所需的稳定输入。
pub struct DocumentWriteCompletion<'a> {
    pub session: &'a mut DocumentSessionService,
    pub lifecycle: &'a mut crate::document_lifecycle::DocumentLifecycleService,
    pub storage: Option<&'a DocumentRecoveryStorage>,
    pub binding: RecoverySessionBinding<'a>,
    pub kind: DocumentWriteKind,
    pub save: RecoverySaveCompletion,
    pub path: &'a Path,
    pub content_digest: &'a str,
    pub succeeded: bool,
    pub now: std::time::Duration,
}

/// 应用层决定完成后 FFI 应呈现的状态或唤醒。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentWriteCompletionDisposition {
    Status,
    Deadline(Option<crate::document_lifecycle::DocumentLifecycleDeadline>),
    Stale,
}

/// Worker 完成时用于裁决恢复快照是否仍属于当前会话的输入。
pub struct RecoveryUpdateCompletion<'a> {
    pub session: &'a DocumentSessionService,
    pub lifecycle: &'a mut crate::document_lifecycle::DocumentLifecycleService,
    pub gate: &'a RecoveryUpdateGate,
    pub runtime_binding_generation: &'a mut u64,
    pub session_generation: u64,
    pub revision: u64,
    pub recovery_id: &'a str,
    pub recovery_binding_generation: u64,
    pub worker_binding_generation: u64,
    pub succeeded: bool,
    pub now: std::time::Duration,
}

/// 将冲突恢复副本绑定到会话所需的状态与候选身份。
pub struct RecoverySessionBind<'a> {
    pub storage: &'a DocumentRecoveryStorage,
    pub session: &'a mut DocumentSessionService,
    pub lifecycle: &'a mut crate::document_lifecycle::DocumentLifecycleService,
    pub binding: RecoverySessionBinding<'a>,
    pub session_generation: u64,
    pub source_revision: u64,
    pub expected_binding_generation: u64,
    pub id: String,
    pub original_path: &'a Path,
    pub baseline_digest: Option<String>,
    pub now: std::time::Duration,
}

/// 活动文档持有的恢复租约、持久化绑定代际和异步更新 gate。
pub struct RecoverySessionBinding<'a> {
    pub lease: &'a mut Option<RecoverySessionLease>,
    pub generation: &'a mut u64,
    pub update_gate: &'a mut Option<std::sync::Arc<RecoveryUpdateGate>>,
}

fn update_gates()
-> &'static Mutex<std::collections::HashMap<String, std::sync::Arc<RecoveryUpdateGate>>> {
    static GATES: OnceLock<
        Mutex<std::collections::HashMap<String, std::sync::Arc<RecoveryUpdateGate>>>,
    > = OnceLock::new();
    GATES.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn pending_leases() -> &'static Mutex<std::collections::HashMap<String, RecoverySessionLease>> {
    static LEASES: OnceLock<Mutex<std::collections::HashMap<String, RecoverySessionLease>>> =
        OnceLock::new();
    LEASES.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// 恢复条目的应用层异步协调操作。
impl DocumentRecoveryCoordinator {
    /// 接收手动或自动文件写入结果，推进保存点、生命周期并按条件清理恢复绑定。
    pub fn document_write_finished(
        &self,
        completion: DocumentWriteCompletion<'_>,
    ) -> DocumentWriteCompletionDisposition {
        let DocumentWriteCompletion {
            session,
            lifecycle,
            storage,
            mut binding,
            kind,
            save,
            path,
            content_digest,
            succeeded,
            now,
        } = completion;
        if session.session_generation() != save.session_generation {
            return DocumentWriteCompletionDisposition::Stale;
        }
        if !succeeded {
            if kind == DocumentWriteKind::AutoSave {
                let _ = lifecycle.auto_save_finished(save.document_revision, false, now);
                if session.document_generation() != save.document_revision {
                    return DocumentWriteCompletionDisposition::Deadline(
                        lifecycle.next_deadline(now),
                    );
                }
            }
            return DocumentWriteCompletionDisposition::Status;
        }
        if !session.mark_saved(
            save.session_generation,
            save.document_revision,
            save.history_state_id,
            path,
            content_digest,
        ) {
            return DocumentWriteCompletionDisposition::Stale;
        }
        match kind {
            DocumentWriteKind::Manual => lifecycle.manually_saved(save.document_revision),
            DocumentWriteKind::AutoSave => {
                let _ = lifecycle.auto_save_finished(save.document_revision, true, now);
            }
        }
        // 清理失败不会回滚已经写入的用户文件；协调器会保留仍有效的恢复绑定。
        let _ = self.cleanup_recovery_after_saved(storage, session, lifecycle, &mut binding, save);
        let current_revision = session.document_generation() == save.document_revision;
        let needs_deadline = kind == DocumentWriteKind::AutoSave && !current_revision;
        if needs_deadline {
            DocumentWriteCompletionDisposition::Deadline(lifecycle.next_deadline(now))
        } else {
            DocumentWriteCompletionDisposition::Status
        }
    }

    /// 配置应用恢复目录并使旧目录的进程租约随配置一起失效。
    pub fn configure_startup_storage(&self, directory: std::path::PathBuf) -> Result<(), String> {
        let _operation = startup_recovery_operation()
            .lock()
            .map_err(|_| "recovery.storage_unavailable".to_owned())?;
        let mut state = startup_recovery_state()
            .lock()
            .map_err(|_| "recovery.storage_unavailable".to_owned())?;
        if state
            .storage
            .as_ref()
            .is_none_or(|storage| storage.directory != directory)
        {
            state.process_lease = None;
        }
        state.storage = Some(DocumentRecoveryStorage::new(directory));
        Ok(())
    }

    /// 返回当前配置的恢复存储服务。
    pub fn configured_startup_storage(&self) -> Result<DocumentRecoveryStorage, String> {
        startup_recovery_state()
            .lock()
            .map_err(|_| "recovery.storage_unavailable".to_owned())?
            .storage
            .clone()
            .ok_or_else(|| "recovery.storage_unavailable".to_owned())
    }

    /// 清理过期条目、确保当前目录持有共享进程租约，再列出轻量恢复元数据。
    pub fn scan_startup_entries(&self) -> Result<Vec<RecoveryEntry>, String> {
        let _operation = startup_recovery_operation()
            .lock()
            .map_err(|_| "recovery.storage_unavailable".to_owned())?;
        let storage = self.configured_startup_storage()?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        // 清理与进程租约获取均为尽力操作，保持既有扫描契约；列表错误仍返回给调用方。
        let _ = storage.purge_expired(now);
        let has_matching_lease = {
            let state = startup_recovery_state()
                .lock()
                .map_err(|_| "recovery.storage_unavailable".to_owned())?;
            state.process_lease.is_some()
        };
        if !has_matching_lease && let Ok(candidate) = storage.acquire_process_lease() {
            let mut state = startup_recovery_state()
                .lock()
                .map_err(|_| "recovery.storage_unavailable".to_owned())?;
            if state.process_lease.is_none() {
                state.process_lease = Some(candidate);
            }
        }
        storage.list_entries().map_err(|error| error.to_string())
    }

    /// 准备持有恢复条目租约和持久化绑定的候选会话。
    ///
    /// 先锁定并读取来源，再检查会话代际，保持错误优先级。准备失败时清理新条目并保留来源。
    /// 调用方用 [`PreparedDocument::recovered`] 封装结果并登记票据，安装与取消由候选会话处理。
    pub fn prepare_recovery(
        &self,
        storage: &DocumentRecoveryStorage,
        id: &str,
        expected_session_generation: u64,
        layout_threads: Option<usize>,
    ) -> Result<PreparedRecoveryDocument, String> {
        let (envelope, payload, source_lease) = storage
            .load_for_restore(id)
            .map_err(|error| error.to_string())?;
        let next_generation = expected_session_generation
            .checked_add(1)
            .ok_or_else(|| "document.session_generation_exhausted".to_owned())?;
        let (session_id, session_lease) = storage
            .fork_for_session(&envelope, &payload)
            .map_err(|error| error.to_string())?;

        let prepared = (|| {
            let (session, snapshot_json) = DocumentSessionService::prepare_recovery(
                &payload,
                session_id.clone(),
                envelope.original_path.clone(),
                envelope.baseline_digest.clone(),
                next_generation,
                layout_threads,
            )?;
            let binding_generation = storage
                .bind_session(
                    &session_id,
                    Path::new(&envelope.original_path),
                    envelope.baseline_digest.clone(),
                    session.document_generation(),
                )
                .map_err(|error| error.to_string())?;
            let update_gate = self.gate(&session_id, binding_generation)?;
            Ok((session, snapshot_json, binding_generation, update_gate))
        })();
        match prepared {
            Ok((session, snapshot_json, binding_generation, update_gate)) => {
                Ok(PreparedRecoveryDocument {
                    session,
                    snapshot_json,
                    source_lease,
                    session_lease,
                    binding_generation,
                    update_gate,
                })
            }
            Err(error) => {
                let _ = self.remove_leased_entry(storage, &session_lease);
                Err(error)
            }
        }
    }

    /// 用现有租约删除条目。只有持久化删除成功后才注销串行更新 gate。
    pub fn remove_leased_entry(
        &self,
        storage: &DocumentRecoveryStorage,
        lease: &RecoverySessionLease,
    ) -> Result<(), RecoveryError> {
        storage.remove_leased(lease)?;
        self.forget_gate(lease.id());
        Ok(())
    }

    /// 与 [`Self::replace_external`] 等价，但写入已通过 `to_bytes` 校验的受信快照。
    pub fn replace_external_trusted(
        &self,
        document_storage: &crate::document_storage::DocumentStorage,
        batch: &crate::document_storage::DocumentWriteBatch,
        recovery_storage: Option<&DocumentRecoveryStorage>,
        target: &Path,
        payload: &crate::document_storage::TrustedSavePayload,
    ) -> Result<crate::document_storage::DocumentWriteOutcome, String> {
        self.backup_external_version(recovery_storage, target)?;
        document_storage
            .save_trusted_snapshot_unconditionally_in_batch(batch, target, payload)
            .map_err(|error| error.to_string())
    }

    fn backup_external_version(
        &self,
        recovery_storage: Option<&DocumentRecoveryStorage>,
        target: &Path,
    ) -> Result<(), String> {
        let external_bytes = std::fs::read(target)
            .map_err(|error| format!("document.external_backup_read_failed: {error}"))?;
        let recovery_storage =
            recovery_storage.ok_or_else(|| "recovery.storage_unavailable".to_owned())?;
        recovery_storage
            .store(
                RecoveryKind::ExternalVersion,
                target,
                Some(crate::document_session::content_digest(&external_bytes)),
                &external_bytes,
            )
            .map_err(|error| format!("document.external_backup_failed: {error}"))?;
        Ok(())
    }

    /// 将用户确认替换的外部版本先备份到恢复区，再原子写入文档快照。
    ///
    /// `target` 是发生外部冲突的文档路径，`bytes` 是待写入的本地文档快照，
    /// `recovery_storage` 是由调用方配置并借用的恢复存储，不会被本方法持有。
    /// 成功返回 `Ok(())`；目标读取、恢复区不可用或备份写入失败时返回可呈现的错误，
    /// 并保持目标文件原样。目标写入失败时，已写入的外部版本恢复副本仍可供用户恢复。
    pub fn replace_external(
        &self,
        document_storage: &crate::document_storage::DocumentStorage,
        batch: &crate::document_storage::DocumentWriteBatch,
        recovery_storage: Option<&DocumentRecoveryStorage>,
        target: &Path,
        bytes: &[u8],
    ) -> Result<crate::document_storage::DocumentWriteOutcome, String> {
        self.backup_external_version(recovery_storage, target)?;
        document_storage
            .save_snapshot_unconditionally_in_batch(batch, target, bytes)
            .map_err(|error| error.to_string())
    }

    /// 条件保存内部受信文档快照，并在外部版本冲突时创建或刷新会话恢复副本。
    ///
    /// 正常写入与冲突恢复副本统一使用 `request.payload.bytes()`，避免字节双源分裂。
    pub fn save_checked_trusted(
        &self,
        document_storage: &crate::document_storage::DocumentStorage,
        recovery_storage: Option<&DocumentRecoveryStorage>,
        request: CheckedTrustedRecoverySave<'_>,
    ) -> CheckedRecoverySaveOutcome {
        let save_result = document_storage.save_trusted_snapshot_in_batch(
            request.batch,
            request.target,
            request.payload,
            request.baseline_digest,
        );
        self.finish_save_checked(
            recovery_storage,
            request.target,
            request.payload.bytes(),
            request.baseline_digest,
            request.recovery_original_path,
            request.recovery_baseline_digest,
            request.recovery_id,
            request.binding_generation,
            request.document_revision,
            save_result,
        )
    }

    /// 条件保存文档，并在外部版本冲突时创建或刷新会话恢复副本。
    pub fn save_checked(
        &self,
        document_storage: &crate::document_storage::DocumentStorage,
        recovery_storage: Option<&DocumentRecoveryStorage>,
        request: CheckedRecoverySave<'_>,
    ) -> CheckedRecoverySaveOutcome {
        let save_result = document_storage.save_snapshot_in_batch(
            request.batch,
            request.target,
            request.bytes,
            request.baseline_digest,
        );
        self.finish_save_checked(
            recovery_storage,
            request.target,
            request.bytes,
            request.baseline_digest,
            request.recovery_original_path,
            request.recovery_baseline_digest,
            request.recovery_id,
            request.binding_generation,
            request.document_revision,
            save_result,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_save_checked(
        &self,
        recovery_storage: Option<&DocumentRecoveryStorage>,
        target: &Path,
        bytes: &[u8],
        baseline_digest: &str,
        recovery_original_path: &Path,
        recovery_baseline_digest: Option<&str>,
        recovery_id: Option<&str>,
        binding_generation: u64,
        document_revision: u64,
        save_result: Result<
            crate::document_storage::DocumentWriteOutcome,
            crate::document_storage::DocumentStorageError,
        >,
    ) -> CheckedRecoverySaveOutcome {
        let baseline = (!baseline_digest.is_empty()).then(|| baseline_digest.to_owned());
        match save_result {
            Ok(outcome) => CheckedRecoverySaveOutcome {
                conflict: false,
                replace_allowed: false,
                recovery_id: None,
                recovery_created: false,
                durability_warning: outcome.durability_warning,
                error: None,
            },
            Err(
                error @ (crate::document_storage::DocumentStorageError::ExternalConflict
                | crate::document_storage::DocumentStorageError::ExternalTargetUnavailable(
                    _,
                )),
            ) => {
                let replace_allowed = matches!(
                    error,
                    crate::document_storage::DocumentStorageError::ExternalConflict
                );
                let recovery_created = recovery_id.is_none();
                let stored = if let Some(recovery_storage) = recovery_storage {
                    if let Some(id) = recovery_id {
                        match self.existing_gate(id) {
                            Ok(gate) => {
                                let update = self.update_snapshot(
                                    recovery_storage,
                                    &gate,
                                    id,
                                    RecoverySnapshotIdentity::new(
                                        recovery_original_path,
                                        recovery_baseline_digest,
                                        binding_generation,
                                        document_revision,
                                    ),
                                    false,
                                    bytes,
                                );
                                if update.error.is_empty() {
                                    Ok(id.to_owned())
                                } else {
                                    Err(update.error)
                                }
                            }
                            Err(error) => Err(error),
                        }
                    } else {
                        recovery_storage
                            .store_for_session(target, baseline, bytes)
                            .and_then(|(id, lease)| {
                                self.register_pending_lease(recovery_storage, lease)
                                    .map(|()| id)
                            })
                            .map_err(|error| error.to_string())
                    }
                } else {
                    Err("recovery.storage_unavailable".to_owned())
                };
                match stored {
                    Ok(id) => CheckedRecoverySaveOutcome {
                        conflict: true,
                        replace_allowed,
                        recovery_id: Some(id),
                        recovery_created,
                        durability_warning: None,
                        error: None,
                    },
                    Err(error) => CheckedRecoverySaveOutcome {
                        conflict: true,
                        replace_allowed: false,
                        recovery_id: None,
                        recovery_created: false,
                        durability_warning: None,
                        error: Some(error),
                    },
                }
            }
            Err(error) => CheckedRecoverySaveOutcome {
                conflict: false,
                replace_allowed: false,
                recovery_id: None,
                recovery_created: false,
                durability_warning: None,
                error: Some(error.to_string()),
            },
        }
    }

    /// 为恢复条目获取进程内串行 gate。
    pub fn gate(
        &self,
        id: &str,
        binding_generation: u64,
    ) -> Result<std::sync::Arc<RecoveryUpdateGate>, String> {
        let mut gates = update_gates()
            .lock()
            .map_err(|_| "recovery.update_gate_unavailable".to_owned())?;
        let gate = gates
            .entry(id.to_owned())
            .or_insert_with(|| std::sync::Arc::new(RecoveryUpdateGate::new(0)))
            .clone();
        if !gate.is_rebind_pending() {
            gate.binding_generation
                .store(binding_generation, Ordering::Release);
        }
        Ok(gate)
    }

    /// 仅取已注册的 gate，未注册的身份视为过期。
    pub fn existing_gate(&self, id: &str) -> Result<std::sync::Arc<RecoveryUpdateGate>, String> {
        update_gates()
            .lock()
            .map_err(|_| "recovery.update_gate_unavailable".to_owned())?
            .get(id)
            .cloned()
            .ok_or_else(|| "recovery.stale_identity".to_owned())
    }

    /// 删除成功后解除 gate 注册；在途 worker 仍持有自己的 Arc。
    pub fn forget_gate(&self, id: &str) {
        if let Ok(mut gates) = update_gates().lock() {
            gates.remove(id);
        }
    }

    /// 暂存冲突创建出的新租约，等待 GUI 线程绑定到文档会话。
    pub fn register_pending_lease(
        &self,
        storage: &DocumentRecoveryStorage,
        lease: RecoverySessionLease,
    ) -> Result<(), RecoveryError> {
        match pending_leases().lock() {
            Ok(mut leases) => {
                leases.insert(lease.id().to_owned(), lease);
                Ok(())
            }
            Err(_) => {
                let _ = storage.remove_leased(&lease);
                Err(RecoveryError::Busy)
            }
        }
    }

    /// 取回冲突创建的新租约；没有暂存租约时调用方可向存储申请已有项租约。
    pub fn take_pending_lease(&self, id: &str) -> Option<RecoverySessionLease> {
        pending_leases()
            .lock()
            .ok()
            .and_then(|mut leases| leases.remove(id))
    }

    /// 返回尚未安装到文档会话的冲突恢复租约数量。
    pub fn pending_lease_count(&self) -> usize {
        pending_leases()
            .lock()
            .map(|leases| leases.len())
            .unwrap_or_default()
    }

    /// 取消未绑定的新租约但保留恢复条目。
    pub fn cancel_pending_lease(&self, id: &str) {
        if let Ok(mut leases) = pending_leases().lock() {
            leases.remove(id);
        }
    }

    /// 按 gate 顺序执行必要重绑和快照写入，拒绝被新修订或绑定取代的 worker。
    pub fn update_snapshot(
        &self,
        storage: &DocumentRecoveryStorage,
        gate: &RecoveryUpdateGate,
        id: &str,
        captured: RecoverySnapshotIdentity<'_>,
        rebind_requested: bool,
        bytes: &[u8],
    ) -> RecoveryUpdateOutcome {
        let RecoverySnapshotIdentity {
            original_path,
            baseline_digest,
            binding_generation: captured_binding_generation,
            document_revision,
        } = captured;
        let fail = |binding_generation, error| RecoveryUpdateOutcome {
            binding_generation,
            superseded: false,
            error,
        };
        let superseded = |binding_generation| RecoveryUpdateOutcome {
            binding_generation,
            superseded: true,
            error: "document.stale_recovery_completion".to_owned(),
        };
        let _operation = match gate.operation.lock() {
            Ok(guard) => guard,
            Err(_) => {
                return fail(
                    captured_binding_generation,
                    "recovery.update_gate_unavailable".to_owned(),
                );
            }
        };
        let pending = gate.pending.load(Ordering::Acquire);
        let target_revision = gate.target_revision.load(Ordering::Acquire);
        let mut binding_generation = gate.binding_generation.load(Ordering::Acquire);
        if pending {
            if !rebind_requested || document_revision != target_revision {
                return superseded(binding_generation);
            }
            match storage.bind_session(
                id,
                original_path,
                baseline_digest.map(str::to_owned),
                document_revision,
            ) {
                Ok(generation) => {
                    binding_generation = generation;
                    gate.binding_generation.store(generation, Ordering::Release);
                    gate.pending.store(false, Ordering::Release);
                }
                Err(error) => return fail(binding_generation, error.to_string()),
            }
        } else if captured_binding_generation != binding_generation
            && !(rebind_requested && target_revision == document_revision)
        {
            return superseded(binding_generation);
        }
        match storage.update_if_identity_matches(
            id,
            RecoveryKind::LocalDocument,
            RecoverySnapshotIdentity::new(
                original_path,
                baseline_digest,
                binding_generation,
                document_revision,
            ),
            bytes,
        ) {
            Ok(()) => RecoveryUpdateOutcome {
                binding_generation,
                superseded: false,
                error: String::new(),
            },
            Err(error) => fail(binding_generation, error.to_string()),
        }
    }

    /// 仲裁 worker 完成回报，并为完成期间产生的新修订恢复恢复快照排期。
    pub fn update_finished(
        &self,
        completion: RecoveryUpdateCompletion<'_>,
    ) -> Result<Option<crate::document_lifecycle::DocumentLifecycleDeadline>, &'static str> {
        let RecoveryUpdateCompletion {
            session,
            lifecycle,
            gate,
            runtime_binding_generation,
            session_generation,
            revision,
            recovery_id,
            recovery_binding_generation,
            worker_binding_generation,
            succeeded,
            now,
        } = completion;
        if session.session_generation() != session_generation
            || session.recovery_id() != Some(recovery_id)
        {
            return Err("document.stale_recovery_completion");
        }
        let pending = gate.is_rebind_pending();
        let current_generation = gate.binding_generation();
        let binding_is_current = !pending && current_generation == worker_binding_generation;
        let failed_rebind_is_current = pending
            && !succeeded
            && *runtime_binding_generation == recovery_binding_generation
            && worker_binding_generation == current_generation;
        if !binding_is_current && !failed_rebind_is_current {
            return Err("document.stale_recovery_completion");
        }
        let _ = lifecycle.recovery_update_finished(revision, succeeded, now);
        let binding_changed =
            binding_is_current && *runtime_binding_generation != worker_binding_generation;
        if binding_changed {
            *runtime_binding_generation = worker_binding_generation;
            lifecycle.recovery_binding_changed();
        }
        if (binding_changed || (pending && !succeeded))
            && session.document_generation() > revision
            && session.recovery_id().is_some()
        {
            lifecycle.resume_recovery_revision(session.document_generation(), now);
        }
        Ok(lifecycle.next_deadline(now))
    }

    /// 删除已持久化保存或用户丢弃的会话恢复项，并原子解除其会话绑定。
    ///
    /// 删除失败时保留所有会话字段、gate、租约和刷新策略，调用方可继续显示并更新恢复项。
    pub fn cleanup_bound_session(
        &self,
        storage: &DocumentRecoveryStorage,
        session: &mut DocumentSessionService,
        lifecycle: &mut crate::document_lifecycle::DocumentLifecycleService,
        binding: &mut RecoverySessionBinding<'_>,
    ) -> Result<bool, RecoveryError> {
        let Some(id) = session.recovery_id().map(str::to_owned) else {
            return Ok(false);
        };
        let removed = match binding.lease.as_ref() {
            Some(lease) if lease.id() == id => self.remove_leased_entry(storage, lease),
            _ => storage.remove(&id).map(|()| self.forget_gate(&id)),
        };
        removed?;

        // 删除期间独占借用 session，成功删除后恢复项身份不会变化。
        let _ = session.clear_recovery_id();
        *binding.generation = binding.generation.saturating_add(1);
        *binding.update_gate = None;
        *binding.lease = None;
        lifecycle.set_recovery_enabled(false);
        Ok(true)
    }

    /// 仅当成功保存回报仍对应当前会话、修订与历史状态时清理恢复项。
    pub fn cleanup_recovery_after_saved(
        &self,
        storage: Option<&DocumentRecoveryStorage>,
        session: &mut DocumentSessionService,
        lifecycle: &mut crate::document_lifecycle::DocumentLifecycleService,
        binding: &mut RecoverySessionBinding<'_>,
        completion: RecoverySaveCompletion,
    ) -> Result<bool, RecoveryError> {
        if session.session_generation() != completion.session_generation
            || session.document_generation() != completion.document_revision
            || session.history_state_id() != completion.history_state_id
        {
            return Ok(false);
        }
        let cleaned = if let Some(storage) = storage {
            self.cleanup_bound_session(storage, session, lifecycle, binding)?
        } else {
            false
        };
        lifecycle.set_recovery_enabled(session.recovery_id().is_some());
        Ok(cleaned)
    }

    /// 将冲突创建的恢复副本绑定到活动会话，并安装对应租约与刷新策略。
    pub fn bind_session(&self, binding: RecoverySessionBind<'_>) -> Result<(), String> {
        let RecoverySessionBind {
            storage,
            session,
            lifecycle,
            binding,
            session_generation,
            source_revision,
            expected_binding_generation,
            id,
            original_path,
            baseline_digest,
            now,
        } = binding;
        let RecoverySessionBinding {
            lease: runtime_lease,
            generation: runtime_binding_generation,
            update_gate: runtime_gate,
        } = binding;
        let original_path_text = original_path.to_string_lossy();
        let binding_unchanged =
            session.recovery_binding_matches(&id, &original_path_text, baseline_digest.as_deref());
        if session.session_generation() != session_generation
            || *runtime_binding_generation != expected_binding_generation
        {
            return Err("document.stale_recovery_completion".to_owned());
        }
        let lease = if runtime_lease.as_ref().is_some_and(|lease| lease.id() == id) {
            None
        } else if let Some(lease) = self.take_pending_lease(&id) {
            Some(lease)
        } else {
            Some(
                storage
                    .acquire_session_lease(&id)
                    .map_err(|error| error.to_string())?,
            )
        };
        let binding_generation = if binding_unchanged {
            *runtime_binding_generation
        } else {
            storage
                .bind_session(&id, original_path, baseline_digest.clone(), source_revision)
                .map_err(|error| error.to_string())?
        };
        let update_gate = self.gate(&id, binding_generation)?;
        if !session.set_recovery_id(
            session_generation,
            id,
            original_path_text.into_owned(),
            baseline_digest,
        ) {
            return Err("document.stale_recovery_completion".to_owned());
        }
        if let Some(lease) = lease {
            *runtime_lease = Some(lease);
        }
        *runtime_gate = Some(update_gate);
        lifecycle.set_recovery_enabled(true);
        if !binding_unchanged {
            *runtime_binding_generation = binding_generation;
            lifecycle.recovery_binding_changed();
        }
        let current_revision = session.document_generation();
        if current_revision > source_revision {
            lifecycle.edited(current_revision, true, now);
        }
        Ok(())
    }
}

/// 恢复快照后台操作的完成状态，供 FFI 转换为稳定桥接结构。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryUpdateOutcome {
    pub binding_generation: u64,
    pub superseded: bool,
    pub error: String,
}

/// 带恢复副本的条件保存输入；FFI 只负责把其 DTO 值组装成该快照。
pub struct CheckedRecoverySave<'a> {
    pub target: &'a Path,
    pub bytes: &'a [u8],
    pub baseline_digest: &'a str,
    pub recovery_original_path: &'a Path,
    pub recovery_baseline_digest: Option<&'a str>,
    pub batch: &'a crate::document_storage::DocumentWriteBatch,
    pub recovery_id: Option<&'a str>,
    pub binding_generation: u64,
    pub document_revision: u64,
}

/// 内部受信快照的条件保存与恢复副本请求；正常写入与冲突备份共用同一份 `payload`。
pub struct CheckedTrustedRecoverySave<'a> {
    pub target: &'a Path,
    pub payload: &'a crate::document_storage::TrustedSavePayload,
    pub baseline_digest: &'a str,
    pub recovery_original_path: &'a Path,
    pub recovery_baseline_digest: Option<&'a str>,
    pub batch: &'a crate::document_storage::DocumentWriteBatch,
    pub recovery_id: Option<&'a str>,
    pub binding_generation: u64,
    pub document_revision: u64,
}

/// 条件保存与恢复副本协调结果，不含桥接层错误前缀或 JSON 格式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedRecoverySaveOutcome {
    pub conflict: bool,
    pub replace_allowed: bool,
    pub recovery_id: Option<String>,
    pub recovery_created: bool,
    pub durability_warning: Option<String>,
    pub error: Option<String>,
}

#[cfg(test)]
mod startup_tests {
    use super::*;
    use crate::document_recovery::RecoveryKind;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);
    static STARTUP_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn test_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "caret-startup-recovery-{label}-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn age_entry(storage: &DocumentRecoveryStorage, id: &str, seconds: u64) -> std::io::Result<()> {
        let path = storage.directory.join(format!("{id}.json"));
        let mut envelope: serde_json::Value =
            serde_json::from_slice(&fs::read(&path)?).map_err(std::io::Error::other)?;
        envelope["created_unix_seconds"] = serde_json::json!(seconds);
        envelope["updated_unix_seconds"] = serde_json::json!(seconds);
        fs::write(path, serde_json::to_vec(&envelope)?)
    }

    #[test]
    fn startup_scan_purges_expired_entries_and_keeps_fresh_metadata() -> Result<(), String> {
        let _guard = STARTUP_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let root = test_root("purge");
        let coordinator = DocumentRecoveryCoordinator;
        coordinator.configure_startup_storage(root.join("recovery"))?;
        let storage = coordinator.configured_startup_storage()?;
        let expired = storage
            .store(
                RecoveryKind::LocalDocument,
                Path::new("expired.cdoc"),
                None,
                b"old",
            )
            .map_err(|error| error.to_string())?;
        let fresh = storage
            .store(
                RecoveryKind::LocalDocument,
                Path::new("fresh.cdoc"),
                None,
                b"new",
            )
            .map_err(|error| error.to_string())?;
        age_entry(&storage, &expired, 1).map_err(|error| error.to_string())?;
        let recovery_directory = root.join("recovery");

        let entries = coordinator.scan_startup_entries()?;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, fresh);
        assert!(!recovery_directory.join(format!("{expired}.json")).exists());
        assert!(recovery_directory.join(format!("{fresh}.json")).exists());
        coordinator.configure_startup_storage(test_root("purge-release"))?;
        fs::remove_dir_all(root).map_err(|error| error.to_string())
    }

    #[test]
    fn startup_scan_respects_an_existing_process_lease_and_reconfiguration_releases_old_root()
    -> Result<(), String> {
        let _guard = STARTUP_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let first_root = test_root("first");
        let second_root = test_root("second");
        let coordinator = DocumentRecoveryCoordinator;
        coordinator.configure_startup_storage(first_root.join("recovery"))?;
        let first = coordinator.configured_startup_storage()?;
        let expired = first
            .store(
                RecoveryKind::LocalDocument,
                Path::new("expired.cdoc"),
                None,
                b"old",
            )
            .map_err(|error| error.to_string())?;
        age_entry(&first, &expired, 1).map_err(|error| error.to_string())?;
        let external_lease = first
            .acquire_process_lease()
            .map_err(|error| error.to_string())?;
        let entries = coordinator.scan_startup_entries()?;
        assert_eq!(entries.len(), 1, "held process lease keeps expired entry");
        assert!(
            first_root
                .join("recovery")
                .join(format!("{expired}.json"))
                .exists()
        );
        drop(external_lease);

        coordinator.configure_startup_storage(first_root.join("recovery"))?;
        assert_eq!(
            first
                .purge_expired(u64::MAX)
                .map_err(|error| error.to_string())?,
            0,
            "reconfiguring the same root retains its process lease"
        );

        coordinator.configure_startup_storage(second_root.join("recovery"))?;
        let second = coordinator.configured_startup_storage()?;
        let second_entry = second
            .store(
                RecoveryKind::LocalDocument,
                Path::new("second.cdoc"),
                None,
                b"second",
            )
            .map_err(|error| error.to_string())?;
        let entries = coordinator.scan_startup_entries()?;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, second_entry);
        age_entry(&second, &second_entry, 1).map_err(|error| error.to_string())?;
        assert_eq!(
            first
                .purge_expired(u64::MAX)
                .map_err(|error| error.to_string())?,
            1,
            "reconfiguring releases the previous root's process lease"
        );
        assert_eq!(
            second
                .purge_expired(u64::MAX)
                .map_err(|error| error.to_string())?,
            0,
            "the startup scan retains a lease for the newly configured root"
        );
        coordinator.configure_startup_storage(test_root("release"))?;
        assert_eq!(
            second
                .purge_expired(u64::MAX)
                .map_err(|error| error.to_string())?,
            1,
            "the second root's expired entry is removable when its lease releases"
        );
        fs::remove_dir_all(first_root).map_err(|error| error.to_string())?;
        fs::remove_dir_all(second_root).map_err(|error| error.to_string())
    }
}
