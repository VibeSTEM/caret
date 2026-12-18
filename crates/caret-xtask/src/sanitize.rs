//! 平台 sanitizer 矩阵、构建目录和子进程环境。

use std::error::Error;
use std::path::Path;
use std::process::Command;

use crate::build::{CtestExclusion, run_ctest_in};
use crate::command::run;
use crate::paths::{repository_root, target_root};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SanitizerProfile {
    Address,
    AddressUndefined,
    Thread,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SanitizerPlatform {
    Linux,
    MacOs,
    Windows,
}

const fn sanitizer_platform() -> SanitizerPlatform {
    if cfg!(windows) {
        SanitizerPlatform::Windows
    } else if cfg!(target_os = "macos") {
        SanitizerPlatform::MacOs
    } else {
        SanitizerPlatform::Linux
    }
}

impl SanitizerProfile {
    const fn name(self) -> &'static str {
        match self {
            Self::Address => "asan",
            Self::AddressUndefined => "asan-ubsan",
            Self::Thread => "tsan",
        }
    }

    const fn flags(self) -> &'static str {
        match self {
            Self::Address => "address",
            Self::AddressUndefined => "address,undefined",
            Self::Thread => "thread",
        }
    }
}

/// 项目矩阵：Unix 使用 ASan+UBSan 和独立的 TSan 构建，Windows 使用 ASan。
/// clang-cl 的 UBSan 支持有限，TSan 不进入 Windows 矩阵；不同组合不共用运行库。
fn sanitizer_profiles(platform: SanitizerPlatform) -> &'static [SanitizerProfile] {
    if platform == SanitizerPlatform::Windows {
        &[SanitizerProfile::Address]
    } else {
        &[SanitizerProfile::AddressUndefined, SanitizerProfile::Thread]
    }
}

pub(super) fn sanitize(arguments: Vec<String>) -> Result<(), Box<dyn Error>> {
    if arguments == ["--help"] {
        println!(
            "cargo sanitize [--profile asan-ubsan | asan | tsan]\n执行 C/C++ sanitizer 构建与 CTest；不传参数时运行当前平台完整矩阵。"
        );
        return Ok(());
    }
    let selected = parse_sanitize_profiles(&arguments, sanitizer_platform())?;
    for profile in selected {
        sanitize_profile(profile)?;
    }
    Ok(())
}

fn parse_sanitize_profiles(
    arguments: &[String],
    platform: SanitizerPlatform,
) -> Result<Vec<SanitizerProfile>, Box<dyn Error>> {
    if arguments.is_empty() {
        return Ok(sanitizer_profiles(platform).to_vec());
    }
    if arguments.len() != 2 || arguments[0] != "--profile" {
        return Err("用法：cargo sanitize [--profile asan-ubsan | asan | tsan]".into());
    }
    let profile = match arguments[1].as_str() {
        "asan" => SanitizerProfile::Address,
        "asan-ubsan" => SanitizerProfile::AddressUndefined,
        "tsan" => SanitizerProfile::Thread,
        other => {
            return Err(
                format!("未知 sanitizer profile '{other}'；可用：asan-ubsan、asan、tsan").into(),
            );
        }
    };
    if !sanitizer_profiles(platform).contains(&profile) {
        return Err(format!("当前平台不支持 sanitizer profile '{}'", profile.name()).into());
    }
    Ok(vec![profile])
}

/// 每个组合构建独立的插桩 CMake 树并完整执行 CTest；UBSan 以
/// `-fno-sanitize-recover=undefined` 保证错误即非零退出，sanitizer 缺省
/// 退出码（ASan/UBSan 非零、TSan 66）经 CTest 原样失败。目录名由 flags
/// 派生，与 launcher build.rs 的构建树命名规则保持一致。
fn sanitize_profile(profile: SanitizerProfile) -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let target = target_root();
    let build = sanitizer_build_command(root, target, profile.flags());
    run(&format!("sanitizer {} build", profile.name()), build)?;
    let native = target.join("native").join(format!(
        "debug-sanitizer-{}",
        profile.flags().replace(',', "-")
    ));
    if !native.is_dir() {
        return Err(format!("sanitizer 构建树不存在：{}", native.display()).into());
    }
    if profile == SanitizerProfile::Address && sanitizer_platform() == SanitizerPlatform::Windows {
        let probe = windows_asan_probe_build_command(&native);
        run("Windows ASan app import-order probe build", probe)?;
        verify_windows_asan_import_order(&native, &caret_build::resolve_llvm_compilers()?.root)?;
    }
    run_ctest_in(
        &native,
        sanitizer_test_env(profile)?,
        &format!("sanitizer {} ctest", profile.name()),
        ctest_exclusion(profile, sanitizer_platform()),
    )
}

/// Qt 6.12.0 / Ubuntu 26 的 TSan 在 QML 测试中报告 QQmlThread/主线程分配冲突，
/// 冲突访问帧位于未插桩的 libQt6Core，真实竞态或工具误报尚未确认。早期 #109 的
/// Nightly run 42735297514 是 Qml.MathTextDrag 的证据。issue #152 记录：#142
/// 新增的 9 个 Qml.Close* 复用同一个 caret_shell_load_test（qml/CMakeLists.txt），
/// 同样会初始化 QML 引擎，因此与既有启动测试同类；run 44426253052 的 job
/// 135231750091 是首次 ubuntu TSan 失败，run 44646139582 再次失败，run
/// 44665955367 的 job 136055176276 报 9 个 Qml.Close 失败 / 17 个测试。
///
/// 会初始化 QML 引擎或创建窗口的 `caret_shell_load_test` 用例统一带
/// `qt-qml-runtime` label（按测试类拆分的 12 个 Qml.*、Qml.MathTextDrag 和 9 个 Qml.Close*），
/// 这里按 label 排除，新增同类 QML 测试只需加 label，不必再扩展排除表。
/// `Qml.PreferencesWithoutRuntime` 只构造 ViewModel、不创建引擎，保持运行；
/// `Qml.FormatCheck` 同样保持运行。App.HeadlessWindowLoads 不经过
/// caret_shell_load_test，仍按名字排除。
///
/// 只跳过 Linux TSan 中的这些测试，其余检查仍运行。复查条件：Qt 提供 TSan
/// 插桩或上游给出结论后复跑 Linux TSan；冲突确认消失时移除这里的 label 排除
/// （连同 App.HeadlessWindowLoads 名字项一起复查），在此之前保留排除。
fn ctest_exclusion(
    profile: SanitizerProfile,
    platform: SanitizerPlatform,
) -> Option<CtestExclusion<'static>> {
    (profile == SanitizerProfile::Thread && platform == SanitizerPlatform::Linux).then_some(
        CtestExclusion {
            names: Some(r"^App\.HeadlessWindowLoads$"),
            labels: Some(r"^qt-qml-runtime$"),
        },
    )
}

/// 确认 Windows 动态 ASan 在 Qt 模块之前初始化，避免未插桩 DLL 的启动期分配被误报。
fn verify_windows_asan_import_order(native: &Path, llvm_root: &Path) -> Result<(), Box<dyn Error>> {
    let binary = windows_asan_probe_binary(native)?;
    let readobj = llvm_root
        .join("bin")
        .join(caret_build::exe_name("llvm-readobj"));
    let output = Command::new(readobj)
        .arg("--coff-imports")
        .arg(&binary)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "llvm-readobj 无法读取 Windows app 导入表：{}\n{}",
            binary.display(),
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let imports = String::from_utf8(output.stdout)?
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Name:").map(str::trim))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    validate_windows_asan_imports(&imports)?;
    println!("Windows ASan import order: {}", imports.join(" -> "));
    Ok(())
}

/// 从 CTest 注册信息读取 app smoke test 的实际 executable 路径。
fn windows_asan_probe_binary(native: &Path) -> Result<std::path::PathBuf, Box<dyn Error>> {
    let cmake = caret_build::resolve_cmake()?;
    let ctest = cmake.with_file_name(caret_build::exe_name("ctest"));
    let output = Command::new(ctest)
        .arg("--test-dir")
        .arg(native)
        .args(["-N", "--show-only=json-v1"])
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "ctest 无法读取 app smoke test 路径：{}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let manifest: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    windows_asan_probe_binary_from_manifest(&manifest)
}

fn windows_asan_probe_binary_from_manifest(
    manifest: &serde_json::Value,
) -> Result<std::path::PathBuf, Box<dyn Error>> {
    let binary = manifest
        .get("tests")
        .and_then(serde_json::Value::as_array)
        .and_then(|tests| {
            tests.iter().find(|test| {
                test.get("name").and_then(serde_json::Value::as_str) == Some("App.Version")
            })
        })
        .and_then(|test| test.get("command"))
        .and_then(serde_json::Value::as_array)
        .and_then(|command| {
            command
                .iter()
                .filter_map(serde_json::Value::as_str)
                .find_map(|arg| {
                    arg.strip_prefix("-DCARET_APP_EXECUTABLE=")
                        .filter(|path| !path.is_empty())
                })
        })
        .ok_or("CTest 未注册 App.Version executable")?;
    Ok(binary.into())
}

fn validate_windows_asan_imports(imports: &[String]) -> Result<(), String> {
    let asan_index = imports
        .iter()
        .position(|name| name.eq_ignore_ascii_case("clang_rt.asan_dynamic-x86_64.dll"));
    let qt_index = imports
        .iter()
        .position(|name| name.eq_ignore_ascii_case("Qt6Core.dll"));
    let (Some(asan_index), Some(qt_index)) = (asan_index, qt_index) else {
        return Err(format!(
            "Windows QML 测试导入表缺少 ASan/Qt6Core：{}",
            imports.join(", ")
        ));
    };
    if asan_index != 0 || asan_index > qt_index {
        return Err(format!(
            "Windows ASan 必须是首个导入依赖并先于 Qt6Core.dll 初始化；当前导入顺序：{}",
            imports.join(" -> ")
        ));
    }
    Ok(())
}

/// 托管 LLVM 的符号器和 Windows ASan 运行库加入 PATH；所有问题默认阻断。
/// Unix 显式开启泄漏检查；macOS 已确认的系统路径使用进程级抑制。
fn sanitizer_test_env(
    profile: SanitizerProfile,
) -> Result<Vec<(std::ffi::OsString, std::ffi::OsString)>, Box<dyn Error>> {
    let root = repository_root()?;
    let environment = caret_build::native_test_env(env!("CARET_TEST_HOST"))?;
    let llvm = caret_build::resolve_llvm_compilers()?;
    let mut prepend = vec![llvm.root.join("bin")];
    if cfg!(windows) {
        prepend.push(caret_build::compiler_rt_dll_dir(&llvm)?);
    }
    let mut environment = caret_build::prepend_path(environment, prepend)?;
    environment.extend(sanitizer_runtime_options(
        profile,
        sanitizer_platform(),
        root,
    ));
    Ok(environment)
}

fn sanitizer_runtime_options(
    profile: SanitizerProfile,
    platform: SanitizerPlatform,
    root: &Path,
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    let mut options = Vec::new();
    if platform != SanitizerPlatform::Windows {
        options.push(("ASAN_OPTIONS".into(), "detect_leaks=1".into()));
    }
    if profile == SanitizerProfile::Thread {
        options.push(("TSAN_OPTIONS".into(), "halt_on_error=1".into()));
    }
    if platform == SanitizerPlatform::MacOs && profile == SanitizerProfile::AddressUndefined {
        options.push((
            "LSAN_OPTIONS".into(),
            format!(
                "suppressions={}",
                root.join("tests/fixtures/sanitizers/macos-system-frameworks-lsan.supp")
                    .display()
            )
            .into(),
        ));
    }
    options
}

fn sanitizer_build_command(root: &Path, target: &Path, flags: &str) -> Command {
    let mut build = Command::new("cargo");
    build
        .current_dir(root)
        .args(["build", "--locked", "-p", "caret-launcher", "--target-dir"])
        .arg(target)
        .env("CARET_NATIVE_SANITIZER", flags);
    build
}

/// 显式构建用于验证 ASan 与 Qt DLL 加载顺序的 app 目标。
fn windows_asan_probe_build_command(native: &Path) -> Command {
    let mut build = Command::new("cmake");
    build
        .arg("--build")
        .arg(native)
        .args(["--target", "caret_native_app"]);
    build
}

#[cfg(test)]
mod tests;
