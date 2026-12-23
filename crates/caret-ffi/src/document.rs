//! 文档运行时句柄、布局命令转发与 glyph 二进制快照转换。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use crate::generated::bridge;

mod autosave;
mod recovery;
pub(crate) use autosave::*;
use caret_app::document_recovery::PreparedDocument;
use caret_app::document_session::{
    DocumentSaveSnapshot, DocumentSessionService, PreparedSaveSnapshot,
};
use caret_app::document_storage::DocumentStorage;
use caret_app::document_view::DocumentViewRuntime;
pub(crate) use recovery::*;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// 跨 FFI 传递的不透明受信保存载荷；`None` 仅用于失败或过期快照占位。
pub struct TrustedSavePayload(pub(crate) Option<caret_app::document_storage::TrustedSavePayload>);

pub(crate) fn status_ok() -> bridge::FfiStatus {
    bridge::FfiStatus {
        category: String::new(),
        code: String::new(),
        detail: String::new(),
    }
}

pub(crate) fn status_error(error: impl AsRef<str>) -> bridge::FfiStatus {
    let error = error.as_ref();
    let (code, detail) = error.split_once(": ").unwrap_or((error, ""));
    bridge::FfiStatus {
        category: code.split('.').next().unwrap_or_default().to_owned(),
        code: code.to_owned(),
        detail: detail.to_owned(),
    }
}

pub(crate) fn json_result(result: Result<String, String>) -> bridge::JsonResult {
    match result {
        Ok(json) => bridge::JsonResult {
            json,
            status: status_ok(),
        },
        Err(error) => bridge::JsonResult {
            json: String::new(),
            status: status_error(error),
        },
    }
}

pub(super) fn prepared_documents() -> &'static Mutex<HashMap<u64, PreparedDocument>> {
    static PREPARED: OnceLock<Mutex<HashMap<u64, PreparedDocument>>> = OnceLock::new();
    PREPARED.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) fn next_prepared_document_ticket() -> u64 {
    static NEXT_TICKET: AtomicU64 = AtomicU64::new(1);
    NEXT_TICKET.fetch_add(1, Ordering::Relaxed)
}

/// 将应用候选会话登记为一次性 FFI ticket；登记失败时由应用层回滚候选资源。
pub(crate) fn register_prepared_document(
    mut prepared: PreparedDocument,
) -> Result<(u64, String), String> {
    let ticket = next_prepared_document_ticket();
    if ticket == 0 {
        prepared.cancel();
        return Err("document.open_ticket_exhausted".to_owned());
    }
    let snapshot = prepared.take_snapshot_json();
    let mut documents = match prepared_documents().lock() {
        Ok(documents) => documents,
        Err(_) => {
            prepared.cancel();
            return Err("document.open_registry_unavailable".to_owned());
        }
    };
    documents.insert(ticket, prepared);
    Ok((ticket, snapshot))
}

/// 持有文档会话、字体目录与布局缓存的 Rust 应用运行时。
pub struct DocumentRuntime {
    pub(super) runtime: Result<DocumentSessionService, String>,
    pub(super) lifecycle: caret_app::document_lifecycle::DocumentLifecycleService,
    pub(super) recovery_lease: Option<caret_app::document_recovery::RecoverySessionLease>,
    pub(super) recovery_binding_generation: u64,
    pub(super) recovery_update_gate: Option<Arc<recovery::RecoveryUpdateGate>>,
    pub(super) monotonic_origin: Instant,
}

/// 一个 native 待处理保存批次的 Rust 成功写入基线。
pub struct DocumentWriteBatch {
    pub(super) storage: caret_app::document_storage::DocumentWriteBatch,
}

/// 创建由串行 I/O worker 持有的保存批次句柄。
pub(crate) fn new_document_write_batch() -> Box<DocumentWriteBatch> {
    Box::new(DocumentWriteBatch {
        storage: caret_app::document_storage::DocumentWriteBatch::default(),
    })
}

/// 创建空白文档运行时；初始化错误由首次快照请求返回。
pub(crate) fn new_blank_document_runtime() -> Box<DocumentRuntime> {
    Box::new(DocumentRuntime {
        runtime: DocumentSessionService::new_blank(),
        lifecycle: caret_app::document_lifecycle::DocumentLifecycleService::new(1),
        recovery_lease: None,
        recovery_binding_generation: 0,
        recovery_update_gate: None,
        monotonic_origin: Instant::now(),
    })
}

/// 设置当前文档后续布局的线程覆盖；0 表示 Auto。
pub(crate) fn set_document_layout_threads(runtime: &mut DocumentRuntime, layout_threads: u32) {
    if let Ok(session) = runtime.runtime.as_mut() {
        session
            .view_mut()
            .set_layout_threads((layout_threads != 0).then_some(layout_threads as usize));
    }
}

/// 在 worker 中读取并准备文档会话；安装由调用方校验 generation 后完成。
pub(crate) fn prepare_document_file(
    path: String,
    expected_session_generation: u64,
    expected_document_generation: u64,
    layout_threads: u32,
) -> bridge::DocumentOpenResult {
    let result = (|| {
        let bytes = DocumentStorage
            .read_file_bytes(Path::new(&path))
            .map_err(|error| error.to_string())?;
        let next_generation = expected_session_generation
            .checked_add(1)
            .ok_or_else(|| "document.session_generation_exhausted".to_owned())?;
        let (session, layout_snapshot) = DocumentSessionService::prepare_open(
            &bytes,
            Path::new(&path),
            next_generation,
            (layout_threads != 0).then_some(layout_threads as usize),
        )?;
        let prepared = PreparedDocument::plain(
            session,
            layout_snapshot,
            expected_session_generation,
            expected_document_generation,
        );
        register_prepared_document(prepared)
    })();
    match result {
        Ok((ticket, snapshot_json)) => bridge::DocumentOpenResult {
            ticket,
            snapshot_json,
            status: status_ok(),
        },
        Err(error) => bridge::DocumentOpenResult {
            ticket: 0,
            snapshot_json: String::new(),
            status: status_error(error),
        },
    }
}

/// 文件打开使用分离的二进制布局数据；恢复候选和小范围更新继续使用 JSON。
pub(crate) fn prepare_document_file_frames(
    path: String,
    expected_session_generation: u64,
    expected_document_generation: u64,
    layout_threads: u32,
) -> bridge::PreparedDocumentFrames {
    let result = (|| {
        let bytes = DocumentStorage
            .read_file_bytes(Path::new(&path))
            .map_err(|error| error.to_string())?;
        let next_generation = expected_session_generation
            .checked_add(1)
            .ok_or_else(|| "document.session_generation_exhausted".to_owned())?;
        let (session, frames) = DocumentSessionService::prepare_open_frames(
            &bytes,
            Path::new(&path),
            next_generation,
            (layout_threads != 0).then_some(layout_threads as usize),
        )?;
        let prepared = PreparedDocument::plain(
            session,
            String::new(),
            expected_session_generation,
            expected_document_generation,
        );
        let (ticket, _) = register_prepared_document(prepared)?;
        Ok::<_, String>((ticket, frames))
    })();
    match result {
        Ok((ticket, frames)) => into_open_frames(ticket, frames),
        Err(error) => empty_open_frames(false, status_error(error)),
    }
}

/// GUI 线程读取后台补页；只有当前会话及布局代次允许发布。
pub(crate) fn poll_document_layout_frames(
    runtime: &mut DocumentRuntime,
) -> bridge::PreparedDocumentFrames {
    use caret_app::document_session::OpenLayoutPoll;

    match runtime.runtime.as_mut() {
        Ok(session) => match session.view_mut().poll_open_layout() {
            Ok(OpenLayoutPoll::Pending) => empty_open_frames(true, status_ok()),
            Ok(OpenLayoutPoll::Idle) => empty_open_frames(false, status_ok()),
            Ok(OpenLayoutPoll::Complete(frames)) => into_open_frames(0, frames),
            Err(error) => empty_open_frames(false, status_error(error)),
        },
        Err(error) => empty_open_frames(false, status_error(error)),
    }
}

fn into_open_frames(
    ticket: u64,
    frames: caret_app::document_session::PreparedLayoutFrames,
) -> bridge::PreparedDocumentFrames {
    bridge::PreparedDocumentFrames {
        ticket,
        layout_pending: frames.has_more_pages,
        metadata: frames.metadata,
        pages: frames
            .pages
            .into_iter()
            .map(|data| bridge::LayoutSnapshotFrame { data })
            .collect(),
        paragraphs: frames
            .paragraph_batches
            .into_iter()
            .map(|data| bridge::LayoutSnapshotFrame { data })
            .collect(),
        status: status_ok(),
    }
}

fn empty_open_frames(
    layout_pending: bool,
    status: bridge::FfiStatus,
) -> bridge::PreparedDocumentFrames {
    bridge::PreparedDocumentFrames {
        ticket: 0,
        layout_pending,
        metadata: Vec::new(),
        pages: Vec::new(),
        paragraphs: Vec::new(),
        status,
    }
}

/// 释放尚未安装的候选会话。
pub(crate) fn cancel_prepared_document(ticket: u64) {
    let prepared = prepared_documents()
        .lock()
        .ok()
        .and_then(|mut documents| documents.remove(&ticket));
    if let Some(prepared) = prepared {
        prepared.cancel();
    }
}

/// 在 GUI 线程以 ticket 安装候选会话；捕获后发生的输入会令本次打开过期。
pub(crate) fn install_prepared_document(
    runtime: &mut DocumentRuntime,
    ticket: u64,
) -> bridge::FfiStatus {
    let prepared = match prepared_documents().lock() {
        Ok(mut documents) => documents.remove(&ticket),
        Err(_) => return status_error("document.open_registry_unavailable"),
    };
    let Some(prepared) = prepared else {
        return status_error("document.open_ticket_expired");
    };
    let session = match &mut runtime.runtime {
        Ok(session) => session,
        Err(error) => {
            prepared.cancel();
            return status_error(error);
        }
    };
    prepared
        .install(
            session,
            &mut runtime.lifecycle,
            caret_app::document_recovery::RecoverySessionBinding {
                lease: &mut runtime.recovery_lease,
                generation: &mut runtime.recovery_binding_generation,
                update_gate: &mut runtime.recovery_update_gate,
            },
        )
        .map_or_else(status_error, |_| status_ok())
}

/// 捕获当前文档的保存快照，并在目标文件冲突时先保存本地恢复副本。
pub(crate) fn document_save_snapshot(
    runtime: &mut DocumentRuntime,
) -> bridge::DocumentSaveSnapshot {
    let mut snapshot = match &mut runtime.runtime {
        Ok(runtime) => match runtime.save_snapshot() {
            Ok(snapshot) => to_bridge_snapshot(snapshot),
            Err(error) => empty_save_snapshot(status_error(error)),
        },
        Err(error) => empty_save_snapshot(status_error(error)),
    };
    snapshot.recovery_binding_generation = runtime.recovery_binding_generation;
    snapshot.recovery_rebind_pending = runtime
        .recovery_update_gate
        .as_ref()
        .is_some_and(|gate| gate.is_rebind_pending());
    snapshot
}

/// 捕获带不透明受信载荷的保存快照，不向 C++ 拷贝文档字节。
pub(crate) fn document_save_trusted_snapshot(
    runtime: &mut DocumentRuntime,
) -> bridge::DocumentTrustedSaveSnapshot {
    let mut snapshot = match &mut runtime.runtime {
        Ok(runtime) => match runtime.prepare_save_snapshot() {
            Ok(snapshot) => to_bridge_trusted_snapshot(snapshot),
            Err(error) => empty_trusted_save_snapshot(status_error(error)),
        },
        Err(error) => empty_trusted_save_snapshot(status_error(error)),
    };
    snapshot.recovery_binding_generation = runtime.recovery_binding_generation;
    snapshot.recovery_rebind_pending = runtime
        .recovery_update_gate
        .as_ref()
        .is_some_and(|gate| gate.is_rebind_pending());
    snapshot
}

/// 轻量读取活动会话代际，供 Qt 拒绝过期 worker 回调。
pub(crate) fn document_session_generation(runtime: &DocumentRuntime) -> u64 {
    runtime
        .runtime
        .as_ref()
        .map(DocumentSessionService::session_generation)
        .unwrap_or_default()
}

fn to_bridge_snapshot(snapshot: DocumentSaveSnapshot) -> bridge::DocumentSaveSnapshot {
    let recovery_id = snapshot.recovery_id.unwrap_or_default();
    bridge::DocumentSaveSnapshot {
        stale_deadline: false,
        session_generation: snapshot.session_generation,
        document_generation: snapshot.document_generation,
        recovery_binding_generation: 0,
        recovery_rebind_pending: false,
        history_state_id: snapshot.history_state_id,
        bytes: snapshot.bytes,
        content_digest: snapshot.content_digest,
        baseline_digest: snapshot.baseline_digest.unwrap_or_default(),
        recovery_id,
        recovery_original_path: snapshot.recovery_original_path.unwrap_or_default(),
        recovery_baseline_digest: snapshot.recovery_baseline_digest.unwrap_or_default(),
        status: status_ok(),
    }
}

pub(super) fn empty_save_snapshot(status: bridge::FfiStatus) -> bridge::DocumentSaveSnapshot {
    bridge::DocumentSaveSnapshot {
        stale_deadline: false,
        session_generation: 0,
        document_generation: 0,
        recovery_binding_generation: 0,
        recovery_rebind_pending: false,
        history_state_id: 0,
        bytes: Vec::new(),
        content_digest: String::new(),
        baseline_digest: String::new(),
        recovery_id: String::new(),
        recovery_original_path: String::new(),
        recovery_baseline_digest: String::new(),
        status,
    }
}

pub(super) fn stale_deadline_snapshot() -> bridge::DocumentSaveSnapshot {
    let mut snapshot = empty_save_snapshot(status_ok());
    snapshot.stale_deadline = true;
    snapshot
}

fn to_bridge_trusted_snapshot(
    snapshot: PreparedSaveSnapshot,
) -> bridge::DocumentTrustedSaveSnapshot {
    let session_generation = snapshot.session_generation;
    let document_generation = snapshot.document_generation;
    let history_state_id = snapshot.history_state_id;
    let content_digest = snapshot.content_digest().to_owned();
    let baseline_digest = snapshot.baseline_digest.clone().unwrap_or_default();
    let recovery_id = snapshot.recovery_id.clone().unwrap_or_default();
    let recovery_original_path = snapshot.recovery_original_path.clone().unwrap_or_default();
    let recovery_baseline_digest = snapshot
        .recovery_baseline_digest
        .clone()
        .unwrap_or_default();
    bridge::DocumentTrustedSaveSnapshot {
        stale_deadline: false,
        session_generation,
        document_generation,
        recovery_binding_generation: 0,
        recovery_rebind_pending: false,
        history_state_id,
        trusted_payload: Box::new(TrustedSavePayload(Some(snapshot.into_payload()))),
        content_digest,
        baseline_digest,
        recovery_id,
        recovery_original_path,
        recovery_baseline_digest,
        status: status_ok(),
    }
}

pub(super) fn empty_trusted_save_snapshot(
    status: bridge::FfiStatus,
) -> bridge::DocumentTrustedSaveSnapshot {
    bridge::DocumentTrustedSaveSnapshot {
        stale_deadline: false,
        session_generation: 0,
        document_generation: 0,
        recovery_binding_generation: 0,
        recovery_rebind_pending: false,
        history_state_id: 0,
        trusted_payload: Box::new(TrustedSavePayload(None)),
        content_digest: String::new(),
        baseline_digest: String::new(),
        recovery_id: String::new(),
        recovery_original_path: String::new(),
        recovery_baseline_digest: String::new(),
        status,
    }
}

pub(super) fn stale_deadline_trusted_snapshot() -> bridge::DocumentTrustedSaveSnapshot {
    let mut snapshot = empty_trusted_save_snapshot(status_ok());
    snapshot.stale_deadline = true;
    snapshot
}

/// 返回当前文档身份和保存状态的轻量 JSON 投影。
pub(crate) fn document_status_json(runtime: &mut DocumentRuntime) -> bridge::JsonResult {
    json_result(match &runtime.runtime {
        Ok(runtime) => Ok(runtime.status_json()),
        Err(error) => Err(error.clone()),
    })
}

pub(crate) fn undo_json(runtime: &mut DocumentRuntime) -> String {
    json_response(runtime, DocumentViewRuntime::undo_json)
}

pub(crate) fn redo_json(runtime: &mut DocumentRuntime) -> String {
    json_response(runtime, DocumentViewRuntime::redo_json)
}

/// 返回页面/段落布局 JSON；布局载荷与错误状态分开传输。
pub(crate) fn layout_snapshot_json(runtime: &mut DocumentRuntime) -> bridge::JsonResult {
    json_result(json_response_result(
        runtime,
        DocumentViewRuntime::layout_snapshot_json,
    ))
}

/// 返回不包含全文布局的 caret、选区与 IME 交互状态。
pub(crate) fn interaction_state_json(runtime: &mut DocumentRuntime) -> String {
    json_response(runtime, DocumentViewRuntime::interaction_state_json)
}

pub(crate) fn command_line_command_json(
    runtime: &mut DocumentRuntime,
    action: String,
    text: String,
) -> String {
    json_response(runtime, |runtime| {
        runtime.command_line_command_json(&action, text)
    })
}

/// 将页面内命中委托给与快照相同的 Rust 布局结果。
pub(crate) fn document_hit_test_json(
    runtime: &mut DocumentRuntime,
    page_index: i32,
    x_pt: f64,
    y_pt: f64,
) -> String {
    json_response(runtime, |runtime| {
        runtime.hit_test_json(page_index, x_pt, y_pt)
    })
}

/// 在同一布局命中结果上更新会话选区，不跨越 FFI 暴露文档节点。
pub(crate) fn place_caret_at_page_json(
    runtime: &mut DocumentRuntime,
    page_index: i32,
    x_pt: f64,
    y_pt: f64,
) -> String {
    json_response(runtime, |runtime| {
        runtime.place_caret_at_page_json(page_index, x_pt, y_pt)
    })
}

pub(crate) fn insert_text_json(runtime: &mut DocumentRuntime, text: String) -> String {
    json_response(runtime, |runtime| runtime.insert_text_delta_json(text))
}

pub(crate) fn paste_text_json(runtime: &mut DocumentRuntime, text: String) -> String {
    json_response(runtime, |runtime| runtime.paste_text_json(text))
}

pub(crate) fn split_paragraph_json(runtime: &mut DocumentRuntime) -> String {
    json_response(runtime, DocumentViewRuntime::split_paragraph_json)
}

pub(crate) fn delete_backward_json(runtime: &mut DocumentRuntime) -> String {
    json_response(runtime, DocumentViewRuntime::delete_backward_json)
}

pub(crate) fn insert_soft_break_json(runtime: &mut DocumentRuntime) -> String {
    json_response(runtime, DocumentViewRuntime::insert_soft_break_json)
}

pub(crate) fn input_method_event_json(
    runtime: &mut DocumentRuntime,
    preedit: String,
    commit: String,
    replacement_start: i32,
    replacement_length: i32,
    cursor_position_utf16: usize,
) -> String {
    json_response(runtime, |runtime| {
        runtime.input_method_event_json(
            preedit,
            commit,
            replacement_start,
            replacement_length,
            cursor_position_utf16,
        )
    })
}

pub(crate) fn drag_hit_map_json(runtime: &mut DocumentRuntime, page_index: i32) -> String {
    json_response(runtime, |runtime| runtime.drag_hit_map_json(page_index))
}

pub(crate) fn drag_start_domain_json(
    runtime: &mut DocumentRuntime,
    page_index: i32,
    x_pt: f64,
    y_pt: f64,
) -> String {
    json_response(runtime, |runtime| {
        runtime.drag_start_domain_json(page_index, x_pt, y_pt)
    })
}

pub(crate) fn set_selection_json(runtime: &mut DocumentRuntime, selection: String) -> String {
    json_response(runtime, |runtime| runtime.set_selection_json(&selection))
}

pub(crate) fn clear_selection_json(runtime: &mut DocumentRuntime) -> String {
    json_response(runtime, DocumentViewRuntime::clear_selection_json)
}

pub(crate) fn selected_text_json(runtime: &mut DocumentRuntime) -> String {
    json_response(runtime, DocumentViewRuntime::selected_text_json)
}

/// 以 JSON 返回 Caret 片段信封与纯文本回退；空选区返回空回退且不覆盖剪贴板。
pub(crate) fn clipboard_copy_json(runtime: &mut DocumentRuntime) -> String {
    json_response(runtime, DocumentViewRuntime::copy_clipboard_json)
}

/// 优先按严格解码的 Caret 片段粘贴；空片段把纯文本交给外部公式识别。
pub(crate) fn clipboard_paste_json(
    runtime: &mut DocumentRuntime,
    text: String,
    fragment: String,
) -> String {
    json_response(runtime, |runtime| {
        runtime.paste_clipboard_json(text, fragment)
    })
}

pub(crate) fn move_visual_caret_json(
    runtime: &mut DocumentRuntime,
    forward: bool,
    extend: bool,
) -> String {
    json_response(runtime, |runtime| {
        runtime.move_visual_caret_json(forward, extend)
    })
}

pub(crate) fn move_vertical_caret_json(
    runtime: &mut DocumentRuntime,
    line_delta: i32,
    extend: bool,
) -> String {
    json_response(runtime, |runtime| {
        runtime.move_vertical_caret_json(line_delta as isize, extend)
    })
}

pub(crate) fn move_to_visual_line_edge_json(
    runtime: &mut DocumentRuntime,
    end: bool,
    extend: bool,
) -> String {
    json_response(runtime, |runtime| {
        runtime.move_to_visual_line_edge_json(end, extend)
    })
}

pub(crate) fn move_structure_json(runtime: &mut DocumentRuntime, action: String) -> String {
    json_response(runtime, |runtime| runtime.move_structure_json(&action))
}

pub(crate) fn handle_editor_key_json(runtime: &mut DocumentRuntime, key: String) -> String {
    json_response(runtime, |runtime| runtime.handle_editor_key_json(&key))
}

pub(crate) fn current_caret_json(runtime: &mut DocumentRuntime) -> String {
    json_response(runtime, DocumentViewRuntime::current_caret_json)
}

// 初始化错误与命令错误在同一处转换，避免新增命令各自拼接边界诊断。
fn json_response(
    runtime: &mut DocumentRuntime,
    operation: impl FnOnce(&mut DocumentViewRuntime) -> Result<String, String>,
) -> String {
    json_response_result(runtime, operation).unwrap_or_else(|error| format!("error:{error}"))
}

fn json_response_result(
    runtime: &mut DocumentRuntime,
    operation: impl FnOnce(&mut DocumentViewRuntime) -> Result<String, String>,
) -> Result<String, String> {
    let origin = runtime.monotonic_origin;
    match &mut runtime.runtime {
        Ok(session) => runtime.lifecycle.run_edit_command(
            session,
            runtime.recovery_update_gate.as_deref(),
            operation,
            || origin.elapsed(),
        ),
        Err(error) => Err(error.clone()),
    }
}

#[cfg(test)]
pub(super) fn document_revision_changed(runtime: &mut DocumentRuntime, before: u64, after: u64) {
    let origin = runtime.monotonic_origin;
    if let Ok(session) = &mut runtime.runtime {
        runtime.lifecycle.edit_command_revision_changed(
            session,
            runtime.recovery_update_gate.as_deref(),
            before,
            after,
            || origin.elapsed(),
        );
    }
}

/// 将 Rust 页面布局和 glyph 栅格结果转换为紧凑 CXX 二进制 DTO。
pub(crate) fn rasterize_page_glyphs(
    runtime: &mut DocumentRuntime,
    request: &bridge::GlyphRasterRequest,
) -> bridge::PageGlyphFrame {
    let page_index = request.page_index;
    let runtime = match &mut runtime.runtime {
        Ok(runtime) => runtime,
        Err(error) => return empty_glyph_frame(page_index, error.clone()),
    };
    let rasterized = match runtime.view_mut().rasterize_page_glyphs(
        usize::try_from(page_index).unwrap_or(usize::MAX),
        request.px_per_pt,
        [
            request.page_origin_device_x_px,
            request.page_origin_device_y_px,
        ],
        [
            request.foreground_red,
            request.foreground_green,
            request.foreground_blue,
            request.foreground_alpha,
        ],
    ) {
        Ok(result) => result,
        Err(error) => return empty_glyph_frame(page_index, error),
    };
    let mut images = Vec::with_capacity(rasterized.images.len());
    for image in rasterized.images {
        images.push(bridge::GlyphImage {
            width: image.width,
            height: image.height,
            left: image.left,
            top: image.top,
            pixel_phase_applied: image.pixel_phase_applied,
            pixels: image.pixels,
        });
    }
    let mut placements = Vec::with_capacity(rasterized.placements.len());
    for placement in rasterized.placements {
        let Ok(image_index) = u32::try_from(placement.image_index) else {
            return empty_glyph_frame(page_index, "layout.glyphs.too_many_images".to_owned());
        };
        let (clip_enabled, clip_y0_pt, clip_y1_pt) = placement
            .line_clip_y_pt
            .map(|clip| (true, clip[0], clip[1]))
            .unwrap_or((false, 0.0, 0.0));
        let (clip_x_enabled, clip_x0_pt, clip_x1_pt) = placement
            .line_clip_x_pt
            .map(|clip| (true, clip[0], clip[1]))
            .unwrap_or((false, 0.0, 0.0));
        placements.push(bridge::GlyphPlacement {
            paint_order: placement.paint_order,
            image_index,
            x_pt: placement.x_pt,
            baseline_y_pt: placement.baseline_y_pt,
            pixel_phase_x: placement.pixel_phase[0],
            pixel_phase_y: placement.pixel_phase[1],
            clip_enabled,
            clip_y0_pt,
            clip_y1_pt,
            clip_x_enabled,
            clip_x0_pt,
            clip_x1_pt,
        });
    }
    let mut decorations = Vec::with_capacity(rasterized.decorations.len());
    for decoration in rasterized.decorations {
        let Some(color) = decoration.color else {
            return empty_glyph_frame(
                page_index,
                "layout.glyphs_missing_decoration_color".to_owned(),
            );
        };
        let (clip_enabled, clip_y0_pt, clip_y1_pt) = decoration
            .line_clip_y_pt
            .map(|clip| (true, clip[0], clip[1]))
            .unwrap_or((false, 0.0, 0.0));
        let (clip_x_enabled, clip_x0_pt, clip_x1_pt) = decoration
            .line_clip_x_pt
            .map(|clip| (true, clip[0], clip[1]))
            .unwrap_or((false, 0.0, 0.0));
        decorations.push(bridge::GlyphDecoration {
            paint_order: decoration.paint_order,
            x_pt: decoration.x_pt,
            y_pt: decoration.y_pt,
            width_pt: decoration.width_pt,
            height_pt: decoration.height_pt,
            color_red: color[0],
            color_green: color[1],
            color_blue: color[2],
            color_alpha: color[3],
            clip_enabled,
            clip_y0_pt,
            clip_y1_pt,
            clip_x_enabled,
            clip_x0_pt,
            clip_x1_pt,
        });
    }
    let mut shapes = Vec::with_capacity(rasterized.shapes.len());
    for shape in rasterized.shapes {
        let (clip_enabled, clip_y0_pt, clip_y1_pt) = shape
            .line_clip_y_pt
            .map(|clip| (true, clip[0], clip[1]))
            .unwrap_or((false, 0.0, 0.0));
        let (clip_x_enabled, clip_x0_pt, clip_x1_pt) = shape
            .line_clip_x_pt
            .map(|clip| (true, clip[0], clip[1]))
            .unwrap_or((false, 0.0, 0.0));
        let fill = shape.fill.unwrap_or([0; 4]);
        let stroke = shape.stroke.unwrap_or([0; 4]);
        shapes.push(bridge::GlyphShape {
            paint_order: shape.paint_order,
            kind: shape.kind as u8,
            x_pt: shape.x_pt,
            y_pt: shape.y_pt,
            dx_pt: shape.dx_pt,
            dy_pt: shape.dy_pt,
            width_pt: shape.width_pt,
            height_pt: shape.height_pt,
            fill_enabled: shape.fill.is_some(),
            fill_red: fill[0],
            fill_green: fill[1],
            fill_blue: fill[2],
            fill_alpha: fill[3],
            stroke_enabled: shape.stroke.is_some(),
            stroke_red: stroke[0],
            stroke_green: stroke[1],
            stroke_blue: stroke[2],
            stroke_alpha: stroke[3],
            stroke_width_pt: shape.stroke_width_pt,
            clip_enabled,
            clip_y0_pt,
            clip_y1_pt,
            clip_x_enabled,
            clip_x0_pt,
            clip_x1_pt,
        });
    }
    bridge::PageGlyphFrame {
        document_generation: rasterized.document_generation,
        font_generation: rasterized.font_generation,
        page_index,
        status: status_ok(),
        images,
        placements,
        decorations,
        shapes,
    }
}

fn empty_glyph_frame(page_index: u32, error: String) -> bridge::PageGlyphFrame {
    bridge::PageGlyphFrame {
        document_generation: 0,
        font_generation: 0,
        page_index,
        status: status_error(error),
        images: Vec::new(),
        placements: Vec::new(),
        decorations: Vec::new(),
        shapes: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_status_separates_category_code_and_error_detail() {
        let status = status_error("document.read_failed: permission denied");
        assert_eq!(status.category, "document");
        assert_eq!(status.code, "document.read_failed");
        assert_eq!(status.detail, "permission denied");
        let success = status_ok();
        assert!(success.category.is_empty());
        assert!(success.code.is_empty());
        assert!(success.detail.is_empty());
    }

    #[test]
    fn revision_rollover_restarts_deadline_epoch_and_saves_revision_zero()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut runtime = new_blank_document_runtime();
        set_document_auto_save_enabled(&mut runtime, true);
        let old_session_generation = runtime
            .runtime
            .as_ref()
            .map(DocumentSessionService::session_generation)
            .map_err(|error| std::io::Error::other(error.clone()))?;
        let history_state_id = runtime
            .runtime
            .as_mut()
            .map(|session| session.view_mut().history_state_id())
            .map_err(|error| std::io::Error::other(error.clone()))?;
        let current_document_generation = runtime
            .runtime
            .as_ref()
            .map(DocumentSessionService::document_generation)
            .map_err(|error| std::io::Error::other(error.clone()))?;
        runtime
            .runtime
            .as_mut()
            .map(|session| {
                session.mark_saved(
                    old_session_generation,
                    current_document_generation,
                    history_state_id.wrapping_add(1),
                    std::path::Path::new("old.cdoc"),
                    "old-digest",
                )
            })
            .map_err(|error| std::io::Error::other(error.clone()))?;
        assert!(
            runtime
                .runtime
                .as_ref()
                .is_ok_and(DocumentSessionService::is_dirty)
        );

        document_revision_changed(&mut runtime, u64::MAX - 1, 0);

        let deadline_json = auto_save_deadline_json(&runtime);
        let deadline: serde_json::Value = serde_json::from_str(&deadline_json)?;
        let session_generation = deadline["sessionGeneration"]
            .as_str()
            .ok_or("deadline session generation is missing")?
            .parse::<u64>()?;
        let generation = deadline["generation"]
            .as_str()
            .ok_or("deadline generation is missing")?
            .parse::<u64>()?;
        assert_eq!(session_generation, old_session_generation + 1);
        runtime.monotonic_origin = Instant::now() - std::time::Duration::from_secs(2);
        assert!(
            auto_save_deadline_fired(&mut runtime, old_session_generation, generation,)
                .stale_deadline
        );

        let snapshot = auto_save_deadline_fired(&mut runtime, session_generation, generation);
        assert!(snapshot.status.code.is_empty());
        assert_eq!(snapshot.document_generation, 0);
        assert_eq!(snapshot.session_generation, session_generation);
        assert_eq!(
            auto_save_write_finished(
                &mut runtime,
                old_session_generation,
                0,
                history_state_id,
                "stale.cdoc".to_owned(),
                "stale-digest".to_owned(),
                true,
            )
            .status
            .code,
            "document.stale_save_completion"
        );

        let response = auto_save_write_finished(
            &mut runtime,
            session_generation,
            snapshot.document_generation,
            snapshot.history_state_id,
            "new.cdoc".to_owned(),
            "new-digest".to_owned(),
            true,
        );
        assert!(response.status.code.is_empty());
        let status: serde_json::Value = serde_json::from_str(&response.json)?;
        assert_eq!(status["path"], "new.cdoc");
        assert_eq!(status["savedGeneration"], "0");
        assert_eq!(status["dirty"], false);
        let saved_snapshot = runtime
            .runtime
            .as_mut()
            .map_err(|error| std::io::Error::other(error.clone()))?
            .save_snapshot()
            .map_err(std::io::Error::other)?;
        assert_eq!(
            saved_snapshot.baseline_digest.as_deref(),
            Some("new-digest")
        );
        Ok(())
    }

    #[test]
    fn committed_revision_schedules_saving_even_when_response_generation_fails() {
        let mut runtime = new_blank_document_runtime();
        set_document_auto_save_enabled(&mut runtime, true);

        let response = json_response(&mut runtime, |view| {
            view.insert_text_delta_json("committed edit".to_owned())?;
            Err("layout.test_failure".to_owned())
        });

        assert_eq!(response, "error:layout.test_failure");
        assert!(auto_save_deadline_json(&runtime).contains("\"delayMs\":"));
    }

    #[test]
    fn initialization_failure_is_reported_by_document_commands_and_binary_results() {
        let mut runtime = DocumentRuntime {
            runtime: Err("document.initialization_failed".to_owned()),
            lifecycle: caret_app::document_lifecycle::DocumentLifecycleService::new(0),
            recovery_lease: None,
            recovery_binding_generation: 0,
            recovery_update_gate: None,
            monotonic_origin: Instant::now(),
        };
        let expected = "error:document.initialization_failed";
        assert_eq!(
            document_status_json(&mut runtime).status.code,
            "document.initialization_failed"
        );
        assert_eq!(
            mark_document_saved_json(&mut runtime, 1, 0, 0, "test.cdoc".to_owned(), String::new())
                .status
                .code,
            "document.initialization_failed"
        );
        assert_eq!(
            layout_snapshot_json(&mut runtime).status.code,
            "document.initialization_failed"
        );
        let responses = [
            interaction_state_json(&mut runtime),
            document_hit_test_json(&mut runtime, 0, 1.0, 1.0),
            place_caret_at_page_json(&mut runtime, 0, 1.0, 1.0),
            insert_text_json(&mut runtime, "text".to_owned()),
            paste_text_json(&mut runtime, "text".to_owned()),
            split_paragraph_json(&mut runtime),
            delete_backward_json(&mut runtime),
            insert_soft_break_json(&mut runtime),
            input_method_event_json(&mut runtime, "ni".to_owned(), String::new(), 0, 0, 2),
            drag_hit_map_json(&mut runtime, 0),
            set_selection_json(&mut runtime, "{}".to_owned()),
            clear_selection_json(&mut runtime),
            selected_text_json(&mut runtime),
            clipboard_copy_json(&mut runtime),
            clipboard_paste_json(&mut runtime, "text".to_owned(), String::new()),
            move_visual_caret_json(&mut runtime, true, false),
            move_vertical_caret_json(&mut runtime, 1, false),
            move_to_visual_line_edge_json(&mut runtime, true, false),
            current_caret_json(&mut runtime),
        ];
        assert!(responses.iter().all(|response| response == expected));

        let snapshot = document_save_snapshot(&mut runtime);
        assert_eq!(snapshot.status.code, "document.initialization_failed");
        assert!(snapshot.bytes.is_empty());
        let frame = rasterize_page_glyphs(
            &mut runtime,
            &bridge::GlyphRasterRequest {
                page_index: 2,
                px_per_pt: 1.0,
                page_origin_device_x_px: 0.0,
                page_origin_device_y_px: 0.0,
                foreground_red: 0,
                foreground_green: 0,
                foreground_blue: 0,
                foreground_alpha: 255,
            },
        );
        assert_eq!(frame.status.code, "document.initialization_failed");
        assert_eq!(frame.page_index, 2);
        assert!(frame.images.is_empty());
        assert!(frame.placements.is_empty());
    }
}

#[cfg(test)]
#[test]
fn document_thread_preference_reaches_active_runtime() {
    let mut runtime = new_blank_document_runtime();
    for (wire, expected) in [(1, Some(1)), (4, Some(4)), (0, None)] {
        set_document_layout_threads(&mut runtime, wire);
        let session = runtime.runtime.as_mut().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(session.view_mut().layout_threads(), expected);
    }
}
