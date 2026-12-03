//! 固定 nightly 的纯 Rust UB 检查；与 native sanitizer 分开编排。

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::process::Command;

use crate::command::run;
use crate::paths::{repository_root, target_root};

mod report;
use report::ShardReport;

/// Miri 只随 nightly 发布；固定日期，本次升级记录见任务 104。
/// 2026-09-22 是 1.100 开发周期内、已验证 `str::trim_prefix` 稳定且 `miri`
/// 组件可用的 nightly；相比旧日期只升级到满足 API 边界的最近版本。
const MIRI_NIGHTLY: &str = "nightly-2026-09-22";
// 新测试缺少完整成功样本时暂按既有其余用例的 26 秒均值分配。
const DEFAULT_MIRI_SECONDS: u32 = 26;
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
const SMOKE_TESTS: &[&str] = &[
    "autosave::tests::revision_epoch_rollover_accepts_zero_and_rejects_old_session_callbacks",
    "document_recovery::tests::recovery_operation_lock_rejects_concurrent_load_update_and_remove",
    "document_session::tests::save_completion_from_a_future_revision_epoch_is_rejected",
    "document_storage::tests::open_failures_distinguish_file_access_from_invalid_document_contents",
    "document_view::open_layout::tests::binary_layout_frame_uses_the_expected_cbor_data_types",
    "settings::tests::settings_default_composes_theme_language_and_preferences",
];

enum AppSelection {
    All,
    Smoke,
    Shard {
        index: usize,
        count: usize,
        report: Option<ShardReport>,
    },
    UpdateWeights(String),
}

fn measured_weights() -> Result<HashMap<&'static str, u32>, Box<dyn Error>> {
    include_str!("miri_test_weights.tsv")
        .lines()
        .skip(1)
        .map(|line| {
            let (seconds, test) = line.split_once('\t').ok_or("Miri 耗时表缺列")?;
            Ok((test, seconds.parse()?))
        })
        .collect()
}

fn app_test_weight(name: &str, weights: &HashMap<&'static str, u32>) -> u32 {
    weights.get(name).copied().unwrap_or(DEFAULT_MIRI_SECONDS)
}

fn app_shard(listing: &str, index: usize, count: usize) -> Result<Vec<&str>, Box<dyn Error>> {
    let weights = measured_weights()?;
    let mut tests: Vec<_> = listing
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .map(|name| (name, app_test_weight(name, &weights)))
        .collect();
    tests.sort_unstable_by_key(|&(name, seconds)| (std::cmp::Reverse(seconds), name));
    let mut durations = vec![0; count.min(tests.len())];
    let mut selected = Vec::new();
    for (name, seconds) in tests {
        let Some((shard, elapsed)) = durations
            .iter_mut()
            .enumerate()
            .min_by_key(|(_, elapsed)| **elapsed)
        else {
            return Err("Miri 分片数必须大于零".into());
        };
        *elapsed += seconds;
        if shard + 1 == index {
            selected.push(name);
        }
    }
    Ok(selected)
}

fn smoke_tests(listing: &str) -> Result<Vec<&'static str>, Box<dyn Error>> {
    let listed: std::collections::HashSet<_> = listing
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .collect();
    for &name in SMOKE_TESTS {
        if !listed.contains(name) {
            return Err(format!("Miri 快速检查缺少测试：{name}").into());
        }
    }
    Ok(SMOKE_TESTS.to_vec())
}

fn test_app(selection: &AppSelection) -> Result<Option<String>, Box<dyn Error>> {
    if matches!(selection, AppSelection::All) {
        run("Miri caret-app", miri_command(APP_TEST_ARGS)?)?;
        return Ok(None);
    }
    let listing = app_test_listing()?;
    let names = match selection {
        AppSelection::Smoke => smoke_tests(&listing)?,
        AppSelection::Shard { index, count, .. } => app_shard(&listing, *index, *count)?,
        AppSelection::All | AppSelection::UpdateWeights(_) => unreachable!("非应用测试选择"),
    };
    if names.is_empty() {
        return Err("Miri 选择范围内没有测试".into());
    }
    if matches!(selection, AppSelection::Shard { .. }) {
        let weights = measured_weights()?;
        let unmeasured: Vec<_> = names
            .iter()
            .filter(|name| !weights.contains_key(**name))
            .copied()
            .collect();
        if !unmeasured.is_empty() {
            eprintln!(
                "Miri shard uses explicit {DEFAULT_MIRI_SECONDS}s fallback for unmeasured tests: {}",
                unmeasured.join(", ")
            );
        }
    }
    let ignored_names = if matches!(
        selection,
        AppSelection::Shard {
            report: Some(_),
            ..
        }
    ) {
        report::app_ignored_test_names()?
    } else {
        HashSet::new()
    };
    let mut arguments = APP_TEST_ARGS.to_vec();
    arguments.extend(["--", "--exact"]);
    arguments.extend(names.iter().copied());
    if let AppSelection::Shard {
        index,
        count,
        report: Some(report),
    } = selection
    {
        report::run_shard_with_report(
            miri_command(&arguments)?,
            report,
            *index,
            *count,
            &names,
            &ignored_names,
        )
        .map(Some)
    } else {
        run("Miri caret-app 选定测试", miri_command(&arguments)?)?;
        Ok(None)
    }
}

pub(super) fn app_test_listing() -> Result<String, Box<dyn Error>> {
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
        [] => Ok(AppSelection::All),
        [flag] if flag == "--smoke" => Ok(AppSelection::Smoke),
        [flag, directory] if flag == "--update-weights" && !directory.is_empty() => {
            Ok(AppSelection::UpdateWeights(directory.clone()))
        }
        [flag, selection] if flag == "--shard" => {
            let (index, count) = selection
                .split_once('/')
                .ok_or("Miri 分片格式应为 --shard 序号/总数")?;
            let (index, count): (usize, usize) = (index.parse()?, count.parse()?);
            if index == 0 || index > count {
                return Err("Miri 分片序号必须在 1 到总数之间".into());
            }
            Ok(AppSelection::Shard {
                index,
                count,
                report: None,
            })
        }
        [flag, selection, report_flag, path, set_flag, run_id]
            if flag == "--shard" && report_flag == "--report" && set_flag == "--report-set" =>
        {
            let (index, count) = selection
                .split_once('/')
                .ok_or("Miri 分片格式应为 --shard 序号/总数")?;
            let (index, count): (usize, usize) = (index.parse()?, count.parse()?);
            if index == 0 || index > count || count == 0 {
                return Err("Miri 分片序号必须在 1 到总数之间".into());
            }
            if path.is_empty()
                || run_id.is_empty()
                || run_id.chars().any(|ch| ch == '\n' || ch == '\t')
            {
                return Err("Miri report 路径和 report-set 必须非空且 report-set 为单行".into());
            }
            Ok(AppSelection::Shard {
                index,
                count,
                report: Some(ShardReport {
                    path: path.clone(),
                    run_id: run_id.clone(),
                }),
            })
        }
        _ => Err("ub-check 仅接受 --smoke、--shard 序号/总数 或 --update-weights 目录".into()),
    }
}

/// 只解释执行纯 Rust 的应用服务和 DSL 测试，不构建 Qt、CXX 或启动进程。
/// 路径和设置测试需要真实临时目录，因此关闭宿主文件操作隔离。
pub(super) fn miri(arguments: Vec<String>) -> Result<(), Box<dyn Error>> {
    let selection = parse_selection(&arguments)?;
    report::remove_stale_report(&selection)?;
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
    if let AppSelection::UpdateWeights(directory) = &selection {
        return report::update_weights(directory);
    }
    let report_contents = test_app(&selection)?;
    if matches!(selection, AppSelection::Shard { index, .. } if index != 1) {
        if let (
            AppSelection::Shard {
                report: Some(report),
                ..
            },
            Some(contents),
        ) = (&selection, report_contents.as_deref())
        {
            report::publish_shard_report(&report.path, contents)?;
        }
        return Ok(());
    }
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
    // 保留诊断、文档格式化、TS 输出和 parser 前置限额等纯 Rust DSL 测试。
    for test in [
        "diagnostic::tests::",
        "format::tests::",
        "ts::tests::",
        "artifact::tests::aggregate_input_bytes_are_bounded_before_parsing",
    ] {
        run(
            "Miri caret-dsl-core",
            miri_command(&["-p", "caret-dsl-core", "--lib", "--", test])?,
        )?;
    }
    if let (
        AppSelection::Shard {
            report: Some(report),
            ..
        },
        Some(contents),
    ) = (&selection, report_contents.as_deref())
    {
        report::publish_shard_report(&report.path, contents)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::paths::repository_root;
    use std::collections::HashMap;
    use std::error::Error;
    use std::path::Path;

    const MAX_CARET_APP_MIRI_IGNORES: usize = 7;

    #[test]
    fn unmeasured_tests_use_the_documented_fallback() {
        assert_eq!(
            super::app_test_weight("new_test", &HashMap::new()),
            super::DEFAULT_MIRI_SECONDS
        );
    }

    #[test]
    fn miri_shards_cover_each_test_once_and_reject_invalid_selection() -> Result<(), Box<dyn Error>>
    {
        let weights = super::measured_weights()?;
        let (&heaviest, _) = weights
            .iter()
            .max_by_key(|(_, seconds)| *seconds)
            .ok_or("Miri 耗时表为空")?;
        let listing = format!("z: test\n{heaviest}: test\nb: test\na: test\nd: benchmark");
        assert_eq!(super::app_shard(&listing, 1, 2)?, [heaviest]);
        assert_eq!(super::app_shard(&listing, 2, 2)?, ["a", "b", "z"]);
        let mut expected: Vec<_> = [heaviest, "a", "b", "z"].into();
        expected.sort_unstable();
        for count in 1..=5 {
            let mut names = Vec::new();
            for index in 1..=count {
                names.extend(super::app_shard(&listing, index, count)?);
            }
            names.sort_unstable();
            assert_eq!(names, expected);
        }
        assert!(super::parse_selection(&["--shard".to_owned(), "0/2".to_owned()]).is_err());
        assert!(super::parse_selection(&["--shard".to_owned(), "3/2".to_owned()]).is_err());
        assert!(
            super::parse_selection(&[
                "--shard".to_owned(),
                "1/12".to_owned(),
                "--report".to_owned(),
                "target/miri-reports/shard-1.tsv".to_owned(),
                "--report-set".to_owned(),
                "run-1".to_owned(),
            ])
            .is_ok()
        );
        assert!(
            super::parse_selection(&[
                "--shard".to_owned(),
                "1/12".to_owned(),
                "--report".to_owned(),
                "target/miri-reports/shard-1.tsv".to_owned(),
            ])
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn miri_smoke_requires_every_named_test() -> Result<(), Box<dyn Error>> {
        let mut listing = String::new();
        for &test in super::SMOKE_TESTS {
            assert!(super::smoke_tests(&listing).is_err());
            listing.push_str(test);
            listing.push_str(": test\n");
        }
        assert_eq!(super::smoke_tests(&listing)?, super::SMOKE_TESTS);
        Ok(())
    }

    /// 跳过 Rust 注释与字符串字面量，统计真实 `#[cfg_attr(miri, ignore ...)]` 属性数量，
    /// 避免被 rustfmt 多行换行漏计或被注释文本误计。
    fn count_miri_ignore_attributes(source: &str) -> usize {
        let bytes = source.as_bytes();
        let mut index = 0;
        let mut count = 0;
        while index < bytes.len() {
            if bytes[index..].starts_with(b"//") {
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
                continue;
            }
            if bytes[index..].starts_with(b"/*") {
                index += 2;
                let mut depth = 1usize;
                while index + 1 < bytes.len() && depth > 0 {
                    if bytes[index..].starts_with(b"/*") {
                        depth += 1;
                        index += 2;
                    } else if bytes[index..].starts_with(b"*/") {
                        depth -= 1;
                        index += 2;
                    } else {
                        index += 1;
                    }
                }
                continue;
            }
            if let Some(after) = skip_string_literal(bytes, index) {
                index = after;
                continue;
            }
            if bytes[index] == b'#' {
                let attr_start = if bytes.get(index + 1) == Some(&b'[') {
                    Some(index + 2)
                } else if bytes.get(index + 1) == Some(&b'!') && bytes.get(index + 2) == Some(&b'[')
                {
                    Some(index + 3)
                } else {
                    None
                };
                if let Some(mut cursor) = attr_start {
                    let mut bracket_depth = 1usize;
                    let mut prefix = String::new();
                    while cursor < bytes.len() && bracket_depth > 0 {
                        if let Some(after) = skip_string_literal(bytes, cursor) {
                            cursor = after;
                            continue;
                        }
                        match bytes[cursor] {
                            b'[' => bracket_depth += 1,
                            b']' => bracket_depth -= 1,
                            ch if bracket_depth == 1
                                && !ch.is_ascii_whitespace()
                                && prefix.len() < 32 =>
                            {
                                prefix.push(ch as char);
                            }
                            _ => {}
                        }
                        cursor += 1;
                    }
                    if prefix.starts_with("cfg_attr(miri,ignore") {
                        count += 1;
                    }
                    index = cursor;
                    continue;
                }
            }
            index += 1;
        }
        count
    }

    fn skip_string_literal(bytes: &[u8], start: usize) -> Option<usize> {
        if bytes[start] == b'"' {
            let mut cursor = start + 1;
            while cursor < bytes.len() {
                if bytes[cursor] == b'\\' {
                    cursor = (cursor + 2).min(bytes.len());
                } else if bytes[cursor] == b'"' {
                    return Some(cursor + 1);
                } else {
                    cursor += 1;
                }
            }
            return Some(bytes.len());
        }
        if bytes[start] == b'r' {
            let mut hashes = 0usize;
            let mut cursor = start + 1;
            while cursor < bytes.len() && bytes[cursor] == b'#' {
                hashes += 1;
                cursor += 1;
            }
            if hashes > 0 && bytes.get(cursor) == Some(&b'"') {
                cursor += 1;
                while cursor < bytes.len() {
                    if bytes[cursor] == b'"'
                        && bytes[cursor + 1..].len() >= hashes
                        && bytes[cursor + 1..cursor + 1 + hashes]
                            .iter()
                            .all(|&b| b == b'#')
                    {
                        return Some(cursor + 1 + hashes);
                    }
                    cursor += 1;
                }
                return Some(bytes.len());
            }
        }
        None
    }

    fn collect_rs_files(dir: &Path, files: &mut Vec<std::path::PathBuf>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                collect_rs_files(&path, files)?;
            } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
                files.push(path);
            }
        }
        Ok(())
    }

    #[test]
    fn miri_ignore_counter_handles_multiline_attributes_and_ignores_comments() {
        let sample = r###"
// #[cfg_attr(miri, ignore = "注释不计数")]
/* #[cfg_attr(miri, ignore)] */
const TEXT: &str = "#[cfg_attr(miri, ignore)]";
#[cfg_attr(miri, ignore = "单行")]
fn one() {}
#[cfg_attr(
    miri,
    ignore = "被 rustfmt 折行的多行属性也必须计入 [brackets]"
)]
fn two() {}
"###;
        assert_eq!(count_miri_ignore_attributes(sample), 2);
    }

    #[test]
    fn caret_app_miri_ignores_stay_at_or_below_audited_ratchet_baseline()
    -> Result<(), Box<dyn Error>> {
        let app_src = repository_root()?.join("crates/caret-app/src");
        let mut files = Vec::new();
        collect_rs_files(&app_src, &mut files)?;
        files.sort();

        let mut total_ignores = 0usize;
        for file in files {
            let content = std::fs::read_to_string(&file)?;
            let count = count_miri_ignore_attributes(&content);
            total_ignores += count;
            if file.ends_with("settings/tests.rs") || file.ends_with("settings/runtime.rs") {
                assert_eq!(
                    count,
                    0,
                    "{} 已有 ThemeService Miri 替身，不得继续忽略",
                    file.display()
                );
            }
            if file.ends_with("settings/language.rs") {
                assert_eq!(
                    count,
                    1,
                    "{} 应仅保留 1 处直接 parser Miri ignore",
                    file.display()
                );
            }
            if file.ends_with("settings/theme/tests.rs") {
                assert_eq!(
                    count,
                    5,
                    "{} 仅应忽略直接调用测试专用 parser 的 5 个 Miri 用例",
                    file.display()
                );
            }
            if file.ends_with("document_lifecycle/tests.rs") {
                assert!(
                    !content.contains("pest/stacker"),
                    "{} 实为系统字体 FFI 阻塞，不得标注 pest/stacker",
                    file.display()
                );
            }
        }
        assert!(
            total_ignores <= MAX_CARET_APP_MIRI_IGNORES,
            "caret-app Miri ignore 数量回涨：{total_ignores} > {MAX_CARET_APP_MIRI_IGNORES}"
        );
        Ok(())
    }
}
