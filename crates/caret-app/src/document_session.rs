//! 组合文档编辑会话、文件路径与保存点。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use crate::document_view::DocumentViewRuntime;
use caret_doc::{CdocFile, CdocFileMetadata, Document, OpenedDocument, open};
use caret_engine::DocumentLayoutRuntime;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// 一次保存捕获的不可变文档字节与对应修订。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSaveSnapshot {
    pub session_generation: u64,
    pub document_generation: u64,
    pub history_state_id: u64,
    pub bytes: Vec<u8>,
    pub content_digest: String,
    pub baseline_digest: Option<String>,
    pub recovery_id: Option<String>,
    pub recovery_original_path: Option<String>,
    pub recovery_baseline_digest: Option<String>,
}

/// 一次保存捕获的受信不可变快照；载荷与摘要不可被外部修改。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedSaveSnapshot {
    pub session_generation: u64,
    pub document_generation: u64,
    pub history_state_id: u64,
    pub baseline_digest: Option<String>,
    pub recovery_id: Option<String>,
    pub recovery_original_path: Option<String>,
    pub recovery_baseline_digest: Option<String>,
    payload: crate::document_storage::TrustedSavePayload,
}

impl PreparedSaveSnapshot {
    pub fn payload(&self) -> &crate::document_storage::TrustedSavePayload {
        &self.payload
    }

    pub fn into_payload(self) -> crate::document_storage::TrustedSavePayload {
        self.payload
    }

    pub fn bytes(&self) -> &[u8] {
        self.payload.bytes()
    }

    pub fn content_digest(&self) -> &str {
        self.payload.content_digest()
    }
}

/// 应用层文档会话；权威持有编辑视图、文件身份和成功保存点。
pub struct DocumentSessionService {
    view: DocumentViewRuntime,
    file: CdocFileMetadata,
    path: Option<PathBuf>,
    session_generation: u64,
    saved_generation: u64,
    saved_history_state_id: u64,
    has_save_point: bool,
    baseline_digest: Option<String>,
    recovery_id: Option<String>,
    recovery_original_path: Option<String>,
    recovery_baseline_digest: Option<String>,
}

pub use crate::document_view::{OpenLayoutPoll, PreparedLayoutFrames};

impl DocumentSessionService {
    /// 创建新的未命名文档。
    pub fn new_blank() -> Result<Self, String> {
        let file = CdocFile::new(Document::blank()).map_err(|error| error.to_string())?;
        let (file, document) = file.into_parts();
        let view = DocumentViewRuntime::from_document(document)?;
        Ok(Self {
            view,
            file,
            path: None,
            session_generation: 1,
            saved_generation: 0,
            saved_history_state_id: 0,
            has_save_point: true,
            baseline_digest: None,
            recovery_id: None,
            recovery_original_path: None,
            recovery_baseline_digest: None,
        })
    }

    /// 返回文档视图给应用边界转发命令；领域修改仍由其 Rust Session 执行。
    pub fn view_mut(&mut self) -> &mut DocumentViewRuntime {
        &mut self.view
    }

    /// 返回当前会话代际，用于拒绝过期的后台打开结果。
    pub fn session_generation(&self) -> u64 {
        self.session_generation
    }

    /// 文档修订代际回绕时尝试推进会话代际，并返回是否成功推进。
    ///
    /// 修订数字基线重置为零，但保留保存路径、摘要和 history 状态；代际耗尽时调用方仍须重置计时器。
    pub fn advance_session_generation(&mut self) -> Option<u64> {
        let next = self.session_generation.checked_add(1);
        self.saved_generation = 0;
        if let Some(next) = next {
            self.session_generation = next;
        }
        next
    }

    /// 返回当前文档修订，用于拒绝过期的后台打开结果。
    pub fn document_generation(&self) -> u64 {
        self.view.document_generation()
    }

    /// 返回当前历史状态标识，用于校验异步保存回报是否仍对应当前内容。
    pub fn history_state_id(&self) -> u64 {
        self.view.history_state_id()
    }

    /// 当前文档内容是否偏离最近一次成功保存点。
    pub fn is_dirty(&self) -> bool {
        !self.has_save_point
            || self.view.history_state_id() != self.saved_history_state_id
            || self.has_uncommitted_math_source_draft()
    }

    /// 返回最近一次打开或成功保存时绑定的路径。
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// 指示当前会话是否含有尚未提交的数学源码草稿。
    pub fn has_uncommitted_math_source_draft(&self) -> bool {
        self.view.has_uncommitted_math_source_draft()
    }

    /// 当前临时恢复会话绑定的恢复项标识。
    pub fn recovery_id(&self) -> Option<&str> {
        self.recovery_id.as_deref()
    }

    /// 返回当前恢复绑定的原始文档路径。
    pub fn recovery_original_path(&self) -> Option<&str> {
        self.recovery_original_path.as_deref()
    }

    /// 返回当前恢复绑定的外部基线摘要。
    pub fn recovery_baseline_digest(&self) -> Option<&str> {
        self.recovery_baseline_digest.as_deref()
    }

    /// 比较恢复绑定的完整身份，避免同一条目更换路径或基线后沿用旧异步工作。
    pub fn recovery_binding_matches(
        &self,
        id: &str,
        original_path: &str,
        baseline_digest: Option<&str>,
    ) -> bool {
        self.recovery_id.as_deref() == Some(id)
            && self.recovery_original_path.as_deref() == Some(original_path)
            && self.recovery_baseline_digest.as_deref() == baseline_digest
    }

    /// 恢复文档成功保存到用户路径后清除其恢复项绑定。
    pub fn clear_recovery_id(&mut self) -> Option<String> {
        self.recovery_original_path = None;
        self.recovery_baseline_digest = None;
        self.recovery_id.take()
    }

    /// 绑定冲突时原子写入的本地恢复项；只允许当前会话改变绑定。
    pub fn set_recovery_id(
        &mut self,
        session_generation: u64,
        id: String,
        original_path: String,
        baseline_digest: Option<String>,
    ) -> bool {
        if session_generation != self.session_generation {
            return false;
        }
        self.recovery_id = Some(id);
        self.recovery_original_path = Some(original_path);
        self.recovery_baseline_digest = baseline_digest;
        true
    }

    /// 使用捕获的线程偏好准备首次 JSON 布局。
    pub fn prepare_open(
        bytes: &[u8],
        path: &Path,
        next_session_generation: u64,
        layout_threads: Option<usize>,
    ) -> Result<(Self, String), String> {
        let mut candidate = Self::prepare_open_session(bytes, path, next_session_generation)?;
        candidate.view.set_layout_threads(layout_threads);
        let snapshot = candidate.view.layout_snapshot_json()?;
        Ok((candidate, snapshot))
    }

    /// 打开文档并返回可分别读取的二进制页面与段落批次。
    pub fn prepare_open_frames(
        bytes: &[u8],
        path: &Path,
        next_session_generation: u64,
        layout_threads: Option<usize>,
    ) -> Result<(Self, PreparedLayoutFrames), String> {
        let mut candidate = Self::prepare_open_session(bytes, path, next_session_generation)?;
        candidate.view.set_layout_threads(layout_threads);
        let pending = candidate.view.prepare_open_prefix()?;
        let mut frames = candidate.view.open_layout_frames()?;
        frames.has_more_pages = pending;
        Ok((candidate, frames))
    }

    /// 解码 `bytes` 中的可编辑 `.cdoc`，绑定 `path` 与会话代际，并生成首批布局帧。
    ///
    /// 返回的会话持有传入的运行时；格式、模型或布局失败时返回诊断且不创建会话。
    pub fn prepare_open_frames_with_layout(
        bytes: &[u8],
        path: &Path,
        next_session_generation: u64,
        layout: DocumentLayoutRuntime,
    ) -> Result<(Self, PreparedLayoutFrames), String> {
        let mut candidate = Self::prepare_open_session_with_layout(
            bytes,
            path,
            next_session_generation,
            Some(layout),
        )?;
        let pending = candidate.view.prepare_open_prefix()?;
        let mut frames = candidate.view.open_layout_frames()?;
        frames.has_more_pages = pending;
        Ok((candidate, frames))
    }

    fn prepare_open_session(
        bytes: &[u8],
        path: &Path,
        next_session_generation: u64,
    ) -> Result<Self, String> {
        Self::prepare_open_session_with_layout(bytes, path, next_session_generation, None)
    }

    fn prepare_open_session_with_layout(
        bytes: &[u8],
        path: &Path,
        next_session_generation: u64,
        layout: Option<DocumentLayoutRuntime>,
    ) -> Result<Self, String> {
        let opened = open(bytes).map_err(|error| error.to_string())?;
        let OpenedDocument::Editable(file) = opened else {
            return Err("cdoc.safe_preview_read_only".to_owned());
        };
        let (file, document) = file.into_parts();
        let view = match layout {
            Some(layout) => DocumentViewRuntime::from_document_with_layout(document, layout)?,
            None => DocumentViewRuntime::from_document(document)?,
        };
        Ok(Self {
            view,
            file,
            path: Some(path.to_path_buf()),
            session_generation: next_session_generation,
            saved_generation: 0,
            saved_history_state_id: 0,
            has_save_point: true,
            baseline_digest: Some(content_digest(bytes)),
            recovery_id: None,
            recovery_original_path: None,
            recovery_baseline_digest: None,
        })
    }

    /// 将冲突恢复快照打开为未命名且 dirty 的临时会话。
    pub fn prepare_recovery(
        bytes: &[u8],
        recovery_id: String,
        recovery_original_path: String,
        recovery_baseline_digest: Option<String>,
        next_session_generation: u64,
        layout_threads: Option<usize>,
    ) -> Result<(Self, String), String> {
        let OpenedDocument::Editable(file) = open(bytes).map_err(|error| error.to_string())? else {
            return Err("cdoc.safe_preview_read_only".to_owned());
        };
        let (file, document) = file.into_parts();
        let mut view = DocumentViewRuntime::from_document(document)?;
        view.set_layout_threads(layout_threads);
        let history_state_id = view.history_state_id();
        let layout_snapshot = view.layout_snapshot_json()?;
        Ok((
            Self {
                view,
                file,
                path: None,
                session_generation: next_session_generation,
                saved_generation: 0,
                saved_history_state_id: history_state_id,
                has_save_point: false,
                baseline_digest: None,
                recovery_id: Some(recovery_id),
                recovery_original_path: Some(recovery_original_path),
                recovery_baseline_digest,
            },
            layout_snapshot,
        ))
    }

    /// 仅在会话身份和文档修订未改变时原子安装后台准备好的候选文档。
    pub fn install_prepared(
        &mut self,
        candidate: Self,
        layout_snapshot: String,
        expected_session_generation: u64,
        expected_document_generation: u64,
    ) -> Result<String, String> {
        self.install_prepared_session(
            candidate,
            expected_session_generation,
            expected_document_generation,
        )?;
        Ok(layout_snapshot)
    }

    /// 仅安装后台准备好的候选会话；快照可由调用方另行异步解析。
    pub fn install_prepared_session(
        &mut self,
        mut candidate: Self,
        expected_session_generation: u64,
        expected_document_generation: u64,
    ) -> Result<(), String> {
        if self.view.has_uncommitted_math_source_draft() {
            return Err("document.math_incomplete_source_draft".to_owned());
        }
        if self.session_generation != expected_session_generation
            || self.view.document_generation() != expected_document_generation
        {
            return Err("document.open_stale_session".to_owned());
        }
        candidate
            .view
            .set_layout_threads(self.view.layout_threads());
        *self = candidate;
        Ok(())
    }

    /// 同步打开入口供 Rust 集成测试使用；桌面端通过 worker 准备候选文档。
    #[cfg(test)]
    fn open_bytes(
        &mut self,
        bytes: &[u8],
        path: &Path,
        expected_session_generation: u64,
        expected_document_generation: u64,
    ) -> Result<String, String> {
        if self.session_generation != expected_session_generation
            || self.view.document_generation() != expected_document_generation
        {
            return Err("document.open_stale_session".to_owned());
        }
        let next_generation = self
            .session_generation
            .checked_add(1)
            .ok_or_else(|| "document.session_generation_exhausted".to_owned())?;
        let (candidate, snapshot) =
            Self::prepare_open(bytes, path, next_generation, self.view.layout_threads())?;
        self.install_prepared(
            candidate,
            snapshot,
            expected_session_generation,
            expected_document_generation,
        )
    }

    /// 捕获可序列化的当前文档修订用于后台写入，载荷为受信不可变快照。
    ///
    /// 未提交数学源码草稿或文档序列化失败时返回错误，且不改变撤销合并边界。成功生成
    /// 快照后会切断连续输入的撤销合并，但不改变文档修订或保存点。
    pub fn prepare_save_snapshot(&mut self) -> Result<PreparedSaveSnapshot, String> {
        if self.view.has_uncommitted_math_source_draft() {
            return Err("document.save_incomplete_math_source_draft".to_owned());
        }
        let bytes = self
            .file
            .to_bytes(self.view.document())
            .map_err(|error| error.to_string())?;
        self.view
            .begin_save_checkpoint()
            .map_err(|error| error.to_string())?;
        let content_digest = content_digest(&bytes);
        Ok(PreparedSaveSnapshot {
            session_generation: self.session_generation,
            document_generation: self.view.document_generation(),
            history_state_id: self.view.history_state_id(),
            baseline_digest: self.baseline_digest.clone(),
            recovery_id: self.recovery_id.clone(),
            recovery_original_path: self.recovery_original_path.clone(),
            recovery_baseline_digest: self.recovery_baseline_digest.clone(),
            payload: crate::document_storage::TrustedSavePayload::new(bytes, content_digest),
        })
    }

    /// 捕获可序列化的当前文档修订用于后台写入。
    ///
    /// 保留已有公开字段结构供 FFI/测试消费；内部受信写入路径请使用 [`Self::prepare_save_snapshot`]。
    pub fn save_snapshot(&mut self) -> Result<DocumentSaveSnapshot, String> {
        let prepared = self.prepare_save_snapshot()?;
        let bytes = prepared.bytes().to_vec();
        let content_digest = prepared.content_digest().to_owned();
        Ok(DocumentSaveSnapshot {
            session_generation: prepared.session_generation,
            document_generation: prepared.document_generation,
            history_state_id: prepared.history_state_id,
            bytes,
            content_digest,
            baseline_digest: prepared.baseline_digest,
            recovery_id: prepared.recovery_id,
            recovery_original_path: prepared.recovery_original_path,
            recovery_baseline_digest: prepared.recovery_baseline_digest,
        })
    }

    /// 只接受当前会话的成功写入回报；旧会话的迟到回报不改路径或保存点。
    pub fn mark_saved(
        &mut self,
        session_generation: u64,
        document_generation: u64,
        history_state_id: u64,
        path: &Path,
        content_digest: &str,
    ) -> bool {
        if session_generation != self.session_generation {
            return false;
        }
        if document_generation > self.view.document_generation() {
            return false;
        }
        // 旧修订的迟到写入不能回退当前文档路径或外部文件基线。
        if document_generation < self.saved_generation {
            return true;
        }
        self.saved_generation = document_generation;
        self.saved_history_state_id = history_state_id;
        self.has_save_point = true;
        self.path = Some(path.to_path_buf());
        self.baseline_digest = Some(content_digest.to_owned());
        true
    }

    /// 返回适合 ViewModel 投影的文件名、路径与脏状态。
    pub fn status_json(&self) -> String {
        let path = self.path.as_deref();
        let file_name = path
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or("Untitled");
        json!({
            "sessionGeneration": self.session_generation.to_string(),
            "documentGeneration": self.view.document_generation().to_string(),
            "savedGeneration": self.saved_generation.to_string(),
            "dirty": self.is_dirty(),
            "mathSourceDraftPending": self.view.has_uncommitted_math_source_draft(),
            "historyStateId": self.view.history_state_id().to_string(),
            "canUndo": self.view.can_undo(),
            "canRedo": self.view.can_redo(),
            "fileName": file_name,
            "path": path.and_then(Path::to_str).unwrap_or_default(),
            "recoveryId": self.recovery_id.as_deref().unwrap_or_default(),
        })
        .to_string()
    }
}

pub fn content_digest(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests;
