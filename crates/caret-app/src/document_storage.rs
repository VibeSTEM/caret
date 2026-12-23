//! `.cdoc` 文件 I/O。领域模型与 JSON 编解码由 `caret-doc` 提供。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use crate::storage::atomic_file::{self, AtomicFileError};
use caret_doc::{CdocFile, DocumentError, OpenedDocument, open};
use std::collections::HashMap;
use std::fmt::{Display, Formatter};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

/// 文档文件访问失败。解码/校验错误与本地 I/O 错误分开报告。
#[derive(Debug)]
pub enum DocumentStorageError {
    Io(std::io::Error),
    Document(DocumentError),
    MissingParent,
    MissingFileName,
    ExternalConflict,
    ExternalTargetUnavailable(std::io::ErrorKind),
    SaveBatchUnavailable,
}

impl Display for DocumentStorageError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "document.storage_access_error: {error}"),
            Self::Document(error) => Display::fmt(error, formatter),
            Self::MissingParent => write!(formatter, "document.storage_missing_parent"),
            Self::MissingFileName => write!(formatter, "document.storage_missing_filename"),
            Self::ExternalConflict => write!(formatter, "document.external_conflict"),
            Self::ExternalTargetUnavailable(kind) => {
                write!(formatter, "document.external_target_unavailable: {kind:?}")
            }
            Self::SaveBatchUnavailable => write!(formatter, "document.save_batch_unavailable"),
        }
    }
}

impl std::error::Error for DocumentStorageError {}

impl From<DocumentError> for DocumentStorageError {
    fn from(error: DocumentError) -> Self {
        Self::Document(error)
    }
}

/// 文档写入结果。返回 `Ok` 表示目标文件已通过 `rename` 提交；
/// `durability_warning` 仅表示提交后的目录同步失败，未确认崩溃持久性。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocumentWriteOutcome {
    pub durability_warning: Option<String>,
}

/// 由 Rust 应用层刚编码、校验并计算摘要的不可变保存快照载荷。
///
/// 字段私有且仅在 `caret-app` 内部构造，防止外部任意字节跳过 `open(bytes)` 校验。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedSavePayload {
    bytes: Vec<u8>,
    content_digest: String,
}

impl TrustedSavePayload {
    pub(crate) fn new(bytes: Vec<u8>, content_digest: String) -> Self {
        Self {
            bytes,
            content_digest,
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn content_digest(&self) -> &str {
        &self.content_digest
    }
}

impl DocumentWriteOutcome {
    fn from_atomic(outcome: atomic_file::AtomicWriteOutcome) -> Self {
        Self {
            durability_warning: outcome
                .durability_warning
                .map(|error| format!("document.storage_durability_warning: {error}")),
        }
    }
}

/// 以显式路径打开或保存 `.cdoc`，不发现平台目录、不依赖 Qt。
#[derive(Debug, Clone, Copy, Default)]
pub struct DocumentStorage;

/// 按目标记录一个串行保存批次中最近一次成功写入的摘要。
/// 状态由 worker 持有的 FFI 批次句柄管理其生命周期。
#[derive(Debug, Default)]
pub struct DocumentWriteBatch {
    successful_digests: Mutex<HashMap<std::path::PathBuf, String>>,
}

impl DocumentStorage {
    /// 在后台读取文件字节；文档解析和会话替换由应用层在 Rust 中完成。
    pub fn read_file_bytes(&self, path: &Path) -> Result<Vec<u8>, DocumentStorageError> {
        fs::read(path).map_err(DocumentStorageError::Io)
    }

    pub fn open_file(&self, path: &Path) -> Result<OpenedDocument, DocumentStorageError> {
        let bytes = fs::read(path).map_err(DocumentStorageError::Io)?;
        Ok(open(&bytes)?)
    }

    /// 只接受可编辑文档类型；安全预览无法传入此方法。
    /// 先写入同目录临时文件并同步，再原子替换目标。
    pub fn save_file(
        &self,
        path: &Path,
        document: &CdocFile,
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        let payload = document.to_bytes()?;
        // rename 是提交点；目录同步失败以警告返回，与 Settings 共用同一回执语义。
        atomic_file::write(path, &payload)
            .map(DocumentWriteOutcome::from_atomic)
            .map_err(DocumentStorageError::from)
    }

    /// 原子写入 Rust 已生成并验证的文档快照。
    pub fn save_snapshot(
        &self,
        path: &Path,
        bytes: &[u8],
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        self.save_snapshot_with(path, bytes, atomic_file::write)
    }

    fn save_snapshot_with(
        &self,
        path: &Path,
        bytes: &[u8],
        write_atomic: impl FnOnce(
            &Path,
            &[u8],
        ) -> Result<atomic_file::AtomicWriteOutcome, AtomicFileError>,
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        let opened = open(bytes)?;
        let OpenedDocument::Editable(_) = opened else {
            return Err(DocumentStorageError::Document(
                DocumentError::ReadOnlyPreview,
            ));
        };
        write_atomic(path, bytes)
            .map(DocumentWriteOutcome::from_atomic)
            .map_err(DocumentStorageError::from)
    }

    /// 原子写入 Rust 内部已通过 `to_bytes` 校验的受信快照，跳过重复 `open(bytes)`。
    pub fn save_trusted_snapshot(
        &self,
        path: &Path,
        payload: &TrustedSavePayload,
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        self.save_trusted_snapshot_with(path, payload, atomic_file::write)
    }

    fn save_trusted_snapshot_with(
        &self,
        path: &Path,
        payload: &TrustedSavePayload,
        write_atomic: impl FnOnce(
            &Path,
            &[u8],
        ) -> Result<atomic_file::AtomicWriteOutcome, AtomicFileError>,
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        write_atomic(path, payload.bytes())
            .map(DocumentWriteOutcome::from_atomic)
            .map_err(DocumentStorageError::from)
    }

    /// 只有目标摘要仍与打开时基线一致才原子替换；缺失或变化一律拒绝。
    pub fn save_snapshot_if_unchanged(
        &self,
        path: &Path,
        bytes: &[u8],
        expected_digest: &str,
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        self.save_snapshot_in_batch(&DocumentWriteBatch::default(), path, bytes, expected_digest)
    }

    /// 首次写入按打开时摘要校验；后续只接受本批次对该路径的最近一次成功写入。
    pub fn save_snapshot_in_batch(
        &self,
        batch: &DocumentWriteBatch,
        path: &Path,
        bytes: &[u8],
        expected_digest: &str,
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        self.save_snapshot_in_batch_with(batch, path, bytes, expected_digest, atomic_file::write)
    }

    /// 在串行批次中条件写入内部受信快照，跳过重复 `open(bytes)` 与摘要重算。
    pub fn save_trusted_snapshot_in_batch(
        &self,
        batch: &DocumentWriteBatch,
        path: &Path,
        payload: &TrustedSavePayload,
        expected_digest: &str,
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        self.save_trusted_snapshot_in_batch_with(
            batch,
            path,
            payload,
            expected_digest,
            atomic_file::write,
        )
    }

    fn save_snapshot_in_batch_with(
        &self,
        batch: &DocumentWriteBatch,
        path: &Path,
        bytes: &[u8],
        expected_digest: &str,
        write_atomic: impl FnOnce(
            &Path,
            &[u8],
        ) -> Result<atomic_file::AtomicWriteOutcome, AtomicFileError>,
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        let mut successful_digests =
            Self::lock_and_verify_batch_target(batch, path, expected_digest)?;
        self.save_snapshot_and_record_digest(&mut successful_digests, path, bytes, write_atomic)
    }

    fn save_trusted_snapshot_in_batch_with(
        &self,
        batch: &DocumentWriteBatch,
        path: &Path,
        payload: &TrustedSavePayload,
        expected_digest: &str,
        write_atomic: impl FnOnce(
            &Path,
            &[u8],
        ) -> Result<atomic_file::AtomicWriteOutcome, AtomicFileError>,
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        let mut successful_digests =
            Self::lock_and_verify_batch_target(batch, path, expected_digest)?;
        self.save_trusted_and_record_digest(&mut successful_digests, path, payload, write_atomic)
    }

    fn lock_and_verify_batch_target<'a>(
        batch: &'a DocumentWriteBatch,
        path: &Path,
        expected_digest: &str,
    ) -> Result<std::sync::MutexGuard<'a, HashMap<std::path::PathBuf, String>>, DocumentStorageError>
    {
        let successful_digests = batch
            .successful_digests
            .lock()
            .map_err(|_| DocumentStorageError::SaveBatchUnavailable)?;
        let current = fs::read(path)
            .map_err(|error| DocumentStorageError::ExternalTargetUnavailable(error.kind()))?;
        let current_digest = crate::document_session::content_digest(&current);
        let accepted_digest = successful_digests
            .get(path)
            .map_or(expected_digest, String::as_str);
        if current_digest != accepted_digest {
            return Err(DocumentStorageError::ExternalConflict);
        }
        Ok(successful_digests)
    }

    /// 保留显式 Save As 覆盖语义，并记录成功结果供本批次后续保存使用。
    pub fn save_snapshot_unconditionally_in_batch(
        &self,
        batch: &DocumentWriteBatch,
        path: &Path,
        bytes: &[u8],
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        let mut successful_digests = batch
            .successful_digests
            .lock()
            .map_err(|_| DocumentStorageError::SaveBatchUnavailable)?;
        self.save_snapshot_and_record_digest(
            &mut successful_digests,
            path,
            bytes,
            atomic_file::write,
        )
    }

    /// 保留显式 Save As 覆盖语义，写入内部受信快照并复用预计算摘要记录批次基线。
    pub fn save_trusted_snapshot_unconditionally_in_batch(
        &self,
        batch: &DocumentWriteBatch,
        path: &Path,
        payload: &TrustedSavePayload,
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        let mut successful_digests = batch
            .successful_digests
            .lock()
            .map_err(|_| DocumentStorageError::SaveBatchUnavailable)?;
        self.save_trusted_and_record_digest(
            &mut successful_digests,
            path,
            payload,
            atomic_file::write,
        )
    }

    /// 成功写入后更新批次基线；调用方持有批次锁以串行化校验、写入和记录。
    fn save_snapshot_and_record_digest(
        &self,
        successful_digests: &mut HashMap<std::path::PathBuf, String>,
        path: &Path,
        bytes: &[u8],
        write_atomic: impl FnOnce(
            &Path,
            &[u8],
        ) -> Result<atomic_file::AtomicWriteOutcome, AtomicFileError>,
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        let outcome = self.save_snapshot_with(path, bytes, write_atomic)?;
        successful_digests.insert(
            path.to_path_buf(),
            crate::document_session::content_digest(bytes),
        );
        Ok(outcome)
    }

    fn save_trusted_and_record_digest(
        &self,
        successful_digests: &mut HashMap<std::path::PathBuf, String>,
        path: &Path,
        payload: &TrustedSavePayload,
        write_atomic: impl FnOnce(
            &Path,
            &[u8],
        ) -> Result<atomic_file::AtomicWriteOutcome, AtomicFileError>,
    ) -> Result<DocumentWriteOutcome, DocumentStorageError> {
        let outcome = self.save_trusted_snapshot_with(path, payload, write_atomic)?;
        successful_digests.insert(path.to_path_buf(), payload.content_digest().to_owned());
        Ok(outcome)
    }
}

impl From<AtomicFileError> for DocumentStorageError {
    fn from(error: AtomicFileError) -> Self {
        match error {
            AtomicFileError::Io(error) => Self::Io(error),
            AtomicFileError::MissingParent => Self::MissingParent,
            AtomicFileError::MissingFileName => Self::MissingFileName,
        }
    }
}

#[cfg(test)]
mod tests;
