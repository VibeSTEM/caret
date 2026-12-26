//! PR 与本地共用的受影响测试规划和分层执行。
//! `qml_lint` 单独追踪静态 QML 源/bridge 影响，不随全量 Rust/native 测试自动扩大。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::error::Error;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use serde_json::Value;

// 只登记当前 native 模块和真实 CTest 标签。未知模块回退全量。
const NATIVE_LABELS: &[(&str, &[&str])] = &[
    ("i18n", &["cpp", "i18n", "qml"]),
    ("app", &["cpp", "app"]),
    ("adapters", &["qml"]),
    ("viewmodels", &["qml"]),
    ("canvas", &["qml"]),
];

// Rust package 的直接消费端可能跨过 CXX/构建脚本进入 native 测试。
// 新增此类边时同步扩展此表和下面的回归用例。
const RUST_NATIVE_LABELS: &[(&str, &[&str])] = &[
    ("caret-app", &["qml"]),
    ("caret-ffi", &["qml"]),
    ("caret-launcher", &["cpp", "i18n", "qml"]),
];

#[derive(Debug, Default)]
struct Plan {
    code: bool,
    format: bool,
    format_rust: bool,
    format_cpp: bool,
    format_cmake: bool,
    format_qml: bool,
    format_vs: bool,
    cargo_deps: bool,
    rust: bool,
    clippy_needs_ffi: bool,
    clippy_needs_launcher: bool,
    rust_needs_ffi: bool,
    rust_needs_launcher: bool,
    rust_needs_fonts: bool,
    runner_tests: bool,
    cpp: bool,
    cpp_lint: bool,
    cpp_lint_all: bool,
    cpp_format_all: bool,
    cmake: bool,
    cmake_lint_all: bool,
    cmake_format_all: bool,
    layering: bool,
    native: bool,
    qml: bool,
    qml_lint: bool,
    miri: bool,
    sanitize_asan: bool,
    rust_lint_packages: BTreeSet<String>,
    rust_format_packages: BTreeSet<String>,
    bench_packages: BTreeSet<String>,
    packages_l1: BTreeSet<String>,
    packages_l2: BTreeSet<String>,
    native_labels: BTreeSet<String>,
    full: bool,
}

#[derive(Debug, Default)]
pub(super) struct FormatPlan {
    pub(super) rust_packages: BTreeSet<String>,
    pub(super) cpp_all: bool,
    pub(super) cmake_all: bool,
}

#[derive(Debug, Default)]
pub(super) struct ChangedLintPlan {
    pub(super) rust_packages: BTreeSet<String>,
    pub(super) cmake: bool,
    pub(super) cmake_all: bool,
    pub(super) layering: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ChangedLintAction {
    CMake { all: bool },
    Layering,
}

impl ChangedLintPlan {
    pub(super) fn actions(&self) -> Vec<ChangedLintAction> {
        let mut actions = Vec::new();
        if self.cmake {
            actions.push(ChangedLintAction::CMake {
                all: self.cmake_all,
            });
        }
        if self.layering {
            actions.push(ChangedLintAction::Layering);
        }
        actions
    }
}

impl Plan {
    fn packages(&self) -> BTreeSet<String> {
        self.packages_l1.union(&self.packages_l2).cloned().collect()
    }

    fn write_github_outputs(&self, mut output: impl Write) -> Result<(), Box<dyn Error>> {
        let packages = json_array(&self.packages())?;
        let packages_l1 = json_array(&self.packages_l1)?;
        let packages_l2 = json_array(&self.packages_l2)?;
        let native_labels = json_array(&self.native_labels)?;
        writeln!(output, "code={}", self.code)?;
        writeln!(output, "format={}", self.format)?;
        writeln!(output, "format_rust={}", self.format_rust)?;
        writeln!(output, "format_cpp={}", self.format_cpp)?;
        writeln!(output, "format_cmake={}", self.format_cmake)?;
        writeln!(output, "format_qml={}", self.format_qml)?;
        writeln!(output, "format_vs={}", self.format_vs)?;
        writeln!(output, "cargo_deps={}", self.cargo_deps)?;
        writeln!(output, "rust={}", self.rust)?;
        writeln!(output, "clippy_needs_ffi={}", self.clippy_needs_ffi)?;
        writeln!(
            output,
            "clippy_needs_launcher={}",
            self.clippy_needs_launcher
        )?;
        writeln!(output, "rust_needs_ffi={}", self.rust_needs_ffi)?;
        writeln!(output, "rust_needs_launcher={}", self.rust_needs_launcher)?;
        writeln!(output, "rust_needs_fonts={}", self.rust_needs_fonts)?;
        writeln!(
            output,
            "rust_lint_packages={}",
            json_array(&self.rust_lint_packages)?
        )?;
        writeln!(output, "runner_tests={}", self.runner_tests)?;
        writeln!(output, "cpp={}", self.cpp)?;
        writeln!(output, "cpp_lint={}", self.cpp_lint)?;
        writeln!(output, "cpp_lint_all={}", self.cpp_lint_all)?;
        writeln!(output, "cpp_format_all={}", self.cpp_format_all)?;
        writeln!(output, "cmake={}", self.cmake)?;
        writeln!(output, "cmake_lint_all={}", self.cmake_lint_all)?;
        writeln!(output, "cmake_format_all={}", self.cmake_format_all)?;
        writeln!(output, "layering={}", self.layering)?;
        writeln!(output, "native={}", self.native)?;
        writeln!(output, "qml={}", self.qml)?;
        writeln!(output, "qml_lint={}", self.qml_lint)?;
        writeln!(output, "miri={}", self.miri)?;
        writeln!(output, "sanitize_asan={}", self.sanitize_asan)?;
        writeln!(
            output,
            "rust_format_packages={}",
            json_array(&self.rust_format_packages)?
        )?;
        writeln!(
            output,
            "bench_packages={}",
            json_array(&self.bench_packages)?
        )?;
        writeln!(output, "test_packages={packages}")?;
        writeln!(output, "test_packages_l1={packages_l1}")?;
        writeln!(output, "test_packages_l2={packages_l2}")?;
        writeln!(output, "native_labels={native_labels}")?;
        writeln!(output, "full_tests={}", self.full)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct Package {
    manifest: PathBuf,
    targets: Vec<PathBuf>,
    has_bench: bool,
    dependencies: Vec<String>,
}

type Packages = BTreeMap<String, Package>;

/// 共享配置或构建输入改变时扫描全部消费端；源文件、头文件与 CXX bridge 按依赖收敛到受影响 TU。
#[derive(Debug, PartialEq, Eq)]
pub(super) enum NativeLintScope {
    All {
        reason: String,
    },
    Targeted {
        sources: BTreeSet<String>,
        headers: BTreeSet<String>,
        bridge_headers: BTreeSet<String>,
        reason: String,
    },
}

impl NativeLintScope {
    pub(super) fn is_empty(&self) -> bool {
        matches!(
            self,
            Self::Targeted {
                sources,
                headers,
                bridge_headers,
                ..
            } if sources.is_empty() && headers.is_empty() && bridge_headers.is_empty()
        )
    }

    pub(super) fn reason(&self) -> &str {
        match self {
            Self::All { reason } | Self::Targeted { reason, .. } => reason,
        }
    }
}

pub(super) fn native_lint_scope() -> Result<NativeLintScope, Box<dyn Error>> {
    if force_full_scope() {
        return Ok(NativeLintScope::All {
            reason: "CARET_FORCE_FULL=true 强制全量扫描".to_owned(),
        });
    }
    let root = repository_root()?;
    let paths = changed_paths()?;
    if make_plan(&paths, &root)?.cpp_lint_all {
        return Ok(NativeLintScope::All {
            reason: "全局静态分析配置或未知全量路径触发全量扫描".to_owned(),
        });
    }
    Ok(native_scope_for_paths(&paths, &root))
}

fn native_scope_for_paths(paths: &[String], root: &Path) -> NativeLintScope {
    for path in paths {
        if Path::new(path)
            .file_name()
            .is_some_and(|name| name == ".clang-tidy")
        {
            return NativeLintScope::All {
                reason: "修改了 .clang-tidy 全局规则配置".to_owned(),
            };
        }
        if path == "Cargo.toml"
            || path == "Cargo.lock"
            || path == "rust-toolchain.toml"
            || path.starts_with(".cargo/")
            || path.starts_with("crates/caret-build/")
            || path.starts_with("crates/launcher/")
            || path == "crates/caret-ffi/Cargo.toml"
            || path == "crates/caret-ffi/build.rs"
        {
            return NativeLintScope::All {
                reason: format!("修改了共享构建或 FFI 清单输入 {path}"),
            };
        }
    }

    let mut sources = BTreeSet::new();
    let mut headers = BTreeSet::new();
    let mut bridge_headers = BTreeSet::new();
    let mut touched_ffi_rust = false;

    for path in paths {
        let candidate = Path::new(path);
        if caret_build::database::is_source(candidate) {
            sources.insert(path.clone());
        } else if caret_build::database::is_header(candidate) {
            headers.insert(path.clone());
        } else if path.starts_with("crates/caret-ffi/") && path.ends_with(".rs") {
            touched_ffi_rust = true;
            if ffi_rust_path_affects_bridge(path, root) {
                bridge_headers.insert("caret_ffi.h".to_owned());
                bridge_headers.insert("lib.rs.h".to_owned());
            }
        }
    }

    let reason = if !sources.is_empty() && (!headers.is_empty() || !bridge_headers.is_empty()) {
        "同时修改了 C++/Objective-C++ 源文件与头文件或 FFI bridge，合并直接与反向 include 依赖"
            .to_owned()
    } else if !bridge_headers.is_empty() {
        "修改了 #[cxx::bridge] 定义，仅检查包含 caret_ffi.h / lib.rs.h 的消费端翻译单元".to_owned()
    } else if !headers.is_empty() {
        format!(
            "修改了 {} 个头文件（{}），按头文件反向依赖筛选消费端翻译单元",
            headers.len(),
            display_set(&headers)
        )
    } else if !sources.is_empty() {
        format!(
            "仅修改了 {} 个直接 C++/Objective-C++ 源文件（跳过无关翻译单元）",
            sources.len()
        )
    } else if touched_ffi_rust {
        "caret-ffi 仅改动纯 Rust 实现（未影响桥接头或构建脚本），无需扫描 C++ 翻译单元".to_owned()
    } else {
        "当前变更不含 C++/Objective-C++ 或头文件输入".to_owned()
    };

    NativeLintScope::Targeted {
        sources,
        headers,
        bridge_headers,
        reason,
    }
}

fn ffi_rust_path_affects_bridge(path: &str, root: &Path) -> bool {
    if path == "crates/caret-ffi/src/lib.rs" || path == "crates/caret-ffi/build.rs" {
        return true;
    }
    let full = root.join(path);
    if !full.is_file() {
        // 已删除或无法定位的文件可能曾包含 #[cxx::bridge]，保守视为影响生成头。
        return true;
    }
    std::fs::read_to_string(&full)
        .map(|content| content.contains("cxx::bridge"))
        .unwrap_or(true)
}

fn ffi_path_requires_cpp_lint(path: &str, root: &Path) -> bool {
    let candidate = Path::new(path);
    path == "crates/caret-ffi/Cargo.toml"
        || path == "crates/caret-ffi/build.rs"
        || caret_build::database::is_header(candidate)
        || caret_build::database::is_source(candidate)
        || (path.ends_with(".rs") && ffi_rust_path_affects_bridge(path, root))
}

pub(super) fn is_cmake_path(path: &str) -> bool {
    let candidate = Path::new(path);
    candidate
        .file_name()
        .is_some_and(|name| name == "CMakeLists.txt")
        || candidate.extension().is_some_and(|ext| ext == "cmake")
}

fn parse_print_plan_args(
    arguments: &[String],
) -> Result<(bool, Option<&str>, &str), Box<dyn Error>> {
    match arguments {
        [] => Ok((false, None, "HEAD")),
        [ci] if ci == "--ci" => Ok((true, None, "HEAD")),
        [ci, base_flag, base]
            if ci == "--ci" && base_flag == "--base" && !base.trim().is_empty() =>
        {
            Ok((true, Some(base.as_str()), "HEAD"))
        }
        [ci, base_flag, base, head_flag, head]
            if ci == "--ci"
                && base_flag == "--base"
                && head_flag == "--head"
                && !base.trim().is_empty()
                && !head.trim().is_empty() =>
        {
            Ok((true, Some(base.as_str()), head.as_str()))
        }
        _ => Err(
            "用法：cargo test-plan [--ci [--base <ref> [--head <ref>]]]；默认比较 origin/main 与当前工作树"
                .into(),
        ),
    }
}

pub(super) fn print_plan(arguments: Vec<String>) -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let (ci_input, base_ref, head_ref) = parse_print_plan_args(&arguments)?;
    let paths = if ci_input {
        if let Some(base) = base_ref {
            yuki_xtask::test_scope::collect_diff_paths(&crate::paths::project()?, base, head_ref)?
        } else {
            let mut input = String::new();
            io::stdin().read_to_string(&mut input)?;
            input.lines().map(str::to_owned).collect::<Vec<_>>()
        }
    } else {
        local_changed_paths(&root, "origin/main")?
    };
    let plan = if paths.is_empty() && !ci_input {
        Plan::default()
    } else {
        make_plan(&paths, &root)?
    };
    write_plan_output(&plan, &paths, ci_input, io::stdout().lock())?;
    eprintln!(
        "测试选择：L1={}；L2={}；CTest labels={}；完整回退={}",
        display_set(&plan.packages_l1),
        display_set(&plan.packages_l2),
        display_set(&plan.native_labels),
        plan.full
    );
    Ok(())
}

fn write_plan_output(
    plan: &Plan,
    paths: &[String],
    ci_input: bool,
    mut output: impl Write,
) -> Result<(), Box<dyn Error>> {
    plan.write_github_outputs(&mut output)?;
    if ci_input {
        writeln!(output, "full_scope={}", paths.is_empty())?;
    }
    writeln!(output, "changed_paths={}", serde_json::to_string(paths)?)?;
    Ok(())
}

/// Returns changed paths from CI's shared selector output or the local Git diff.
pub(super) fn changed_paths() -> Result<Vec<String>, Box<dyn Error>> {
    if let Some(paths) = std::env::var_os("CARET_CHANGED_PATHS_JSON") {
        let paths: Vec<String> = serde_json::from_str(&paths.to_string_lossy())?;
        if paths.iter().any(|path| path.is_empty()) {
            return Err("变更路径列表包含空路径".into());
        }
        return Ok(paths);
    }
    local_changed_paths(&repository_root()?, "origin/main")
}

pub(super) fn qml_lint_needed() -> Result<bool, Box<dyn Error>> {
    if force_full_scope() {
        return Ok(true);
    }
    let root = repository_root()?;
    Ok(make_plan(&changed_paths()?, &root)?.qml_lint)
}

pub(super) fn force_full_scope() -> bool {
    std::env::var("CARET_FORCE_FULL").is_ok_and(|value| value.eq_ignore_ascii_case("true"))
}

/// Returns the Cargo package closure affected by changed Rust code.
pub(super) fn changed_lint_packages() -> Result<BTreeSet<String>, Box<dyn Error>> {
    let root = repository_root()?;
    let paths = changed_paths()?;
    if force_full_scope() {
        return Ok(cargo_packages(&root)?.keys().cloned().collect());
    }
    Ok(make_plan(&paths, &root)?.rust_lint_packages)
}

/// 本地增量 lint 与 CI 共用同一份 selector 计划，避免某个域只在 CI 执行。
pub(super) fn changed_lint_plan(
    paths: &[String],
    root: &Path,
) -> Result<ChangedLintPlan, Box<dyn Error>> {
    let plan = make_plan(paths, root)?;
    Ok(ChangedLintPlan {
        rust_packages: plan.rust_lint_packages,
        cmake: plan.cmake,
        cmake_all: plan.cmake_lint_all,
        layering: plan.layering,
    })
}

/// 从同一批路径生成一次计划，供各格式检查共用。
pub(super) fn changed_format_plan(
    paths: &[String],
    root: &Path,
) -> Result<FormatPlan, Box<dyn Error>> {
    if paths.is_empty() {
        return Ok(FormatPlan::default());
    }
    let plan = make_plan(paths, root)?;
    Ok(FormatPlan {
        rust_packages: plan.rust_format_packages,
        cpp_all: plan.cpp_format_all,
        cmake_all: plan.cmake_format_all,
    })
}

#[cfg(test)]
fn is_rust_package_path(path: &str) -> bool {
    path.starts_with("crates/")
        || path.starts_with("tests/rust/")
        || path.starts_with("tests/integration/")
        || (path.starts_with("tests/performance/rust/cpu/") && path.ends_with(".rs"))
        || matches!(
            path,
            "Cargo.toml" | "Cargo.lock" | "rust-toolchain.toml" | "rustfmt.toml" | ".rustfmt.toml"
        )
        || path.starts_with(".cargo/")
        || path.ends_with("/Cargo.toml")
}

pub(super) fn run_scope(arguments: Vec<String>) -> Result<(), Box<dyn Error>> {
    let (scope, base) = parse_scope_args(arguments)?;
    let root = repository_root()?;
    let paths = local_changed_paths(&root, &base)?;
    if paths.is_empty() {
        println!("本地测试范围：{scope}\n工作树相对 {base} 没有变更，无需运行受影响测试。");
        return Ok(());
    }
    let plan = make_plan(&paths, &root)?;
    println!("本地测试范围：{scope}\n变更路径：{}", paths.len());
    plan.write_github_outputs(io::stdout().lock())?;

    let selected = selected_packages(&scope, &plan)?;
    run_rust_packages_set(&selected)?;
    // 全范围验证仍检查调度器自身，即使没有选中文档集成测试所在的包。
    if scope == "all" && plan.rust && !selected.contains("caret-xtask") {
        let mut command = cargo_nextest_command([
            "nextest".to_owned(),
            "run".to_owned(),
            "--locked".to_owned(),
            "--package".to_owned(),
            "caret-xtask".to_owned(),
            "--bin".to_owned(),
            "caret-xtask".to_owned(),
        ])?;
        command.status_checked("caret-xtask 自测")?;
    }

    let run_native = scope_runs_native(&scope, &plan);
    if run_native {
        run_cargo(["build", "--locked", "--package", "caret-launcher"])?;
        let mut command = cargo_command([
            "test",
            "--locked",
            "--package",
            "caret-tests",
            "--test",
            "native",
        ])?;
        if !plan.full && !plan.native_labels.is_empty() {
            command.env("CARET_TEST_CTEST_LABELS", label_regex(&plan.native_labels));
        }
        command.status_checked("受影响的 native/QML 测试")?;
    }
    Ok(())
}

/// 执行 `cargo test-plan` 输出的 package 列表；CI 传入合并后的 `test_packages` JSON 或 `--workspace`，本地传入对应集合。
pub(super) fn run_rust_packages(arguments: Vec<String>) -> Result<(), Box<dyn Error>> {
    let argument = arguments
        .first()
        .ok_or("用法：cargo run -p caret-xtask -- test-rust '<JSON package list>|--workspace'")?;
    if arguments.len() != 1 {
        return Err("test-rust 只接受一个 JSON package 列表或 --workspace".into());
    }
    if argument == "--workspace" {
        let mut command = cargo_nextest_command(workspace_rust_invocation())?;
        return command.status_checked("全量 workspace Rust 测试");
    }
    let packages: Vec<String> = serde_json::from_str(argument)?;
    if packages.iter().any(String::is_empty) {
        return Err("Rust package 列表包含空名称".into());
    }
    let packages = packages.into_iter().collect();
    run_rust_packages_set(&packages)
}

fn workspace_rust_invocation() -> Vec<String> {
    vec![
        "nextest".to_owned(),
        "run".to_owned(),
        "--locked".to_owned(),
        "--workspace".to_owned(),
        "-E".to_owned(),
        "not (package(caret-tests) & binary(native))".to_owned(),
    ]
}

fn run_rust_packages_set(packages: &BTreeSet<String>) -> Result<(), Box<dyn Error>> {
    println!("Rust 测试 package：{}", display_set(packages));
    for arguments in rust_test_invocations(packages) {
        let mut command = cargo_nextest_command(arguments)?;
        command.status_checked("受影响的 Rust 测试")?;
    }
    Ok(())
}

fn cargo_nextest_command(
    arguments: impl IntoIterator<Item = String>,
) -> Result<Command, Box<dyn Error>> {
    let nextest = crate::command::ensure_cargo_nextest()?;
    let nextest_bin = nextest
        .parent()
        .ok_or("cargo-nextest 路径缺少父目录")?
        .to_path_buf();
    let env = caret_build::prepend_path(Vec::new(), vec![nextest_bin])?;
    let mut command = cargo_command(arguments)?;
    command.envs(env);
    Ok(command)
}

fn rust_test_invocations(packages: &BTreeSet<String>) -> Vec<Vec<String>> {
    if packages.is_empty() {
        return Vec::new();
    }
    let mut arguments = vec![
        "nextest".to_owned(),
        "run".to_owned(),
        "--locked".to_owned(),
    ];
    for package in packages {
        arguments.extend(["--package".to_owned(), package.clone()]);
    }
    if packages.contains("caret-tests") {
        arguments.extend([
            "-E".to_owned(),
            "not (package(caret-tests) & binary(native))".to_owned(),
        ]);
    }
    vec![arguments]
}

fn parse_scope_args(arguments: Vec<String>) -> Result<(String, String), Box<dyn Error>> {
    let mut args = arguments.into_iter();
    let scope = args
        .next()
        .ok_or("用法：cargo test-scope <l1|l2|all> [--base <ref>]")?;
    if !matches!(scope.as_str(), "l1" | "l2" | "all") {
        return Err("范围须为 l1、l2 或 all".into());
    }
    let mut base = "origin/main".to_owned();
    while let Some(argument) = args.next() {
        if argument == "--base" {
            base = args.next().ok_or("--base 后缺少 Git ref")?;
        } else {
            return Err(format!("未知 test-scope 参数：{argument}").into());
        }
    }
    Ok((scope, base))
}

fn selected_packages(scope: &str, plan: &Plan) -> Result<BTreeSet<String>, Box<dyn Error>> {
    if plan.full {
        return Ok(plan.packages());
    }
    match scope {
        "l1" => Ok(plan.packages_l1.clone()),
        "l2" => Ok(plan.packages_l2.clone()),
        "all" => Ok(plan.packages()),
        _ => Err("范围须为 l1、l2 或 all".into()),
    }
}

fn scope_runs_native(scope: &str, plan: &Plan) -> bool {
    plan.full || (scope != "l1" && (plan.native || plan.qml))
}

fn local_changed_paths(root: &Path, base: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let merge_base = git_output(root, ["merge-base", base, "HEAD"])?;
    let mut paths = BTreeSet::new();
    for args in [
        vec![
            "diff",
            "--no-renames",
            "--name-only",
            merge_base.trim(),
            "HEAD",
        ],
        vec!["diff", "--no-renames", "--name-only", "HEAD"],
        vec!["diff", "--cached", "--no-renames", "--name-only"],
        vec!["ls-files", "--others", "--exclude-standard"],
    ] {
        let output = git_output_vec(root, args.into_iter().map(str::to_owned).collect())?;
        paths.extend(
            output
                .lines()
                .filter(|path| !path.is_empty())
                .map(str::to_owned),
        );
    }
    Ok(paths.into_iter().collect())
}

fn make_plan(paths: &[String], root: &Path) -> Result<Plan, Box<dyn Error>> {
    let mut plan = Plan::default();
    if !paths.is_empty() && paths.iter().all(|path| is_document_path(path)) {
        return Ok(plan);
    }

    // 先分类路径的直接影响，再扩展依赖并推导任务开关。
    let packages = cargo_packages(root)?;
    let all_packages = packages.keys().cloned().collect::<BTreeSet<_>>();
    let reverse = reverse_dependencies(&packages);
    let mut changed_packages = BTreeSet::new();
    let mut rust_source_packages = BTreeSet::new();
    let mut native_dependency_changed = false;
    let all_native_labels = all_native_labels();
    plan.full = paths.is_empty();
    if paths.is_empty() {
        plan.cargo_deps = true;
        plan.rust = true;
        plan.cpp = true;
        plan.cpp_lint = true;
        plan.cpp_lint_all = true;
        plan.cpp_format_all = true;
        plan.cmake = true;
        plan.cmake_lint_all = true;
        plan.cmake_format_all = true;
        plan.native = true;
        plan.qml = true;
        plan.qml_lint = true;
    }

    for path in paths {
        if is_document_path(path) {
            continue;
        }
        if matches!(
            Path::new(path).file_name().and_then(|name| name.to_str()),
            Some(".clang-format" | ".clang-tidy" | ".cmake-format.py")
        ) {
            // 工具配置只扩展对应工具的作用域，不广播到其它质量检查。
            plan.cpp |= matches!(
                Path::new(path).file_name().and_then(|name| name.to_str()),
                Some(".clang-format" | ".clang-tidy")
            );
            plan.cpp_format_all |= Path::new(path)
                .file_name()
                .is_some_and(|name| name == ".clang-format");
            plan.cpp_lint |= matches!(
                Path::new(path).file_name().and_then(|name| name.to_str()),
                Some(".clang-tidy")
            );
            plan.cpp_lint_all |= Path::new(path)
                .file_name()
                .is_some_and(|name| name == ".clang-tidy");
            plan.cmake |= path.ends_with(".cmake-format.py");
            plan.cmake_lint_all |= path.ends_with(".cmake-format.py");
            plan.cmake_format_all |= path.ends_with(".cmake-format.py");
            plan.layering |= path.ends_with(".cmake-format.py");
            continue;
        }
        if matches!(
            path.as_str(),
            ".github/workflows/ci.yml" | ".github/actions/changed-paths/action.yml"
        ) {
            // CI 路由变化由 runner 自测覆盖，不启动无关源码检查。
            plan.runner_tests = true;
            continue;
        }
        if path == "Cargo.toml"
            || path == "Cargo.lock"
            || path == "rust-toolchain.toml"
            || path.starts_with(".cargo/")
        {
            // 工作区依赖锁、目标配置和 toolchain 均可能改变 CXX/native 产物。
            plan.full = true;
            plan.rust = true;
            plan.cpp = true;
            plan.cmake = true;
            plan.layering = true;
            plan.cargo_deps = true;
            changed_packages.extend(all_packages.iter().cloned());
            rust_source_packages.extend(all_packages.iter().cloned());
            continue;
        }
        if path == "deny.toml" {
            plan.cargo_deps = true;
            continue;
        }
        if path == "tests/Cargo.toml" {
            plan.cargo_deps = true;
            plan.rust = true;
            plan.layering = true;
            if let Some(package) = package_for_path(path, &packages, root) {
                rust_source_packages.insert(package.clone());
                changed_packages.insert(package);
            } else {
                plan.full = true;
                plan.qml = true;
                plan.qml_lint = true;
                plan.cpp = true;
                plan.cpp_lint = true;
                plan.cmake = true;
                rust_source_packages.extend(all_packages.iter().cloned());
            }
            continue;
        }
        if path.ends_with("/Cargo.toml") {
            plan.cargo_deps = true;
            plan.rust = true;
            plan.layering = true;
            if let Some(package) = package_for_path(path, &packages, root) {
                apply_rust_package_native_flags(
                    &mut plan,
                    &package,
                    path,
                    root,
                    &mut native_dependency_changed,
                );
                rust_source_packages.insert(package.clone());
                changed_packages.insert(package);
            } else {
                plan.full = true;
                plan.native = true;
                plan.qml = true;
                plan.qml_lint = true;
                plan.cpp = true;
                plan.cmake = true;
                rust_source_packages.extend(all_packages.iter().cloned());
                changed_packages.extend(all_packages.iter().cloned());
            }
            continue;
        }
        if path.starts_with("crates/caret-xtask/src/") {
            plan.rust = true;
            plan.runner_tests = true;
            changed_packages.insert("caret-xtask".into());
            rust_source_packages.insert("caret-xtask".into());
            if path == "crates/caret-xtask/src/layering.rs" {
                plan.layering = true;
            }
            if path == "crates/caret-xtask/src/build.rs" {
                plan.native = true;
                plan.native_labels.extend(all_native_labels.iter().cloned());
            }
            continue;
        }
        if path.starts_with("crates/") || path.starts_with("tests/rust/") {
            plan.rust = true;
            if let Some(package) = package_for_path(path, &packages, root) {
                apply_rust_package_native_flags(
                    &mut plan,
                    &package,
                    path,
                    root,
                    &mut native_dependency_changed,
                );
                rust_source_packages.insert(package.clone());
                changed_packages.insert(package);
            } else {
                plan.full = true;
                plan.native = true;
                plan.qml = true;
                plan.qml_lint = true;
                plan.cpp = true;
                plan.cmake = true;
                rust_source_packages.extend(all_packages.iter().cloned());
                changed_packages.extend(all_packages.iter().cloned());
            }
            continue;
        }
        if path.starts_with("tests/performance/rust/cpu/") && path.ends_with(".rs") {
            plan.rust = true;
            if let Some(package) = package_for_path(path, &packages, root) {
                apply_rust_package_native_flags(
                    &mut plan,
                    &package,
                    path,
                    root,
                    &mut native_dependency_changed,
                );
                rust_source_packages.insert(package.clone());
                changed_packages.insert(package);
            } else {
                plan.full = true;
                plan.native = true;
                plan.qml = true;
                plan.qml_lint = true;
                plan.cpp = true;
                plan.cpp_lint = true;
                plan.cmake = true;
                rust_source_packages.extend(all_packages.iter().cloned());
                changed_packages.extend(all_packages.iter().cloned());
            }
            continue;
        }
        if path.starts_with("tests/performance/qt/") {
            // Qt 基准目标在 nightly 手动构建；日常 PR 仅格式化源码，不运行基准或 native 测试。
            let source = Path::new(path);
            plan.format |= caret_build::database::is_source(source)
                || caret_build::database::is_header(source);
            continue;
        }
        if path.starts_with("tests/integration/") {
            plan.rust = true;
            plan.native = true;
            if let Some(package) = package_for_path(path, &packages, root) {
                rust_source_packages.insert(package.clone());
                changed_packages.insert(package);
            } else {
                plan.full = true;
                plan.qml = true;
            }
            plan.native_labels.extend(all_native_labels.iter().cloned());
            continue;
        }
        if path.starts_with("tests/cpp/") || path.starts_with("native/") {
            plan.native = true;
            plan.cpp = true;
            plan.cpp_lint |= caret_build::database::is_header(Path::new(path))
                || caret_build::database::is_source(Path::new(path));
            plan.cmake |= is_cmake_path(path);
            plan.layering |= is_cmake_path(path);
            let parts = Path::new(path)
                .components()
                .filter_map(|part| part.as_os_str().to_str())
                .collect::<Vec<_>>();
            if parts.len() >= 3 && parts[0] == "native" {
                if parts[1] == "performance" {
                    plan.full = true;
                    plan.native_labels.extend(all_native_labels.iter().cloned());
                } else if let Some((_, labels)) =
                    NATIVE_LABELS.iter().find(|(module, _)| *module == parts[1])
                {
                    plan.native_labels
                        .extend(labels.iter().map(|label| (*label).to_owned()));
                    plan.qml_lint |= native_header_affects_qml_typeinfo(path);
                } else {
                    plan.full = true;
                    plan.qml_lint = true;
                    plan.native_labels.extend(all_native_labels.iter().cloned());
                }
            } else if path.starts_with("native/") {
                plan.full = true;
                plan.cmake = true;
                plan.native_labels.extend(all_native_labels.iter().cloned());
            } else if path.starts_with("tests/cpp/i18n/") {
                plan.native_labels.insert("cpp".to_owned());
            } else if path.starts_with("tests/cpp/shell/") {
                plan.qml = true;
                plan.native_labels.insert("qml".to_owned());
            } else if path.starts_with("tests/cpp/") {
                plan.full = true;
                plan.cpp_lint = true;
                plan.qml_lint = true;
                plan.native_labels.extend(all_native_labels.iter().cloned());
            }
            continue;
        }
        if path.starts_with("tests/fixtures/") || path.starts_with("tests/support/") {
            plan.full = true;
            plan.rust = true;
            plan.native = true;
            plan.qml = true;
            plan.qml_lint |= path.ends_with(".qml");
            plan.cpp |= caret_build::database::is_header(Path::new(path))
                || caret_build::database::is_source(Path::new(path));
            plan.cpp_lint |= caret_build::database::is_header(Path::new(path))
                || caret_build::database::is_source(Path::new(path));
            plan.cmake |= is_cmake_path(path);
            changed_packages.extend(all_packages.iter().cloned());
            plan.native_labels.extend(all_native_labels.iter().cloned());
            continue;
        }
        if path.starts_with("qml/Themes/") && path.ends_with(".vs") {
            plan.rust = true;
            changed_packages.insert("caret-app".into());
            plan.qml = true;
            plan.native = true;
            plan.native_labels.insert("qml".to_owned());
            continue;
        }
        if path.starts_with("qml/")
            || path.starts_with("tests/qml/")
            || path.starts_with("prototypes/shell/")
        {
            plan.qml = true;
            plan.qml_lint = true;
            plan.cmake |= is_cmake_path(path);
            plan.layering |= is_cmake_path(path);
            plan.cpp |= is_cmake_path(path);
            plan.native = true;
            plan.native_labels.insert("qml".to_owned());
            continue;
        }
        if path.starts_with("resources/") {
            plan.full = true;
            plan.rust = true;
            plan.native = true;
            plan.qml = true;
            changed_packages.extend(all_packages.iter().cloned());
            plan.native_labels.extend(all_native_labels.iter().cloned());
            continue;
        }
        // 新增/未登记路径保守回退，避免选择器落后时 CI 假绿。
        plan.full = true;
        plan.qml_lint = true;
        plan.rust = true;
        plan.cpp = true;
        plan.cpp_lint = true;
        plan.cpp_lint_all = true;
        plan.cmake = true;
        plan.cmake_lint_all = true;
        plan.cpp_format_all = true;
        plan.cmake_format_all = true;
        plan.layering = true;
        plan.native = true;
        plan.qml = true;
        plan.cargo_deps = true;
        changed_packages.extend(all_packages.iter().cloned());
        rust_source_packages.extend(all_packages.iter().cloned());
        plan.native_labels.extend(all_native_labels.iter().cloned());
    }

    expand_dependency_impacts(
        &mut plan,
        paths,
        &changed_packages,
        &all_packages,
        &reverse,
        native_dependency_changed,
    );
    // --benches 也会构建普通 lib/bin 的测试入口；这些入口由后续 nextest 覆盖。
    plan.bench_packages = plan
        .packages_l1
        .union(&plan.packages_l2)
        .filter(|name| packages.get(*name).is_some_and(|package| package.has_bench))
        .cloned()
        .collect();
    derive_ci_flags(&mut plan, paths, all_packages, rust_source_packages);
    Ok(plan)
}

/// 根据 Cargo 反向依赖扩展受影响的包与 Native 消费者。
fn expand_dependency_impacts(
    plan: &mut Plan,
    paths: &[String],
    changed_packages: &BTreeSet<String>,
    all_packages: &BTreeSet<String>,
    reverse: &BTreeMap<String, BTreeSet<String>>,
    native_dependency_changed: bool,
) {
    let all_native_labels = all_native_labels();
    if plan.full {
        plan.packages_l2 = all_packages.clone();
        plan.native_labels = all_native_labels;
    } else {
        plan.packages_l1 = changed_packages.clone();
        let mut affected = dependency_closure(changed_packages.clone(), reverse);
        if !native_dependency_changed && !changed_packages.contains("caret-launcher") {
            // 纯 Rust 改动无需构建 launcher 的 Qt/CMake 树；仍编译其他直接消费者。
            affected.remove("caret-launcher");
        }
        if !affected.is_empty() {
            plan.rust = true;
        }
        if native_dependency_changed {
            for (package, labels) in RUST_NATIVE_LABELS {
                if affected.contains(*package) {
                    plan.native = true;
                    plan.qml |= labels.contains(&"qml");
                    plan.native_labels
                        .extend(labels.iter().map(|label| (*label).to_owned()));
                }
            }
        }
        if changed_packages.iter().any(|name| name == "caret-build")
            && paths
                .iter()
                .any(|path| path.starts_with("crates/caret-build/"))
        {
            plan.full = true;
            plan.cpp = true;
            plan.cmake = true;
            plan.layering = true;
            plan.native = true;
            plan.qml = true;
            plan.qml_lint |= changed_packages.contains("caret-build");
            plan.packages_l1.clear();
            plan.packages_l2 = all_packages.clone();
            plan.native_labels = all_native_labels;
        } else {
            plan.packages_l2 = affected.difference(&plan.packages_l1).cloned().collect();
        }
    }
}

fn is_cpp_format_path(path: &str) -> bool {
    let candidate = Path::new(path);
    (caret_build::database::is_source(candidate) || caret_build::database::is_header(candidate))
        && [
            "native",
            "tests/cpp",
            "tests/qml",
            "tests/performance",
            "tests/support",
            "crates/caret-ffi/src",
            "crates/caret-ffi/include",
        ]
        .iter()
        .any(|directory| candidate.starts_with(directory))
}

fn is_cmake_format_path(path: &str) -> bool {
    let candidate = Path::new(path);
    is_cmake_path(path)
        && ["native", "qml", "tools"]
            .iter()
            .any(|directory| candidate.starts_with(directory))
}

fn is_qml_format_path(path: &str) -> bool {
    let candidate = Path::new(path);
    candidate.extension().is_some_and(|ext| ext == "qml")
        && ["qml", "tests/qml", "tests/fixtures/qml"]
            .iter()
            .any(|directory| candidate.starts_with(directory))
}

fn is_vs_format_path(path: &str) -> bool {
    let candidate = Path::new(path);
    candidate.extension().is_some_and(|ext| ext == "vs")
        && ["crates", "resources", "qml/Themes"]
            .iter()
            .any(|directory| candidate.starts_with(directory))
        && candidate
            .components()
            .all(|part| part.as_os_str() != "fixtures")
}

/// 根据直接变更与依赖影响推导 CI 开关和包清单。
fn derive_ci_flags(
    plan: &mut Plan,
    paths: &[String],
    all_packages: BTreeSet<String>,
    mut rust_source_packages: BTreeSet<String>,
) {
    if plan.full {
        // 完整回退必须同步唤起每个域对应的 CI job，不能只扩大测试列表。
        plan.cargo_deps = true;
        plan.rust = true;
        plan.layering = true;
        plan.native = true;
        plan.qml = true;
    }
    plan.cpp |= plan.native_labels.contains("cpp");
    plan.qml |= plan.native_labels.contains("qml");
    if paths.is_empty() {
        rust_source_packages.extend(all_packages);
    }
    plan.rust_lint_packages = rust_source_packages.clone();
    plan.rust_format_packages = rust_source_packages;
    let packages_union = plan.packages();
    plan.clippy_needs_ffi = plan.rust_lint_packages.contains("caret-ffi")
        || plan.rust_lint_packages.contains("caret-launcher");
    plan.clippy_needs_launcher = plan.rust_lint_packages.contains("caret-launcher");
    plan.rust_needs_ffi =
        packages_union.contains("caret-ffi") || packages_union.contains("caret-launcher");
    plan.rust_needs_launcher = packages_union.contains("caret-launcher");
    plan.rust_needs_fonts = packages_union.iter().any(|package| {
        matches!(
            package.as_str(),
            "caret-layout"
                | "caret-engine"
                | "caret-app"
                | "caret-ffi"
                | "caret-tests"
                | "caret-launcher"
        )
    });
    plan.miri = plan.full
        || packages_union.contains("caret-app")
        || paths
            .iter()
            .any(|path| path == "crates/caret-xtask/src/miri.rs");
    plan.sanitize_asan = plan.full
        || plan.native
        || plan.cpp
        || !plan.native_labels.is_empty()
        || paths
            .iter()
            .any(|path| path == "crates/caret-xtask/src/sanitize.rs");
    let all_paths_empty = paths.is_empty();
    plan.code = plan.rust || plan.cpp || plan.cmake || plan.native || plan.qml;
    plan.format_rust = all_paths_empty || !plan.rust_format_packages.is_empty();
    plan.format_cpp =
        all_paths_empty || plan.cpp_format_all || paths.iter().any(|path| is_cpp_format_path(path));
    plan.format_cmake = all_paths_empty
        || plan.cmake_format_all
        || paths.iter().any(|path| is_cmake_format_path(path));
    plan.format_qml = all_paths_empty || paths.iter().any(|path| is_qml_format_path(path));
    plan.format_vs = all_paths_empty || paths.iter().any(|path| is_vs_format_path(path));
    plan.format |= plan.code
        || plan.format_rust
        || plan.format_cpp
        || plan.format_cmake
        || plan.format_qml
        || plan.format_vs;
}

fn apply_rust_package_native_flags(
    plan: &mut Plan,
    package: &str,
    path: &str,
    root: &Path,
    native_dependency_changed: &mut bool,
) {
    plan.qml_lint |= package_path_affects_qml_bridge(package, path);
    plan.cpp |= package == "caret-ffi"
        || package == "caret-build"
        || (package == "caret-launcher" && path.ends_with("/build.rs"));
    plan.cpp_lint |= (package == "caret-ffi" && ffi_path_requires_cpp_lint(path, root))
        || package == "caret-build"
        || (package == "caret-launcher" && path.ends_with("/build.rs"));
    plan.cmake |=
        package == "caret-build" || (package == "caret-launcher" && path.ends_with("/build.rs"));
    *native_dependency_changed |= package_path_requires_native_tests(package, path);
}

fn package_path_affects_qml_bridge(package: &str, path: &str) -> bool {
    match package {
        "caret-ffi" | "caret-build" => true,
        "caret-launcher" => path.ends_with("/build.rs"),
        "caret-app" => path.starts_with("crates/caret-app/src/settings/theme"),
        _ => false,
    }
}

fn native_header_affects_qml_typeinfo(path: &str) -> bool {
    matches!(
        path,
        "native/adapters/document_path_adapter.hpp"
            | "native/adapters/platform_fonts.hpp"
            | "native/adapters/window_chrome_metrics.hpp"
            | "native/viewmodels/theme/theme_view_model.hpp"
            | "native/viewmodels/settings/preferences_view_model.hpp"
            | "native/viewmodels/settings/settings_dialog_controller.hpp"
            | "native/viewmodels/document/layout_view_model.hpp"
            | "native/canvas/document_canvas.hpp"
            | "native/canvas/document_units.hpp"
            | "native/canvas/canvas_policy.hpp"
    )
}

fn package_path_requires_native_tests(package: &str, path: &str) -> bool {
    match package {
        "caret-ffi" | "caret-build" | "caret-launcher" => true,
        "caret-app" => path.starts_with("crates/caret-app/src/settings/"),
        _ => false,
    }
}

fn cargo_packages(root: &Path) -> Result<Packages, Box<dyn Error>> {
    #[cfg(test)]
    if let Ok(repo_root) = crate::paths::repository_root()
        && root == repo_root
    {
        static REPO_PACKAGES: std::sync::OnceLock<Packages> = std::sync::OnceLock::new();
        if let Some(cached) = REPO_PACKAGES.get() {
            return Ok(cached.clone());
        }
        let loaded = load_cargo_packages(root)?;
        let _ = REPO_PACKAGES.set(loaded.clone());
        return Ok(loaded);
    }
    load_cargo_packages(root)
}

fn load_cargo_packages(root: &Path) -> Result<Packages, Box<dyn Error>> {
    let output = Command::new("cargo")
        .args(["metadata", "--locked", "--format-version", "1", "--no-deps"])
        .current_dir(root)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata 失败：{}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let metadata: Value = serde_json::from_slice(&output.stdout)?;
    let mut packages = Packages::new();
    for package in metadata["packages"]
        .as_array()
        .ok_or("Cargo metadata 缺少 packages")?
    {
        let name = package["name"]
            .as_str()
            .ok_or("Cargo package 缺少 name")?
            .to_owned();
        let manifest = PathBuf::from(
            package["manifest_path"]
                .as_str()
                .ok_or("Cargo package 缺少 manifest_path")?,
        );
        let mut targets = Vec::new();
        let mut has_bench = false;
        for target in package["targets"]
            .as_array()
            .ok_or("Cargo package 缺少 targets")?
        {
            let kinds = target["kind"].as_array().ok_or("Cargo target 缺少 kind")?;
            has_bench |= kinds.iter().any(|kind| kind == "bench");
            targets.push(PathBuf::from(
                target["src_path"]
                    .as_str()
                    .ok_or("Cargo target 缺少 src_path")?,
            ));
        }
        let dependencies = package["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|dependency| dependency["name"].as_str().map(str::to_owned))
            .collect();
        packages.insert(
            name,
            Package {
                manifest,
                targets,
                has_bench,
                dependencies,
            },
        );
    }
    Ok(packages)
}

fn reverse_dependencies(packages: &Packages) -> BTreeMap<String, BTreeSet<String>> {
    let mut reverse = BTreeMap::<String, BTreeSet<String>>::new();
    for (consumer, package) in packages {
        for dependency in &package.dependencies {
            if packages.contains_key(dependency) {
                reverse
                    .entry(dependency.clone())
                    .or_default()
                    .insert(consumer.clone());
            }
        }
    }
    reverse
}

fn dependency_closure(
    changed: BTreeSet<String>,
    reverse: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeSet<String> {
    let mut result = changed.clone();
    let mut queue = VecDeque::from_iter(changed);
    while let Some(package) = queue.pop_front() {
        if let Some(consumers) = reverse.get(&package) {
            for consumer in consumers {
                if result.insert(consumer.clone()) {
                    queue.push_back(consumer.clone());
                }
            }
        }
    }
    result
}

fn package_for_path(path: &str, packages: &Packages, root: &Path) -> Option<String> {
    let resolved = normalize_path(&root.join(path));
    packages
        .iter()
        .filter_map(|(name, package)| {
            let manifest = normalize_path(&package.manifest);
            let package_root = normalize_path(package.manifest.parent()?);
            let manifest_match = resolved == manifest || resolved.starts_with(&package_root);
            let target_depth = package
                .targets
                .iter()
                .filter(|source| resolved == normalize_path(source))
                .map(|source| normalize_path(source).components().count())
                .max()
                .unwrap_or(0);
            let root_depth = if manifest_match {
                package_root.components().count()
            } else {
                0
            };
            let depth = root_depth.max(target_depth);
            (depth > 0).then_some((depth, name.clone()))
        })
        .max_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)))
        .map(|(_, name)| name)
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

fn is_document_path(path: &str) -> bool {
    if path.starts_with("tests/performance/") && path.ends_with(".md") {
        return true;
    }
    if ["crates/", "tests/", "native/", "qml/", "resources/"]
        .iter()
        .any(|prefix| path.starts_with(prefix))
    {
        return false;
    }
    path.ends_with(".md") || matches!(path, "LICENSE" | ".gitignore")
}

fn all_native_labels() -> BTreeSet<String> {
    NATIVE_LABELS
        .iter()
        .flat_map(|(_, labels)| labels.iter().map(|label| (*label).to_owned()))
        .chain(["build".into(), "qml".into()])
        .collect()
}

fn repository_root() -> Result<PathBuf, Box<dyn Error>> {
    crate::paths::repository_root().map(Path::to_path_buf)
}

fn git_output<const N: usize>(root: &Path, arguments: [&str; N]) -> Result<String, Box<dyn Error>> {
    git_output_vec(root, arguments.into_iter().map(str::to_owned).collect())
}

fn git_output_vec(root: &Path, arguments: Vec<String>) -> Result<String, Box<dyn Error>> {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(root)
        .output()?;
    if !output.status.success() {
        return Err(format!("git 命令失败：{}", String::from_utf8_lossy(&output.stderr)).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn run_cargo<I, S>(arguments: I) -> Result<(), Box<dyn Error>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    cargo_command(arguments)?.status_checked("Cargo 测试")
}

fn cargo_command<I, S>(arguments: I) -> Result<Command, Box<dyn Error>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut command = Command::new("cargo");
    command.args(arguments).current_dir(repository_root()?);
    Ok(command)
}

trait CheckedStatus {
    fn status_checked(&mut self, description: &str) -> Result<(), Box<dyn Error>>;
}

impl CheckedStatus for Command {
    fn status_checked(&mut self, description: &str) -> Result<(), Box<dyn Error>> {
        let status = self.status()?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("{description}失败（退出码 {:?}）", status.code()).into())
        }
    }
}

fn json_array(values: &BTreeSet<String>) -> Result<String, serde_json::Error> {
    serde_json::to_string(&values.iter().collect::<Vec<_>>())
}

fn display_set(values: &BTreeSet<String>) -> String {
    if values.is_empty() {
        "无".into()
    } else {
        values.iter().cloned().collect::<Vec<_>>().join(",")
    }
}

fn label_regex(labels: &BTreeSet<String>) -> String {
    format!(
        "^({})$",
        labels.iter().cloned().collect::<Vec<_>>().join("|")
    )
}

#[cfg(test)]
mod tests;
