//! Settings 运行时句柄、偏好快照与设置意图的边界转换。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use crate::document::{json_result, status_error, status_ok};
use crate::generated::bridge;

/// Settings 组合服务及其宿主注入的持久化路径。
pub struct SettingsRuntime {
    pub(crate) runtime: caret_app::settings::SettingsRuntime,
}

/// 内置主题目录的 JSON 载荷与失败诊断使用独立字段。
pub(crate) fn builtin_theme_catalog() -> bridge::ThemeCatalogResult {
    theme_catalog_result(caret_app::settings::theme::builtin_theme_catalog())
}

fn theme_catalog_result(
    result: Result<String, caret_app::settings::theme::ThemeError>,
) -> bridge::ThemeCatalogResult {
    match result {
        Ok(json) => bridge::ThemeCatalogResult {
            json,
            error_code: String::new(),
            error_message: String::new(),
        },
        Err(error) => bridge::ThemeCatalogResult {
            json: String::new(),
            error_code: error.code.to_owned(),
            error_message: error.detail,
        },
    }
}

#[cfg(test)]
#[test]
fn theme_catalog_failure_preserves_the_code_and_leaves_the_json_empty() {
    let result = theme_catalog_result(Err(caret_app::settings::theme::ThemeError {
        code: "theme.invalid_definition",
        detail: "invalid theme token".to_owned(),
    }));
    assert_eq!(result.error_code, "theme.invalid_definition");
    assert_eq!(result.error_message, "invalid theme token");
    assert!(result.json.is_empty());
}

pub(crate) fn new_settings_runtime(settings_path: String) -> Box<SettingsRuntime> {
    Box::new(SettingsRuntime {
        runtime: caret_app::settings::SettingsRuntime::open(std::path::PathBuf::from(
            settings_path,
        )),
    })
}

pub(crate) fn settings_snapshot(runtime: &mut SettingsRuntime) -> bridge::SettingsSnapshot {
    match runtime.runtime.snapshot() {
        Ok(snapshot) => bridge::SettingsSnapshot {
            caret_blink_enabled: snapshot.preferences.caret_blink_enabled,
            command_suggestions_enabled: snapshot.preferences.command_suggestions_enabled,
            auto_save_enabled: snapshot.preferences.auto_save_enabled,
            layout_threads: snapshot.preferences.layout_threads.unwrap_or(0),
            window_width: snapshot.preferences.window_width,
            window_height: snapshot.preferences.window_height,
            theme_id: snapshot.theme_id,
            language: snapshot.language,
            status: status_ok(),
            warning: runtime
                .runtime
                .persistence_warning()
                .unwrap_or_default()
                .to_owned(),
        },
        Err(error) => bridge::SettingsSnapshot {
            caret_blink_enabled: true,
            command_suggestions_enabled: true,
            auto_save_enabled: false,
            layout_threads: 0,
            window_width: 0,
            window_height: 0,
            theme_id: String::new(),
            language: String::new(),
            status: status_error(format!("settings.initialize: {error}")),
            warning: String::new(),
        },
    }
}

pub(crate) fn settings_theme_catalog(runtime: &mut SettingsRuntime) -> bridge::ThemeCatalogResult {
    theme_catalog_result(runtime.runtime.theme_catalog_json())
}

pub(crate) fn settings_language_catalog(runtime: &mut SettingsRuntime) -> bridge::JsonResult {
    json_result(runtime.runtime.language_catalog_json())
}

pub(crate) fn settings_constraints() -> bridge::SettingsConstraints {
    bridge::SettingsConstraints {
        layout_cpu_profile: caret_app::settings::preferences::layout_cpu_profile().to_owned(),
        auto_layout_threads: caret_app::settings::preferences::auto_layout_threads(),
        max_layout_threads: caret_app::settings::preferences::max_layout_threads(),
        minimum_window_width: caret_app::settings::preferences::MINIMUM_WINDOW_WIDTH,
        minimum_window_height: caret_app::settings::preferences::MINIMUM_WINDOW_HEIGHT,
    }
}

pub(crate) fn settings_load_warning(runtime: &mut SettingsRuntime) -> String {
    runtime
        .runtime
        .load_warning()
        .unwrap_or_default()
        .to_owned()
}

pub(crate) fn set_caret_blink_enabled(
    runtime: &mut SettingsRuntime,
    enabled: bool,
) -> bridge::SettingsSnapshot {
    if let Err(error) = runtime.runtime.set_caret_blink_enabled(enabled) {
        let mut snapshot = settings_snapshot(runtime);
        snapshot.status = status_error(error);
        return snapshot;
    }
    settings_snapshot(runtime)
}

pub(crate) fn set_auto_save_enabled(
    runtime: &mut SettingsRuntime,
    enabled: bool,
) -> bridge::SettingsSnapshot {
    if let Err(error) = runtime.runtime.set_auto_save_enabled(enabled) {
        let mut snapshot = settings_snapshot(runtime);
        snapshot.status = status_error(error);
        return snapshot;
    }
    settings_snapshot(runtime)
}

pub(crate) fn set_ui_selection(
    runtime: &mut SettingsRuntime,
    theme_id: String,
    language: String,
    caret_blink_enabled: bool,
    command_suggestions_enabled: bool,
    layout_threads: u32,
) -> bridge::SettingsSnapshot {
    if let Err(error) = runtime.runtime.set_ui_selection(
        &theme_id,
        &language,
        caret_blink_enabled,
        command_suggestions_enabled,
        (layout_threads != 0).then_some(layout_threads),
    ) {
        let mut snapshot = settings_snapshot(runtime);
        snapshot.status = status_error(error);
        return snapshot;
    }
    settings_snapshot(runtime)
}
