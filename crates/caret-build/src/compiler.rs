//! 构建与质量工具的入口定位；托管安装和显式系统旁路共用公开契约。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::assets::{LLVM_VERSION, Tool};
use crate::environment::use_system_tools;
use crate::install::ensure_tool;
use crate::paths::{find_binary, find_on_path, set_executable};

/// 两条 C++ 构建链必须消费同一份 LLVM 目录中的工具。
#[derive(Clone, Debug)]
pub struct LlvmCompilers {
    pub root: PathBuf,
    pub clang: PathBuf,
    pub clangxx: PathBuf,
    pub clang_cl: Option<PathBuf>,
    pub clang_format: PathBuf,
}

/// 解析 Cargo CXX 与 CMake 共用的固定 LLVM 工具链。
pub fn resolve_llvm_compilers() -> Result<LlvmCompilers, String> {
    if use_system_tools() {
        return resolve_system_llvm();
    }

    let primary = ensure_tool(Tool::Llvm, None)?;
    let bin_dir = primary
        .parent()
        .ok_or_else(|| format!("LLVM 编译器路径没有父目录：{}", primary.display()))?;
    let root = bin_dir
        .parent()
        .ok_or_else(|| format!("LLVM bin 目录没有安装根：{}", bin_dir.display()))?
        .to_path_buf();
    let clang = find_binary(&root, "clang")
        .ok_or_else(|| format!("LLVM {} 缺少 clang：{}", LLVM_VERSION, root.display()))?;
    let clangxx = find_binary(&root, "clang++")
        .ok_or_else(|| format!("LLVM {} 缺少 clang++：{}", LLVM_VERSION, root.display()))?;
    let clang_format = find_binary(&root, "clang-format").ok_or_else(|| {
        format!(
            "LLVM {} 缺少 clang-format：{}",
            LLVM_VERSION,
            root.display()
        )
    })?;
    let clang_cl = find_binary(&root, "clang-cl");
    for path in [&clang, &clangxx, &clang_format] {
        set_executable(path)?;
    }
    if let Some(path) = &clang_cl {
        set_executable(path)?;
    }
    Ok(LlvmCompilers {
        root,
        clang,
        clangxx,
        clang_cl,
        clang_format,
    })
}

fn resolve_system_llvm() -> Result<LlvmCompilers, String> {
    resolve_system_llvm_from(
        std::env::var_os("CXX").as_deref(),
        std::env::var_os("CC").as_deref(),
        std::env::var_os("CLANG_FORMAT").as_deref(),
        find_on_path,
    )
}

fn resolve_system_llvm_from(
    cxx_env: Option<&std::ffi::OsStr>,
    c_env: Option<&std::ffi::OsStr>,
    clang_format_env: Option<&std::ffi::OsStr>,
    lookup_on_path: impl Fn(&str) -> Option<PathBuf>,
) -> Result<LlvmCompilers, String> {
    let cxx_name = if cfg!(windows) { "clang-cl" } else { "clang++" };
    let c_name = if cfg!(windows) { "clang-cl" } else { "clang" };
    let clangxx = env_or_path_from("CXX", cxx_name, cxx_env, &lookup_on_path)?;
    let clang = env_or_path_from("CC", c_name, c_env, &lookup_on_path)?;
    let clang_format = env_or_path_from(
        "CLANG_FORMAT",
        "clang-format",
        clang_format_env,
        &lookup_on_path,
    )?;
    let root = clangxx
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let clang_cl = cfg!(windows).then_some(clangxx.clone());
    Ok(LlvmCompilers {
        root,
        clang,
        clangxx,
        clang_cl,
        clang_format,
    })
}

fn env_or_path_from(
    variable: &str,
    name: &str,
    value: Option<&std::ffi::OsStr>,
    lookup_on_path: &impl Fn(&str) -> Option<PathBuf>,
) -> Result<PathBuf, String> {
    if let Some(value) = value {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Ok(path);
        }
        return Err(format!(
            "{variable} 环境变量指向的编译器不存在：{}",
            path.display()
        ));
    }
    lookup_on_path(name).ok_or_else(|| format!("系统工具旁路需要 {variable} 或 PATH 中的 {name}"))
}

/// 解析 CMake：仅在显式开启系统工具旁路后读取 `CMAKE`/PATH。
pub fn resolve_cmake() -> Result<PathBuf, String> {
    if use_system_tools() {
        if let Some(path) = std::env::var_os("CMAKE") {
            let path = PathBuf::from(path);
            if path.is_file() {
                return Ok(path);
            }
            return Err(format!(
                "CMAKE 环境变量指向的可执行文件不存在：{}",
                path.display()
            ));
        }
        if let Some(path) = find_on_path("cmake") {
            return Ok(path);
        }
    }
    ensure_tool(Tool::Cmake, None)
}

/// 解析 Ninja：默认使用托管缓存/下载。Ninja zip 需要 libarchive 解包，
/// 复用上一步解析到的 cmake（系统或托管）。只有显式开启系统工具旁路，
/// 才读取 PATH。
pub fn resolve_ninja(cmake: &Path) -> Result<PathBuf, String> {
    if use_system_tools()
        && let Some(path) = find_on_path("ninja")
    {
        return Ok(path);
    }
    ensure_tool(Tool::Ninja, Some(cmake))
}

/// 解析可选的 C/C++ 编译器启动器（如 `ccache`）；未显式请求时返回 `None`。
pub fn resolve_compiler_launcher() -> Result<Option<PathBuf>, String> {
    resolve_compiler_launcher_from(
        std::env::var("CARET_USE_CCACHE").ok().as_deref(),
        std::env::var_os("CMAKE_CXX_COMPILER_LAUNCHER").as_deref(),
        std::env::var_os("CMAKE_C_COMPILER_LAUNCHER").as_deref(),
        find_on_path,
    )
}

fn resolve_compiler_launcher_from(
    use_ccache: Option<&str>,
    cxx_launcher: Option<&std::ffi::OsStr>,
    c_launcher: Option<&std::ffi::OsStr>,
    lookup_on_path: impl Fn(&str) -> Option<PathBuf>,
) -> Result<Option<PathBuf>, String> {
    if matches!(use_ccache, Some("0" | "false" | "no")) {
        return Ok(None);
    }
    for (variable, value) in [
        ("CMAKE_CXX_COMPILER_LAUNCHER", cxx_launcher),
        ("CMAKE_C_COMPILER_LAUNCHER", c_launcher),
    ] {
        let Some(value) = value.filter(|value| !value.is_empty()) else {
            continue;
        };
        let path = PathBuf::from(value);
        if path.is_file() {
            return Ok(Some(path));
        }
        if let Some(found) = lookup_on_path(&value.to_string_lossy()) {
            return Ok(Some(found));
        }
        return Err(format!(
            "{variable} 指向的编译器启动器不存在：{}",
            path.display()
        ));
    }
    if matches!(use_ccache, Some("1" | "true" | "yes")) {
        return lookup_on_path("ccache")
            .map(Some)
            .ok_or_else(|| "已启用 CARET_USE_CCACHE，但 PATH 中未找到 ccache".to_owned());
    }
    Ok(None)
}

/// Windows sanitizer 的 compiler-rt 运行库目录（`<资源目录>/lib/windows`）：
/// 动态 ASan 的 DLL 在此，测试环境必须能解析；链接期导入库由 CMake 侧按
/// clang 驱动器的注入序列显式消费（native/cmake/build-policy.cmake）。
/// 非 Windows 的 sanitizer 运行库随驱动器静态注入，无此目录需求。
pub fn compiler_rt_dll_dir(llvm: &LlvmCompilers) -> Result<PathBuf, String> {
    let output = Command::new(&llvm.clangxx)
        .arg("-print-resource-dir")
        .output()
        .map_err(|error| format!("执行 clang -print-resource-dir：{error}"))?;
    if !output.status.success() {
        return Err("clang -print-resource-dir 失败".into());
    }
    let resource = String::from_utf8_lossy(&output.stdout);
    let runtime = PathBuf::from(resource.trim()).join("lib").join("windows");
    if !runtime.is_dir() {
        return Err(format!("ASan 运行库目录不存在：{}", runtime.display()));
    }
    Ok(runtime)
}

#[cfg(test)]
mod tests {
    use super::resolve_compiler_launcher_from;
    use std::ffi::OsStr;
    use std::path::PathBuf;

    #[test]
    fn compiler_launcher_respects_explicit_disable_and_ccache_flag() -> Result<(), String> {
        let fake_ccache = PathBuf::from("/tools/bin/ccache");
        let disabled =
            resolve_compiler_launcher_from(Some("0"), Some(OsStr::new("ccache")), None, |_| {
                Some(fake_ccache.clone())
            })?;
        assert_eq!(disabled, None);

        let default_off =
            resolve_compiler_launcher_from(None, None, None, |_| Some(fake_ccache.clone()))?;
        assert_eq!(default_off, None);

        let enabled = resolve_compiler_launcher_from(Some("1"), None, None, |name| {
            (name == "ccache").then(|| fake_ccache.clone())
        })?;
        assert_eq!(enabled, Some(fake_ccache));

        let missing = resolve_compiler_launcher_from(Some("1"), None, None, |_| None);
        assert!(missing.is_err());

        let invalid_explicit =
            resolve_compiler_launcher_from(None, Some(OsStr::new("/missing/ccache")), None, |_| {
                None
            });
        assert!(invalid_explicit.is_err());

        // 通过真实文件与 C 启动器回退覆盖全部启动器解析路径，不读取宿主环境。
        let temp_launcher =
            std::env::temp_dir().join(format!("caret-launcher-fixture-{}", std::process::id()));
        std::fs::write(&temp_launcher, "fixture").map_err(|e| e.to_string())?;
        let direct =
            resolve_compiler_launcher_from(None, None, Some(temp_launcher.as_os_str()), |_| None)?;
        assert_eq!(direct.as_ref(), Some(&temp_launcher));
        let explicit_cxx =
            resolve_compiler_launcher_from(None, Some(temp_launcher.as_os_str()), None, |_| None)?;
        assert_eq!(explicit_cxx.as_ref(), Some(&temp_launcher));
        let _ = std::fs::remove_file(&temp_launcher);

        let via_path =
            resolve_compiler_launcher_from(None, Some(OsStr::new("sccache")), None, |name| {
                (name == "sccache").then(|| PathBuf::from("/usr/bin/sccache"))
            })?;
        assert_eq!(via_path, Some(PathBuf::from("/usr/bin/sccache")));
        Ok(())
    }

    #[test]
    fn system_llvm_resolution_validates_explicit_env_paths_and_path_lookup() -> Result<(), String> {
        use super::resolve_system_llvm_from;

        let dir = std::env::temp_dir().join(format!("caret-sys-llvm-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
        let cxx = bin.join("clang++");
        let cc = bin.join("clang");
        let fmt = bin.join("clang-format");
        for file in [&cxx, &cc, &fmt] {
            std::fs::write(file, b"tool").map_err(|e| e.to_string())?;
        }

        let resolved =
            resolve_system_llvm_from(Some(cxx.as_os_str()), None, Some(fmt.as_os_str()), |name| {
                matches!(name, "clang" | "clang-cl").then(|| cc.clone())
            })?;
        assert_eq!(resolved.root, dir);
        assert_eq!(resolved.clangxx, cxx);
        assert_eq!(resolved.clang, cc);
        assert_eq!(resolved.clang_format, fmt);

        let missing_env =
            resolve_system_llvm_from(Some(OsStr::new("/nonexistent/clang++")), None, None, |_| {
                None
            });
        assert!(missing_env.is_err());

        let missing_path = resolve_system_llvm_from(None, None, None, |_| None);
        assert!(missing_path.is_err());

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
