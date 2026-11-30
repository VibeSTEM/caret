//! Settings 聚合、磁盘兼容与失败原子性的行为测试。

use super::{
    DEFAULT_THEME_ID, SETTINGS_SCHEMA_VERSION, SettingsError, SettingsService, UserSettings,
};
use crate::settings::preferences::{MAX_RECENT_PROJECTS, MINIMUM_WINDOW_WIDTH, PreferencesError};
use core::mem::DropGuard;
use std::path::PathBuf;

fn service() -> SettingsService {
    SettingsService::builtin().unwrap_or_else(|error| panic!("{error}"))
}

fn absolute_path(name: &str) -> String {
    std::env::temp_dir()
        .join(name)
        .to_string_lossy()
        .into_owned()
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn settings_default_composes_theme_language_and_preferences() {
    let service = service();
    let current = service.current();
    assert_eq!(current.theme_id, DEFAULT_THEME_ID);
    assert_eq!(current.schema_version, SETTINGS_SCHEMA_VERSION);
    assert_eq!(current.language, "en");
    assert!(current.preferences.window_maximized);
    assert!(current.preferences.caret_blink_enabled);
    assert_eq!(current, UserSettings::default());
    assert_eq!(service.validate(current.clone()), Ok(current));
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn invalid_subservice_candidates_preserve_the_complete_settings_snapshot() {
    let mut service = service();
    let original = service.current();
    let mut invalid_preferences = original.preferences.clone();
    invalid_preferences.window_width = MINIMUM_WINDOW_WIDTH - 1;
    let invalid_candidates = [
        UserSettings {
            schema_version: 99,
            ..original.clone()
        },
        UserSettings {
            theme_id: "bad id".to_owned(),
            ..original.clone()
        },
        UserSettings {
            language: "fr".to_owned(),
            ..original.clone()
        },
        UserSettings {
            preferences: invalid_preferences,
            ..original.clone()
        },
    ];
    for candidate in invalid_candidates {
        assert!(service.commit(candidate).is_err());
        assert_eq!(service.current(), original);
    }
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn recent_projects_are_deduplicated_ordered_and_bounded() -> Result<(), PreferencesError> {
    let paths: Vec<_> = (0..MAX_RECENT_PROJECTS)
        .map(|index| absolute_path(&format!("{index}.cdoc")))
        .collect();
    let mut service_runtime = service();
    let mut candidate = service_runtime.current();
    candidate.preferences.recent_project_paths = paths.clone();
    service_runtime
        .commit(candidate)
        .map_err(|error| match error {
            SettingsError::InvalidPreferences(error) => error,
            _ => PreferencesError::InvalidRecentProjectPath("unexpected settings error".into()),
        })?;

    let promoted = service_runtime
        .candidate_recent_project(&absolute_path("new.cdoc"))
        .map_err(|error| match error {
            SettingsError::InvalidPreferences(error) => error,
            _ => PreferencesError::InvalidRecentProjectPath("unexpected settings error".into()),
        })?;
    assert_eq!(
        promoted.preferences.recent_project_paths.len(),
        MAX_RECENT_PROJECTS
    );
    assert_eq!(
        promoted.preferences.recent_project_paths[0],
        absolute_path("new.cdoc")
    );
    assert!(
        !promoted
            .preferences
            .recent_project_paths
            .contains(&paths[MAX_RECENT_PROJECTS - 1])
    );
    Ok(())
}

/// 临时目录的清理守卫。
type TempDirGuard = DropGuard<PathBuf, fn(PathBuf)>;

/// 创建测试临时目录；守卫在作用域结束时递归删除该目录。
fn temp_dir(label: &str) -> std::io::Result<(PathBuf, TempDirGuard)> {
    let base = std::fs::canonicalize(std::env::temp_dir()).unwrap_or_else(|_| std::env::temp_dir());
    let root = base.join(format!("caret-settings-{}-{label}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let guard: TempDirGuard = DropGuard::new(root.clone(), |root| {
        let _ = std::fs::remove_dir_all(root);
    });
    Ok((root, guard))
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn settings_file_round_trips_all_services() -> Result<(), Box<dyn std::error::Error>> {
    let (dir, _cleanup) = temp_dir("roundtrip")?;
    let path = dir.join("settings.json");
    let mut service_runtime = service();
    let mut candidate = service_runtime.current();
    candidate.language = "zh-Hans".to_owned();
    candidate.theme_id = "dark".to_owned();
    candidate.preferences.window_maximized = false;
    candidate.preferences.caret_blink_enabled = false;
    service_runtime.commit_and_save(candidate.clone(), &path)?;

    let mut loaded = service();
    loaded.load_file(&path)?;
    assert_eq!(loaded.current(), candidate);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
    assert!(saved.get("preferences").is_none());
    assert_eq!(saved["caretBlinkEnabled"], false);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn legacy_china_locale_loads_as_generic_simplified_chinese()
-> Result<(), Box<dyn std::error::Error>> {
    let (dir, _cleanup) = temp_dir("legacy-language")?;
    let path = dir.join("settings.json");
    std::fs::write(
        &path,
        br#"{"schemaVersion":1,"themeId":"light","language":"zh-CN","windowWidth":1280,"windowHeight":720,"windowMaximized":true,"caretBlinkEnabled":true,"autoSaveEnabled":false,"recentProjectPaths":[]}"#,
    )?;

    let mut loaded = service();
    loaded.load_file(&path)?;
    assert_eq!(loaded.current().language, "zh-Hans");
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn old_flat_settings_without_blink_flag_use_the_default() -> Result<(), Box<dyn std::error::Error>>
{
    let (dir, _cleanup) = temp_dir("legacy-caret-blink")?;
    let path = dir.join("settings.json");
    std::fs::write(
        &path,
        r#"{"schemaVersion":1,"themeId":"light","language":"en","windowWidth":1280,"windowHeight":720,"windowMaximized":true,"recentProjectPaths":[]}"#,
    )?;
    let mut service = service();
    service.load_file(&path)?;
    assert!(service.current().preferences.caret_blink_enabled);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn failed_persistence_does_not_publish_the_candidate() -> Result<(), Box<dyn std::error::Error>> {
    let (dir, _cleanup) = temp_dir("commit-failure")?;
    let mut service = service();
    let original = service.current();
    let mut candidate = original.clone();
    candidate.preferences.caret_blink_enabled = false;

    assert!(service.commit_and_save(candidate, &dir).is_err());
    assert_eq!(service.current(), original);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn unknown_fields_are_rejected_and_quarantined() -> Result<(), Box<dyn std::error::Error>> {
    let (dir, _cleanup) = temp_dir("unknown-field")?;
    let path = dir.join("settings.json");
    std::fs::write(
        &path,
        r#"{"schemaVersion":1,"themeId":"light","language":"en","windowWidth":1280,"windowHeight":720,"windowMaximized":true,"recentProjectPaths":[],"futureSetting":true}"#,
    )?;
    let mut service = service();
    let original = service.current();
    assert!(matches!(
        service.load_file(&path),
        Err(super::SettingsFileError::Isolated { .. })
    ));
    assert_eq!(service.current(), original);
    assert!(dir.join("settings.json.isolated").exists());
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn invalid_settings_isolation_keeps_existing_quarantines() -> Result<(), Box<dyn std::error::Error>>
{
    let (dir, _cleanup) = temp_dir("isolation-collision")?;
    let path = dir.join("settings.json");
    let existing = dir.join("settings.json.isolated");
    std::fs::write(&existing, b"previous invalid settings")?;
    std::fs::write(&path, b"new invalid settings")?;
    let mut service = service();
    let before = service.current();

    let Err(error) = service.load_file(&path) else {
        panic!("invalid file should not be accepted");
    };
    let super::SettingsFileError::Isolated { quarantined, .. } = &error else {
        panic!("invalid file should have been isolated: {error}");
    };
    assert_eq!(quarantined, &dir.join("settings.json.isolated-1"));
    assert_eq!(std::fs::read(existing)?, b"previous invalid settings");
    assert_eq!(std::fs::read(quarantined)?, b"new invalid settings");
    assert!(!path.exists());
    assert_eq!(service.current(), before);
    assert!(error.to_string().starts_with("settings.isolated:"));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn invalid_candidate_is_rejected_before_creating_a_settings_file()
-> Result<(), Box<dyn std::error::Error>> {
    let (dir, _cleanup) = temp_dir("invalid-candidate")?;
    let path = dir.join("settings.json");
    let mut service = service();
    let before = service.current();
    let candidate = UserSettings {
        schema_version: SETTINGS_SCHEMA_VERSION + 1,
        ..before.clone()
    };

    let Err(error) = service.commit_and_save(candidate, &path) else {
        panic!("invalid candidate should not be saved");
    };
    assert!(matches!(error, super::SettingsUpdateError::Validation(_)));
    assert!(
        error
            .to_string()
            .starts_with("settings.unsupported_version:")
    );
    assert_eq!(service.current(), before);
    assert!(!path.exists());
    Ok(())
}
