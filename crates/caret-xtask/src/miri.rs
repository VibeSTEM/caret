//! 固定 nightly 的纯 Rust UB 检查；与 native sanitizer 分开编排。

use std::collections::HashSet;
use std::error::Error;
use std::process::Command;

use crate::command::run;
use crate::paths::{repository_root, target_root};

/// Miri 只随 nightly 发布；固定日期，本次升级记录见任务 104。
/// 2026-09-22 是 1.100 开发周期内、已验证 `str::trim_prefix` 稳定且 `miri`
/// 组件可用的 nightly；相比旧日期只升级到满足 API 边界的最近版本。
const MIRI_NIGHTLY: &str = "nightly-2026-09-22";

fn miri_command(args: &[&str]) -> Result<Command, Box<dyn Error>> {
    let mut test = Command::new("cargo");
    test.arg(format!("+{MIRI_NIGHTLY}"))
        .args(["miri", "test", "--locked"])
        .args(args)
        .env("MIRIFLAGS", "-Zmiri-disable-isolation")
        .env("CARGO_TARGET_DIR", target_root().join("miri"))
        .current_dir(repository_root()?);
    Ok(test)
}

const APP_TEST_ARGS: &[&str] = &["-p", "caret-app", "--lib"];

/// PR 与 push CI 按需运行的快速 Miri 烟测集。
const SMOKE_TESTS: &[&str] = &[
    "autosave::tests::revision_epoch_rollover_accepts_zero_and_rejects_old_session_callbacks",
    "document_recovery::tests::recovery_operation_lock_rejects_concurrent_load_update_and_remove",
    "document_session::tests::save_completion_from_a_future_revision_epoch_is_rejected",
    "document_storage::tests::open_failures_distinguish_file_access_from_invalid_document_contents",
    "document_view::open_layout::tests::binary_layout_frame_uses_the_expected_cbor_data_types",
    "settings::tests::settings_default_composes_theme_language_and_preferences",
];

/// Nightly 单作业运行的定向 Miri 用例集，覆盖 `caret-app` 全部 10 个核心模块。
const NIGHTLY_TESTS: &[&str] = &[
    "autosave::tests::revision_epoch_rollover_accepts_zero_and_rejects_old_session_callbacks",
    "document_lifecycle::tests::autosave_wins_when_both_deadlines_match",
    "document_recovery::tests::recovery_operation_lock_rejects_concurrent_load_update_and_remove",
    "document_session::tests::document_session_can_be_moved_between_worker_and_gui_threads",
    "document_session::tests::save_completion_from_a_future_revision_epoch_is_rejected",
    "document_storage::tests::open_failures_distinguish_file_access_from_invalid_document_contents",
    "document_view::open_layout::tests::binary_layout_frame_uses_the_expected_cbor_data_types",
    "document_view::open_layout::tests::stale_revision_debounce_tracks_document_and_font_generations",
    "path::tests::dangling_symlinks_are_not_treated_as_new_write_targets",
    "runtime::tests::closed_context_and_cancelled_scope_cannot_resolve_resources",
    "settings::tests::settings_default_composes_theme_language_and_preferences",
    "storage::atomic_file::tests::failed_replacement_preserves_target_directory_and_removes_temporary_file",
];

#[derive(Debug, PartialEq, Eq)]
enum AppSelection {
    /// 定向代表性套件（默认，用于 Nightly 单作业与日常手动检查）。
    Targeted,
    /// PR 按需快速烟测。
    Smoke,
    /// 手动运行全部 `caret-app --lib` 用例。
    All,
}

fn verify_listed_tests(
    listing: &str,
    selected: &[&'static str],
    label: &str,
) -> Result<Vec<&'static str>, Box<dyn Error>> {
    let listed: HashSet<_> = listing
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .collect();
    for &name in selected {
        if !listed.contains(name) {
            return Err(format!("Miri {label} 缺少测试：{name}").into());
        }
    }
    Ok(selected.to_vec())
}

fn test_app(selection: &AppSelection) -> Result<(), Box<dyn Error>> {
    if *selection == AppSelection::All {
        return run("Miri caret-app 全部库测试", miri_command(APP_TEST_ARGS)?);
    }
    let listing = app_test_listing()?;
    let (label, names) = match selection {
        AppSelection::Smoke => (
            "快速检查",
            verify_listed_tests(&listing, SMOKE_TESTS, "快速检查")?,
        ),
        AppSelection::Targeted => (
            "定向检查",
            verify_listed_tests(&listing, NIGHTLY_TESTS, "定向检查")?,
        ),
        AppSelection::All => unreachable!("全量路径已提前返回"),
    };
    let mut arguments = APP_TEST_ARGS.to_vec();
    arguments.push("--");
    arguments.push("--exact");
    arguments.extend(names);
    run(
        &format!("Miri caret-app {label}"),
        miri_command(&arguments)?,
    )
}

fn app_test_listing() -> Result<String, Box<dyn Error>> {
    let mut args = APP_TEST_ARGS.to_vec();
    args.extend(["--", "--list"]);
    let output = miri_command(&args)?.output()?;
    if !output.status.success() {
        return Err(format!(
            "Miri 测试列表读取失败：{}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn parse_selection(arguments: &[String]) -> Result<AppSelection, Box<dyn Error>> {
    match arguments {
        [] => Ok(AppSelection::Targeted),
        [flag] if flag == "--smoke" => Ok(AppSelection::Smoke),
        [flag] if flag == "--all" => Ok(AppSelection::All),
        _ => Err("ub-check 仅接受无参数（定向套件）、--smoke 或 --all".into()),
    }
}

/// 只解释执行纯 Rust 的应用服务和内置字体测试，不构建 Qt、CXX 或启动进程。
/// 路径和设置测试需要真实临时目录，因此关闭宿主文件操作隔离。
pub(super) fn miri(arguments: Vec<String>) -> Result<(), Box<dyn Error>> {
    let selection = parse_selection(&arguments)?;
    let already_installed = Command::new("rustup")
        .args(["run", MIRI_NIGHTLY, "cargo", "miri", "--version"])
        .output()
        .is_ok_and(|output| output.status.success());
    if !already_installed {
        let mut install = Command::new("rustup");
        install.args(["toolchain", "install", MIRI_NIGHTLY]).args([
            "--profile",
            "minimal",
            "--component",
            "miri",
            "--no-self-update",
        ]);
        run("安装 Miri 工具链", install)?;
    }
    test_app(&selection)?;
    run(
        "Miri 内置字体目录",
        miri_command(&[
            "-p",
            "caret-layout",
            "--lib",
            "--",
            "miri_font_catalog_contains_only_the_embedded_families",
        ])?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::paths::repository_root;
    use std::error::Error;
    use std::path::Path;

    const MAX_CARET_APP_MIRI_IGNORES: usize = 7;

    #[test]
    fn miri_selection_parses_supported_modes_and_rejects_unknown_flags()
    -> Result<(), Box<dyn Error>> {
        assert_eq!(super::parse_selection(&[])?, super::AppSelection::Targeted);
        assert_eq!(
            super::parse_selection(&["--smoke".to_owned()])?,
            super::AppSelection::Smoke
        );
        assert_eq!(
            super::parse_selection(&["--all".to_owned()])?,
            super::AppSelection::All
        );
        assert!(super::parse_selection(&["--shard".to_owned(), "1/12".to_owned()]).is_err());
        assert!(
            super::parse_selection(&["--update-weights".to_owned(), "dir".to_owned()]).is_err()
        );
        Ok(())
    }

    #[test]
    fn miri_smoke_and_nightly_suites_require_every_named_test() -> Result<(), Box<dyn Error>> {
        for (label, suite) in [
            ("快速检查", super::SMOKE_TESTS),
            ("定向检查", super::NIGHTLY_TESTS),
        ] {
            let listing = suite
                .iter()
                .map(|name| format!("{name}: test\n"))
                .collect::<String>();
            assert_eq!(super::verify_listed_tests(&listing, suite, label)?, suite);
            let missing = suite[1..]
                .iter()
                .map(|name| format!("{name}: test\n"))
                .collect::<String>();
            assert!(super::verify_listed_tests(&missing, suite, label).is_err());
        }
        Ok(())
    }

    /// 跳过 Rust 注释与字符串字面量，统计真实 `#[cfg_attr(miri, ignore ...)]` 属性数量，
    /// 避免注释或测试样例串干扰基线防线。
    fn count_miri_ignore_attributes(source: &str) -> usize {
        let bytes = source.as_bytes();
        let mut index = 0usize;
        let mut stripped = String::with_capacity(source.len());
        let mut block_comment_depth = 0usize;
        while index < bytes.len() {
            if block_comment_depth > 0 {
                if bytes[index] == b'/' && index + 1 < bytes.len() && bytes[index + 1] == b'*' {
                    block_comment_depth += 1;
                    index += 2;
                } else if bytes[index] == b'*'
                    && index + 1 < bytes.len()
                    && bytes[index + 1] == b'/'
                {
                    block_comment_depth -= 1;
                    index += 2;
                } else {
                    index += 1;
                }
                continue;
            }
            if bytes[index] == b'/' && index + 1 < bytes.len() && bytes[index + 1] == b'/' {
                index += 2;
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
                continue;
            }
            if bytes[index] == b'/' && index + 1 < bytes.len() && bytes[index + 1] == b'*' {
                block_comment_depth = 1;
                index += 2;
                continue;
            }
            if bytes[index] == b'"' {
                index += 1;
                while index < bytes.len() {
                    if bytes[index] == b'\\' {
                        index += 2;
                    } else if bytes[index] == b'"' {
                        index += 1;
                        break;
                    } else {
                        index += 1;
                    }
                }
                stripped.push_str("\"\"");
                continue;
            }
            if bytes[index] == b'r' {
                let mut probe = index + 1;
                let mut hashes = 0usize;
                while probe < bytes.len() && bytes[probe] == b'#' {
                    hashes += 1;
                    probe += 1;
                }
                if probe < bytes.len() && bytes[probe] == b'"' {
                    index = probe + 1;
                    while index < bytes.len() {
                        if bytes[index] == b'"' {
                            let mut closing = index + 1;
                            let mut matched = 0usize;
                            while matched < hashes
                                && closing < bytes.len()
                                && bytes[closing] == b'#'
                            {
                                matched += 1;
                                closing += 1;
                            }
                            if matched == hashes {
                                index = closing;
                                break;
                            }
                        }
                        index += 1;
                    }
                    stripped.push_str("\"\"");
                    continue;
                }
            }
            let ch = source[index..].chars().next().unwrap_or('\0');
            stripped.push(ch);
            index += ch.len_utf8();
        }
        let compact: String = stripped.chars().filter(|ch| !ch.is_whitespace()).collect();
        compact.matches("#[cfg_attr(miri,ignore").count()
    }

    fn collect_rs_files(
        directory: &Path,
        out: &mut Vec<std::path::PathBuf>,
    ) -> Result<(), Box<dyn Error>> {
        for entry in std::fs::read_dir(directory)? {
            let path = entry?.path();
            if path.is_dir() {
                collect_rs_files(&path, out)?;
            } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
                out.push(path);
            }
        }
        Ok(())
    }

    #[test]
    fn miri_ignore_counter_handles_multiline_attributes_and_ignores_comments() {
        let sample = r##"
// #[cfg_attr(miri, ignore = "注释不计数")]
/* #[cfg_attr(miri, ignore)] */
const TEXT: &str = "#[cfg_attr(miri, ignore)]";
#[cfg_attr(miri, ignore = "单行")]
#[cfg_attr(
    miri,
    ignore = "跨行"
)]
"##;
        assert_eq!(count_miri_ignore_attributes(sample), 2);
    }

    #[test]
    fn caret_app_miri_ignores_stay_at_or_below_audited_ratchet_baseline()
    -> Result<(), Box<dyn Error>> {
        let app_src = repository_root()?.join("crates/caret-app/src");
        let mut files = Vec::new();
        collect_rs_files(&app_src, &mut files)?;
        let mut total_ignores = 0usize;
        for file in files {
            let content = std::fs::read_to_string(&file)?;
            total_ignores += count_miri_ignore_attributes(&content);
        }
        assert!(
            total_ignores <= MAX_CARET_APP_MIRI_IGNORES,
            "caret-app Miri ignore 数量回涨：{total_ignores} > {MAX_CARET_APP_MIRI_IGNORES}"
        );
        Ok(())
    }
}
