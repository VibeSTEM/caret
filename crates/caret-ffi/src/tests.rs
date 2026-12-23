//! FFI 版本、主题、布局与栅格返回契约的行为测试。

use crate::document::{
    RECOVERY_TEST_CONFIGURATION, auto_save_can_flush, auto_save_deadline_fired,
    auto_save_deadline_json, auto_save_preference, auto_save_write_finished, begin_auto_save_path,
    cancel_prepared_document, clear_selection_json, clipboard_copy_json, clipboard_paste_json,
    configure_document_recovery, current_caret_json, delete_backward_json, document_hit_test_json,
    document_save_snapshot, document_session_generation, document_status_json, drag_hit_map_json,
    finish_auto_save_path, input_method_event_json, insert_soft_break_json, insert_text_json,
    install_prepared_document, interaction_state_json, layout_snapshot_json,
    mark_document_saved_json, move_to_visual_line_edge_json, move_vertical_caret_json,
    move_visual_caret_json, new_blank_document_runtime, new_document_write_batch, paste_text_json,
    place_caret_at_page_json, poll_document_layout_frames, prepare_document_file,
    prepare_document_file_frames, prepare_recovery_document, rasterize_page_glyphs,
    selected_text_json, set_document_auto_save_enabled, set_selection_json, split_paragraph_json,
    write_document_file_in_batch,
};

use crate::generated::bridge::{AutoSavePreferenceIntent, GlyphRasterRequest};
use crate::settings::{
    builtin_theme_catalog, new_settings_runtime, set_auto_save_enabled, set_caret_blink_enabled,
    set_ui_selection, settings_constraints, settings_language_catalog, settings_load_warning,
    settings_snapshot, settings_theme_catalog,
};
use crate::version;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[test]
fn ffi_version_matches_package_metadata() {
    assert_eq!(version(), env!("CARGO_PKG_VERSION"));
}

#[test]
fn ffi_crash_handler_reports_an_unusable_log_directory() -> std::io::Result<()> {
    let parent = std::env::temp_dir().join(format!(
        "caret-ffi-crash-handler-parent-is-file-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&parent)?;
    // 守卫在写入前创建，写入失败时同样删除临时文件；任何返回路径都先关闭文件
    // 句柄再由守卫删除，避免 Windows 上删除仍打开的文件。
    let _cleanup = core::mem::DropGuard::new(parent.clone(), |path| {
        let _ = std::fs::remove_file(path);
    });
    let write_result = std::io::Write::write_all(&mut file, b"not a directory");
    drop(file);
    write_result?;
    let log_directory = parent.join("log");
    let log_directory = log_directory.to_str().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "temporary path cannot be represented as UTF-8",
        )
    })?;

    let error = match crate::install_crash_handler(log_directory) {
        Ok(_) => return Err(std::io::Error::other("unusable log directory was accepted")),
        Err(error) => error,
    };

    assert!(!error.is_empty());
    assert_eq!(std::fs::read(&parent)?, b"not a directory");
    Ok(())
}

#[test]
fn ffi_theme_catalog_contains_the_builtin_theme_snapshots() {
    let catalog = builtin_theme_catalog();
    assert!(catalog.error_code.is_empty());
    assert!(catalog.error_message.is_empty());
    assert!(catalog.json.contains("\"light\""));
    assert!(catalog.json.contains("\"dark\""));
    assert!(catalog.json.contains("\"colorPanel\""));
}

#[test]
fn ffi_settings_runtime_round_trips_preferences_and_reports_constraints() -> std::io::Result<()> {
    let root = std::env::temp_dir().join(format!("caret-ffi-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let path = root.join("settings.json");
    let mut runtime = new_settings_runtime(path.to_string_lossy().into_owned());

    let defaults = settings_snapshot(&mut runtime);
    assert!(defaults.status.code.is_empty());
    assert!(defaults.warning.is_empty());
    assert!(settings_load_warning(&mut runtime).is_empty());
    let constraints = settings_constraints();
    assert!(constraints.max_layout_threads >= 1);
    assert_eq!(
        constraints.auto_layout_threads,
        caret_app::settings::preferences::auto_layout_threads()
    );
    assert_eq!(
        constraints.layout_cpu_profile,
        caret_app::settings::preferences::layout_cpu_profile()
    );
    assert_eq!(
        constraints.max_layout_threads,
        caret_app::settings::preferences::max_layout_threads()
    );
    assert!(defaults.window_width >= constraints.minimum_window_width);
    assert!(defaults.window_height >= constraints.minimum_window_height);

    let themes = settings_theme_catalog(&mut runtime);
    assert!(themes.error_code.is_empty());
    assert!(themes.error_message.is_empty());
    assert!(themes.json.contains("\"light\""));

    let updated = set_caret_blink_enabled(&mut runtime, false);
    assert!(updated.status.code.is_empty());
    assert!(!updated.caret_blink_enabled);
    assert!(path.is_file());

    let mut reopened = new_settings_runtime(path.to_string_lossy().into_owned());
    assert!(!settings_snapshot(&mut reopened).caret_blink_enabled);
    let _ = std::fs::remove_dir_all(root);
    Ok(())
}

#[test]
fn ffi_settings_runtime_surfaces_unreadable_configuration_and_rejected_write() -> std::io::Result<()>
{
    let root = std::env::temp_dir().join(format!(
        "caret-ffi-settings-directory-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let mut runtime = new_settings_runtime(root.to_string_lossy().into_owned());

    let snapshot = settings_snapshot(&mut runtime);
    assert!(snapshot.status.code.is_empty());
    assert!(snapshot.warning.is_empty());
    assert!(!settings_load_warning(&mut runtime).is_empty());

    let rejected = set_caret_blink_enabled(&mut runtime, false);
    assert!(!rejected.status.code.is_empty());
    assert!(rejected.caret_blink_enabled);
    let rejected_auto_save = set_auto_save_enabled(&mut runtime, true);
    assert!(
        rejected_auto_save
            .status
            .code
            .starts_with("settings.read_only")
    );
    assert!(!rejected_auto_save.auto_save_enabled);
    assert!(root.is_dir());
    let _ = std::fs::remove_dir_all(root);
    Ok(())
}

#[test]
fn ffi_settings_selection_commits_a_supported_locale_and_rejects_an_unknown_theme_atomically()
-> Result<(), Box<dyn std::error::Error>> {
    let directory =
        std::env::temp_dir().join(format!("caret-ffi-ui-selection-{}", std::process::id()));
    std::fs::create_dir_all(&directory)?;
    let _cleanup = std::mem::DropGuard::new(&directory, |path| {
        let _ = std::fs::remove_dir_all(path);
    });
    let path = directory
        .join("settings.json")
        .to_string_lossy()
        .into_owned();
    let mut settings = new_settings_runtime(path.clone());
    let languages: Vec<serde_json::Value> =
        serde_json::from_str(&settings_language_catalog(&mut settings).json)?;
    assert!(languages.iter().any(|language| language["locale"] == "ja"));

    let applied = set_ui_selection(&mut settings, "dark".into(), "ja".into(), false, false, 4);
    assert!(applied.status.code.is_empty());
    assert_eq!(applied.theme_id, "dark");
    assert_eq!(applied.language, "ja");
    assert_eq!(applied.layout_threads, 4);

    let rejected = set_ui_selection(
        &mut settings,
        "unsupported".into(),
        "en".into(),
        true,
        true,
        4,
    );
    assert!(!rejected.status.code.is_empty());
    assert_eq!(rejected.theme_id, "dark");
    assert_eq!(rejected.language, "ja");
    assert!(!rejected.caret_blink_enabled);
    assert!(!rejected.command_suggestions_enabled);
    assert_eq!(rejected.layout_threads, 4);
    let stored = settings_snapshot(&mut new_settings_runtime(path.clone()));
    assert_eq!(stored.theme_id, "dark");
    assert_eq!(stored.language, "ja");
    assert_eq!(stored.layout_threads, 4);
    for threads in [1, 2, 0] {
        let snapshot = set_ui_selection(
            &mut settings,
            "dark".into(),
            "ja".into(),
            false,
            false,
            threads,
        );
        assert!(snapshot.status.code.is_empty());
        assert_eq!(snapshot.layout_threads, threads);
    }
    assert_eq!(
        settings_snapshot(&mut new_settings_runtime(path)).layout_threads,
        0
    );
    Ok(())
}

#[test]
fn ffi_autosave_path_cancel_preserves_the_selection_until_the_current_attempt_completes()
-> std::io::Result<()> {
    let directory =
        std::env::temp_dir().join(format!("caret-ffi-autosave-path-{}", std::process::id()));
    std::fs::create_dir_all(&directory)?;
    let _cleanup = std::mem::DropGuard::new(&directory, |path| {
        let _ = std::fs::remove_dir_all(path);
    });
    let path = directory
        .join("settings.json")
        .to_string_lossy()
        .into_owned();
    let mut settings = new_settings_runtime(path.clone());
    let enabled = set_auto_save_enabled(&mut settings, true);
    assert!(enabled.status.code.is_empty());
    assert!(enabled.auto_save_enabled);

    let mut document = new_blank_document_runtime();
    let startup = auto_save_preference(
        &mut document,
        &mut settings,
        AutoSavePreferenceIntent::Startup,
    );
    assert!(startup.status.code.is_empty());
    assert!(startup.needs_path);
    assert!(!startup.changed);
    assert!(!auto_save_can_flush(&document));

    let attempt = begin_auto_save_path(&mut document);
    assert_ne!(attempt, 0);
    assert_eq!(begin_auto_save_path(&mut document), 0);
    let stale = finish_auto_save_path(&mut document, &mut settings, 0, "");
    assert!(stale.status.code.is_empty());
    assert!(!stale.changed);
    assert!(settings_snapshot(&mut settings).auto_save_enabled);

    let cancelled = finish_auto_save_path(&mut document, &mut settings, attempt, "");
    assert!(cancelled.status.code.is_empty());
    assert!(cancelled.changed);
    assert!(!cancelled.needs_path);
    assert!(!settings_snapshot(&mut new_settings_runtime(path)).auto_save_enabled);
    Ok(())
}

#[test]
fn ffi_layout_snapshot_contains_rust_page_and_paragraph_layout() {
    let mut runtime = new_blank_document_runtime();
    let snapshot = layout_snapshot_json(&mut runtime);
    assert!(snapshot.status.code.is_empty());
    assert!(snapshot.json.contains("\"widthPt\":595."));
    assert!(snapshot.json.contains("\"heightPt\":841."));
    assert!(snapshot.json.contains("\"paragraphs\":["));
    let font_generation = serde_json::from_str::<serde_json::Value>(&snapshot.json)
        .ok()
        .and_then(|snapshot| {
            snapshot
                .get("fontGeneration")?
                .as_str()?
                .parse::<u64>()
                .ok()
        });
    assert!(font_generation.is_some_and(|generation| generation > 0));
    assert_eq!(layout_snapshot_json(&mut runtime).json, snapshot.json);
    let hit = document_hit_test_json(&mut runtime, 0, 73.0, 73.0);
    assert!(hit.contains("\"offsetUtf8\":\"0\""));
    assert_eq!(document_hit_test_json(&mut runtime, -1, 73.0, 73.0), "null");
    assert!(place_caret_at_page_json(&mut runtime, 0, 73.0, 73.0).contains("\"offsetUtf8\":\"0\""));
    assert_eq!(
        place_caret_at_page_json(&mut runtime, -1, 73.0, 73.0),
        "null"
    );
    let inserted = insert_text_json(&mut runtime, "xλ".to_owned());
    assert!(!inserted.starts_with("error:"));
    assert!(inserted.contains("\"documentGeneration\":\"1\""));
    assert!(inserted.contains("\"text\":\"xλ\""));
    let caret = current_caret_json(&mut runtime);
    assert!(caret.contains("\"pageIndex\":0"));
    assert!(caret.contains("\"xPt\":"));

    let split = split_paragraph_json(&mut runtime);
    assert!(!split.starts_with("error:"));
    assert!(split.contains("\"documentGeneration\":\"2\""));
    assert!(split.contains("\"text\":\"xλ\""));
    let soft_break = insert_soft_break_json(&mut runtime);
    assert!(!soft_break.starts_with("error:"));
    assert!(soft_break.contains("\"documentGeneration\":\"3\""));
    let deleted = delete_backward_json(&mut runtime);
    assert!(!deleted.starts_with("error:"));
    assert!(deleted.contains("\"documentGeneration\":\"4\""));
}

#[test]
fn ffi_navigation_selection_and_clipboard_forward_the_active_document() {
    let mut runtime = new_blank_document_runtime();
    let pasted = paste_text_json(&mut runtime, "alpha\nbeta".to_owned());
    assert!(pasted.contains("\"text\":\"alpha\""));
    assert!(pasted.contains("\"text\":\"beta\""));
    assert!(drag_hit_map_json(&mut runtime, 0).contains("\"segments\":"));
    assert_eq!(
        drag_hit_map_json(&mut runtime, -1),
        "error:selection.invalid_page_index"
    );

    assert!(!move_to_visual_line_edge_json(&mut runtime, false, false).starts_with("error:"));
    assert!(!move_visual_caret_json(&mut runtime, true, true).starts_with("error:"));
    assert_eq!(selected_text_json(&mut runtime), "{\"text\":\"b\"}");
    assert!(interaction_state_json(&mut runtime).contains("\"selectionRects\":[{"));
    assert!(!clear_selection_json(&mut runtime).starts_with("error:"));
    assert_eq!(selected_text_json(&mut runtime), "{\"text\":\"\"}");

    assert!(!move_to_visual_line_edge_json(&mut runtime, false, false).starts_with("error:"));
    assert!(!move_vertical_caret_json(&mut runtime, -1, false).starts_with("error:"));
    assert!(!move_visual_caret_json(&mut runtime, true, true).starts_with("error:"));
    assert_eq!(selected_text_json(&mut runtime), "{\"text\":\"a\"}");
    assert!(
        set_selection_json(&mut runtime, "invalid".to_owned())
            .starts_with("error:selection.invalid_payload:")
    );
    assert_eq!(selected_text_json(&mut runtime), "{\"text\":\"a\"}");
}

#[test]
fn ffi_clipboard_payload_round_trips_math_fragment_and_rejects_invalid_json() {
    let mut runtime = new_blank_document_runtime();
    assert_eq!(
        clipboard_copy_json(&mut runtime),
        "{\"fragment\":null,\"text\":\"\"}"
    );

    // 外部纯文本中的闭合行内公式进入 InlineMath；布局投影用对象替换符占位。
    let pasted = clipboard_paste_json(
        &mut runtime,
        "before \\(x\\) after".to_owned(),
        String::new(),
    );
    assert!(!pasted.starts_with("error:"), "{pasted}");
    assert!(
        pasted.contains("\"text\":\"before \u{fffc} after\""),
        "{pasted}"
    );

    // 选区复制同时产出 Caret 片段信封和不含 U+FFFC 的 TeX 纯文本回退。
    assert!(!move_to_visual_line_edge_json(&mut runtime, false, false).starts_with("error:"));
    assert!(!move_to_visual_line_edge_json(&mut runtime, true, true).starts_with("error:"));
    let copy_response = clipboard_copy_json(&mut runtime);
    let Ok(copy) = serde_json::from_str::<serde_json::Value>(&copy_response) else {
        panic!("clipboard copy must return a JSON payload: {copy_response}");
    };
    let Some(fragment) = copy["fragment"].as_str() else {
        panic!("clipboard copy must contain a fragment envelope: {copy}");
    };
    assert!(
        fragment.contains("\"format\":\"caret.fragment\""),
        "{fragment}"
    );
    assert!(fragment.contains("inlineMath"), "{fragment}");
    let Some(text) = copy["text"].as_str() else {
        panic!("clipboard copy must contain plain text: {copy}");
    };
    assert_eq!(text, "before \\(x\\) after");
    assert!(!text.contains('\u{fffc}'), "{text}");

    // 片段粘贴原样保留 InlineMath，恰好推进一次 generation。
    let generation_before = document_save_snapshot(&mut runtime).document_generation;
    let pasted_fragment = clipboard_paste_json(&mut runtime, text.to_owned(), fragment.to_owned());
    assert!(!pasted_fragment.starts_with("error:"), "{pasted_fragment}");
    assert_eq!(
        document_save_snapshot(&mut runtime).document_generation,
        generation_before + 1
    );
    assert!(pasted_fragment.contains('\u{fffc}'), "{pasted_fragment}");

    // 损坏的 Caret 载荷整次拒绝，不降级为 text/plain，也不推进 generation。
    let invalid = clipboard_paste_json(&mut runtime, "plain".to_owned(), "{".to_owned());
    assert!(
        invalid.starts_with("error:clipboard.invalid_fragment:"),
        "{invalid}"
    );
    assert_eq!(
        document_save_snapshot(&mut runtime).document_generation,
        generation_before + 1
    );
}

#[test]
fn ffi_ime_preview_is_transient_until_commit() {
    let mut runtime = new_blank_document_runtime();
    let before = document_save_snapshot(&mut runtime);
    let preview = input_method_event_json(&mut runtime, "ni".to_owned(), String::new(), 0, 0, 2);
    assert!(preview.contains("\"compositionPreview\":true"));
    assert_eq!(document_save_snapshot(&mut runtime).bytes, before.bytes);

    let committed = input_method_event_json(&mut runtime, String::new(), "你".to_owned(), 0, 0, 0);
    assert!(committed.contains("\"text\":\"你\""));
    let saved = document_save_snapshot(&mut runtime);
    assert_eq!(saved.document_generation, before.document_generation + 1);
    assert!(String::from_utf8_lossy(&saved.bytes).contains("你"));
}

#[test]
fn ffi_auto_save_captures_and_marks_only_the_written_revision() {
    let mut runtime = new_blank_document_runtime();
    assert!(!insert_text_json(&mut runtime, "初稿".to_owned()).starts_with("error:"));

    set_document_auto_save_enabled(&mut runtime, true);
    let deadline_result: Result<serde_json::Value, _> =
        serde_json::from_str(&auto_save_deadline_json(&runtime));
    assert!(deadline_result.is_ok(), "autosave deadline should be JSON");
    let deadline = deadline_result.unwrap_or_default();
    let session_generation = deadline["sessionGeneration"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_default();
    let generation = deadline["generation"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_default();
    assert_ne!(
        session_generation, 0,
        "deadline should identify its session"
    );
    assert_ne!(
        generation, 0,
        "deadline should identify its policy generation"
    );

    let stale = auto_save_deadline_fired(&mut runtime, session_generation, generation + 1);
    assert!(stale.stale_deadline);

    // 只推进测试时钟，让单次 deadline 到期，不依赖固定睡眠。
    runtime.monotonic_origin = Instant::now() - Duration::from_secs(2);
    let snapshot = auto_save_deadline_fired(&mut runtime, session_generation, generation);
    assert!(!snapshot.stale_deadline);
    assert!(snapshot.status.code.is_empty());
    assert_eq!(snapshot.document_generation, 1);
    assert!(String::from_utf8_lossy(&snapshot.bytes).contains("初稿"));

    assert!(!insert_text_json(&mut runtime, "追加".to_owned()).starts_with("error:"));
    let path = std::env::temp_dir()
        .join("caret-ffi-autosave.cdoc")
        .to_string_lossy()
        .into_owned();
    let stale_failed = auto_save_write_finished(
        &mut runtime,
        snapshot.session_generation + 1,
        snapshot.document_generation,
        snapshot.history_state_id,
        path.clone(),
        snapshot.content_digest.clone(),
        false,
    );
    assert_eq!(stale_failed.status.code, "document.stale_save_completion");
    let follow_up = auto_save_write_finished(
        &mut runtime,
        snapshot.session_generation,
        snapshot.document_generation,
        snapshot.history_state_id,
        path,
        snapshot.content_digest,
        true,
    );
    assert!(follow_up.json.contains("\"delayMs\":"));
    let status_result: Result<serde_json::Value, _> =
        serde_json::from_str(&document_status_json(&mut runtime).json);
    assert!(status_result.is_ok(), "document status should be JSON");
    let status = status_result.unwrap_or_default();
    assert_eq!(status["dirty"], true);

    let mut failed_runtime = new_blank_document_runtime();
    assert!(
        !insert_text_json(&mut failed_runtime, "written revision".to_owned()).starts_with("error:")
    );
    set_document_auto_save_enabled(&mut failed_runtime, true);
    let deadline: serde_json::Value =
        serde_json::from_str(&auto_save_deadline_json(&failed_runtime)).unwrap_or_default();
    let session_generation = deadline["sessionGeneration"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_default();
    let generation = deadline["generation"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_default();
    failed_runtime.monotonic_origin = Instant::now() - Duration::from_secs(2);
    let failed_snapshot =
        auto_save_deadline_fired(&mut failed_runtime, session_generation, generation);
    assert!(failed_snapshot.status.code.is_empty());
    assert!(
        !insert_text_json(&mut failed_runtime, "newer revision".to_owned()).starts_with("error:")
    );
    let failed_late_result = auto_save_write_finished(
        &mut failed_runtime,
        failed_snapshot.session_generation,
        failed_snapshot.document_generation,
        failed_snapshot.history_state_id,
        "failed-late-autosave.cdoc".to_owned(),
        failed_snapshot.content_digest,
        false,
    );
    assert!(failed_late_result.status.code.is_empty());
    let failed_status: serde_json::Value =
        serde_json::from_str(&document_status_json(&mut failed_runtime).json).unwrap_or_default();
    assert_eq!(failed_status["dirty"], true);
}

#[test]
fn ffi_late_auto_save_keeps_recovery_until_the_current_revision_is_saved() -> std::io::Result<()> {
    use caret_app::document_recovery::{DocumentRecoveryStorage, RecoveryKind};

    let root = std::env::temp_dir().join(format!(
        "caret-ffi-late-autosave-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir(&root)?;
    let _cleanup = core::mem::DropGuard::new(root.clone(), |path| {
        let _ = std::fs::remove_dir_all(path);
    });
    let _configuration = RECOVERY_TEST_CONFIGURATION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(
        configure_document_recovery(root.to_string_lossy().into_owned())
            .code
            .is_empty()
    );
    let storage = DocumentRecoveryStorage::new(root.join("recovery"));
    let path = root.join("document.cdoc");
    let path_text = path.to_string_lossy().into_owned();
    let mut runtime = new_blank_document_runtime();
    let batch = new_document_write_batch();

    let initial = document_save_snapshot(&mut runtime);
    assert!(initial.status.code.is_empty(), "{}", initial.status.code);
    assert!(
        write_document_file_in_batch(&batch, path_text.clone(), initial.bytes)
            .code
            .is_empty()
    );
    assert!(
        mark_document_saved_json(
            &mut runtime,
            initial.session_generation,
            initial.document_generation,
            initial.history_state_id,
            path_text.clone(),
            initial.content_digest,
        )
        .status
        .code
        .is_empty()
    );

    assert!(!insert_text_json(&mut runtime, "revision one".to_owned()).starts_with("error:"));
    let first = document_save_snapshot(&mut runtime);
    assert!(first.status.code.is_empty(), "{}", first.status.code);
    let id = storage
        .store(
            RecoveryKind::LocalDocument,
            &path,
            Some(first.baseline_digest.clone()),
            &first.bytes,
        )
        .map_err(std::io::Error::other)?;
    assert!(
        crate::document::set_document_recovery_id(
            &mut runtime,
            first.session_generation,
            first.document_generation,
            first.recovery_binding_generation,
            id.clone(),
            path_text.clone(),
            first.baseline_digest,
        )
        .code
        .is_empty()
    );

    set_document_auto_save_enabled(&mut runtime, true);
    let deadline: serde_json::Value =
        serde_json::from_str(&auto_save_deadline_json(&runtime)).map_err(std::io::Error::other)?;
    let generation = deadline["generation"]
        .as_str()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_default();
    runtime.monotonic_origin = Instant::now() - Duration::from_secs(3);
    let captured = auto_save_deadline_fired(&mut runtime, first.session_generation, generation);
    assert!(captured.status.code.is_empty(), "{}", captured.status.code);
    assert!(!captured.stale_deadline);
    assert_eq!(captured.recovery_id, id);
    assert!(
        write_document_file_in_batch(&batch, path_text.clone(), captured.bytes.clone())
            .code
            .is_empty()
    );

    assert!(!insert_text_json(&mut runtime, " revision two".to_owned()).starts_with("error:"));
    let stale_result = auto_save_write_finished(
        &mut runtime,
        captured.session_generation,
        captured.document_generation,
        captured.history_state_id,
        path_text.clone(),
        captured.content_digest,
        true,
    );
    assert!(
        stale_result.json.contains("delayMs"),
        "{}",
        stale_result.json
    );
    let status: serde_json::Value = serde_json::from_str(&document_status_json(&mut runtime).json)
        .map_err(std::io::Error::other)?;
    assert!(status["dirty"].as_bool().unwrap_or(false));
    assert_eq!(status["recoveryId"], id);
    assert_eq!(std::fs::read(&path)?, captured.bytes);
    assert!(storage.list().map_err(std::io::Error::other)?.contains(&id));

    runtime.monotonic_origin -= Duration::from_secs(3);
    let deadline = runtime
        .lifecycle
        .next_deadline(runtime.monotonic_origin.elapsed())
        .ok_or_else(|| std::io::Error::other("missing follow-up AutoSave deadline"))?;
    assert!(!deadline.is_recovery_update());
    let current = auto_save_deadline_fired(
        &mut runtime,
        deadline.session_generation(),
        deadline.generation(),
    );
    assert!(current.status.code.is_empty(), "{}", current.status.code);
    assert!(!current.stale_deadline);
    assert_eq!(
        current.document_generation,
        captured.document_generation + 1
    );
    assert!(
        write_document_file_in_batch(&batch, path_text.clone(), current.bytes.clone())
            .code
            .is_empty()
    );
    let saved = auto_save_write_finished(
        &mut runtime,
        current.session_generation,
        current.document_generation,
        current.history_state_id,
        path_text,
        current.content_digest,
        true,
    );
    let status: serde_json::Value =
        serde_json::from_str(&saved.json).map_err(std::io::Error::other)?;
    assert_eq!(status["dirty"], false);
    assert_eq!(status["recoveryId"], "");
    assert_eq!(std::fs::read(&path)?, current.bytes);
    assert!(!storage.list().map_err(std::io::Error::other)?.contains(&id));
    Ok(())
}

#[test]
fn ffi_glyph_frame_uses_binary_pixels_and_reports_invalid_geometry() {
    let mut runtime = new_blank_document_runtime();
    assert!(!insert_text_json(&mut runtime, "Caret".to_owned()).starts_with("error:"));
    let mut request = GlyphRasterRequest {
        page_index: 0,
        px_per_pt: 1.0,
        page_origin_device_x_px: 0.0,
        page_origin_device_y_px: 0.0,
        foreground_red: 32,
        foreground_green: 32,
        foreground_blue: 32,
        foreground_alpha: 255,
    };
    let frame = rasterize_page_glyphs(&mut runtime, &request);
    assert!(frame.status.code.is_empty());
    assert_eq!(frame.page_index, 0);
    assert_eq!(frame.document_generation, 1);
    assert!(frame.font_generation > 0);
    assert!(!frame.images.is_empty());
    assert!(!frame.placements.is_empty());
    assert!(
        frame.images.iter().all(|image| {
            image.pixels.len() == image.width as usize * image.height as usize * 4
        })
    );
    assert!(frame.placements.iter().all(|placement| {
        placement.image_index < frame.images.len() as u32
            && placement.x_pt.is_finite()
            && placement.baseline_y_pt.is_finite()
    }));

    request.px_per_pt = f64::NAN;
    let invalid = rasterize_page_glyphs(&mut runtime, &request);
    assert_eq!(invalid.status.code, "layout.glyphs.invalid_raster_geometry");
    assert!(invalid.images.is_empty());
    assert!(invalid.placements.is_empty());
}

#[test]
fn ffi_document_file_round_trip_preserves_edits_and_only_marks_written_revisions_saved()
-> std::io::Result<()> {
    let root = std::env::temp_dir().join(format!("caret-ffi-document-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let path = root.join("edited.cdoc");
    let path = path.to_string_lossy().into_owned();
    let batch = new_document_write_batch();

    let mut first_runtime = new_blank_document_runtime();
    assert!(
        layout_snapshot_json(&mut first_runtime)
            .status
            .code
            .is_empty()
    );
    assert!(!insert_text_json(&mut first_runtime, "Hello 世界".to_owned()).starts_with("error:"));
    let captured = document_save_snapshot(&mut first_runtime);
    assert!(captured.status.code.is_empty());
    assert_eq!(captured.document_generation, 1);
    assert!(!insert_text_json(&mut first_runtime, " later".to_owned()).starts_with("error:"));
    assert!(
        write_document_file_in_batch(&batch, path.clone(), captured.bytes.clone())
            .code
            .is_empty()
    );
    assert!(
        write_document_file_in_batch(&batch, path.clone(), b"invalid".to_vec())
            .code
            .starts_with("cdoc.invalid_json")
    );

    let mut reopened_runtime = new_blank_document_runtime();
    let opened = prepare_document_file(path.clone(), 1, 0, 0);
    assert!(opened.status.code.is_empty());
    assert!(opened.snapshot_json.contains("Hello 世界"));
    assert!(
        install_prepared_document(&mut reopened_runtime, opened.ticket)
            .code
            .is_empty()
    );
    assert_eq!(
        install_prepared_document(&mut reopened_runtime, opened.ticket).code,
        "document.open_ticket_expired"
    );
    let status = document_status_json(&mut reopened_runtime).json;
    assert!(status.contains("\"fileName\":\"edited.cdoc\""));
    assert!(status.contains("\"dirty\":false"));

    let mut stale_runtime = new_blank_document_runtime();
    let stale_open = prepare_document_file(path.clone(), 1, 0, 0);
    assert!(stale_open.status.code.is_empty());
    assert!(!insert_text_json(&mut stale_runtime, "new edit".to_owned()).starts_with("error:"));
    assert_eq!(
        install_prepared_document(&mut stale_runtime, stale_open.ticket).code,
        "document.open_stale_session"
    );

    let saved_status = mark_document_saved_json(
        &mut first_runtime,
        captured.session_generation,
        captured.document_generation,
        captured.history_state_id,
        path.clone(),
        captured.content_digest.clone(),
    );
    assert!(saved_status.status.code.is_empty());
    assert!(saved_status.json.contains("\"dirty\":true"));
    assert_eq!(
        mark_document_saved_json(
            &mut reopened_runtime,
            captured.session_generation,
            captured.document_generation,
            captured.history_state_id,
            path.clone(),
            captured.content_digest.clone(),
        )
        .status
        .code,
        "document.stale_save_completion"
    );
    let exhausted = prepare_document_file(path.clone(), u64::MAX, 0, 0);
    assert_eq!(
        exhausted.status.code,
        "document.session_generation_exhausted"
    );
    assert_eq!(exhausted.ticket, 0);

    let _ = std::fs::remove_dir_all(root);
    Ok(())
}

#[test]
fn ffi_binary_open_preserves_the_ticket_and_publishes_ordered_pages()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = std::env::temp_dir().join(format!(
        "caret-ffi-binary-open-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    std::fs::create_dir(&directory)?;
    let _cleanup = core::mem::DropGuard::new(directory.clone(), |path| {
        let _ = std::fs::remove_dir_all(path);
    });
    let path = directory.join("multipage.cdoc");
    let mut file: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../tests/fixtures/document/v1-minimal.cdoc"
    ))?;
    let template = file["document"]["body"][0].clone();
    const PARAGRAPH_COUNT: usize = 160;
    file["document"]["body"] = serde_json::Value::Array(
        (0..PARAGRAPH_COUNT)
            .map(|index| {
                let mut paragraph = template.clone();
                paragraph["id"] = format!("paragraph-{index}").into();
                paragraph
            })
            .collect(),
    );
    std::fs::write(&path, serde_json::to_vec(&file)?)?;
    let path = path.to_string_lossy().into_owned();

    let missing = prepare_document_file_frames(format!("{path}.missing"), 1, 0, 0);
    assert!(!missing.status.code.is_empty());
    assert_eq!(missing.ticket, 0);
    assert!(missing.pages.is_empty());
    let exhausted = prepare_document_file_frames(path.clone(), u64::MAX, 0, 0);
    assert_eq!(
        exhausted.status.code,
        "document.session_generation_exhausted"
    );

    let mut runtime = new_blank_document_runtime();
    let first = prepare_document_file_frames(path, 1, 0, 0);
    assert!(first.status.code.is_empty(), "{}", first.status.code);
    assert!(first.layout_pending);
    assert!(!first.metadata.is_empty());
    assert!(!first.pages.is_empty() && !first.paragraphs.is_empty());
    assert_eq!(document_session_generation(&runtime), 1);
    assert!(
        install_prepared_document(&mut runtime, first.ticket)
            .code
            .is_empty()
    );
    assert_eq!(document_session_generation(&runtime), 2);

    let deadline = Instant::now() + Duration::from_secs(20);
    let complete = loop {
        let frames = poll_document_layout_frames(&mut runtime);
        assert!(frames.status.code.is_empty(), "{}", frames.status.code);
        if !frames.metadata.is_empty() {
            break frames;
        }
        assert!(frames.layout_pending && Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(complete.ticket, 0);
    assert!(!complete.layout_pending);
    assert!(complete.pages.len() > first.pages.len());
    for (prefix, page) in first.pages.iter().zip(&complete.pages) {
        assert_eq!(prefix.data, page.data);
    }
    let full: serde_json::Value = serde_json::from_str(&layout_snapshot_json(&mut runtime).json)?;
    assert_eq!(
        full["paragraphs"].as_array().map(Vec::len),
        Some(PARAGRAPH_COUNT)
    );

    let idle = poll_document_layout_frames(&mut runtime);
    assert!(idle.status.code.is_empty());
    assert!(!idle.layout_pending);
    assert!(idle.metadata.is_empty());
    Ok(())
}

#[test]
fn ffi_recovery_ticket_cancel_stale_and_install_preserve_source_and_session_lifecycle()
-> Result<(), Box<dyn std::error::Error>> {
    let _configuration = RECOVERY_TEST_CONFIGURATION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = std::env::temp_dir().join(format!(
        "caret-ffi-recovery-ticket-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    std::fs::create_dir_all(&root)?;
    let _cleanup = core::mem::DropGuard::new(root.clone(), |path| {
        let _ = std::fs::remove_dir_all(path);
    });
    assert!(
        configure_document_recovery(root.to_string_lossy().into_owned())
            .code
            .is_empty()
    );
    let storage = caret_app::document_recovery::DocumentRecoveryStorage::new(root.join("recovery"));

    let mut source_runtime = new_blank_document_runtime();
    assert!(
        !insert_text_json(&mut source_runtime, "recovered body".to_owned()).starts_with("error:")
    );
    let source_snapshot = document_save_snapshot(&mut source_runtime);
    assert!(source_snapshot.status.code.is_empty());
    let source_id = storage.store(
        caret_app::document_recovery::RecoveryKind::LocalDocument,
        &root.join("original.cdoc"),
        Some(source_snapshot.content_digest.clone()),
        &source_snapshot.bytes,
    )?;

    let mut runtime = new_blank_document_runtime();
    assert!(!insert_text_json(&mut runtime, "active draft".to_owned()).starts_with("error:"));
    let initial_status =
        serde_json::from_str::<serde_json::Value>(&document_status_json(&mut runtime).json)?;
    assert_eq!(initial_status["dirty"], true);
    assert_eq!(initial_status["fileName"], "Untitled");
    let session_generation = document_session_generation(&runtime);
    let document_generation = document_save_snapshot(&mut runtime).document_generation;

    // 准备只产生 ticket 和候选 fork，不替换当前的 dirty 会话。
    let cancelled = prepare_recovery_document(
        source_id.clone(),
        session_generation,
        document_generation,
        0,
    );
    assert!(
        cancelled.status.code.is_empty(),
        "{}",
        cancelled.status.code
    );
    assert_eq!(document_session_generation(&runtime), session_generation);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&document_status_json(&mut runtime).json)?,
        initial_status
    );
    assert!(matches!(
        storage.load(&source_id),
        Err(caret_app::document_recovery::RecoveryError::Busy)
    ));
    let alternate_root = root.join("alternate-local-data");
    assert!(
        configure_document_recovery(alternate_root.to_string_lossy().into_owned())
            .code
            .is_empty()
    );
    cancel_prepared_document(cancelled.ticket);
    assert!(
        configure_document_recovery(root.to_string_lossy().into_owned())
            .code
            .is_empty()
    );
    assert_eq!(storage.list_entries()?.len(), 1);
    assert_eq!(storage.load(&source_id)?.1, source_snapshot.bytes);
    assert_eq!(
        document_save_snapshot(&mut runtime).document_generation,
        document_generation
    );

    // 准备后编辑会话使票据过期。失败只回滚候选条目，来源仍可再次恢复。
    let stale = prepare_recovery_document(
        source_id.clone(),
        session_generation,
        document_generation,
        0,
    );
    assert!(stale.status.code.is_empty(), "{}", stale.status.code);
    assert!(!insert_text_json(&mut runtime, " after prepare".to_owned()).starts_with("error:"));
    let edited = document_save_snapshot(&mut runtime);
    assert_eq!(
        install_prepared_document(&mut runtime, stale.ticket).code,
        "document.open_stale_session"
    );
    assert_eq!(storage.list_entries()?.len(), 1);
    assert_eq!(storage.load(&source_id)?.1, source_snapshot.bytes);
    let retained = document_save_snapshot(&mut runtime);
    assert_eq!(retained.session_generation, edited.session_generation);
    assert_eq!(retained.document_generation, edited.document_generation);
    assert_eq!(retained.bytes, edited.bytes);

    // 安装后删除来源，未命名的未保存会话接管候选条目租约。
    let session_generation = document_session_generation(&runtime);
    let document_generation = document_save_snapshot(&mut runtime).document_generation;
    let prepared = prepare_recovery_document(
        source_id.clone(),
        session_generation,
        document_generation,
        0,
    );
    assert!(prepared.status.code.is_empty(), "{}", prepared.status.code);
    assert!(!prepared.snapshot_json.is_empty());
    assert!(
        install_prepared_document(&mut runtime, prepared.ticket)
            .code
            .is_empty()
    );
    assert!(
        !storage
            .list_entries()?
            .iter()
            .any(|entry| entry.id == source_id)
    );
    assert!(matches!(
        storage.load(&source_id),
        Err(caret_app::document_recovery::RecoveryError::Io(error))
            if error.kind() == std::io::ErrorKind::NotFound
    ));

    let status =
        serde_json::from_str::<serde_json::Value>(&document_status_json(&mut runtime).json)?;
    assert_eq!(
        status["sessionGeneration"],
        (session_generation + 1).to_string()
    );
    assert_eq!(status["dirty"], true);
    assert_eq!(status["fileName"], "Untitled");
    assert_eq!(status["path"], "");
    let session_recovery_id = status["recoveryId"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or("installed recovery session must retain its recovery id")?;
    assert!(matches!(
        storage.load(session_recovery_id),
        Err(caret_app::document_recovery::RecoveryError::Busy)
    ));
    let layout = layout_snapshot_json(&mut runtime);
    assert!(layout.json.contains("recovered body"));
    assert!(!layout.json.contains("active draft"));
    Ok(())
}
