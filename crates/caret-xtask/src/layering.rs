//! Rust 与 CMake 仓库内依赖边及上游 `vibestem-kit` / `yuki-kit` 来源/版本一致性的架构 lint。

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::process::Command;

use serde_json::Value;

use crate::build::build_launcher;
use crate::command::run;
use crate::paths::{project, repository_root, target_root};

const VIBESTEM_KIT_GIT_SOURCE_PREFIX: &str = "git+https://github.com/VibeSTEM/vibestem-kit";
const YUKI_KIT_GIT_SOURCE_PREFIX: &str = "git+https://github.com/Yuki-Nagori/yuki-kit";

const ALLOWED_RUST_EDGES: &[(&str, &[&str])] = &[
    ("caret-build", &["yuki-platform"]),
    ("caret-font-roles", &[]),
    ("caret-doc", &[]),
    // caret-math 解析与布局都直接读写 caret-doc 的数学树。
    (
        "caret-math",
        &["caret-doc", "caret-font-roles", "vibestem-grid-layout"],
    ),
    (
        "caret-layout",
        &["caret-doc", "caret-font-roles", "vibestem-grid-layout"],
    ),
    (
        "caret-engine",
        &[
            "caret-doc",
            "caret-font-roles",
            "caret-layout",
            "caret-math",
            "caret-structure",
        ],
    ),
    ("caret-structure", &["caret-doc"]),
    (
        "caret-app",
        &[
            "caret-engine",
            "caret-doc",
            "caret-font-roles",
            "vibestem-dsl-core",
        ],
    ),
    ("caret-tests", &["caret-app", "caret-build", "caret-doc"]),
    (
        "caret-xtask",
        &["caret-build", "vibestem-dsl-core", "yuki-xtask"],
    ),
    // 运行时依赖 yuki-platform 安装进程崩溃处理器；build script 使用 caret-build 定位托管 Clang。
    ("caret-ffi", &["caret-app", "caret-build", "yuki-platform"]),
    (
        "caret-launcher",
        &[
            "caret-ffi",
            "caret-build",
            "vibestem-dsl-core",
            "yuki-platform",
        ],
    ),
];

pub(super) fn run_lint() -> Result<(), Box<dyn Error>> {
    check()?;
    build_launcher()?;
    Ok(())
}

pub(super) fn check() -> Result<(), Box<dyn Error>> {
    check_cargo_graph()?;
    check_cmake_fixture()?;
    Ok(())
}

pub(super) fn check_cargo_graph() -> Result<(), Box<dyn Error>> {
    let project = project()?;
    let metadata = yuki_xtask::metadata::load_resolved_locked(&project)?;
    let edges = validate_cargo_metadata(&metadata)
        .map_err(|error| format!("Cargo 分层检查失败：{error}"))?;
    for (source, dependency) in edges {
        println!("Cargo 允许依赖：{source} -> {dependency}");
    }
    Ok(())
}

fn validate_cargo_metadata(metadata: &Value) -> Result<BTreeSet<(String, String)>, String> {
    let member_ids = metadata
        .get("workspace_members")
        .and_then(Value::as_array)
        .ok_or_else(|| "metadata 缺少 workspace_members 数组".to_owned())?
        .iter()
        .map(|id| {
            id.as_str()
                .map(str::to_owned)
                .ok_or_else(|| "workspace member id 不是字符串".to_owned())
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let packages = metadata
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(|| "metadata 缺少 packages 数组".to_owned())?;

    let mut package_names = BTreeMap::new();
    let mut vibestem_revs: Vec<(String, String)> = Vec::new();
    let mut yuki_revs: Vec<(String, String)> = Vec::new();

    for package in packages {
        let id = required_string(package, "id")?;
        let name = required_string(package, "name")?;
        if member_ids.contains(id) {
            package_names.insert(id.to_owned(), name.to_owned());
        }
        if name.starts_with("vibestem-") {
            validate_kit_package(
                package,
                name,
                "vibestem-*",
                VIBESTEM_KIT_GIT_SOURCE_PREFIX,
                &member_ids,
                &mut vibestem_revs,
            )?;
        } else if name.starts_with("yuki-") {
            validate_kit_package(
                package,
                name,
                "yuki-*",
                YUKI_KIT_GIT_SOURCE_PREFIX,
                &member_ids,
                &mut yuki_revs,
            )?;
        }
    }

    if let Some(missing) = member_ids
        .iter()
        .find(|id| !package_names.contains_key(*id))
    {
        return Err(format!("workspace member 在 packages 中缺失：{missing}"));
    }

    ensure_single_kit_rev("vibestem-*", "vibestem-kit", &vibestem_revs)?;
    ensure_single_kit_rev("yuki-*", "yuki-kit", &yuki_revs)?;

    let workspace_names = package_names.values().cloned().collect::<BTreeSet<_>>();
    let mut edges = BTreeSet::new();

    for package in packages {
        let id = required_string(package, "id")?;
        let Some(source) = package_names.get(id) else {
            continue;
        };
        let allowed = ALLOWED_RUST_EDGES
            .iter()
            .find_map(|(name, edges)| (*name == source).then_some(*edges))
            .ok_or_else(|| format!("workspace crate 未登记分层：{source}"))?;
        let dependencies = package
            .get("dependencies")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{source} 缺少 dependencies 数组"))?;
        for dependency in dependencies {
            let destination = required_string(dependency, "name")?;
            let is_checked_target = workspace_names.contains(destination)
                || destination.starts_with("vibestem-")
                || destination.starts_with("yuki-");
            if !is_checked_target {
                continue;
            }
            let kind = dependency
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("normal");
            if source == "caret-ffi" && destination == "caret-build" && kind != "build" {
                return Err("caret-ffi -> caret-build 仅允许 build script 依赖".to_owned());
            }
            if !allowed.contains(&destination) {
                return Err(format!("禁止的依赖边：{source} -> {destination}（{kind}）"));
            }
            edges.insert((source.to_owned(), destination.to_owned()));
        }
    }
    Ok(edges)
}

fn ensure_single_kit_rev(
    prefix_label: &str,
    repo_label: &str,
    kit_revs: &[(String, String)],
) -> Result<(), String> {
    let unique_revs: BTreeSet<&str> = kit_revs.iter().map(|(_, rev)| rev.as_str()).collect();
    if unique_revs.len() > 1 {
        let details = kit_revs
            .iter()
            .map(|(pkg, rev)| format!("{pkg}@{rev}"))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "所有 {prefix_label} 包必须锁定到同一个 {repo_label} rev：{details}"
        ));
    }
    Ok(())
}

fn validate_kit_package(
    package: &Value,
    name: &str,
    prefix_label: &str,
    source_prefix: &str,
    member_ids: &BTreeSet<String>,
    kit_revs: &mut Vec<(String, String)>,
) -> Result<(), String> {
    let id = required_string(package, "id")?;
    let dependencies = package
        .get("dependencies")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{name} 缺少 dependencies 数组"))?;
    for dependency in dependencies {
        let destination = required_string(dependency, "name")?;
        if destination == "caret"
            || destination.starts_with("caret-")
            || destination.starts_with("caret_")
        {
            let kind = dependency
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("normal");
            let target = dependency
                .get("target")
                .and_then(Value::as_str)
                .map(|value| format!(", target = {value}"))
                .unwrap_or_default();
            let rename = dependency
                .get("rename")
                .and_then(Value::as_str)
                .map(|value| format!(", rename = {value}"))
                .unwrap_or_default();
            return Err(format!(
                "{prefix_label} 禁止反向依赖 caret-*：{name} -> {destination}（{kind}{target}{rename}）"
            ));
        }
    }

    if !member_ids.contains(id) {
        let source = package
            .get("source")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("外部 {prefix_label} 包缺少 source：{name}"))?;
        let Some(rev) = extract_kit_git_rev(source, source_prefix) else {
            return Err(format!(
                "{prefix_label} 包来源必须为 {source_prefix} 固定 rev：{name}（实际：{source}）"
            ));
        };
        kit_revs.push((name.to_owned(), rev.to_owned()));
    }
    Ok(())
}

fn extract_kit_git_rev<'a>(source: &'a str, source_prefix: &str) -> Option<&'a str> {
    let rest = source.strip_prefix(source_prefix)?;
    let rest = rest.strip_prefix(".git").unwrap_or(rest);
    let rest = rest.strip_prefix("?rev=")?;
    let (query_rev, resolved_rev) = rest.split_once('#')?;
    if query_rev == resolved_rev
        && resolved_rev.len() == 40
        && resolved_rev.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        Some(resolved_rev)
    } else {
        None
    }
}

fn required_string<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("metadata 字段 {key} 缺失或不是字符串"))
}

fn check_cmake_fixture() -> Result<(), Box<dyn Error>> {
    let cmake = caret_build::resolve_cmake()?;
    let script = repository_root()?.join("native/cmake/tests/check-layering.cmake");
    if !script.is_file() {
        return Err(format!("CMake layering fixture 不存在：{}", script.display()).into());
    }
    let mut command = Command::new(&cmake);
    command
        .arg(format!("-DCMAKE_COMMAND={}", cmake.display()))
        .arg(format!(
            "-DCARET_FIXTURE_ROOT={}",
            target_root().join("caret-layering-fixtures").display()
        ))
        .arg("-P")
        .arg(&script)
        .current_dir(repository_root()?);
    run("CMake layering fixture", command)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::validate_cargo_metadata;

    const SAMPLE_REV: &str = "44c27f632176793c2b5cffcfc76bce7160d6c962";

    fn kit_source(rev: &str) -> String {
        format!("git+https://github.com/VibeSTEM/vibestem-kit?rev={rev}#{rev}")
    }

    #[test]
    fn accepts_registered_workspace_and_pinned_kit_edges() {
        let metadata = json!({
            "workspace_members": ["app-id"],
            "packages": [
                {"id": "app-id", "name": "caret-app", "dependencies": [
                    {"name": "vibestem-dsl-core", "kind": null},
                    {"name": "serde", "kind": null}
                ]},
                {
                    "id": "dsl-id",
                    "name": "vibestem-dsl-core",
                    "source": kit_source(SAMPLE_REV),
                    "dependencies": []
                }
            ]
        });
        let result = validate_cargo_metadata(&metadata);
        assert!(
            result.is_ok(),
            "expected registered graph to pass: {result:?}"
        );
    }

    #[test]
    fn rejects_forbidden_workspace_edge_with_source_and_kind() {
        let metadata = json!({
            "workspace_members": ["doc-id", "app-id"],
            "packages": [
                {"id": "doc-id", "name": "caret-doc", "dependencies": [
                    {"name": "caret-app", "kind": "build"}
                ]},
                {"id": "app-id", "name": "caret-app", "dependencies": []}
            ]
        });
        let error = validate_cargo_metadata(&metadata);
        assert!(
            error.is_err(),
            "forbidden architecture edge unexpectedly passed"
        );
        let message = error.err().unwrap_or_default();
        assert!(message.contains("caret-doc -> caret-app"));
        assert!(message.contains("build"));
    }

    #[test]
    fn rejects_vibestem_reverse_dependency_on_caret_including_renamed_dev_target() {
        let metadata = json!({
            "workspace_members": ["app-id"],
            "packages": [
                {"id": "app-id", "name": "caret-app", "dependencies": [
                    {"name": "vibestem-dsl-core", "kind": null}
                ]},
                {
                    "id": "dsl-id",
                    "name": "vibestem-dsl-core",
                    "source": kit_source(SAMPLE_REV),
                    "dependencies": [
                        {
                            "name": "caret-doc",
                            "rename": "editor_doc",
                            "kind": "dev",
                            "target": "cfg(unix)",
                            "optional": true
                        }
                    ]
                }
            ]
        });
        let error = validate_cargo_metadata(&metadata).err().unwrap_or_default();
        assert!(error.contains("vibestem-* 禁止反向依赖 caret-*"), "{error}");
        assert!(error.contains("caret-doc"), "{error}");
        assert!(error.contains("rename = editor_doc"), "{error}");
        assert!(error.contains("target = cfg(unix)"), "{error}");
    }

    fn yuki_source(rev: &str) -> String {
        format!("git+https://github.com/Yuki-Nagori/yuki-kit?rev={rev}#{rev}")
    }

    #[test]
    fn rejects_mismatched_kit_revs_and_unknown_kit_sources() {
        let mismatched = json!({
            "workspace_members": ["app-id", "math-id"],
            "packages": [
                {"id": "app-id", "name": "caret-app", "dependencies": [
                    {"name": "vibestem-dsl-core", "kind": null}
                ]},
                {"id": "math-id", "name": "caret-math", "dependencies": [
                    {"name": "vibestem-grid-layout", "kind": null}
                ]},
                {
                    "id": "grid-id",
                    "name": "vibestem-grid-layout",
                    "source": kit_source(SAMPLE_REV),
                    "dependencies": []
                },
                {
                    "id": "dsl-id",
                    "name": "vibestem-dsl-core",
                    "source": kit_source("1111111111111111111111111111111111111111"),
                    "dependencies": []
                }
            ]
        });
        let error = validate_cargo_metadata(&mismatched)
            .err()
            .unwrap_or_default();
        assert!(error.contains("同一个 vibestem-kit rev"), "{error}");

        let mismatched_yuki = json!({
            "workspace_members": ["build-id", "xtask-id"],
            "packages": [
                {"id": "build-id", "name": "caret-build", "dependencies": [
                    {"name": "yuki-platform", "kind": null}
                ]},
                {"id": "xtask-id", "name": "caret-xtask", "dependencies": [
                    {"name": "yuki-xtask", "kind": null}
                ]},
                {
                    "id": "plat-id",
                    "name": "yuki-platform",
                    "source": yuki_source(SAMPLE_REV),
                    "dependencies": []
                },
                {
                    "id": "xtask-dep-id",
                    "name": "yuki-xtask",
                    "source": yuki_source("2222222222222222222222222222222222222222"),
                    "dependencies": []
                }
            ]
        });
        let error = validate_cargo_metadata(&mismatched_yuki)
            .err()
            .unwrap_or_default();
        assert!(error.contains("同一个 yuki-kit rev"), "{error}");

        let bad_source = json!({
            "workspace_members": ["app-id"],
            "packages": [
                {"id": "app-id", "name": "caret-app", "dependencies": [
                    {"name": "vibestem-dsl-core", "kind": null}
                ]},
                {
                    "id": "dsl-id",
                    "name": "vibestem-dsl-core",
                    "source": "git+https://github.com/example/other-kit#44c27f632176793c2b5cffcfc76bce7160d6c962",
                    "dependencies": []
                }
            ]
        });
        let error = validate_cargo_metadata(&bad_source)
            .err()
            .unwrap_or_default();
        assert!(error.contains("包来源必须为"), "{error}");
    }

    #[test]
    fn rejects_workspace_crate_missing_from_allowed_layer_table() {
        let metadata = json!({
            "workspace_members": ["unknown-id"],
            "packages": [{"id": "unknown-id", "name": "caret-new-crate", "dependencies": []}]
        });
        let error = validate_cargo_metadata(&metadata);
        assert!(
            error.is_err(),
            "unregistered workspace crate unexpectedly passed"
        );
        assert!(error.err().unwrap_or_default().contains("caret-new-crate"));
    }

    #[test]
    fn caret_ffi_can_use_caret_build_only_from_its_build_script() {
        let build_dependency = json!({
            "workspace_members": ["ffi-id", "build-id"],
            "packages": [
                {"id": "ffi-id", "name": "caret-ffi", "dependencies": [
                    {"name": "caret-build", "kind": "build"}
                ]},
                {"id": "build-id", "name": "caret-build", "dependencies": []}
            ]
        });
        assert!(validate_cargo_metadata(&build_dependency).is_ok());

        let runtime_dependency = json!({
            "workspace_members": ["ffi-id", "build-id"],
            "packages": [
                {"id": "ffi-id", "name": "caret-ffi", "dependencies": [
                    {"name": "caret-build", "kind": null}
                ]},
                {"id": "build-id", "name": "caret-build", "dependencies": []}
            ]
        });
        let result = validate_cargo_metadata(&runtime_dependency);
        assert!(result.is_err());
        let error = result.err().unwrap_or_default();
        assert!(error.contains("仅允许 build script"));
    }
}
