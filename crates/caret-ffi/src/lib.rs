//! native 与 Rust 的类型桥接入口；手写转发按文档和设置分类。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

mod document;
mod settings;
#[cfg(test)]
mod tests;

fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

fn command_line_wire_default_mode() -> String {
    caret_app::document_view::command_line_wire_default()
        .0
        .to_owned()
}

fn command_line_wire_default_prefix(mode: &str) -> String {
    caret_app::document_view::command_line_wire_default_prefix(mode).to_owned()
}

fn command_line_wire_valid(mode: &str, prefix: &str) -> bool {
    caret_app::document_view::command_line_wire_valid(mode, prefix)
}

/// 安装进程级崩溃处理器；CXX 将错误转换成 `rust::Error` 交给 native 入口显示。
fn install_crash_handler(log_dir: &str) -> Result<String, String> {
    yuki_platform::crash::install_crash_handler(log_dir, "caret-native")
        .map(|path| path.display().to_string())
        .map_err(|error| error.to_string())
}

// 宏展开允许生成胶水使用 unsafe；手写运行时和转发保持普通 workspace lint。
#[allow(unsafe_code, clippy::all)]
mod generated {
    use crate::document::{
        DocumentRuntime, DocumentWriteBatch, TrustedSavePayload, auto_save_deadline_fired,
        auto_save_deadline_fired_trusted, auto_save_deadline_json, auto_save_write_finished,
        cancel_pending_recovery_lease, cancel_prepared_document, clear_selection_json,
        clipboard_copy_json, clipboard_paste_json, command_line_command_json,
        configure_document_recovery, current_caret_json, delete_backward_json,
        discard_document_recovery, discard_recovery, document_hit_test_json,
        document_save_snapshot, document_save_trusted_snapshot, document_session_generation,
        document_status_json, drag_hit_map_json, drag_start_domain_json, export_recovery,
        handle_editor_key_json, input_method_event_json, insert_soft_break_json, insert_text_json,
        install_prepared_document, interaction_state_json, layout_snapshot_json,
        mark_document_saved_json, move_structure_json, move_to_visual_line_edge_json,
        move_vertical_caret_json, move_visual_caret_json, new_blank_document_runtime,
        new_document_write_batch, paste_text_json, place_caret_at_page_json,
        poll_document_layout_frames, prepare_document_file, prepare_document_file_frames,
        prepare_recovery_document, rasterize_page_glyphs, recovery_entries_json,
        recovery_update_deadline_fired, recovery_update_write_finished_with_binding, redo_json,
        selected_text_json, set_document_auto_save_enabled, set_document_layout_threads,
        set_document_recovery_id, set_selection_json, split_paragraph_json, undo_json,
        update_recovery_document_for_snapshot, write_document_file_checked_in_batch,
        write_document_file_in_batch, write_document_file_replace_external,
        write_document_trusted_checked_in_batch, write_document_trusted_in_batch,
        write_document_trusted_replace_external,
    };
    use crate::document::{
        auto_save_can_flush, auto_save_preference, begin_auto_save_path, finish_auto_save_path,
    };
    use crate::settings::{
        SettingsRuntime, builtin_theme_catalog, new_settings_runtime, set_auto_save_enabled,
        set_caret_blink_enabled, set_ui_selection, settings_constraints, settings_language_catalog,
        settings_load_warning, settings_snapshot, settings_theme_catalog,
    };
    use crate::{
        command_line_wire_default_mode, command_line_wire_default_prefix, command_line_wire_valid,
        install_crash_handler, version,
    };

    #[cxx::bridge(namespace = "caret::ffi")]
    pub(crate) mod bridge {
        /// 跨层失败状态；`code` 为空表示成功，错误详情保留领域返回的诊断文本。
        struct FfiStatus {
            category: String,
            code: String,
            detail: String,
        }

        /// 失败时载荷为空；成功时载荷为有效 JSON，可选数据缺省时使用 `null`。
        struct JsonResult {
            json: String,
            status: FfiStatus,
        }

        struct GlyphRasterRequest {
            page_index: u32,
            px_per_pt: f64,
            page_origin_device_x_px: f64,
            page_origin_device_y_px: f64,
            foreground_red: u8,
            foreground_green: u8,
            foreground_blue: u8,
            foreground_alpha: u8,
        }

        struct GlyphImage {
            width: u32,
            height: u32,
            left: i32,
            top: i32,
            pixel_phase_applied: bool,
            pixels: Vec<u8>,
        }

        struct GlyphPlacement {
            paint_order: u64,
            image_index: u32,
            x_pt: f64,
            baseline_y_pt: f64,
            pixel_phase_x: f32,
            pixel_phase_y: f32,
            clip_enabled: bool,
            clip_y0_pt: f64,
            clip_y1_pt: f64,
            clip_x_enabled: bool,
            clip_x0_pt: f64,
            clip_x1_pt: f64,
        }

        struct GlyphDecoration {
            paint_order: u64,
            x_pt: f64,
            y_pt: f64,
            width_pt: f64,
            height_pt: f64,
            color_red: u8,
            color_green: u8,
            color_blue: u8,
            color_alpha: u8,
            clip_enabled: bool,
            clip_y0_pt: f64,
            clip_y1_pt: f64,
            clip_x_enabled: bool,
            clip_x0_pt: f64,
            clip_x1_pt: f64,
        }

        struct GlyphShape {
            paint_order: u64,
            kind: u8,
            x_pt: f64,
            y_pt: f64,
            dx_pt: f64,
            dy_pt: f64,
            width_pt: f64,
            height_pt: f64,
            fill_enabled: bool,
            fill_red: u8,
            fill_green: u8,
            fill_blue: u8,
            fill_alpha: u8,
            stroke_enabled: bool,
            stroke_red: u8,
            stroke_green: u8,
            stroke_blue: u8,
            stroke_alpha: u8,
            stroke_width_pt: f64,
            clip_enabled: bool,
            clip_y0_pt: f64,
            clip_y1_pt: f64,
            clip_x_enabled: bool,
            clip_x0_pt: f64,
            clip_x1_pt: f64,
        }

        struct PageGlyphFrame {
            document_generation: u64,
            font_generation: u64,
            page_index: u32,
            status: FfiStatus,
            images: Vec<GlyphImage>,
            placements: Vec<GlyphPlacement>,
            decorations: Vec<GlyphDecoration>,
            shapes: Vec<GlyphShape>,
        }

        struct DocumentOpenResult {
            ticket: u64,
            snapshot_json: String,
            status: FfiStatus,
        }

        struct LayoutSnapshotFrame {
            data: Vec<u8>,
        }

        struct PreparedDocumentFrames {
            ticket: u64,
            layout_pending: bool,
            metadata: Vec<u8>,
            pages: Vec<LayoutSnapshotFrame>,
            paragraphs: Vec<LayoutSnapshotFrame>,
            status: FfiStatus,
        }

        struct ThemeCatalogResult {
            json: String,
            error_code: String,
            error_message: String,
        }

        struct DocumentSaveRecoveryBinding {
            id: String,
            original_path: String,
            baseline_digest: String,
            generation: u64,
        }

        struct DocumentWriteResult {
            conflict: bool,
            replace_allowed: bool,
            recovery_binding: DocumentSaveRecoveryBinding,
            recovery_created: bool,
            status: FfiStatus,
        }

        struct DocumentSaveSnapshot {
            stale_deadline: bool,
            session_generation: u64,
            document_generation: u64,
            recovery_binding_generation: u64,
            recovery_rebind_pending: bool,
            history_state_id: u64,
            bytes: Vec<u8>,
            content_digest: String,
            baseline_digest: String,
            recovery_id: String,
            recovery_original_path: String,
            recovery_baseline_digest: String,
            status: FfiStatus,
        }

        struct DocumentTrustedSaveSnapshot {
            stale_deadline: bool,
            session_generation: u64,
            document_generation: u64,
            recovery_binding_generation: u64,
            recovery_rebind_pending: bool,
            history_state_id: u64,
            trusted_payload: Box<TrustedSavePayload>,
            content_digest: String,
            baseline_digest: String,
            recovery_id: String,
            recovery_original_path: String,
            recovery_baseline_digest: String,
            status: FfiStatus,
        }

        struct RecoveryUpdateResult {
            binding_generation: u64,
            superseded: bool,
            status: FfiStatus,
        }

        struct SettingsSnapshot {
            caret_blink_enabled: bool,
            command_suggestions_enabled: bool,
            auto_save_enabled: bool,
            layout_threads: u32,
            window_width: u32,
            window_height: u32,
            theme_id: String,
            language: String,
            status: FfiStatus,
            warning: String,
        }

        struct SettingsConstraints {
            layout_cpu_profile: String,
            auto_layout_threads: u32,
            max_layout_threads: u32,
            minimum_window_width: u32,
            minimum_window_height: u32,
        }

        #[repr(u8)]
        enum AutoSavePreferenceIntent {
            Enable,
            Disable,
            Startup,
            Sync,
            CancelPath,
        }

        struct AutoSavePreferenceResult {
            needs_path: bool,
            changed: bool,
            status: FfiStatus,
            warning: String,
        }

        extern "Rust" {
            type DocumentRuntime;
            type DocumentWriteBatch;
            type TrustedSavePayload;
            type SettingsRuntime;

            fn version() -> String;
            /// 获取 Rust 命令行快照协议默认值及模式/前缀校验结果。
            fn command_line_wire_default_mode() -> String;
            fn command_line_wire_default_prefix(mode: &str) -> String;
            fn command_line_wire_valid(mode: &str, prefix: &str) -> bool;
            /// 安装进程级崩溃处理器；空目录使用系统临时目录。
            fn install_crash_handler(log_dir: &str) -> Result<String>;
            fn builtin_theme_catalog() -> ThemeCatalogResult;
            /// Rust 分配运行时；C++ 通过 rust::Box 持有并负责析构，句柄有效期随 Box。
            fn new_blank_document_runtime() -> Box<DocumentRuntime>;
            fn set_document_layout_threads(runtime: &mut DocumentRuntime, layout_threads: u32);
            /// 创建由保存 worker 共享持有的 Rust 保存批次。
            fn new_document_write_batch() -> Box<DocumentWriteBatch>;
            /// 后台解析文档、构建 Session 并完成首次布局；返回临时 ticket。
            fn poll_document_layout_frames(runtime: &mut DocumentRuntime)
            -> PreparedDocumentFrames;
            fn prepare_document_file_frames(
                path: String,
                expected_session_generation: u64,
                expected_document_generation: u64,
                layout_threads: u32,
            ) -> PreparedDocumentFrames;
            fn prepare_document_file(
                path: String,
                expected_session_generation: u64,
                expected_document_generation: u64,
                layout_threads: u32,
            ) -> DocumentOpenResult;
            /// 释放未安装的候选文档 ticket。
            fn cancel_prepared_document(ticket: u64);
            /// 在 GUI 线程安装候选文档；打开期间文档若被修改则拒绝替换。
            fn install_prepared_document(runtime: &mut DocumentRuntime, ticket: u64) -> FfiStatus;
            /// 使用当前批次最近一次成功写入推进条件保存基线。
            fn write_document_file_checked_in_batch(
                batch: &DocumentWriteBatch,
                path: String,
                bytes: Vec<u8>,
                baseline_digest: String,
                recovery_binding: DocumentSaveRecoveryBinding,
                document_generation: u64,
            ) -> DocumentWriteResult;
            /// 使用内部受信载荷在当前批次中条件保存，跳过重复 `open(bytes)` 与摘要重算。
            fn write_document_trusted_checked_in_batch(
                batch: &DocumentWriteBatch,
                path: String,
                payload: &TrustedSavePayload,
                baseline_digest: String,
                recovery_binding: DocumentSaveRecoveryBinding,
                document_generation: u64,
            ) -> DocumentWriteResult;
            /// 执行显式 Save As 覆盖并记录成功快照，供同批后续保存校验。
            fn write_document_file_in_batch(
                batch: &DocumentWriteBatch,
                path: String,
                bytes: Vec<u8>,
            ) -> FfiStatus;
            /// 使用内部受信载荷执行显式 Save As 覆盖并记录预计算摘要。
            fn write_document_trusted_in_batch(
                batch: &DocumentWriteBatch,
                path: String,
                payload: &TrustedSavePayload,
            ) -> FfiStatus;
            /// 释放未领取的新恢复租约，保留恢复条目。
            fn cancel_pending_recovery_lease(id: String);
            /// 将冲突恢复项绑定至仍然活动的文档会话。
            fn set_document_recovery_id(
                runtime: &mut DocumentRuntime,
                session_generation: u64,
                source_revision: u64,
                expected_binding_generation: u64,
                id: String,
                original_path: String,
                baseline_digest: String,
            ) -> FfiStatus;
            /// 用户确认替换前备份外部原始字节，并登记成功写入的批次基线。
            fn write_document_file_replace_external(
                batch: &DocumentWriteBatch,
                path: String,
                bytes: Vec<u8>,
            ) -> FfiStatus;
            /// 使用内部受信载荷覆盖外部冲突文件，先备份外部原始字节。
            fn write_document_trusted_replace_external(
                batch: &DocumentWriteBatch,
                path: String,
                payload: &TrustedSavePayload,
            ) -> FfiStatus;
            /// 配置由 Qt 提供的本机应用数据目录。
            fn configure_document_recovery(root: String) -> FfiStatus;
            /// 列出启动恢复提示所需的本地文档元数据。
            fn recovery_entries_json() -> JsonResult;
            /// 丢弃用户明确选择的恢复条目。
            fn discard_recovery(id: String) -> FfiStatus;
            /// 将恢复区中的外部原始文件备份写到用户选择的位置。
            fn export_recovery(id: String, path: String) -> FfiStatus;
            /// 丢弃当前文档时删除其关联恢复条目。
            fn discard_document_recovery(runtime: &mut DocumentRuntime) -> FfiStatus;
            /// 后台准备恢复文档，安装前仍校验当前会话代际。
            fn prepare_recovery_document(
                id: String,
                expected_session_generation: u64,
                expected_document_generation: u64,
                layout_threads: u32,
            ) -> DocumentOpenResult;
            /// 将恢复会话的新快照原子更新到同一恢复项。
            fn update_recovery_document_for_snapshot(
                id: String,
                original_path: String,
                baseline_digest: String,
                binding_generation: u64,
                document_generation: u64,
                rebind_pending: bool,
                bytes: Vec<u8>,
            ) -> RecoveryUpdateResult;
            /// 捕获恢复副本刷新 deadline 对应的最新文档快照。
            fn recovery_update_deadline_fired(
                runtime: &mut DocumentRuntime,
                session_generation: u64,
                generation: u64,
            ) -> DocumentSaveSnapshot;
            /// 完成恢复副本写入并返回下一个有效 deadline；失败状态不携带载荷。
            fn recovery_update_write_finished_with_binding(
                runtime: &mut DocumentRuntime,
                session_generation: u64,
                revision: u64,
                recovery_id: String,
                recovery_binding_generation: u64,
                worker_binding_generation: u64,
                succeeded: bool,
            ) -> JsonResult;
            /// 捕获不可变文档字节和会话/文档代际。
            fn document_save_snapshot(runtime: &mut DocumentRuntime) -> DocumentSaveSnapshot;
            /// 捕获带不透明受信载荷的保存快照，供桌面后台写入跳过重复校验与摘要重算。
            fn document_save_trusted_snapshot(
                runtime: &mut DocumentRuntime,
            ) -> DocumentTrustedSaveSnapshot;
            /// 轻量读取当前会话代际，避免仅校验回调时序列化整份文档。
            fn document_session_generation(runtime: &DocumentRuntime) -> u64;
            /// 设置当前会话 AutoSave 运行状态；持久化由 Preferences 服务负责。
            fn set_document_auto_save_enabled(runtime: &mut DocumentRuntime, enabled: bool);
            fn auto_save_preference(
                runtime: &mut DocumentRuntime,
                settings: &mut SettingsRuntime,
                intent: AutoSavePreferenceIntent,
            ) -> AutoSavePreferenceResult;
            fn begin_auto_save_path(runtime: &mut DocumentRuntime) -> u64;
            /// `path` 为空表示选定的保存失败；过期标记无操作。
            fn finish_auto_save_path(
                runtime: &mut DocumentRuntime,
                settings: &mut SettingsRuntime,
                attempt: u64,
                path: &str,
            ) -> AutoSavePreferenceResult;
            fn auto_save_can_flush(runtime: &DocumentRuntime) -> bool;
            /// 返回 Rust 决定的单次 deadline；空字符串表示没有待办触发。
            fn auto_save_deadline_json(runtime: &DocumentRuntime) -> String;
            /// 校验 timer generation 后捕获自动保存快照。
            fn auto_save_deadline_fired(
                runtime: &mut DocumentRuntime,
                session_generation: u64,
                generation: u64,
            ) -> DocumentSaveSnapshot;
            /// 校验 Qt 单次唤醒并捕获带不透明受信载荷的自动保存快照。
            fn auto_save_deadline_fired_trusted(
                runtime: &mut DocumentRuntime,
                session_generation: u64,
                generation: u64,
            ) -> DocumentTrustedSaveSnapshot;
            /// 报告自动保存结果并校验快照对应的保存点。
            fn auto_save_write_finished(
                runtime: &mut DocumentRuntime,
                session_generation: u64,
                document_generation: u64,
                history_state_id: u64,
                path: String,
                content_digest: String,
                succeeded: bool,
            ) -> JsonResult;
            /// 写入成功后推进对应会话的保存点；返回原有状态 JSON 载荷及独立错误状态。
            fn mark_document_saved_json(
                runtime: &mut DocumentRuntime,
                session_generation: u64,
                document_generation: u64,
                history_state_id: u64,
                path: String,
                content_digest: String,
            ) -> JsonResult;
            /// 返回文档名、路径和未保存状态。
            fn document_status_json(runtime: &mut DocumentRuntime) -> JsonResult;
            /// 在 Rust Session 中撤销/重做并返回最新布局快照。
            fn undo_json(runtime: &mut DocumentRuntime) -> String;
            fn redo_json(runtime: &mut DocumentRuntime) -> String;
            /// 从宿主给定的配置路径载入 Rust 偏好服务；无效文件会按服务规则隔离并回退默认值。
            fn new_settings_runtime(settings_path: String) -> Box<SettingsRuntime>;
            /// 获取 Rust SettingsService 派生的界面快照。
            fn settings_snapshot(runtime: &mut SettingsRuntime) -> SettingsSnapshot;
            /// 获取当前 SettingsService 中活动主题对应的完整主题目录。
            fn settings_theme_catalog(runtime: &mut SettingsRuntime) -> ThemeCatalogResult;
            /// 返回由 Rust LanguageService 提供的语言标识与原生显示名称。
            fn settings_language_catalog(runtime: &mut SettingsRuntime) -> JsonResult;
            /// 返回由 Rust Preferences 校验的窗口尺寸约束。
            fn settings_constraints() -> SettingsConstraints;
            /// 返回启动时设置加载的非致命诊断；无诊断时为空。
            fn settings_load_warning(runtime: &mut SettingsRuntime) -> String;
            /// 更新单项偏好；校验或持久化失败时保留当前内存快照。
            fn set_caret_blink_enabled(
                runtime: &mut SettingsRuntime,
                enabled: bool,
            ) -> SettingsSnapshot;
            /// 更新 AutoSave 全局偏好；失败时设置服务保留原快照。
            fn set_auto_save_enabled(
                runtime: &mut SettingsRuntime,
                enabled: bool,
            ) -> SettingsSnapshot;
            /// 同步持久化主题、应用语言和设置页偏好；失败时保留原快照。
            fn set_ui_selection(
                runtime: &mut SettingsRuntime,
                theme_id: String,
                language: String,
                caret_blink_enabled: bool,
                command_suggestions_enabled: bool,
                layout_threads: u32,
            ) -> SettingsSnapshot;
            /// 同步调用期间借用句柄，不得留存引用或跨线程调用；JSON 与诊断分开返回。
            fn layout_snapshot_json(runtime: &mut DocumentRuntime) -> JsonResult;
            /// 返回仅含 caret、选区和 IME 上下文的轻量交互快照。
            fn interaction_state_json(runtime: &mut DocumentRuntime) -> String;
            /// 更新 Session 命令查询；非执行交互返回轻量快照，不触发布局。
            fn command_line_command_json(
                runtime: &mut DocumentRuntime,
                action: String,
                text: String,
            ) -> String;
            /// 仅在持有句柄的 UI 线程同步调用，不保留借用；无位置返回 JSON null，错误以 error: 开头。
            fn document_hit_test_json(
                runtime: &mut DocumentRuntime,
                page_index: i32,
                x_pt: f64,
                y_pt: f64,
            ) -> String;
            /// 在命中位置设置 Rust 会话插入点；无位置返回 JSON null。
            fn place_caret_at_page_json(
                runtime: &mut DocumentRuntime,
                page_index: i32,
                x_pt: f64,
                y_pt: f64,
            ) -> String;
            /// 将 Qt 文本输入提交给 Rust Session，返回完整分页和当前段落的布局增量。
            fn insert_text_json(runtime: &mut DocumentRuntime, text: String) -> String;
            /// 原子插入剪贴板文本，换行拆段并以 Rust 快照返回结果。
            fn paste_text_json(runtime: &mut DocumentRuntime, text: String) -> String;
            /// 在 Rust Session 中执行 Enter 对应的段落拆分。
            fn split_paragraph_json(runtime: &mut DocumentRuntime) -> String;
            /// 在 Rust Session 中执行 Backspace，对向后删除与段首合并进行处理。
            fn delete_backward_json(runtime: &mut DocumentRuntime) -> String;
            /// 在 Rust Session 中插入段内软换行。
            fn insert_soft_break_json(runtime: &mut DocumentRuntime) -> String;
            /// 将 Qt 输入法预编辑、提交或取消事件提交给 Rust Session。
            fn input_method_event_json(
                runtime: &mut DocumentRuntime,
                preedit: String,
                commit: String,
                replacement_start: i32,
                replacement_length: i32,
                cursor_position_utf16: usize,
            ) -> String;
            /// 为一次鼠标拖选请求当前页的 caret 命中缓存。
            fn drag_hit_map_json(runtime: &mut DocumentRuntime, page_index: i32) -> String;
            /// 按正文点击仲裁规则返回拖选起点域，不修改会话状态。
            fn drag_start_domain_json(
                runtime: &mut DocumentRuntime,
                page_index: i32,
                x_pt: f64,
                y_pt: f64,
            ) -> String;
            /// 在 Rust Session 中提交拖选释放后的稳定位置。
            fn set_selection_json(runtime: &mut DocumentRuntime, selection_json: String) -> String;
            /// 清除当前选区并保留 Rust 会话中的焦点位置。
            fn clear_selection_json(runtime: &mut DocumentRuntime) -> String;
            /// 以 JSON 返回按文档顺序提取的选中文本。
            fn selected_text_json(runtime: &mut DocumentRuntime) -> String;
            /// 以 JSON 返回 Caret 片段信封与纯文本回退；空选区不覆盖系统剪贴板。
            fn clipboard_copy_json(runtime: &mut DocumentRuntime) -> String;
            /// 优先按严格解码的 Caret 片段粘贴；空片段走外部纯文本公式识别。
            fn clipboard_paste_json(
                runtime: &mut DocumentRuntime,
                text: String,
                fragment: String,
            ) -> String;
            /// 按 Parley 视觉顺序移动 caret，可选择扩展当前选区。
            fn move_visual_caret_json(
                runtime: &mut DocumentRuntime,
                forward: bool,
                extend: bool,
            ) -> String;
            /// 在相邻视觉行间移动并保留期望横坐标。
            fn move_vertical_caret_json(
                runtime: &mut DocumentRuntime,
                line_delta: i32,
                extend: bool,
            ) -> String;
            /// 移到当前视觉行首尾，可选择扩展当前选区。
            fn move_to_visual_line_edge_json(
                runtime: &mut DocumentRuntime,
                end: bool,
                extend: bool,
            ) -> String;
            /// 在 Rust 结构索引中导航或按 Esc 语义跳出结构。
            fn move_structure_json(runtime: &mut DocumentRuntime, action: String) -> String;
            /// 将 Qt 识别的编辑器按键意图交给 Rust 会话按上下文裁决。
            fn handle_editor_key_json(runtime: &mut DocumentRuntime, key: String) -> String;
            /// 返回当前 Session 插入点在最新布局中的页面几何。
            fn current_caret_json(runtime: &mut DocumentRuntime) -> String;
            /// 只栅格化请求页，图像字节走二进制向量，不经 JSON/Base64。
            fn rasterize_page_glyphs(
                runtime: &mut DocumentRuntime,
                request: &GlyphRasterRequest,
            ) -> PageGlyphFrame;
        }
    }
}
