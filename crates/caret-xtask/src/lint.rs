//! 各质量工具执行顺序、检查 / 修复模式及扫描诊断。

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use crate::build::{build_benchmark_moc, build_launcher, run_qmllint};
use crate::command::{cargo, cargo_scanner, run, run_scanner};
use crate::format::run_cmake_tool;
use crate::paths::{native_build_dir, repository_root, target_root};
use crate::test_scope::{ChangedLintAction, NativeLintScope};

pub(super) fn lint(
    tool: Option<&str>,
    check: bool,
    changed: bool,
    arguments: &[String],
) -> Result<(), Box<dyn Error>> {
    let mut objcxx_only = false;
    let mut no_build = false;
    for argument in arguments {
        match argument.as_str() {
            "--objcxx-only" if !objcxx_only => objcxx_only = true,
            "--no-build" if !no_build => no_build = true,
            _ => {
                return Err(
                    "lint 仅接受工具名及 --check、--changed、--objcxx-only、--no-build".into(),
                );
            }
        }
    }
    if objcxx_only
        && (!matches!(tool, Some("clang-tidy" | "includes")) || !cfg!(target_os = "macos"))
    {
        return Err("--objcxx-only 仅用于 macOS 的 clang-tidy/includes".into());
    }
    if no_build
        && !matches!(
            tool,
            Some("layering" | "qmllint" | "clang-tidy" | "includes" | "cppcheck")
        )
    {
        return Err("--no-build 仅用于 layering、qmllint、clang-tidy、includes 或 cppcheck".into());
    }
    match tool {
        None if changed => lint_changed(check),
        None => {
            eprintln!("cargo lint [1/9] Rust Clippy");
            lint(Some("clippy"), check, false, &[])?;
            eprintln!("cargo lint [2/9] unused Cargo dependencies");
            lint(Some("machete"), check, false, &[])?;
            eprintln!("cargo lint [3/9] CMake format and lint");
            lint(Some("cmake"), check, false, &[])?;
            eprintln!("cargo lint [4/9] Rust/CMake layering");
            crate::layering::check()?;
            eprintln!("cargo lint [5/9] native build and QML metadata");
            build_launcher()?;
            eprintln!("cargo lint [6/9] qmllint");
            run_qmllint()?;
            build_benchmark_moc()?;
            eprintln!("cargo lint [7/9] clang-tidy");
            scan_clang_tidy(
                false,
                check,
                &NativeLintScope::All {
                    reason: "完整 workspace lint".to_owned(),
                },
                false,
            )?;
            eprintln!("cargo lint [8/9] include-cleaner");
            scan_clang_tidy(
                true,
                check,
                &NativeLintScope::All {
                    reason: "完整 workspace lint".to_owned(),
                },
                false,
            )?;
            eprintln!("cargo lint [9/9] cppcheck");
            scan_cppcheck()
        }
        Some("clippy") if changed => run_changed_clippy(check),
        Some("clippy") if check => cargo(
            "clippy",
            [
                "--locked",
                "--workspace",
                "--all-targets",
                "--target-dir",
                "--",
                "-D",
                "warnings",
            ],
        ),
        // 修复模式先应用机器可修复建议，再落回检查模式确认剩余问题。
        Some("clippy") => {
            cargo(
                "clippy",
                [
                    "--fix",
                    "--locked",
                    "--workspace",
                    "--all-targets",
                    "--allow-dirty",
                ],
            )?;
            lint(Some("clippy"), true, false, &[])
        }
        Some("machete") => cargo_scanner("machete", []),
        Some("cmake") if changed => run_selected_changed_cmake_lint(),
        Some("cmake") => run_cmake_lint(),
        Some("native-prepare") => run_native_prepare(changed),
        Some("layering") if no_build => crate::layering::check(),
        Some("layering") => crate::layering::run_lint(),
        Some("qmllint") => {
            if !no_build {
                build_launcher()?;
            }
            run_qmllint()
        }
        Some("clang-tidy") => run_clang_tidy(false, check, changed, objcxx_only, no_build),
        Some("includes") => run_clang_tidy(true, check, changed, objcxx_only, no_build),
        Some("cppcheck") => run_cppcheck(changed, no_build),
        Some(other) => Err(format!(
            "未知 lint 工具 '{other}'；可用：clippy、machete、cmake、native-prepare、layering、qmllint、clang-tidy、\
             includes、cppcheck；--check 只检查不修复"
        )
        .into()),
    }
}

fn run_native_prepare(changed: bool) -> Result<(), Box<dyn Error>> {
    if !changed || crate::test_scope::force_full_scope() {
        build_launcher()?;
        build_benchmark_moc()?;
        return Ok(());
    }
    let native_scope = active_native_scope(crate::test_scope::native_lint_scope()?, false);
    let qml_needed = crate::test_scope::qml_lint_needed()?;
    let layering_needed = crate::test_scope::layering_lint_needed()?;
    if native_scope.is_empty() && !qml_needed && !layering_needed {
        println!("原生 lint 构建准备：没有当前平台需要构建的输入，跳过构建");
        return Ok(());
    }
    build_launcher()?;
    if !native_scope.is_empty() {
        build_benchmark_moc()?;
    }
    Ok(())
}

fn lint_changed(check: bool) -> Result<(), Box<dyn Error>> {
    if crate::test_scope::force_full_scope() {
        return lint(None, check, false, &[]);
    }
    let paths = crate::test_scope::changed_paths()?;
    if paths.is_empty() {
        println!("变更 lint：没有变更路径");
        return Ok(());
    }
    let lint_plan = crate::test_scope::changed_lint_plan(&paths, repository_root()?)?;
    if !lint_plan.rust_packages.is_empty() {
        run_changed_clippy(check)?;
        lint(Some("machete"), check, false, &[])?;
    }

    for action in lint_plan.actions() {
        match action {
            ChangedLintAction::CMake { all } => run_changed_cmake_lint(&paths, all)?,
            ChangedLintAction::Layering => crate::layering::check()?,
        }
    }

    let native_scope = active_native_scope(crate::test_scope::native_lint_scope()?, false);
    let qml_changed = crate::test_scope::qml_lint_needed()?;

    if !native_scope.is_empty() || qml_changed {
        // 当前平台共用一次构建；没有静态分析输入时不准备 LLVM/编译数据库。
        build_launcher()?;
    }
    if !native_scope.is_empty() {
        build_benchmark_moc()?;
        scan_clang_tidy(false, check, &native_scope, false)?;
        scan_clang_tidy(true, check, &native_scope, false)?;
        // unusedFunction 依赖跨翻译单元信息，源文件集合或共享输入变化均完整检查。
        scan_cppcheck()?;
    }

    if qml_changed {
        run_qmllint()?;
    }
    Ok(())
}

fn run_changed_clippy(check: bool) -> Result<(), Box<dyn Error>> {
    let packages = crate::test_scope::changed_lint_packages()?;
    if packages.is_empty() {
        println!("Clippy 变更检查：没有受影响的 Rust package");
        return Ok(());
    }

    let mut command = Command::new("cargo");
    command.args(["clippy", "--locked", "--all-targets"]);
    if !check {
        command.args(["--fix", "--allow-dirty"]);
    }
    for package in &packages {
        command.arg("--package").arg(package);
    }
    command.arg("--target-dir").arg(target_root());
    if check {
        command.args(["--", "-D", "warnings"]);
    }
    let label = packages.iter().cloned().collect::<Vec<_>>().join(", ");
    run(&format!("Clippy 变更包（{label}）"), command)?;
    if !check {
        run_changed_clippy(true)?;
    }
    Ok(())
}

fn run_cmake_lint() -> Result<(), Box<dyn Error>> {
    run_cmake_tool("cmake-lint", &[])
}

fn run_selected_changed_cmake_lint() -> Result<(), Box<dyn Error>> {
    let paths = crate::test_scope::changed_paths()?;
    let plan = crate::test_scope::changed_lint_plan(&paths, repository_root()?)?;
    run_changed_cmake_lint(&paths, plan.cmake_all)
}

fn run_changed_cmake_lint(paths: &[String], cmake_all: bool) -> Result<(), Box<dyn Error>> {
    if crate::test_scope::force_full_scope() || cmake_all {
        return run_cmake_lint();
    }
    let root = repository_root()?;
    let files = paths
        .iter()
        .map(|path| root.join(path))
        .filter(|path| {
            path.is_file()
                && (path
                    .file_name()
                    .is_some_and(|name| name == "CMakeLists.txt")
                    || path
                        .extension()
                        .is_some_and(|extension| extension == "cmake"))
                && ["native", "qml", "tools"]
                    .iter()
                    .any(|directory| path.starts_with(root.join(directory)))
        })
        .collect::<Vec<_>>();
    if files.is_empty() {
        println!("cmake-lint 变更检查：没有修改的 CMake 文件");
        return Ok(());
    }
    let mut command = caret_build::python::command(root, "cmake-lint")?;
    command.args(&files);
    run_scanner("cmake-lint 变更文件", command)
}

fn active_native_scope(mut scope: NativeLintScope, objcxx_only: bool) -> NativeLintScope {
    if let NativeLintScope::Targeted { sources, .. } = &mut scope {
        sources.retain(|source| {
            let objcxx = Path::new(source).extension().is_some_and(|ext| ext == "mm");
            if objcxx_only {
                objcxx
            } else {
                !objcxx || cfg!(target_os = "macos")
            }
        });
    }
    scope
}

fn worker_count(task_count: usize) -> usize {
    let parallelism = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1);
    parallelism.min(task_count).max(1)
}

fn run_clang_tidy(
    includes_only: bool,
    check: bool,
    changed: bool,
    objcxx_only: bool,
    no_build: bool,
) -> Result<(), Box<dyn Error>> {
    let scope = active_native_scope(
        if changed {
            crate::test_scope::native_lint_scope()?
        } else {
            NativeLintScope::All {
                reason: "手动或 Nightly 全量检查".to_owned(),
            }
        },
        objcxx_only,
    );
    if scope.is_empty() {
        println!("LLVM 变更检查：{}，跳过构建", scope.reason());
        return Ok(());
    }
    if !no_build {
        build_launcher()?;
        if !objcxx_only {
            build_benchmark_moc()?;
        }
    }
    scan_clang_tidy(includes_only, check, &scope, objcxx_only)
}

#[derive(Debug)]
struct SelectedNativeCommands {
    commands: Vec<caret_build::database::CompileCommand>,
    total_platform_commands: usize,
    selection_reason: String,
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() && !path.is_absolute() {
                    normalized.push(component.as_os_str());
                }
            }
            component => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

fn canonical_or_normalized(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| normalize_path(path))
}

fn is_clang_cl_driver(compiler: &Path) -> bool {
    let text = compiler.to_string_lossy();
    let Some(name) = text.rsplit(['/', '\\']).next() else {
        return false;
    };
    let stem = name.strip_suffix(".exe").unwrap_or(name);
    stem.eq_ignore_ascii_case("clang-cl")
}

fn build_driver_args(
    entry: &caret_build::database::CompileCommand,
    clang_extra: &[&str],
) -> Result<(PathBuf, Vec<String>), String> {
    let mut clean = entry.clone();
    clean.strip_compiler_launcher()?;
    let compiler = clean.compiler()?;
    let clang_cl = is_clang_cl_driver(&compiler);
    let tokens = clean.command_tokens()?;
    let source = entry.source();
    let source_canonical = canonical_or_normalized(&source);

    let mut args = Vec::new();
    let mut iter = tokens.into_iter().skip(1);
    while let Some(arg) = iter.next() {
        if matches!(arg.as_str(), "-o" | "-MF" | "-MT" | "-MQ") {
            let _ = iter.next();
            continue;
        }
        if matches!(
            arg.as_str(),
            "-c" | "/c" | "--" | "-MD" | "-MMD" | "-M" | "-MM" | "-MP" | "-MG" | "/showIncludes"
        ) || arg.starts_with("/Fo")
            || arg.starts_with("/Fd")
            || arg.starts_with("/Fe")
            || arg.starts_with("/Fi")
            || arg.starts_with("/Tp")
        {
            continue;
        }
        let candidate = if Path::new(&arg).is_absolute() {
            PathBuf::from(&arg)
        } else {
            entry.directory.join(&arg)
        };
        if arg == entry.file.to_string_lossy()
            || arg == source.to_string_lossy()
            || (candidate.exists() && canonical_or_normalized(&candidate) == source_canonical)
        {
            continue;
        }
        args.push(arg);
    }
    if clang_cl {
        for flag in clang_extra {
            args.push(format!("/clang:{flag}"));
        }
    } else {
        for flag in clang_extra {
            args.push((*flag).to_owned());
        }
    }
    args.push("--".to_owned());
    args.push(source.to_string_lossy().into_owned());
    Ok((compiler, args))
}

fn parse_makefile_deps(dep_output: &str, base_dir: &Path) -> Result<BTreeSet<PathBuf>, String> {
    let unfolded = dep_output.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut colon_index = None;
    let bytes = unfolded.as_bytes();
    for (index, &byte) in bytes.iter().enumerate() {
        if byte != b':' {
            continue;
        }
        let is_drive_letter = index == 1
            && bytes[0].is_ascii_alphabetic()
            && matches!(bytes.get(2), Some(b'/' | b'\\'));
        if is_drive_letter {
            continue;
        }
        if matches!(
            bytes.get(index + 1),
            None | Some(b' ' | b'\t' | b'\r' | b'\n')
        ) {
            colon_index = Some(index);
            break;
        }
    }
    let Some(colon) = colon_index else {
        return Err("Makefile 依赖输出缺少目标分隔符 ':'".to_owned());
    };
    let tail = &unfolded[colon + 1..];
    let mut deps = BTreeSet::new();
    let mut current = String::new();
    let mut chars = tail.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(&next) = chars.peek()
                && (next == ' ' || next == '\\' || next == '#')
            {
                current.push(next);
                chars.next();
                continue;
            }
            current.push(ch);
            continue;
        }
        if ch == '$' && chars.peek() == Some(&'$') {
            current.push('$');
            chars.next();
            continue;
        }
        if ch.is_whitespace() {
            if !current.is_empty() {
                insert_dep_token(&mut deps, &current, base_dir);
                current.clear();
            }
            continue;
        }
        current.push(ch);
    }
    if !current.is_empty() {
        insert_dep_token(&mut deps, &current, base_dir);
    }
    Ok(deps)
}

fn insert_dep_token(deps: &mut BTreeSet<PathBuf>, token: &str, base_dir: &Path) {
    let path = Path::new(token);
    if path.is_absolute() {
        deps.insert(canonical_or_normalized(path));
    } else {
        let joined = base_dir.join(path);
        if joined.exists() {
            deps.insert(canonical_or_normalized(&joined));
        } else {
            deps.insert(path.to_path_buf());
        }
    }
}

fn extract_tu_dependencies(
    entry: &caret_build::database::CompileCommand,
    env: &[(std::ffi::OsString, std::ffi::OsString)],
) -> Result<BTreeSet<PathBuf>, String> {
    let (compiler, args) = build_driver_args(entry, &["-MM", "-MG"])?;
    let output = Command::new(&compiler)
        .args(&args)
        .current_dir(&entry.directory)
        .envs(env.iter().cloned())
        .output()
        .map_err(|error| format!("运行 {} -MM 失败：{error}", compiler.display()))?;
    if !output.status.success() {
        return Err(format!(
            "clang -MM 退出码 {:?}：{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    parse_makefile_deps(&String::from_utf8_lossy(&output.stdout), &entry.directory)
}

/// 输入已由共享影响规则分类；头文件/FFI bridge 按真实 include 依赖筛选，异常或缺失时保守回退全量。
fn select_native_commands_with_deps<F>(
    mut commands: Vec<caret_build::database::CompileCommand>,
    scope: &NativeLintScope,
    root: &Path,
    objcxx_only: bool,
    extract_deps: F,
) -> Result<SelectedNativeCommands, Box<dyn Error>>
where
    F: Fn(&caret_build::database::CompileCommand) -> Result<BTreeSet<PathBuf>, String> + Sync,
{
    if commands.is_empty() {
        return Err("clang-tidy 翻译单元清单为空".into());
    }
    if objcxx_only {
        commands.retain(|entry| entry.source().extension().is_some_and(|ext| ext == "mm"));
        if commands.is_empty() {
            return Err("Objective-C++ 翻译单元清单为空".into());
        }
    }
    let total_platform_commands = commands.len();
    match scope {
        NativeLintScope::All { reason } => Ok(SelectedNativeCommands {
            commands,
            total_platform_commands,
            selection_reason: reason.clone(),
        }),
        NativeLintScope::Targeted {
            sources,
            headers,
            bridge_headers,
            reason,
        } => {
            let selected_sources = sources
                .iter()
                .map(|source| root.join(source))
                .filter(|source| source.is_file())
                .map(|source| canonical_or_normalized(&source))
                .collect::<BTreeSet<_>>();
            let registered = commands
                .iter()
                .map(|entry| canonical_or_normalized(&entry.source()))
                .collect::<BTreeSet<_>>();
            if !selected_sources.is_subset(&registered) {
                return Ok(SelectedNativeCommands {
                    commands,
                    total_platform_commands,
                    selection_reason:
                        "变更源码未完整登记在编译图中，保守扩大到当前平台完整 LLVM 扫描".to_owned(),
                });
            }

            let mut target_headers = BTreeSet::new();
            for header in headers {
                let full = root.join(header);
                if !full.is_file() {
                    return Ok(SelectedNativeCommands {
                        commands,
                        total_platform_commands,
                        selection_reason: format!(
                            "头文件 {header} 不在当前工作树（可能已删除或重命名），保守扩大到当前平台完整 LLVM 扫描"
                        ),
                    });
                }
                target_headers.insert(canonical_or_normalized(&full));
            }

            if headers.is_empty() && bridge_headers.is_empty() {
                commands.retain(|entry| {
                    selected_sources.contains(&canonical_or_normalized(&entry.source()))
                });
                return Ok(SelectedNativeCommands {
                    commands,
                    total_platform_commands,
                    selection_reason: reason.clone(),
                });
            }

            let next_index = AtomicUsize::new(0);
            let workers = worker_count(commands.len());
            let dep_results: Mutex<BTreeMap<usize, Result<BTreeSet<PathBuf>, String>>> =
                Mutex::new(BTreeMap::new());
            std::thread::scope(|thread_scope| {
                for _ in 0..workers {
                    thread_scope.spawn(|| {
                        loop {
                            let index = next_index.fetch_add(1, Ordering::Relaxed);
                            if index >= commands.len() {
                                break;
                            }
                            let deps = extract_deps(&commands[index]);
                            if let Ok(mut guard) = dep_results.lock() {
                                guard.insert(index, deps);
                            }
                        }
                    });
                }
            });
            let dep_map = dep_results
                .into_inner()
                .map_err(|_| "提取头文件依赖表锁状态异常")?;

            let mut selected_indices = BTreeSet::new();
            for (index, entry) in commands.iter().enumerate() {
                if selected_sources.contains(&canonical_or_normalized(&entry.source())) {
                    selected_indices.insert(index);
                    continue;
                }
                let Some(deps_result) = dep_map.get(&index) else {
                    return Ok(SelectedNativeCommands {
                        commands,
                        total_platform_commands,
                        selection_reason: "部分翻译单元未产出依赖图，保守扩大到全量扫描".to_owned(),
                    });
                };
                let deps = match deps_result {
                    Ok(deps) if !deps.is_empty() => deps,
                    Ok(_) => {
                        let fallback_reason = format!(
                            "翻译单元 {} 的依赖列表为空，保守扩大到全量扫描",
                            entry.source().display()
                        );
                        return Ok(SelectedNativeCommands {
                            commands,
                            total_platform_commands,
                            selection_reason: fallback_reason,
                        });
                    }
                    Err(error) => {
                        let fallback_reason = format!(
                            "无法提取 {} 的头文件依赖（{error}），保守扩大到全量扫描",
                            entry.source().display()
                        );
                        return Ok(SelectedNativeCommands {
                            commands,
                            total_platform_commands,
                            selection_reason: fallback_reason,
                        });
                    }
                };
                let hits_repo_header = deps.iter().any(|dep| target_headers.contains(dep));
                let hits_bridge_header = deps.iter().any(|dep| {
                    dep.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| bridge_headers.contains(name))
                });
                if hits_repo_header || hits_bridge_header {
                    selected_indices.insert(index);
                }
            }

            let filtered = commands
                .into_iter()
                .enumerate()
                .filter_map(|(index, entry)| selected_indices.contains(&index).then_some(entry))
                .collect::<Vec<_>>();
            let selected_len = filtered.len();
            Ok(SelectedNativeCommands {
                selection_reason: format!(
                    "{reason}（在 {total_platform_commands} 个平台 TU 中命中 {selected_len} 个消费端）"
                ),
                commands: filtered,
                total_platform_commands,
            })
        }
    }
}

fn clang_tidy_cache_dir() -> Result<Option<PathBuf>, Box<dyn Error>> {
    if let Some(value) = std::env::var_os("CARET_CLANG_TIDY_CACHE_DIR") {
        let text = value.to_string_lossy();
        if text.trim().is_empty() {
            return Ok(None);
        }
        return Ok(Some(PathBuf::from(value)));
    }
    Ok(Some(target_root().join("clang-tidy-cache")))
}

fn normalize_arg_prefixes(arg: &str, replacements: &[(&str, &str)]) -> String {
    let mut value = arg.replace('\\', "/");
    for &(from, to) in replacements {
        if !from.is_empty() {
            value = value.replace(from, to);
        }
    }
    value
}

fn preprocess_tu_bytes(
    entry: &caret_build::database::CompileCommand,
    env: &[(std::ffi::OsString, std::ffi::OsString)],
) -> Result<Vec<u8>, String> {
    let (compiler, args) = build_driver_args(entry, &["-E", "-C", "-dD"])?;
    let output = Command::new(&compiler)
        .args(&args)
        .current_dir(&entry.directory)
        .envs(env.iter().cloned())
        .output()
        .map_err(|error| format!("预处理 {} 失败：{error}", entry.source().display()))?;
    if !output.status.success() {
        return Err(format!(
            "预处理退出码 {:?}：{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

struct ClangTidyCacheContext<'a> {
    includes_only: bool,
    check: bool,
    cache_dir: Option<&'a Path>,
    clang_tidy_version: &'a str,
    config_bytes: &'a [u8],
    replacements: &'a [(&'a str, &'a str)],
}

fn compute_clang_tidy_cache_key(
    entry: &caret_build::database::CompileCommand,
    context: &ClangTidyCacheContext<'_>,
    preprocess: &dyn Fn(&caret_build::database::CompileCommand) -> Result<Vec<u8>, String>,
) -> Result<String, String> {
    let source = entry.source();
    let source_bytes = std::fs::read(&source)
        .map_err(|error| format!("读取 {} 失败：{error}", source.display()))?;
    let preprocessed = preprocess(entry)?;
    let (_, args) = build_driver_args(entry, &[])?;
    let normalized_source = normalize_arg_prefixes(&source.to_string_lossy(), context.replacements);

    let normalized_pp = normalize_arg_prefixes(
        &String::from_utf8_lossy(&preprocessed),
        context.replacements,
    );

    let mut payload = Vec::new();
    let push_part = |buf: &mut Vec<u8>, tag: &[u8], data: &[u8]| {
        buf.extend_from_slice(tag);
        buf.extend_from_slice(&(data.len() as u64).to_le_bytes());
        buf.extend_from_slice(data);
    };
    push_part(&mut payload, b"ver", b"caret-clang-tidy-cache-v2");
    push_part(
        &mut payload,
        b"mode",
        if context.includes_only {
            b"includes"
        } else {
            b"full"
        },
    );
    push_part(
        &mut payload,
        b"tool",
        context.clang_tidy_version.trim().as_bytes(),
    );
    push_part(&mut payload, b"cfg", context.config_bytes);
    push_part(&mut payload, b"srcpath", normalized_source.as_bytes());
    for arg in &args {
        let norm = normalize_arg_prefixes(arg, context.replacements);
        push_part(&mut payload, b"arg", norm.as_bytes());
    }
    push_part(&mut payload, b"src", &source_bytes);
    push_part(&mut payload, b"pp", normalized_pp.as_bytes());
    Ok(caret_build::sha256_bytes(&payload))
}

fn touch_cache_entry(path: &Path) {
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

fn prune_clang_tidy_cache(cache_dir: &Path) {
    const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
    const MAX_TMP_AGE: Duration = Duration::from_secs(60 * 60);
    const MAX_ENTRIES: usize = 2000;
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return;
    };
    let now = SystemTime::now();
    let mut kept = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let ext = path.extension().and_then(|ext| ext.to_str());
        let modified = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        if ext.is_some_and(|value| value.starts_with("tmp-")) {
            if now
                .duration_since(modified)
                .is_ok_and(|age| age > MAX_TMP_AGE)
            {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        if ext != Some("ok") {
            continue;
        }
        let expired = now.duration_since(modified).is_ok_and(|age| age > MAX_AGE);
        if expired {
            let _ = std::fs::remove_file(&path);
        } else {
            kept.push((modified, path));
        }
    }
    if kept.len() > MAX_ENTRIES {
        kept.sort_by_key(|(modified, _)| *modified);
        for (_, path) in kept.iter().take(kept.len() - MAX_ENTRIES) {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn evaluate_clang_tidy_commands<R, P>(
    commands: &[caret_build::database::CompileCommand],
    context: &ClangTidyCacheContext<'_>,
    preprocess: P,
    run_single: R,
) -> Result<(usize, usize), Box<dyn Error>>
where
    P: Fn(&caret_build::database::CompileCommand) -> Result<Vec<u8>, String> + Sync,
    R: Fn(&caret_build::database::CompileCommand) -> Result<(), String> + Sync,
{
    if context.check
        && let Some(dir) = context.cache_dir
    {
        std::fs::create_dir_all(dir)?;
    }
    let next_index = AtomicUsize::new(0);
    let cache_hits = AtomicUsize::new(0);
    let executed = AtomicUsize::new(0);
    let failures: Mutex<Vec<(usize, String)>> = Mutex::new(Vec::new());
    let workers = worker_count(commands.len());

    // TU 之间相互独立，按原子索引动态窃取负载，避免按固定分片因重模板 TU 拖尾；
    // 单 TU 失败不短路，收集全部诊断按原始顺序转发。
    std::thread::scope(|thread_scope| {
        for _ in 0..workers {
            thread_scope.spawn(|| {
                loop {
                    let index = next_index.fetch_add(1, Ordering::Relaxed);
                    if index >= commands.len() {
                        break;
                    }
                    let entry = &commands[index];
                    let cache_file = if context.check {
                        context.cache_dir.and_then(|dir| {
                            match compute_clang_tidy_cache_key(entry, context, &preprocess) {
                                Ok(hash) => Some(dir.join(format!("{hash}.ok"))),
                                Err(error) => {
                                    eprintln!(
                                        "clang-tidy 缓存键计算失败（回退直跑）{}：{error}",
                                        entry.file.display()
                                    );
                                    None
                                }
                            }
                        })
                    } else {
                        None
                    };
                    if let Some(path) = &cache_file
                        && path.is_file()
                    {
                        cache_hits.fetch_add(1, Ordering::Relaxed);
                        touch_cache_entry(path);
                        continue;
                    }
                    executed.fetch_add(1, Ordering::Relaxed);
                    match run_single(entry) {
                        Ok(()) => {
                            if let Some(path) = &cache_file {
                                let tmp = path.with_extension(format!(
                                    "tmp-{}-{}",
                                    std::process::id(),
                                    index
                                ));
                                if std::fs::write(&tmp, entry.file.to_string_lossy().as_bytes())
                                    .is_ok()
                                {
                                    if std::fs::rename(&tmp, path).is_err() {
                                        let _ = std::fs::remove_file(&tmp);
                                    }
                                } else {
                                    let _ = std::fs::remove_file(&tmp);
                                }
                            }
                        }
                        Err(error) => {
                            if let Ok(mut guard) = failures.lock() {
                                guard.push((index, error));
                            }
                        }
                    }
                }
            });
        }
    });

    if context.check
        && let Some(dir) = context.cache_dir
    {
        prune_clang_tidy_cache(dir);
    }

    let mut errors = failures
        .into_inner()
        .unwrap_or_else(|_| vec![(0, "clang-tidy 失败记录锁异常".to_owned())]);
    errors.sort_by_key(|(index, _)| *index);
    if !errors.is_empty() {
        let joined = errors
            .into_iter()
            .map(|(_, message)| message)
            .collect::<Vec<_>>()
            .join("\n");
        return Err(joined.into());
    }
    Ok((
        cache_hits.load(Ordering::Relaxed),
        executed.load(Ordering::Relaxed),
    ))
}

fn scan_clang_tidy(
    includes_only: bool,
    check: bool,
    scope: &NativeLintScope,
    objcxx_only: bool,
) -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let directory = native_build_dir().join("quality");
    let env = caret_build::native_test_env(env!("CARET_TEST_HOST"))?;
    let selected = select_native_commands_with_deps(
        caret_build::database::read(&directory.join("compile_commands.json"))?,
        scope,
        root,
        objcxx_only,
        |entry| extract_tu_dependencies(entry, &env),
    )?;
    if selected.commands.is_empty() {
        println!(
            "LLVM 变更检查：0 个翻译单元（原因：{}）",
            selected.selection_reason
        );
        return Ok(());
    }
    let tool_kind = if includes_only {
        "include-cleaner"
    } else {
        "clang-tidy"
    };
    println!(
        "LLVM {tool_kind}：选中 {}/{} 个自有翻译单元（选择原因：{}；工作线程：{}）",
        selected.commands.len(),
        selected.total_platform_commands,
        selected.selection_reason,
        worker_count(selected.commands.len())
    );

    let llvm = caret_build::resolve_llvm_compilers()?;
    let tool = llvm
        .root
        .join("bin")
        .join(caret_build::exe_name("clang-tidy"));
    let version_output = Command::new(&tool).arg("--version").output()?;
    if !version_output.status.success() {
        return Err("获取 clang-tidy --version 失败".into());
    }
    let clang_tidy_version = String::from_utf8_lossy(&version_output.stdout).into_owned();
    let config_bytes = std::fs::read(root.join(".clang-tidy"))?;
    let cache_dir = clang_tidy_cache_dir()?;
    let root_str = root.to_string_lossy().replace('\\', "/");
    let build_str = native_build_dir().to_string_lossy().replace('\\', "/");
    let toolchain_str = caret_build::toolchain_root()?
        .to_string_lossy()
        .replace('\\', "/");
    let replacements = [
        (toolchain_str.as_str(), "<TOOLCHAIN>"),
        (build_str.as_str(), "<BUILD>"),
        (root_str.as_str(), "<REPO>"),
    ];

    let context = ClangTidyCacheContext {
        includes_only,
        check,
        cache_dir: cache_dir.as_deref(),
        clang_tidy_version: &clang_tidy_version,
        config_bytes: &config_bytes,
        replacements: &replacements,
    };
    let (hits, ran) = evaluate_clang_tidy_commands(
        &selected.commands,
        &context,
        |entry| preprocess_tu_bytes(entry, &env),
        |entry| {
            let file = entry.source();
            let mut command = Command::new(&tool);
            command.envs(env.clone());
            command.arg("-p").arg(&directory).arg("-quiet");
            if includes_only {
                command.arg("--checks=-*,misc-include-cleaner");
            }
            if !check {
                command.arg("--fix");
            }
            command.arg(&file);
            run_scanner(&format!("clang-tidy {}", file.display()), command)
                .map_err(|error| error.to_string())
        },
    )?;
    println!(
        "LLVM {tool_kind} 完成：{} 个单元通过（缓存命中 {hits}，实际执行 {ran}）",
        selected.commands.len()
    );
    Ok(())
}

fn run_cppcheck(changed: bool, no_build: bool) -> Result<(), Box<dyn Error>> {
    if changed && active_native_scope(crate::test_scope::native_lint_scope()?, false).is_empty() {
        println!("Cppcheck 变更检查：没有静态分析输入，跳过构建");
        return Ok(());
    }
    if !no_build {
        build_launcher()?;
        build_benchmark_moc()?;
    }
    scan_cppcheck()
}

fn scan_cppcheck() -> Result<(), Box<dyn Error>> {
    let database = native_build_dir().join("quality/cppcheck.json");
    let mut entries = caret_build::database::read(&database)?;
    let root = repository_root()?;
    // Qt 6.11 的编译器宏超出 Cppcheck 解析能力；使用 Qt 库模型，LLVM 负责真实头文件。
    for entry in &mut entries {
        entry.exclude_include_root(&caret_build::toolchain_root()?.join("qt"))?;
        escape_cppcheck_defines(entry);
    }
    let database = database.with_file_name("cppcheck-configured.json");
    caret_build::database::write(&database, &entries)?;
    let mut command = caret_build::python::command(repository_root()?, "cppcheck")?;
    command
        .arg(format!("--project={}", database.display()))
        // 只补充跨翻译单元的未使用函数；常规诊断由 clang-tidy 负责。
        .args([
            "--enable=unusedFunction",
            "--error-exitcode=1",
            "--inline-suppr",
            "--quiet",
            "--check-level=exhaustive",
            "--suppress=missingIncludeSystem",
            // CXX Slice 迭代器的类型擦除被 Cppcheck 误判；仅排除其固定生成头。
            "--suppress=eraseDereference:*cxxbridge/include/rust/cxx.h",
            // CXX 生成的 Rust bridge 迭代器也触发同一误报；只忽略生成源码中的该诊断。
            "--suppress=eraseDereference:*cxxbridge/sources/caret-ffi/src/lib.rs.cc",
        ]);
    command.arg(format!(
        "--library=qt,googletest,{}",
        root.join("tests/cppcheck-qt.cfg").display()
    ));
    command.arg(if cfg!(windows) {
        "--platform=win64"
    } else {
        "--platform=unix64"
    });
    command.arg(format!(
        "--suppress=unusedFunction:{}/*",
        target_root().display()
    ));
    command.arg(format!(
        "--suppress-xml={}",
        repository_root()?
            .join("tests/cppcheck-suppressions.xml")
            .display()
    ));
    run_scanner("cppcheck", command)
}

/// Cppcheck 的 arguments 导入仍会消费宏值中的引号，须保留字符串字面量。
/// 只转换其专用数据库，不能改变 Clang 使用的原始编译命令。
fn escape_cppcheck_defines(entry: &mut caret_build::database::CompileCommand) {
    if let Some(arguments) = &mut entry.arguments {
        for argument in arguments {
            if argument.starts_with("-D") || argument.starts_with("/D") {
                *argument = argument.replace('"', "\\\"");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use caret_build::database::CompileCommand;
    use std::collections::BTreeSet;

    #[test]
    fn cppcheck_preserves_quoted_definitions_without_changing_other_arguments() {
        let mut entry = CompileCommand {
            directory: "/repo".into(),
            file: "test.cpp".into(),
            arguments: Some(vec![
                "clang++".into(),
                "-DROOT=\"/repo with space\"".into(),
                "/DNAME=\"Caret\"".into(),
                "-DCOUNT=2".into(),
                "-I/repo with space".into(),
            ]),
            command: None,
        };
        escape_cppcheck_defines(&mut entry);
        assert_eq!(
            entry.arguments,
            Some(vec![
                "clang++".into(),
                "-DROOT=\\\"/repo with space\\\"".into(),
                "/DNAME=\\\"Caret\\\"".into(),
                "-DCOUNT=2".into(),
                "-I/repo with space".into(),
            ])
        );
    }

    #[test]
    fn native_scan_preserves_shared_consumers_and_rejects_an_empty_platform_graph()
    -> Result<(), Box<dyn Error>> {
        let root = std::env::temp_dir().join(format!("caret-native-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        for file in [
            "a.cpp",
            "b.mm",
            "c.cpp",
            "unregistered.cpp",
            "shared.hpp",
            "indirect.hpp",
        ] {
            std::fs::write(root.join(file), "")?;
        }
        let commands = ["a.cpp", "b.mm", "c.cpp"]
            .map(|file| CompileCommand {
                directory: root.clone(),
                file: file.into(),
                arguments: Some(vec!["clang++".into(), file.into()]),
                command: None,
            })
            .to_vec();

        let dep_graph = |entry: &CompileCommand| -> Result<BTreeSet<PathBuf>, String> {
            let name = entry
                .file
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            let mut deps = BTreeSet::from([canonical_or_normalized(&entry.source())]);
            match name {
                // a.cpp 直接包含 shared.hpp 与 caret_ffi.h
                "a.cpp" => {
                    deps.insert(canonical_or_normalized(&root.join("shared.hpp")));
                    deps.insert(PathBuf::from("caret_ffi.h"));
                }
                // b.mm 间接经 indirect.hpp 包含 shared.hpp（关键反向依赖，不能漏扫）
                "b.mm" => {
                    deps.insert(canonical_or_normalized(&root.join("indirect.hpp")));
                    deps.insert(canonical_or_normalized(&root.join("shared.hpp")));
                }
                // c.cpp 完全无关
                _ => {}
            }
            Ok(deps)
        };

        let source_scope = |source: &str| NativeLintScope::Targeted {
            sources: BTreeSet::from([source.to_owned()]),
            headers: BTreeSet::new(),
            bridge_headers: BTreeSet::new(),
            reason: "source".into(),
        };
        let header_scope = |header: &str| NativeLintScope::Targeted {
            sources: BTreeSet::new(),
            headers: BTreeSet::from([header.to_owned()]),
            bridge_headers: BTreeSet::new(),
            reason: "header".into(),
        };
        let bridge_scope = NativeLintScope::Targeted {
            sources: BTreeSet::new(),
            headers: BTreeSet::new(),
            bridge_headers: BTreeSet::from(["caret_ffi.h".into(), "lib.rs.h".into()]),
            reason: "bridge".into(),
        };
        let all_scope = NativeLintScope::All {
            reason: "full".into(),
        };

        let result = (|| -> Result<(), Box<dyn Error>> {
            let changed = select_native_commands_with_deps(
                commands.clone(),
                &source_scope("a.cpp"),
                &root,
                false,
                dep_graph,
            )?;
            assert_eq!(changed.commands.len(), 1);
            assert!(changed.commands[0].source().ends_with("a.cpp"));

            // 头文件反向依赖：命中直接消费者 a.cpp 与间接消费者 b.mm，排除无关的 c.cpp。
            let header_selected = select_native_commands_with_deps(
                commands.clone(),
                &header_scope("shared.hpp"),
                &root,
                false,
                dep_graph,
            )?;
            let selected_files = header_selected
                .commands
                .iter()
                .map(|c| c.file.to_string_lossy().into_owned())
                .collect::<BTreeSet<_>>();
            assert_eq!(
                selected_files,
                BTreeSet::from(["a.cpp".into(), "b.mm".into()])
            );
            // 反例：若漏掉依赖该头文件的间接消费端 b.mm，完备性校验必须失败。
            let incomplete_tu_set = BTreeSet::from(["a.cpp".to_owned()]);
            let missing_consumer_check = selected_files.is_subset(&incomplete_tu_set);
            assert!(
                !missing_consumer_check,
                "反例检测：漏扫间接包含 shared.hpp 的 b.mm 必须触发失败"
            );

            // FFI bridge 仅选择真正包含 caret_ffi.h 的 a.cpp，不扫描 b.mm 与 c.cpp。
            let bridge_selected = select_native_commands_with_deps(
                commands.clone(),
                &bridge_scope,
                &root,
                false,
                dep_graph,
            )?;
            assert_eq!(bridge_selected.commands.len(), 1);
            assert!(bridge_selected.commands[0].source().ends_with("a.cpp"));

            // 保守回退 1：依赖提取失败 -> 退回全量 3 个 TU。
            let dep_fail_fallback = select_native_commands_with_deps(
                commands.clone(),
                &header_scope("shared.hpp"),
                &root,
                false,
                |entry| {
                    if entry.file == Path::new("c.cpp") {
                        Err("模拟 -MM 失败".into())
                    } else {
                        dep_graph(entry)
                    }
                },
            )?;
            assert_eq!(dep_fail_fallback.commands.len(), 3);

            // 保守回退 2：已删除或不在磁盘的头文件 -> 退回全量 3 个 TU。
            let missing_header_fallback = select_native_commands_with_deps(
                commands.clone(),
                &header_scope("deleted.hpp"),
                &root,
                false,
                dep_graph,
            )?;
            assert_eq!(missing_header_fallback.commands.len(), 3);

            assert_eq!(
                select_native_commands_with_deps(
                    commands.clone(),
                    &all_scope,
                    &root,
                    false,
                    dep_graph
                )?
                .commands
                .len(),
                3
            );
            // 已存在但未登记的源文件不能成功筛空；删除的源文件则无需再分析。
            assert_eq!(
                select_native_commands_with_deps(
                    commands.clone(),
                    &source_scope("unregistered.cpp"),
                    &root,
                    false,
                    dep_graph
                )?
                .commands
                .len(),
                3
            );
            assert!(
                select_native_commands_with_deps(
                    commands.clone(),
                    &source_scope("deleted.cpp"),
                    &root,
                    false,
                    dep_graph
                )?
                .commands
                .is_empty()
            );
            let objcxx = select_native_commands_with_deps(
                commands.clone(),
                &all_scope,
                &root,
                true,
                dep_graph,
            )?;
            assert_eq!(objcxx.commands.len(), 1);
            assert!(objcxx.commands[0].source().ends_with("b.mm"));
            assert!(
                select_native_commands_with_deps(
                    vec![commands[0].clone()],
                    &all_scope,
                    &root,
                    true,
                    dep_graph
                )
                .is_err()
            );
            assert!(
                select_native_commands_with_deps(vec![], &all_scope, &root, false, dep_graph)
                    .is_err()
            );
            Ok(())
        })();
        std::fs::remove_dir_all(root)?;
        result
    }

    #[test]
    fn makefile_dep_parser_handles_spaces_continuations_and_windows_drives()
    -> Result<(), Box<dyn Error>> {
        let base = std::env::temp_dir();
        let depfile = "unit.o: \\\n  foo\\ bar.cpp \\\r\n  C:\\sdk\\header.hpp \\\n  caret_ffi.h\n";
        let deps = parse_makefile_deps(depfile, &base)?;
        assert!(deps.contains(&PathBuf::from("foo bar.cpp")));
        assert!(deps.contains(&PathBuf::from("caret_ffi.h")));
        assert!(
            deps.iter()
                .any(|d| d.to_string_lossy().contains("C:\\sdk\\header.hpp")),
            "{deps:?}"
        );
        Ok(())
    }

    #[test]
    fn clang_tidy_result_cache_hits_and_invalidates_on_config_or_source_changes()
    -> Result<(), Box<dyn Error>> {
        let root = std::env::temp_dir().join(format!("caret-tidy-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cache_dir = root.join("cache");
        std::fs::create_dir_all(&root)?;
        let src = root.join("sample.cpp");
        std::fs::write(&src, "int f() { return 1; }\n")?;
        let commands = vec![CompileCommand {
            directory: root.clone(),
            file: "sample.cpp".into(),
            arguments: Some(vec![
                "clang++".into(),
                "-std=c++20".into(),
                "-c".into(),
                "sample.cpp".into(),
            ]),
            command: None,
        }];
        let preprocess =
            |entry: &CompileCommand| std::fs::read(entry.source()).map_err(|e| e.to_string());
        let invocations = AtomicUsize::new(0);
        let runner = |_: &CompileCommand| -> Result<(), String> {
            invocations.fetch_add(1, Ordering::Relaxed);
            Ok(())
        };

        let make_ctx = |includes_only: bool, config: &'static [u8]| ClangTidyCacheContext {
            includes_only,
            check: true,
            cache_dir: Some(&cache_dir),
            clang_tidy_version: "LLVM 22.1.7",
            config_bytes: config,
            replacements: &[],
        };

        let result = (|| -> Result<(), Box<dyn Error>> {
            let ctx_bugprone = make_ctx(false, b"Checks: bugprone-*");
            let (hits1, ran1) =
                evaluate_clang_tidy_commands(&commands, &ctx_bugprone, preprocess, runner)?;
            assert_eq!((hits1, ran1), (0, 1));

            let (hits2, ran2) =
                evaluate_clang_tidy_commands(&commands, &ctx_bugprone, preprocess, runner)?;
            assert_eq!((hits2, ran2), (1, 0));

            // 改动 NOLINT 注释或源码会破坏缓存命中
            std::fs::write(&src, "int f() { return 1; } // NOLINT\n")?;
            let (hits3, ran3) =
                evaluate_clang_tidy_commands(&commands, &ctx_bugprone, preprocess, runner)?;
            assert_eq!((hits3, ran3), (0, 1));

            // 改动 .clang-tidy 规则同样失效
            let ctx_perf = make_ctx(false, b"Checks: performance-*");
            let (hits4, ran4) =
                evaluate_clang_tidy_commands(&commands, &ctx_perf, preprocess, runner)?;
            assert_eq!((hits4, ran4), (0, 1));
            assert_eq!(invocations.load(Ordering::Relaxed), 3);

            // 失败场景不得写入缓存
            std::fs::write(&src, "int fail() { return 0; }\n")?;
            let ctx_includes = make_ctx(true, b"Checks: bugprone-*");
            let err = evaluate_clang_tidy_commands(&commands, &ctx_includes, preprocess, |_| {
                Err("diagnostic error".into())
            });
            assert!(err.is_err());
            let (hits5, ran5) =
                evaluate_clang_tidy_commands(&commands, &ctx_includes, preprocess, runner)?;
            assert_eq!((hits5, ran5), (0, 1));
            Ok(())
        })();
        std::fs::remove_dir_all(root)?;
        result
    }

    #[test]
    fn lint_rejects_unrecognized_options_without_running_tools() {
        assert!(lint(Some("clippy"), true, true, &["--unknown".into()]).is_err());
        assert!(lint(None, true, true, &["--objcxx-only".into()]).is_err());
        assert!(lint(Some("clippy"), true, true, &["--no-build".into()]).is_err());
        assert!(lint(Some("native-prepare"), true, true, &["--no-build".into()]).is_err());
        assert!(
            lint(
                Some("qmllint"),
                true,
                true,
                &["--no-build".into(), "--no-build".into()]
            )
            .is_err()
        );
    }

    #[test]
    fn driver_args_strip_existing_separator_and_keep_obj_flags() -> Result<(), Box<dyn Error>> {
        let entry = CompileCommand {
            directory: PathBuf::from("/repo/build"),
            file: "src/sample.cpp".into(),
            arguments: Some(vec![
                "C:\\Toolchain\\llvm\\bin\\clang-cl.exe".into(),
                "/c".into(),
                "/FoCMakeFiles\\sample.dir\\sample.cpp.obj".into(),
                "-objcmt-migrate-property".into(),
                "--".into(),
                "src/sample.cpp".into(),
            ]),
            command: None,
        };
        let (compiler, args) = build_driver_args(&entry, &["-MM", "-MG"])?;
        assert!(compiler.to_string_lossy().contains("clang-cl.exe"));
        let expected_source = entry.source();
        assert_eq!(
            args,
            vec![
                "-objcmt-migrate-property",
                "/clang:-MM",
                "/clang:-MG",
                "--",
                expected_source.to_string_lossy().as_ref(),
            ]
        );
        Ok(())
    }
}
