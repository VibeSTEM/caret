//! 固定 nightly 的纯 Rust UB 检查；与 native sanitizer 分开编排。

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

fn app_shard(listing: &str, index: usize, count: usize) -> Vec<&str> {
    let mut names: Vec<_> = listing
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .collect();
    names.sort_unstable();
    names.into_iter().skip(index - 1).step_by(count).collect()
}

fn test_app(shard: Option<(usize, usize)>) -> Result<(), Box<dyn Error>> {
    let Some((index, count)) = shard else {
        return run("Miri caret-app", miri_command(APP_TEST_ARGS)?);
    };
    let mut list_args = APP_TEST_ARGS.to_vec();
    list_args.extend(["--", "--list"]);
    let output = miri_command(&list_args)?.output()?;
    if !output.status.success() {
        return Err(format!(
            "Miri 测试列表读取失败：{}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let listing = String::from_utf8(output.stdout)?;
    let names = app_shard(&listing, index, count);
    if names.is_empty() {
        return Err(format!("Miri 分片 {index}/{count} 没有测试").into());
    }
    let mut arguments = APP_TEST_ARGS.to_vec();
    arguments.extend(["--", "--exact"]);
    arguments.extend(names);
    run("Miri caret-app 分片", miri_command(&arguments)?)
}

fn parse_shard(arguments: &[String]) -> Result<Option<(usize, usize)>, Box<dyn Error>> {
    match arguments {
        [] => Ok(None),
        [flag, selection] if flag == "--shard" => {
            let (index, count) = selection
                .split_once('/')
                .ok_or("Miri 分片格式应为 --shard 序号/总数")?;
            let (index, count): (usize, usize) = (index.parse()?, count.parse()?);
            if index == 0 || index > count {
                return Err("Miri 分片序号必须在 1 到总数之间".into());
            }
            Ok(Some((index, count)))
        }
        _ => Err("ub-check 仅接受 --shard 序号/总数".into()),
    }
}

/// 只解释执行纯 Rust 的应用服务和 DSL 测试，不构建 Qt、CXX 或启动进程。
/// 路径和设置测试需要真实临时目录，因此关闭宿主文件操作隔离。
pub(super) fn miri(arguments: Vec<String>) -> Result<(), Box<dyn Error>> {
    let shard = parse_shard(&arguments)?;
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
    test_app(shard)?;
    if shard.is_some_and(|(index, _)| index != 1) {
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::paths::repository_root;
    use std::error::Error;
    use std::path::Path;

    const MAX_CARET_APP_MIRI_IGNORES: usize = 7;

    #[test]
    fn miri_shards_cover_each_test_once_and_reject_invalid_selection() {
        let listing = "z: test\nb: test\na: test\nd: benchmark\n3 tests, 1 benchmark";
        assert_eq!(super::app_shard(listing, 1, 2), ["a", "z"]);
        assert_eq!(super::app_shard(listing, 2, 2), ["b"]);
        assert!(super::parse_shard(&["--shard".to_owned(), "0/2".to_owned()]).is_err());
        assert!(super::parse_shard(&["--shard".to_owned(), "3/2".to_owned()]).is_err());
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
