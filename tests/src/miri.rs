//! 固定 nightly 的纯 Rust UB 检查；与 native sanitizer 分开编排。

use std::error::Error;
use std::process::Command;

use crate::command::run;
use crate::paths::{repository_root, target_root};

/// Miri 只随 nightly 发布；固定日期，本次升级记录见任务 104。
/// 2026-09-22 是 1.100 开发周期内、已验证 `str::trim_prefix` 稳定且 `miri`
/// 组件可用的 nightly；相比旧日期只升级到满足 API 边界的最近版本。
const MIRI_NIGHTLY: &str = "nightly-2026-09-22";
/// 在 Miri 语义内运行一组 Cargo 测试目标。
fn miri_test(args: &[&str]) -> Result<(), Box<dyn Error>> {
    let mut test = Command::new("cargo");
    test.arg(format!("+{MIRI_NIGHTLY}"))
        .args(["miri", "test", "--locked"])
        .args(args)
        .env("MIRIFLAGS", "-Zmiri-disable-isolation")
        .env("CARGO_TARGET_DIR", target_root().join("miri"))
        .current_dir(repository_root()?);
    run("cargo miri test", test)
}

/// 只解释执行纯 Rust 的应用服务和 DSL 测试，不构建 Qt、CXX 或启动进程。
/// 路径和设置测试需要真实临时目录，因此关闭宿主文件操作隔离。
pub(super) fn miri() -> Result<(), Box<dyn Error>> {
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
    miri_test(&["-p", "caret-app", "--lib"])?;
    // 保留诊断、文档格式化、TS 输出和 parser 前置限额等纯 Rust DSL 测试。
    for test in [
        "diagnostic::tests::",
        "format::tests::",
        "ts::tests::",
        "artifact::tests::aggregate_input_bytes_are_bounded_before_parsing",
    ] {
        miri_test(&["-p", "caret-dsl-core", "--lib", "--", test])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::paths::repository_root;
    use std::error::Error;
    use std::path::Path;

    const MAX_CARET_APP_MIRI_IGNORES: usize = 306;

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
                    7,
                    "{} 应精确保留 7 处直接 ThemeService::new Miri ignore",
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
