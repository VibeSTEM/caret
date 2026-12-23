//! 合并 CMake 与 CXX 的真实编译命令；静态检查只选择自有翻译单元。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CompileCommand {
    pub directory: PathBuf,
    pub file: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

impl CompileCommand {
    pub fn source(&self) -> PathBuf {
        self.directory.join(&self.file)
    }

    /// 用库模型代替指定依赖的头文件，同时保留自有头文件和真实编译选项。
    pub fn exclude_include_root(&mut self, root: &Path) -> Result<(), String> {
        self.exclude_include_root_for(root, cfg!(windows))
    }

    pub(crate) fn exclude_include_root_for(
        &mut self,
        root: &Path,
        windows_mode: bool,
    ) -> Result<(), String> {
        let arguments = self.command_tokens_for(windows_mode)?;
        let prefixes = [
            "-isystem",
            "-imsvc",
            "-iframework",
            "/external:I",
            "-I",
            "-F",
            "/I",
        ];
        let mut filtered = Vec::new();
        let mut args = arguments.into_iter();
        while let Some(arg) = args.next() {
            if prefixes.contains(&arg.as_str()) {
                let path = args.next().ok_or_else(|| format!("{arg} 缺少路径"))?;
                if !self.directory.join(&path).starts_with(root) {
                    filtered.extend([arg, path]);
                }
            } else if !prefixes.iter().any(|prefix| {
                arg.strip_prefix(prefix)
                    .is_some_and(|path| self.directory.join(path).starts_with(root))
            }) {
                filtered.push(arg);
            }
        }
        self.arguments = Some(filtered);
        self.command = None;
        Ok(())
    }

    /// CMake 的 command 使用引号保护含空格的编译器路径；CXX 直接提供 arguments。
    /// 若前面挂了 ccache/sccache 启动器，则跳过启动器返回真实编译器路径。
    pub fn compiler(&self) -> Result<PathBuf, String> {
        let tokens = self.command_tokens()?;
        let value = if tokens
            .first()
            .is_some_and(|token| is_compiler_launcher(token))
        {
            tokens.get(1).ok_or("编译器启动器后缺少实际编译器路径")?
        } else {
            tokens.first().ok_or("编译命令 arguments 为空")?
        };
        Ok(self.directory.join(value))
    }

    /// 剥离前导的编译器启动器（如 ccache/sccache），避免影响静态检查工具与编译器校验。
    pub fn strip_compiler_launcher(&mut self) -> Result<(), String> {
        let mut tokens = self.command_tokens()?;
        if tokens
            .first()
            .is_some_and(|token| is_compiler_launcher(token))
        {
            if tokens.len() < 2 {
                return Err("编译器启动器后缺少实际编译器路径".to_owned());
            }
            tokens.remove(0);
            self.arguments = Some(tokens);
            self.command = None;
        }
        Ok(())
    }

    /// 解析 `arguments` 或 `command` 里的命令行参数列表。
    pub fn command_tokens(&self) -> Result<Vec<String>, String> {
        self.command_tokens_for(cfg!(windows))
    }

    fn command_tokens_for(&self, windows_mode: bool) -> Result<Vec<String>, String> {
        if let Some(arguments) = &self.arguments {
            if arguments.is_empty() {
                return Err("编译命令 arguments 为空".to_owned());
            }
            Ok(arguments.clone())
        } else {
            let command = self
                .command
                .as_deref()
                .ok_or("编译命令缺少 command/arguments")?
                .trim();
            if command.is_empty() {
                return Err("编译命令为空".to_owned());
            }
            split_command_tokens(command, windows_mode)
        }
    }
}

pub(crate) fn split_command_tokens(
    command: &str,
    windows_mode: bool,
) -> Result<Vec<String>, String> {
    if command.contains('\0') {
        return Err("编译命令包含内嵌 NUL".to_owned());
    }
    #[cfg(not(windows))]
    if !windows_mode {
        return shlex::split(command).ok_or_else(|| "编译命令包含无效引号".to_owned());
    }
    let _ = windows_mode;
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut in_quotes = false;
    let mut chars = command.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                in_token = true;
                push_windows_backslashes(&mut current, &mut chars);
            }
            '"' => {
                in_token = true;
                if in_quotes && chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                    in_quotes = false;
                } else {
                    in_quotes = !in_quotes;
                }
            }
            other if !in_quotes && other.is_ascii_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            other => {
                in_token = true;
                current.push(other);
            }
        }
    }
    if in_quotes {
        return Err("编译命令包含无效引号".to_owned());
    }
    if in_token {
        tokens.push(current);
    }
    Ok(tokens)
}

fn push_windows_backslashes(
    current: &mut String,
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
) {
    let mut backslashes = 1usize;
    while chars.peek() == Some(&'\\') {
        chars.next();
        backslashes += 1;
    }
    if chars.peek() == Some(&'"') {
        for _ in 0..(backslashes / 2) {
            current.push('\\');
        }
        if backslashes % 2 == 1 {
            chars.next();
            current.push('"');
        }
        return;
    }
    for _ in 0..backslashes {
        current.push('\\');
    }
}

pub(crate) fn is_compiler_launcher(token: &str) -> bool {
    let Some(name) = token.rsplit(['/', '\\']).next().filter(|s| !s.is_empty()) else {
        return false;
    };
    let stem = name
        .rsplit_once('.')
        .filter(|(_, ext)| ext.eq_ignore_ascii_case("exe"))
        .map_or(name, |(base, _)| base);
    stem.eq_ignore_ascii_case("ccache") || stem.eq_ignore_ascii_case("sccache")
}

pub fn read(path: &Path) -> Result<Vec<CompileCommand>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读取 {}：{e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("解析 {}：{e}", path.display()))
}

pub fn write(path: &Path, commands: &[CompileCommand]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(commands).map_err(|e| e.to_string())?;
    if std::fs::read(path).ok().as_deref() == Some(bytes.as_slice()) {
        return Ok(());
    }
    std::fs::write(path, bytes).map_err(|e| format!("写入 {}：{e}", path.display()))
}

/// 自有 C++ 与 Objective-C++ 翻译单元；头文件随实际消费者检查。
pub fn is_source(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|extension| extension.to_str()),
        Some("cpp" | "cc" | "cxx" | "mm")
    )
}

/// 同时供格式检查与增量静态分析识别公共头输入，包括已删除的路径。
pub fn is_header(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|extension| extension.to_str()),
        Some("h" | "hh" | "hpp" | "hxx")
    )
}

/// 排除构建目录、第三方与头文件；头文件随包含它的真实翻译单元检查。
pub fn owned(commands: Vec<CompileCommand>, root: &Path) -> Vec<CompileCommand> {
    let directories = [
        "native",
        "tests/cpp",
        "tests/qml",
        "tests/performance",
        "crates/caret-ffi",
    ];
    let mut commands: Vec<_> = commands
        .into_iter()
        .filter(|entry| {
            let source = entry.source();
            is_source(&source)
                && directories
                    .iter()
                    .any(|dir| source.starts_with(root.join(dir)))
        })
        .collect();
    commands.sort_by_key(CompileCommand::source);
    commands.dedup_by_key(|entry| entry.source());
    commands
}

/// 比较实际编译命令中的可执行文件，阻止只安装托管资产却继续使用系统编译器。
pub fn verify(commands: &[CompileCommand], compiler: &Path) -> Result<(), String> {
    if commands.is_empty() {
        return Err("自有 C++ 编译命令为空".into());
    }
    let expected = compiler.canonicalize().map_err(|e| e.to_string())?;
    for entry in commands {
        let actual = entry.compiler()?;
        if actual
            .canonicalize()
            .map_err(|e| format!("{}：{e}", actual.display()))?
            != expected
        {
            return Err(format!(
                "{} 使用 {}，期望 {}",
                entry.source().display(),
                actual.display(),
                compiler.display()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
