//! 验证变更路径选择测试范围和检查任务。

use super::*;

#[cfg(unix)]
#[test]
fn sccache_setup_scopes_selected_and_xtask_only_jobs() -> Result<(), Box<dyn Error>> {
    let action = parse_workflow_yaml(include_str!(
        "../../../../.github/actions/caret-sccache/action.yml"
    ))?;
    let steps = action["runs"]["steps"]
        .as_vec()
        .ok_or("sccache action steps are missing")?;
    let setup = steps
        .iter()
        .find(|step| step["id"].as_str() == Some("setup"))
        .ok_or("sccache setup step is missing")?;
    let script = setup["run"]
        .as_str()
        .ok_or("sccache setup script is missing")?;

    let run_setup = |selection: &str,
                     xtask_only: bool|
     -> Result<BTreeMap<String, String>, Box<dyn Error>> {
        let script = script.replace(" >> \"$GITHUB_OUTPUT\"", "");
        let output = std::process::Command::new("/bin/bash")
            .arg("-c")
            .arg(format!(
                "git() {{ if [[ $1 == ls-tree ]]; then printf tree; else command git \"$@\"; fi; }}\n{script}"
            ))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("PROFILE", "debug")
            .env("TOOLCHAIN", "toolchainhash")
            .env("RUNNER_OS", "Linux")
            .env("RUNNER_ARCH", "X64")
            .env("GITHUB_JOB", "test-rust")
            .env("SELECTION", selection)
            .env("XTASK_ONLY", if xtask_only { "true" } else { "false" })
            .output()?;
        if !output.status.success() {
            return Err(format!(
                "sccache setup failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        Ok(String::from_utf8(output.stdout)?
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect())
    };

    let regular_a = run_setup(r#"["caret-app"]"#, false)?;
    let regular_b = run_setup(r#"["caret-tests"]"#, false)?;
    let isolated = run_setup(r#"["caret-xtask"]"#, true)?;
    for values in [&regular_a, &regular_b, &isolated] {
        assert!(values["scope_prefix"].starts_with(&values["prefix"]));
        assert!(values["key"].starts_with(&values["scope_prefix"]));
    }
    assert_eq!(regular_a["prefix"], regular_b["prefix"]);
    assert_ne!(regular_a["scope_prefix"], regular_b["scope_prefix"]);
    assert_eq!(regular_a["size"], "256M");
    assert_eq!(isolated["size"], "32M");
    assert_ne!(isolated["prefix"], regular_a["prefix"]);

    let restore_keys = steps
        .iter()
        .find(|step| step["id"].as_str() == Some("cache"))
        .and_then(|step| step["with"]["restore-keys"].as_str())
        .ok_or("sccache restore-keys are missing")?;
    assert_eq!(
        restore_keys
            .lines()
            .map(wrapped_expression_body)
            .collect::<Vec<_>>(),
        [
            Some("steps.setup.outputs.scope_prefix"),
            Some("steps.setup.outputs.prefix")
        ]
    );

    Ok(())
}

#[test]
fn sccache_wraps_selected_cargo_jobs() -> Result<(), Box<dyn Error>> {
    let ci = parse_workflow_yaml(include_str!("../../../../.github/workflows/ci.yml"))?;
    let nightly = parse_workflow_yaml(include_str!("../../../../.github/workflows/nightly.yml"))?;
    let package = parse_workflow_yaml(include_str!("../../../../.github/workflows/package.yml"))?;

    for (job, profile, final_mode, command) in [
        (
            &ci["jobs"]["test-rust"],
            "debug",
            "save",
            "cargo check --locked --benches",
        ),
        (
            &nightly["jobs"]["full-tests"],
            "debug",
            "save",
            "cargo test --locked --workspace",
        ),
        (
            &nightly["jobs"]["sanitize"],
            "debug",
            "stats",
            "cargo sanitize",
        ),
        (
            &package["jobs"]["package"],
            "release",
            "save",
            "cargo run --locked --release",
        ),
    ] {
        let steps = job["steps"]
            .as_vec()
            .ok_or("workflow job steps are missing")?;
        let sccache_steps = steps
            .iter()
            .enumerate()
            .filter(|(_, step)| step["uses"].as_str() == Some("./.github/actions/caret-sccache"))
            .collect::<Vec<_>>();
        assert_eq!(
            sccache_steps.len(),
            2,
            "expected setup and final sccache steps"
        );
        let (setup_index, setup) = sccache_steps[0];
        let (final_index, final_step) = sccache_steps[1];
        assert_eq!(setup["id"].as_str(), Some("sccache"));
        assert_eq!(setup["with"]["profile"].as_str(), Some(profile));
        assert_eq!(final_step["with"]["profile"].as_str(), Some(profile));
        assert_eq!(final_step["with"]["mode"].as_str(), Some(final_mode));
        if final_mode == "save" {
            assert_eq!(
                wrapped_expression_body(final_step["with"]["key"].as_str().unwrap_or_default()),
                Some("steps.sccache.outputs.key")
            );
            assert_eq!(
                wrapped_expression_body(
                    final_step["with"]["cache-hit"].as_str().unwrap_or_default()
                ),
                Some("steps.sccache.outputs.cache-hit")
            );
        }
        assert!(
            steps[setup_index + 1..final_index]
                .iter()
                .any(|step| step["run"]
                    .as_str()
                    .is_some_and(|run| run.contains(command))),
            "sccache must cover actual Cargo work"
        );
    }

    for name in ["miri", "rust-coverage", "native-coverage"] {
        let steps = nightly["jobs"][name]["steps"]
            .as_vec()
            .ok_or("specialized workflow job steps are missing")?;
        assert!(
            !steps
                .iter()
                .any(|step| step["uses"].as_str() == Some("./.github/actions/caret-sccache")),
            "sccache must not be injected into {name}"
        );
    }

    let setup = ci["jobs"]["test-rust"]["steps"]
        .as_vec()
        .and_then(|steps| {
            steps
                .iter()
                .find(|step| step["id"].as_str() == Some("sccache"))
        })
        .ok_or("missing test-rust cache setup")?;
    let inputs = &setup["with"];
    assert!(
        inputs["selection"]
            .as_str()
            .is_some_and(|value| value.contains("needs.changes.outputs.test_packages"))
    );
    assert_eq!(
        inputs["xtask-only"]
            .as_str()
            .and_then(wrapped_expression_body),
        Some("needs.changes.outputs.test_packages == '[\"caret-xtask\"]'"),
    );
    let packages = package["jobs"]["package"]["strategy"]["matrix"]["include"]
        .as_str()
        .ok_or("missing package matrix")?;
    for os in ["macos-latest", "ubuntu-latest", "windows-2022"] {
        for job in ["full-tests", "sanitize"] {
            let runners = nightly["jobs"][job]["strategy"]["matrix"]["os"]
                .as_vec()
                .ok_or("missing nightly matrix")?;
            assert!(runners.iter().any(|runner| runner.as_str() == Some(os)));
        }
        assert!(packages.contains(os));
    }
    Ok(())
}

#[test]
fn reverse_dependency_closure_is_transitive() {
    let reverse = BTreeMap::from([
        ("base".into(), BTreeSet::from(["middle".into()])),
        ("middle".into(), BTreeSet::from(["app".into()])),
    ]);
    assert_eq!(
        dependency_closure(BTreeSet::from(["base".into()]), &reverse),
        BTreeSet::from(["base".into(), "middle".into(), "app".into()])
    );
}

#[test]
fn local_scope_escalates_to_full_suite_when_impact_is_unknown() -> Result<(), Box<dyn Error>> {
    let plan = Plan {
        packages_l2: BTreeSet::from(["caret-app".into(), "caret-tests".into()]),
        full: true,
        ..Plan::default()
    };
    for scope in ["l1", "l2", "all"] {
        assert_eq!(
            selected_packages(scope, &plan)?,
            plan.packages(),
            "{scope} must not become a false-green partial run"
        );
        assert!(scope_runs_native(scope, &plan));
    }
    Ok(())
}

#[test]
fn documents_are_recognized_only_outside_code_and_test_roots() {
    assert!(is_document_path("ai-docs/task/120.md"));
    assert!(is_document_path("README.md"));
    assert!(!is_document_path("tests/fixtures/readme.md"));
    assert!(!is_document_path("native/app/README.md"));
    assert!(!is_document_path("ai-docs/unregistered-input.js"));
}

#[test]
fn prototype_input_runs_qml_tests_and_unknown_document_inputs_fail_closed()
-> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let prototype = make_plan(&["prototypes/shell/shell.js".into()], &root)?;
    assert!(prototype.code && prototype.native && prototype.qml);
    assert!(prototype.format, "{prototype:?}");
    assert!(prototype.native_labels.contains("qml"));
    assert!(!prototype.full);
    let unknown = make_plan(&["ai-docs/unregistered-input.js".into()], &root)?;
    assert!(unknown.full);
    let docs = make_plan(&["ai-docs/task/120.md".into()], &root)?;
    assert!(!docs.format && !docs.code, "{docs:?}");
    Ok(())
}

#[test]
fn unknown_modules_and_shared_test_support_fail_closed() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    for input in [
        "crates/unregistered-module/src/lib.rs",
        "tests/support/qt/theme_snapshot_helpers.hpp",
    ] {
        let plan = make_plan(&[input.into()], &root)?;
        assert!(
            plan.full && plan.rust && plan.native && plan.qml,
            "{input}: {plan:?}"
        );
        assert!(plan.native_labels.contains("qml"));
        if input.starts_with("crates/") {
            assert!(plan.qml_lint, "{input}: {plan:?}");
            assert_eq!(
                plan.rust_lint_packages.len(),
                cargo_packages(&root)?.len(),
                "{input}: {plan:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn native_analysis_follows_build_and_generated_header_inputs() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    for input in [
        "qml/CMakeLists.txt",
        "native/cmake/build-policy.cmake",
        "crates/caret-ffi/Cargo.toml",
        "crates/caret-ffi/build.rs",
        "crates/launcher/build.rs",
        "crates/caret-build/src/assets.rs",
    ] {
        let scope = native_scope_for_paths(&[input.into()], &root);
        if is_cmake_path(input) || input.ends_with(".cmake") {
            assert!(scope.is_empty(), "CMake-only input must skip C++ lint");
        } else {
            assert!(
                matches!(scope, NativeLintScope::All { .. }),
                "{input}: {scope:?}"
            );
        }
    }
    let bridge = native_scope_for_paths(&["crates/caret-ffi/src/lib.rs".into()], &root);
    match bridge {
        NativeLintScope::Targeted {
            sources,
            headers,
            bridge_headers,
            ..
        } => {
            assert!(sources.is_empty());
            assert!(headers.is_empty());
            assert_eq!(
                bridge_headers,
                BTreeSet::from(["caret_ffi.h".into(), "lib.rs.h".into()])
            );
        }
        other => panic!("caret-ffi bridge 应收敛到生成的 FFI 头文件消费端：{other:?}"),
    }
    let ffi_pure_rust = native_scope_for_paths(&["crates/caret-ffi/src/settings.rs".into()], &root);
    assert!(
        ffi_pure_rust.is_empty(),
        "caret-ffi 纯 Rust 模块不应触发 C++ clang-tidy：{ffi_pure_rust:?}"
    );
    let header_scope = native_scope_for_paths(&["native/adapters/icon_provider.hpp".into()], &root);
    assert!(matches!(
        header_scope,
        NativeLintScope::Targeted { ref headers, .. } if headers.contains("native/adapters/icon_provider.hpp")
    ));
    let source = "native/adapters/window_chrome_metrics_mac.mm";
    match native_scope_for_paths(&[source.into()], &root) {
        NativeLintScope::Targeted {
            sources,
            headers,
            bridge_headers,
            ..
        } => {
            assert_eq!(sources, BTreeSet::from([source.into()]));
            assert!(headers.is_empty());
            assert!(bridge_headers.is_empty());
        }
        other => panic!("单源码应仅命中自身：{other:?}"),
    }
    assert!(
        native_scope_for_paths(&["crates/caret-app/src/settings/theme.rs".into()], &root)
            .is_empty()
    );
    assert!(native_scope_for_paths(&["qml/App.qml".into()], &root).is_empty());

    // 混合 PR：Rust 实现 + 非 bridge FFI Rust + 单个 C++ 测试，应仅选择该 .cpp，不触发全量。
    let mixed = [
        "crates/caret-app/src/document_storage.rs".to_owned(),
        "crates/caret-ffi/src/settings.rs".to_owned(),
        "tests/cpp/i18n/qm_load_test.cpp".to_owned(),
    ];
    let mixed_plan = make_plan(&mixed, &root)?;
    assert!(mixed_plan.cpp_lint && !mixed_plan.cpp_lint_all);
    assert!(
        !make_plan(&["crates/caret-ffi/src/settings.rs".into()], &root)?.cpp_lint,
        "仅改 caret-ffi/src/settings.rs 时无需启动 cpp_lint"
    );
    match native_scope_for_paths(&mixed, &root) {
        NativeLintScope::Targeted {
            sources,
            headers,
            bridge_headers,
            ..
        } => {
            assert_eq!(
                sources,
                BTreeSet::from(["tests/cpp/i18n/qm_load_test.cpp".into()])
            );
            assert!(headers.is_empty());
            assert!(bridge_headers.is_empty());
        }
        other => panic!("混合 PR 不应升级为全量 C++ 扫描：{other:?}"),
    }
    Ok(())
}

#[test]
fn label_regex_is_anchored_and_deterministic() {
    let labels = BTreeSet::from(["qml".into(), "i18n".into()]);
    assert_eq!(label_regex(&labels), "^(i18n|qml)$");
}

#[test]
fn repository_crate_change_selects_direct_package_and_consumers() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let plan = make_plan(&["crates/caret-doc/Cargo.toml".into()], &root)?;
    assert!(plan.packages_l1.contains("caret-doc"));
    assert!(plan.packages_l2.contains("caret-ffi"), "{plan:?}");
    assert!(!plan.native);
    assert!(plan.native_labels.is_empty());
    assert!(!plan.full);
    Ok(())
}

#[test]
fn qml_lint_follows_direct_and_mixed_qml_bridge_changes() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    for path in [
        "crates/caret-app/src/settings/theme.rs",
        "crates/caret-app/src/settings/theme/schema.rs",
        "crates/caret-ffi/src/lib.rs",
    ] {
        assert!(make_plan(&[path.into()], &root)?.qml_lint, "{path}");
    }
    let storage = make_plan(&["crates/caret-app/src/document_storage.rs".into()], &root)?;
    assert!(!storage.qml_lint, "{storage:?}");
    assert!(!storage.native, "{storage:?}");
    let theme = make_plan(&["crates/caret-app/src/settings/theme.rs".into()], &root)?;
    assert!(theme.native && theme.qml, "{theme:?}");

    let mixed = make_plan(
        &["Cargo.toml".into(), "crates/caret-ffi/src/lib.rs".into()],
        &root,
    )?;
    assert!(mixed.full, "{mixed:?}");
    assert!(mixed.qml_lint && mixed.cpp && mixed.qml, "{mixed:?}");
    Ok(())
}

#[test]
fn native_test_source_skips_rust_lint_and_qml_lint() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let plan = make_plan(&["tests/cpp/i18n/qm_load_test.cpp".into()], &root)?;
    assert!(plan.native, "{plan:?}");
    assert!(plan.cpp, "{plan:?}");
    assert!(plan.cpp_lint, "{plan:?}");
    assert!(!plan.rust, "{plan:?}");
    assert!(plan.rust_lint_packages.is_empty(), "{plan:?}");
    assert!(!plan.qml, "{plan:?}");
    assert!(!plan.qml_lint, "{plan:?}");
    assert_eq!(plan.native_labels, BTreeSet::from(["cpp".into()]));

    let shell = make_plan(&["tests/cpp/shell/shell_load_test.cpp".into()], &root)?;
    assert!(shell.native && shell.cpp && shell.qml, "{shell:?}");
    assert!(shell.cpp_lint, "{shell:?}");
    assert!(!shell.rust && !shell.qml_lint, "{shell:?}");
    assert!(shell.rust_lint_packages.is_empty(), "{shell:?}");
    assert_eq!(shell.native_labels, BTreeSet::from(["qml".into()]));

    let qml_cmake = make_plan(&["qml/CMakeLists.txt".into()], &root)?;
    assert!(qml_cmake.qml && qml_cmake.qml_lint, "{qml_cmake:?}");
    assert!(qml_cmake.cmake && qml_cmake.layering, "{qml_cmake:?}");
    assert!(!qml_cmake.cpp_lint, "{qml_cmake:?}");
    let i18n_cmake = make_plan(&["native/i18n/CMakeLists.txt".into()], &root)?;
    assert!(i18n_cmake.cmake && i18n_cmake.layering, "{i18n_cmake:?}");
    assert!(!i18n_cmake.cpp_lint, "{i18n_cmake:?}");
    assert!(i18n_cmake.rust_lint_packages.is_empty(), "{i18n_cmake:?}");
    Ok(())
}

#[test]
fn lint_runner_changes_stay_scoped_to_runner_tests() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let path = "crates/caret-xtask/src/lint.rs";
    let plan = make_plan(&[path.into()], &root)?;
    assert!(!plan.full, "{path}: {plan:?}");
    assert!(!plan.qml_lint, "{path}: {plan:?}");
    assert!(!plan.cpp_lint && !plan.cpp_lint_all, "{path}: {plan:?}");
    assert!(plan.packages_l1.contains("caret-xtask"), "{plan:?}");
    assert!(!plan.native, "{path}: {plan:?}");
    Ok(())
}

#[test]
fn rust_test_harness_sources_stay_scoped_to_the_runner() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    for (path, expected_pkg) in [
        ("tests/Cargo.toml", "caret-tests"),
        ("crates/caret-xtask/Cargo.toml", "caret-xtask"),
        ("crates/caret-xtask/src/coverage.rs", "caret-xtask"),
        ("crates/caret-xtask/src/layering.rs", "caret-xtask"),
    ] {
        let plan = make_plan(&[path.into()], &root)?;
        assert!(plan.rust, "{path}: {plan:?}");
        assert!(plan.packages_l1.contains(expected_pkg), "{path}: {plan:?}");
        assert!(!plan.full, "{path}: {plan:?}");
        assert!(!plan.native, "{path}: {plan:?}");
        assert!(
            plan.layering
                == (path == "crates/caret-xtask/src/layering.rs"
                    || path == "tests/Cargo.toml"
                    || path == "crates/caret-xtask/Cargo.toml"),
            "{path}: {plan:?}"
        );
    }
    let build = make_plan(&["crates/caret-xtask/src/build.rs".into()], &root)?;
    assert!(build.native, "{build:?}");
    assert!(build.native_labels.contains("qml"), "{build:?}");
    assert!(!build.full, "{build:?}");
    let selector = make_plan(&["crates/caret-xtask/src/test_scope.rs".into()], &root)?;
    assert!(!selector.full && selector.rust, "{selector:?}");
    assert!(selector.packages_l1.contains("caret-xtask"), "{selector:?}");
    assert_eq!(
        selector.rust_lint_packages,
        BTreeSet::from(["caret-xtask".into()]),
        "{selector:?}"
    );
    assert!(selector.native_labels.is_empty(), "{selector:?}");
    assert!(!selector.cpp_lint, "{selector:?}");
    assert!(!selector.qml_lint, "{selector:?}");
    Ok(())
}

#[test]
fn font_roles_and_app_changes_select_their_packages() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let font_roles = make_plan(&["crates/caret-font-roles/src/lib.rs".into()], &root)?;
    assert!(
        font_roles.packages_l1.contains("caret-font-roles"),
        "{font_roles:?}"
    );
    assert!(
        font_roles.packages_l2.contains("caret-layout"),
        "{font_roles:?}"
    );
    assert!(!font_roles.native);

    let app = make_plan(&["crates/caret-app/src/lib.rs".into()], &root)?;
    assert!(app.packages_l1.contains("caret-app"), "{app:?}");
    // 普通应用服务只编译 Rust 消费端，不构建 Qt/CMake launcher。
    assert!(app.packages_l2.contains("caret-ffi"), "{app:?}");
    assert!(!app.packages_l2.contains("caret-launcher"), "{app:?}");
    assert!(!app.native && !app.qml, "{app:?}");
    assert!(!app.full);
    assert!(!app.qml_lint, "{app:?}");
    Ok(())
}

#[test]
fn rust_dispatch_runs_document_integration_target_for_selected_packages()
-> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let document = make_plan(&["tests/rust/document.rs".into()], &root)?;
    assert_eq!(document.packages_l1, BTreeSet::from(["caret-tests".into()]));

    let app = make_plan(&["crates/caret-app/src/lib.rs".into()], &root)?;
    let selected = app.packages();
    assert!(selected.contains("caret-app"));
    assert!(selected.contains("caret-tests"));
    let args = |values: &[&str]| {
        values
            .iter()
            .map(|value| (*value).to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        rust_test_invocations(&selected),
        vec![args(&[
            "nextest",
            "run",
            "--locked",
            "--package",
            "caret-app",
            "--package",
            "caret-ffi",
            "--package",
            "caret-tests",
            "-E",
            "not (package(caret-tests) & binary(native))",
        ])]
    );
    assert_eq!(
        rust_test_invocations(&document.packages()),
        vec![args(&[
            "nextest",
            "run",
            "--locked",
            "--package",
            "caret-tests",
            "-E",
            "not (package(caret-tests) & binary(native))",
        ])]
    );
    assert_eq!(
        rust_test_invocations(&BTreeSet::from(["caret-app".into()])),
        vec![args(&[
            "nextest",
            "run",
            "--locked",
            "--package",
            "caret-app",
        ])]
    );
    assert!(rust_test_invocations(&BTreeSet::new()).is_empty());
    Ok(())
}

#[test]
fn criterion_benches_select_their_registered_cargo_packages() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    for (path, package) in [
        (
            "tests/performance/rust/cpu/layout_criterion.rs",
            "caret-layout",
        ),
        (
            "tests/performance/rust/cpu/novel_document_criterion.rs",
            "caret-engine",
        ),
        (
            "tests/performance/rust/cpu/math_edit_criterion.rs",
            "caret-engine",
        ),
        (
            "tests/performance/rust/cpu/table_layout_criterion.rs",
            "caret-engine",
        ),
        (
            "tests/performance/rust/cpu/document_position_criterion.rs",
            "caret-engine",
        ),
        (
            "tests/performance/rust/cpu/document_view_input_criterion.rs",
            "caret-app",
        ),
        (
            "tests/performance/rust/cpu/document_open_delete_criterion.rs",
            "caret-app",
        ),
        (
            "tests/performance/rust/cpu/document_history_save_criterion.rs",
            "caret-app",
        ),
    ] {
        assert!(is_rust_package_path(path), "{path}");
        let plan = make_plan(&[path.into()], &root)?;
        assert!(plan.rust, "{path}");
        assert!(plan.packages_l1.contains(package), "{plan:?}");
        assert!(!plan.full, "{path} should stay package-scoped");
    }
    assert!(!is_rust_package_path(
        "tests/performance/qt/cpu/example.cpp"
    ));
    Ok(())
}

#[test]
fn qt_performance_sources_do_not_select_performance_or_native_tests() -> Result<(), Box<dyn Error>>
{
    let root = repository_root()?;
    for path in [
        "tests/performance/qt/cpu/software_canvas_benchmark.cpp",
        "tests/performance/qt/gpu/headless_canvas_benchmark.cpp",
        "tests/performance/qt/canvas_fixture.hpp",
    ] {
        let plan = make_plan(&[path.into()], &root)?;
        assert!(plan.format, "{path} must schedule format checks");
        assert!(!plan.code, "{path} must not schedule general code checks");
        assert!(!plan.full, "{path}");
        assert!(!plan.native, "{path}");
        assert!(!plan.cpp, "{path}");
        assert!(!plan.qml, "{path}");
        assert!(!plan.sanitize_asan && !plan.miri, "{path}: {plan:?}");
        assert!(!plan.qml_lint && !plan.runner_tests, "{path}: {plan:?}");
    }
    Ok(())
}

const QT_FORMAT_BENCHMARK: &str = "tests/performance/qt/cpu/software_canvas_benchmark.cpp";

#[test]
fn qt_benchmark_format_signal_reaches_the_ci_format_job() -> Result<(), Box<dyn Error>> {
    let plan = make_plan(&[QT_FORMAT_BENCHMARK.into()], &repository_root()?)?;
    let mut outputs = Vec::new();
    plan.write_github_outputs(&mut outputs)?;
    let outputs = String::from_utf8(outputs)?;
    assert!(outputs.lines().any(|line| line == "format=true"));
    assert!(outputs.lines().any(|line| line == "code=false"));

    let action = parse_workflow_yaml(include_str!(
        "../../../../.github/actions/changed-paths/action.yml"
    ))?;
    let workflow = parse_workflow_yaml(include_str!("../../../../.github/workflows/ci.yml"))?;
    let changes = &workflow["jobs"]["changes"];
    let format_job = &workflow["jobs"]["format"];
    for output in [
        &action["outputs"]["format"]["value"],
        &changes["outputs"]["format"],
    ] {
        assert_eq!(
            output.as_str().and_then(wrapped_expression_body),
            Some("steps.filter.outputs.format"),
            "the changed-path action and job must forward the format output"
        );
    }
    assert_eq!(
        filter_step(changes)?["uses"].as_str(),
        Some("./.github/actions/changed-paths")
    );
    let needs = &format_job["needs"];
    assert!(
        needs.as_str() == Some("changes")
            || needs
                .as_vec()
                .is_some_and(|jobs| jobs.iter().any(|job| job.as_str() == Some("changes"))),
        "the format job must depend on changes"
    );
    assert!(
        is_format_gate(format_job["if"].as_str().unwrap_or_default()),
        "the format-only path must use the format output to enable the job"
    );
    let filter = filter_step(&action["runs"])?;
    for (name, context) in [
        ("EVENT_NAME", "github.event_name"),
        ("BASE_SHA", "github.event.pull_request.base.sha"),
        ("BEFORE", "github.event.before"),
    ] {
        assert_eq!(
            filter["env"][name]
                .as_str()
                .and_then(wrapped_expression_body),
            Some(context),
            "the action filter must receive {name} from the GitHub event"
        );
    }
    assert!(
        filter["run"].as_str().is_some(),
        "the filter step must have a script"
    );
    assert_eq!(filter["shell"].as_str(), Some("bash"));

    // The Bash action runs on Ubuntu. Other hosts still check the YAML wiring.
    #[cfg(unix)]
    {
        let run = filter["run"]
            .as_str()
            .ok_or("the action filter script is missing")?;
        let mut selector_output = Vec::new();
        write_plan_output(
            &plan,
            &[QT_FORMAT_BENCHMARK.into()],
            true,
            &mut selector_output,
        )?;
        let selector_output = String::from_utf8(selector_output)?;
        assert_eq!(
            published_format_outputs(run, &selector_output)?,
            selector_output,
            "a recognized narrow path must keep its targeted format plan"
        );
        for broken_script in [
            r#"echo 'cargo run --package caret-xtask -- test-plan --ci >> $GITHUB_OUTPUT'"#,
            r#"git diff | cargo run -p caret-xtask -- test-plan --ci >/dev/null # >> "$GITHUB_OUTPUT""#,
            r#"git diff | cargo run -p caret-xtask -- test-plan --wrong >> "$GITHUB_OUTPUT""#,
        ] {
            assert!(
                !matches!(published_format_outputs(broken_script, &outputs), Ok(published) if published == outputs),
                "invalid filter script published the selector outputs: {broken_script}"
            );
        }
    }
    Ok(())
}

#[test]
fn empty_ci_baseline_keeps_empty_paths_and_enables_full_scope_format() -> Result<(), Box<dyn Error>>
{
    let action = parse_workflow_yaml(include_str!(
        "../../../../.github/actions/changed-paths/action.yml"
    ))?;
    let workflow = parse_workflow_yaml(include_str!("../../../../.github/workflows/ci.yml"))?;
    assert_eq!(
        action["outputs"]["full_scope"]["value"]
            .as_str()
            .and_then(wrapped_expression_body),
        Some("steps.filter.outputs.full_scope"),
        "the action must expose a distinct full-check fallback signal"
    );
    assert_eq!(
        workflow["jobs"]["changes"]["outputs"]["full_scope"]
            .as_str()
            .and_then(wrapped_expression_body),
        Some("steps.filter.outputs.full_scope"),
        "the changes job must forward the fallback signal"
    );

    let root = repository_root()?;
    let empty_plan = make_plan(&[], &root)?;
    assert!(empty_plan.format && empty_plan.miri && empty_plan.sanitize_asan);
    let mut empty_outputs = Vec::new();
    write_plan_output(&empty_plan, &[], true, &mut empty_outputs)?;
    let empty_outputs = String::from_utf8(empty_outputs)?;
    assert!(empty_outputs.lines().any(|line| line == "full_scope=true"));

    let narrow = [QT_FORMAT_BENCHMARK.to_owned()];
    let narrow_plan = make_plan(&narrow, &root)?;
    let mut narrow_outputs = Vec::new();
    write_plan_output(&narrow_plan, &narrow, true, &mut narrow_outputs)?;
    assert!(
        String::from_utf8(narrow_outputs)?
            .lines()
            .any(|line| line == "full_scope=false"),
        "recognized CI paths keep the selector's narrow job scopes"
    );

    let mut local_outputs = Vec::new();
    write_plan_output(&Plan::default(), &[], false, &mut local_outputs)?;
    let local_outputs = String::from_utf8(local_outputs)?;
    assert!(
        !local_outputs
            .lines()
            .any(|line| line.starts_with("full_scope="))
    );
    assert!(local_outputs.lines().any(|line| line == "format=false"));

    #[cfg(unix)]
    {
        let script = filter_step(&action["runs"])?["run"]
            .as_str()
            .ok_or("filter script missing")?;
        for (before, diff_mode) in [
            ("0000000000000000000000000000000000000000", "empty"),
            ("abc123", "empty"),
            ("abc123", "failure"),
        ] {
            let published = published_empty_baseline_outputs(script, before, diff_mode)?;
            assert!(
                published.lines().any(|line| line == "changed_paths=[]"),
                "{before}/{diff_mode}: {published}"
            );
            assert!(
                published.lines().any(|line| line == "full_scope=true"),
                "{before}/{diff_mode}: {published}"
            );
        }
        let unguarded = r#"files=$(git diff --name-only)
printf '%s\n' "$files" | cargo run --quiet --locked --package caret-xtask -- test-plan --ci >> "$GITHUB_OUTPUT""#;
        assert!(
            published_empty_baseline_outputs(unguarded, "abc123", "empty").is_err(),
            "the old unguarded printf must not turn an empty diff into an empty path"
        );
    }

    let format = &workflow["jobs"]["format"];
    assert!(is_format_gate(format["if"].as_str().unwrap_or_default()));
    assert!(
        format_check_is_runnable(format),
        "format job must execute the changed format check with both scope inputs"
    );
    let removed = parse_workflow_yaml("runs-on: ubuntu-latest\nsteps: []\n")?;
    assert!(
        !format_check_is_runnable(&removed),
        "a removed format check must fail the route assertion"
    );
    let skipped = parse_workflow_yaml(
        "runs-on: ubuntu-latest\nsteps:\n  - shell: bash\n    if: ${{ false }}\n    env:\n      CARET_CHANGED_PATHS_JSON: ${{ needs.changes.outputs.changed_paths }}\n      CARET_FORCE_FULL: ${{ needs.changes.outputs.full_scope }}\n    run: cargo format --changed --check\n",
    )?;
    assert!(
        !format_check_is_runnable(&skipped),
        "a skipped format check must fail the route assertion"
    );
    for condition in ["false", "${{false}}", "${{ 1 == 2 }}"] {
        let skipped = parse_workflow_yaml(&format!(
            "runs-on: ubuntu-latest\nsteps:\n  - if: {condition}\n    env:\n      CARET_CHANGED_PATHS_JSON: ${{{{ needs.changes.outputs.changed_paths }}}}\n      CARET_FORCE_FULL: ${{{{ needs.changes.outputs.full_scope }}}}\n    run: cargo format --changed --check\n"
        ))?;
        assert!(
            !format_check_is_runnable(&skipped),
            "statically false condition must fail route assertion: {condition}"
        );
    }
    let reordered = parse_workflow_yaml(
        "runs-on: ubuntu-latest\nsteps:\n  - env:\n      CARET_CHANGED_PATHS_JSON: ${{ needs.changes.outputs.changed_paths }}\n      CARET_FORCE_FULL: ${{ needs.changes.outputs.full_scope }}\n    run: cargo   format --check --changed\n",
    )?;
    assert!(
        format_check_is_runnable(&reordered),
        "equivalent Cargo argument order and Ubuntu's default Bash shell must be accepted"
    );
    Ok(())
}

fn format_check_is_runnable(job: &yaml_rust2::Yaml) -> bool {
    job["runs-on"].as_str() == Some("ubuntu-latest")
        && job["steps"].as_vec().is_some_and(|steps| {
            steps.iter().any(|step| {
                is_changed_format_command(step["run"].as_str().unwrap_or_default())
                    && (step["shell"].is_badvalue() || step["shell"].as_str() == Some("bash"))
                    && step_runs_on_success(step)
                    && step["env"]["CARET_CHANGED_PATHS_JSON"]
                        .as_str()
                        .and_then(wrapped_expression_body)
                        == Some("needs.changes.outputs.changed_paths")
                    && step["env"]["CARET_FORCE_FULL"]
                        .as_str()
                        .and_then(wrapped_expression_body)
                        == Some("needs.changes.outputs.full_scope")
            })
        })
}

fn is_changed_format_command(command: &str) -> bool {
    let mut words = command.split_whitespace();
    if words.next() != Some("cargo") || words.next() != Some("format") {
        return false;
    }
    let mut flags = words.collect::<Vec<_>>();
    flags.sort_unstable();
    flags == ["--changed", "--check"]
}

#[cfg(unix)]
fn published_empty_baseline_outputs(
    script: &str,
    before: &str,
    diff_mode: &str,
) -> Result<String, Box<dyn Error>> {
    const HARNESS: &str = r#"
set -euo pipefail
git() {
  if [[ $1 == cat-file ]]; then
    [[ $DIFF_MODE != failure ]]
    return
  fi
  [[ $1 == diff ]] || return 20
  if [[ $DIFF_MODE == failure ]]; then
    printf '%s\n' 'tests/cpp/benchmark/partial.cpp'
    return 1
  fi
  return 0
}
cargo() {
  [[ $1 == run ]] || return 21
  shift
  local package=""
  while (($#)); do
    case "$1" in
      -p|--package) package=$2; shift ;;
      --package=*) package=${1#*=} ;;
      --) shift; break ;;
    esac
    shift
  done
  [[ "$package" == caret-xtask && $1 == test-plan && $2 == --ci ]] || return 22
  if [[ $# == 2 ]]; then
    local input
    input=$(cat; printf '\001')
    [[ $input == $'\001' ]] || return 22
  fi
  printf 'changed_paths=[]\nformat=true\nfull_scope=true\n'
}
"#;
    let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    let output_path = std::env::temp_dir().join(format!(
        "caret-empty-ci-scope-{}-{}",
        std::process::id(),
        timestamp.as_nanos()
    ));
    std::fs::File::create_new(&output_path)?;
    let output = std::process::Command::new("/bin/bash")
        .args(["-c", &format!("{HARNESS}\n{script}")])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GITHUB_OUTPUT", &output_path)
        .env("EVENT_NAME", "push")
        .env("BASE_SHA", "")
        .env("BEFORE", before)
        .env("DIFF_MODE", diff_mode)
        .output();
    let published = std::fs::read_to_string(&output_path);
    std::fs::remove_file(output_path)?;
    let output = output?;
    if !output.status.success() {
        return Err(format!(
            "action filter script failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(published?)
}

fn parse_workflow_yaml(source: &str) -> Result<yaml_rust2::Yaml, Box<dyn Error>> {
    yaml_rust2::YamlLoader::load_from_str(source)?
        .into_iter()
        .next()
        .ok_or_else(|| "workflow YAML has no document".into())
}

fn filter_step(job: &yaml_rust2::Yaml) -> Result<&yaml_rust2::Yaml, Box<dyn Error>> {
    let step = job["steps"]
        .as_vec()
        .and_then(|steps| {
            steps
                .iter()
                .find(|step| step["id"].as_str() == Some("filter"))
        })
        .ok_or("filter step is missing")?;
    if !step_runs_on_success(step) {
        return Err("the filter step must run on successful jobs".into());
    }
    Ok(step)
}

fn step_runs_on_success(step: &yaml_rust2::Yaml) -> bool {
    match &step["if"] {
        yaml_rust2::Yaml::BadValue => true,
        yaml_rust2::Yaml::Boolean(true) => true,
        yaml_rust2::Yaml::String(condition) => matches!(
            wrapped_expression_body(condition).unwrap_or_else(|| condition.trim()),
            "true" | "success()"
        ),
        _ => false,
    }
}

fn wrapped_expression_body(expression: &str) -> Option<&str> {
    expression
        .trim()
        .strip_prefix("${{")
        .and_then(|inner| inner.strip_suffix("}}"))
        .map(str::trim)
}

fn is_format_gate(expression: &str) -> bool {
    let expression = wrapped_expression_body(expression).unwrap_or(expression);
    expression.split("||").any(|condition| {
        condition.split_once("==").is_some_and(|(key, value)| {
            key.trim() == "needs.changes.outputs.format" && value.trim() == "'true'"
        })
    })
}

#[test]
fn format_route_accepts_expression_spacing_and_rejects_invalid_outputs()
-> Result<(), Box<dyn Error>> {
    assert!(is_format_gate("${{needs.changes.outputs.format=='true'}}"));
    assert_eq!(
        wrapped_expression_body("${{steps.filter.outputs.format}}"),
        Some("steps.filter.outputs.format")
    );
    assert_eq!(wrapped_expression_body("steps.filter.outputs.format"), None);
    assert!(!is_format_gate("needs.changes.outputs.code == 'true'"));
    assert!(!is_format_gate("needs.changes.outputs.format == 't rue'"));
    let disabled_step = parse_workflow_yaml("steps:\n  - id: filter\n    if: ${{ false }}\n")?;
    assert!(filter_step(&disabled_step).is_err());
    Ok(())
}

#[cfg(unix)]
fn published_format_outputs(
    script: &str,
    expected_outputs: &str,
) -> Result<String, Box<dyn Error>> {
    const HARNESS: &str = r#"
set -euo pipefail

git() {
  if [[ $1 == cat-file ]]; then
    return 0
  fi
  [[ $1 == diff ]] || return 20
  printf '%s\n' "$BENCHMARK"
}

cargo() {
  [[ $1 == run ]] || return 21
  shift
  local package=""
  while (($#)); do
    case "$1" in
      -p|--package) package=$2; shift ;;
      --package=*) package=${1#*=} ;;
      --) shift; break ;;
    esac
    shift
  done
  [[ "$package" == caret-xtask && $1 == test-plan && $2 == --ci ]] || return 22
  if [[ $# == 4 && $3 == --base && -n "$4" ]]; then
    printf '%s' "$SELECTOR_OUTPUTS"
    return 0
  fi
  [[ $# == 2 ]] || return 22
  local changed_path
  IFS= read -r changed_path
  [[ $changed_path == "$BENCHMARK" ]] || return 23
  printf '%s' "$SELECTOR_OUTPUTS"
}
"#;
    let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    let output_path = std::env::temp_dir().join(format!(
        "caret-format-route-{}-{}",
        std::process::id(),
        timestamp.as_nanos()
    ));
    std::fs::File::create_new(&output_path)?;
    let output = std::process::Command::new("/bin/bash")
        .args(["-c", &format!("{HARNESS}\n{script}")])
        .env_clear()
        .env("PATH", "/nonexistent")
        .env("GITHUB_OUTPUT", &output_path)
        .env("EVENT_NAME", "pull_request")
        .env("BASE_SHA", "deadbeef")
        .env("BEFORE", "")
        .env("BENCHMARK", QT_FORMAT_BENCHMARK)
        .env("SELECTOR_OUTPUTS", expected_outputs)
        .output();
    let published = std::fs::read_to_string(&output_path);
    std::fs::remove_file(output_path)?;
    let output = output?;
    if !output.status.success() {
        return Err(format!(
            "action filter script failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(published?)
}

#[test]
fn changed_lint_dispatch_follows_the_shared_selector_plan() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let cmake_style = changed_lint_plan(&[".cmake-format.py".into()], &root)?;
    assert_eq!(
        cmake_style.actions(),
        [
            ChangedLintAction::CMake { all: true },
            ChangedLintAction::Layering
        ],
        "CMake style configuration must dispatch both CMake and layering lint"
    );

    let cmake_file = changed_lint_plan(&["native/adapters/CMakeLists.txt".into()], &root)?;
    assert_eq!(
        cmake_file.actions(),
        [
            ChangedLintAction::CMake { all: false },
            ChangedLintAction::Layering
        ],
        "single CMake file changes retain targeted cmake-lint plus layering"
    );

    let rust_only = changed_lint_plan(&["crates/caret-doc/src/lib.rs".into()], &root)?;
    assert!(
        rust_only.rust_packages.contains("caret-doc"),
        "Rust changes must preserve the selected package scope: {rust_only:?}"
    );
    assert!(rust_only.actions().is_empty(), "{rust_only:?}");

    let unknown = changed_lint_plan(&["unregistered/lint-input.txt".into()], &root)?;
    assert_eq!(
        unknown.rust_packages,
        cargo_packages(&root)?.into_keys().collect(),
        "unknown inputs must retain the full Rust lint fallback"
    );
    assert_eq!(
        unknown.actions(),
        [
            ChangedLintAction::CMake { all: true },
            ChangedLintAction::Layering
        ],
        "unknown inputs must retain the full CMake/layering fallback"
    );
    Ok(())
}

#[test]
fn changed_format_plan_keeps_rust_and_native_format_scopes() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let benchmark = "tests/performance/qt/cpu/software_canvas_benchmark.cpp";
    for path in [benchmark, "ai-docs/task/124-health-followup.md"] {
        let plan = changed_format_plan(&[path.into()], &root)?;
        assert!(
            plan.rust_packages.is_empty() && !plan.cpp_all && !plan.cmake_all,
            "{path}: {plan:?}"
        );
    }

    let mixed = changed_format_plan(
        &[benchmark.into(), "crates/caret-doc/src/lib.rs".into()],
        &root,
    )?;
    assert_eq!(
        mixed.rust_packages,
        BTreeSet::from(["caret-doc".to_owned()])
    );
    assert!(!mixed.cpp_all && !mixed.cmake_all, "{mixed:?}");

    let full = changed_format_plan(&["unregistered-build-input.txt".into()], &root)?;
    assert_eq!(
        full.rust_packages,
        cargo_packages(&root)?.into_keys().collect()
    );
    assert!(full.cpp_all && full.cmake_all, "{full:?}");
    Ok(())
}

#[test]
fn workspace_and_test_harness_changes_skip_qml_lint() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    for path in [
        "tests/Cargo.toml",
        "crates/caret-xtask/src/layering.rs",
        ".github/workflows/ci.yml",
        ".github/actions/changed-paths/action.yml",
    ] {
        let plan = make_plan(&[path.into()], &root)?;
        assert!(!plan.qml_lint, "{path}: {plan:?}");
    }
    Ok(())
}

#[test]
fn ffi_sources_select_the_ffi_package_and_native_labels() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    for path in [
        "crates/caret-ffi/src/lib.rs",
        "crates/caret-ffi/Cargo.toml",
        "crates/caret-ffi/build.rs",
    ] {
        let plan = make_plan(&[path.into()], &root)?;
        assert!(!plan.full, "{path}: {plan:?}");
        assert!(plan.packages_l1.contains("caret-ffi"), "{path}: {plan:?}");
        assert!(plan.native_labels.contains("qml"), "{path}: {plan:?}");
    }
    let outside = make_plan(&["unregistered/outside-any-crate.rs".into()], &root)?;
    assert!(outside.full, "{outside:?}");
    Ok(())
}

#[test]
fn unknown_native_module_selects_all_tests() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let plan = make_plan(&["native/unregistered/src/adapter.cpp".into()], &root)?;
    assert!(plan.full && plan.native && plan.qml, "{plan:?}");
    assert_eq!(plan.native_labels, all_native_labels());
    Ok(())
}

#[test]
fn kit_pin_manifest_change_triggers_full_scope_and_native_translation_tests()
-> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let plan = make_plan(&["Cargo.toml".into(), "Cargo.lock".into()], &root)?;
    assert!(plan.full, "{plan:?}");
    assert!(plan.native_labels.contains("i18n"));
    assert!(plan.native_labels.contains("qml"));
    Ok(())
}

#[test]
fn theme_sources_select_the_app_package_and_qml_tests() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    for path in [
        "qml/Themes/gui-default.vs",
        "qml/Themes/dark.vs",
        "qml/Themes/light.vs",
    ] {
        let plan = make_plan(&[path.into()], &root)?;
        assert!(plan.rust, "{plan:?}");
        assert!(plan.packages_l1.contains("caret-app"), "{plan:?}");
        assert!(plan.packages_l2.contains("caret-ffi"), "{plan:?}");
        assert!(!plan.packages_l2.contains("caret-launcher"), "{plan:?}");
        assert!(plan.native && plan.qml, "{plan:?}");
        assert!(plan.native_labels.contains("qml"), "{plan:?}");
        assert!(!plan.full, "{plan:?}");
    }
    Ok(())
}

#[test]
fn full_fallback_paths_schedule_every_domain() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    for path in [
        Some("native/CMakeLists.txt"),
        Some("unregistered/new-area/file.rs"),
        None,
    ] {
        let paths = path.map(|path| vec![path.into()]).unwrap_or_default();
        let plan = make_plan(&paths, &root)?;
        assert!(plan.full, "{path:?} must select the full suite");
        assert!(plan.code, "{path:?} must schedule code checks");
        assert!(plan.cargo_deps, "{path:?} must schedule dependency checks");
        assert!(
            plan.rust && plan.native && plan.qml,
            "{path:?} must schedule all domains"
        );
        assert!(plan.layering, "{path:?} must schedule layering checks");
        assert_eq!(plan.packages_l1.len(), 0);
        assert_eq!(plan.packages_l2.len(), cargo_packages(&root)?.len());
        assert_eq!(plan.native_labels, all_native_labels());
        if path.is_none() || path.is_some_and(|path| path.starts_with("unregistered/")) {
            assert!(plan.qml_lint, "{path:?} must retain fail-closed QML lint");
        }
        if path.is_none() {
            assert!(plan.cpp_lint_all && plan.cmake_lint_all, "{plan:?}");
            assert_eq!(plan.rust_lint_packages.len(), cargo_packages(&root)?.len());
        }
    }
    let launcher_build = make_plan(&["crates/launcher/build.rs".into()], &root)?;
    assert!(!launcher_build.full, "{launcher_build:?}");
    assert!(
        launcher_build.cpp && launcher_build.cmake,
        "{launcher_build:?}"
    );
    assert!(launcher_build.native, "{launcher_build:?}");
    Ok(())
}

#[test]
fn public_rust_build_inputs_expand_quality_together_with_tests() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let path = "crates/caret-build/src/assets.rs";
    let plan = make_plan(&[path.into()], &root)?;
    assert!(plan.full, "{path}");
    Ok(())
}

#[test]
fn native_module_change_selects_registered_label_closure() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let plan = make_plan(&["native/i18n/qm_catalog.cpp".into()], &root)?;
    assert!(!plan.full);
    assert_eq!(
        plan.native_labels,
        BTreeSet::from(["cpp".into(), "i18n".into(), "qml".into()])
    );
    let viewmodels = make_plan(&["native/viewmodels/theme/theme_catalog.cpp".into()], &root)?;
    assert!(!viewmodels.full);
    assert_eq!(viewmodels.native_labels, BTreeSet::from(["qml".into()]));
    assert!(!viewmodels.qml_lint, "{viewmodels:?}");
    // App.* CTest 用例在 native/app/CMakeLists.txt 注册为 "cpp;app"，改动 native/app 必须选中它们。
    let app_entry = make_plan(&["native/app/main.cpp".into()], &root)?;
    assert!(!app_entry.full);
    assert_eq!(
        app_entry.native_labels,
        BTreeSet::from(["app".into(), "cpp".into()])
    );
    assert!(!app_entry.qml, "{app_entry:?}");
    assert!(!app_entry.qml_lint, "{app_entry:?}");
    for header in [
        "native/adapters/document_path_adapter.hpp",
        "native/adapters/platform_fonts.hpp",
        "native/viewmodels/theme/theme_view_model.hpp",
        "native/adapters/window_chrome_metrics.hpp",
    ] {
        assert!(make_plan(&[header.into()], &root)?.qml_lint, "{header}");
    }
    let i18n = make_plan(&["native/i18n/qm_catalog.cpp".into()], &root)?;
    assert!(!i18n.qml_lint, "{i18n:?}");
    Ok(())
}

#[test]
fn tool_configs_expand_only_their_own_lint_scope() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let clang_format = make_plan(&[".clang-format".into()], &root)?;
    assert!(!clang_format.full);
    assert!(clang_format.format, "{clang_format:?}");
    assert!(clang_format.cpp_format_all);
    assert!(!clang_format.cpp_lint && !clang_format.qml_lint);

    let cmake = make_plan(&["native/CMakeLists.txt".into()], &root)?;
    assert!(cmake.cmake && cmake.layering);
    assert!(!cmake.cpp_lint && !cmake.qml_lint);

    let clang_tidy = make_plan(&[".clang-tidy".into()], &root)?;
    assert!(clang_tidy.cpp_lint && clang_tidy.cpp_lint_all);
    assert!(!clang_tidy.qml_lint && !clang_tidy.full);

    let cmake_format = make_plan(&[".cmake-format.py".into()], &root)?;
    assert!(cmake_format.cmake && cmake_format.cmake_lint_all);
    assert!(cmake_format.cmake_format_all);
    assert!(!cmake_format.cpp_lint && !cmake_format.qml_lint);

    let cargo_config = make_plan(&["Cargo.toml".into()], &root)?;
    assert!(cargo_config.full, "{cargo_config:?}");
    assert!(cargo_config.cpp && cargo_config.cmake && cargo_config.layering);
    assert!(!cargo_config.cpp_lint && !cargo_config.qml_lint);
    assert!(cargo_config.native && cargo_config.qml);

    let ci = make_plan(&[".github/workflows/ci.yml".into()], &root)?;
    assert!(!ci.full, "{ci:?}");
    assert!(ci.runner_tests, "{ci:?}");
    assert!(!ci.format, "{ci:?}");
    assert!(!ci.rust && !ci.code, "{ci:?}");
    assert!(ci.rust_lint_packages.is_empty(), "{ci:?}");
    assert!(!ci.cpp_lint, "{ci:?}");

    let mixed = make_plan(
        &[
            ".github/workflows/ci.yml".into(),
            "crates/caret-doc/src/lib.rs".into(),
        ],
        &root,
    )?;
    assert!(mixed.runner_tests && mixed.rust, "{mixed:?}");
    assert!(mixed.rust_lint_packages.contains("caret-doc"));
    assert!(!mixed.cpp_lint && !mixed.qml_lint, "{mixed:?}");

    for path in ["resources/i18n/caret-en.vs", "qml/Themes/gui-default.vs"] {
        let plan = make_plan(&[path.into()], &root)?;
        assert!(plan.rust, "{path}: {plan:?}");
        assert!(plan.rust_lint_packages.is_empty(), "{path}: {plan:?}");
    }
    Ok(())
}

#[test]
fn conditional_miri_and_sanitize_asan_follow_affected_domains() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;

    // 1. 应用、传递依赖和 Miri 调度改动触发烟测，native 检查留给其受影响路径。
    for path in [
        "crates/caret-app/src/document_storage.rs",
        "crates/caret-doc/src/lib.rs",
        "crates/caret-xtask/src/miri.rs",
    ] {
        let plan = make_plan(&[path.into()], &root)?;
        assert!(plan.miri, "{path}: 应触发条件 Miri: {plan:?}");
        assert!(
            !plan.sanitize_asan,
            "{path}: 不应触发 native ASan: {plan:?}"
        );
    }

    // 2. native C++/QML/FFI 触发条件 ASan+UBSan，不触发无关的 Miri。
    for path in [
        "native/adapters/icon_provider.cpp",
        "tests/cpp/i18n/qm_load_test.cpp",
        "crates/caret-ffi/src/settings.rs",
        "qml/App.qml",
    ] {
        let plan = make_plan(&[path.into()], &root)?;
        assert!(
            plan.sanitize_asan,
            "{path}: 应触发条件 ASan+UBSan: {plan:?}"
        );
        assert!(!plan.miri, "{path}: 不应触发 Miri: {plan:?}");
    }

    // 3. 不相关改动（workflow）两者均跳过。
    let workflow = make_plan(&[".github/workflows/ci.yml".into()], &root)?;
    assert!(!workflow.miri && !workflow.sanitize_asan, "{workflow:?}");

    // 5. main 全量 nextest 命令与单包分发保持排除 native 集成可执行目标。
    assert_eq!(
        workspace_rust_invocation(),
        [
            "nextest",
            "run",
            "--locked",
            "--workspace",
            "-E",
            "not (package(caret-tests) & binary(native))",
        ]
    );
    Ok(())
}

#[test]
fn fine_grained_format_and_asset_outputs_follow_path_scope() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;

    let rust_doc = make_plan(&["crates/caret-doc/src/lib.rs".into()], &root)?;
    assert!(rust_doc.format_rust);
    assert!(
        !rust_doc.format_cpp
            && !rust_doc.format_cmake
            && !rust_doc.format_qml
            && !rust_doc.format_vs
    );
    assert!(!rust_doc.clippy_needs_ffi && !rust_doc.clippy_needs_launcher);
    assert!(rust_doc.rust_needs_ffi && !rust_doc.rust_needs_launcher && rust_doc.rust_needs_fonts);

    let font_roles = make_plan(&["crates/caret-font-roles/src/lib.rs".into()], &root)?;
    assert!(font_roles.format_rust);
    assert!(!font_roles.clippy_needs_ffi && !font_roles.clippy_needs_launcher);
    assert!(
        font_roles.rust_needs_ffi && !font_roles.rust_needs_launcher && font_roles.rust_needs_fonts
    );

    let xtask = make_plan(&["crates/caret-xtask/src/lint.rs".into()], &root)?;
    assert!(!xtask.rust_needs_ffi && !xtask.rust_needs_launcher && !xtask.rust_needs_fonts);
    assert!(!xtask.clippy_needs_ffi && !xtask.clippy_needs_launcher);

    let ffi = make_plan(&["crates/caret-ffi/src/settings.rs".into()], &root)?;
    assert!(ffi.clippy_needs_ffi && !ffi.clippy_needs_launcher);
    assert!(ffi.rust_needs_ffi && ffi.rust_needs_launcher && ffi.rust_needs_fonts);

    let launcher = make_plan(&["crates/launcher/src/main.rs".into()], &root)?;
    assert!(launcher.clippy_needs_ffi && launcher.clippy_needs_launcher);
    assert!(launcher.rust_needs_ffi && launcher.rust_needs_launcher && launcher.rust_needs_fonts);

    let cpp_bench = make_plan(&[QT_FORMAT_BENCHMARK.into()], &root)?;
    assert!(cpp_bench.format_cpp && !cpp_bench.format_rust && !cpp_bench.format_cmake);
    assert!(!cpp_bench.format_qml && !cpp_bench.format_vs);

    let cmake = make_plan(&["native/i18n/CMakeLists.txt".into()], &root)?;
    assert!(cmake.format_cmake && !cmake.format_cpp && !cmake.format_qml && !cmake.format_vs);

    let qml = make_plan(&["qml/App.qml".into()], &root)?;
    assert!(qml.format_qml && !qml.format_cpp && !qml.format_cmake && !qml.format_vs);

    let theme = make_plan(&["qml/Themes/gui-default.vs".into()], &root)?;
    assert!(theme.format_vs && !theme.format_qml && !theme.format_cpp && !theme.format_cmake);

    assert!(!is_vs_format_path("tests/fixtures/dsl/artifacts.vs"));
    assert!(!is_vs_format_path("qml/Themes/fixtures/sample.vs"));
    assert!(!is_cmake_path("native/.cmake"));
    let fixture_vs = make_plan(&["tests/fixtures/dsl/artifacts.vs".into()], &root)?;
    assert!(fixture_vs.full && !fixture_vs.format_vs && !fixture_vs.format_rust);
    let non_utf8 = make_plan(&[yuki_xtask::test_scope::NON_UTF8_PATH.into()], &root)?;
    assert!(non_utf8.full && non_utf8.rust && non_utf8.native && non_utf8.qml);

    assert_eq!(parse_print_plan_args(&[])?, (false, None, "HEAD"));
    assert_eq!(
        parse_print_plan_args(&["--ci".into()])?,
        (true, None, "HEAD")
    );
    assert_eq!(
        parse_print_plan_args(&["--ci".into(), "--base".into(), "abc123".into()])?,
        (true, Some("abc123"), "HEAD")
    );
    assert_eq!(
        parse_print_plan_args(&[
            "--ci".into(),
            "--base".into(),
            "abc123".into(),
            "--head".into(),
            "def456".into(),
        ])?,
        (true, Some("abc123"), "def456")
    );
    assert!(parse_print_plan_args(&["--ci".into(), "--base".into()]).is_err());
    assert!(parse_print_plan_args(&["--ci".into(), "--base".into(), "   ".into()]).is_err());
    assert!(parse_print_plan_args(&["--base".into(), "abc123".into()]).is_err());

    let mut outputs = Vec::new();
    write_plan_output(
        &rust_doc,
        &["crates/caret-doc/src/lib.rs".into()],
        true,
        &mut outputs,
    )?;
    let outputs = String::from_utf8(outputs)?;
    for expected in [
        "format_rust=true",
        "format_cpp=false",
        "format_cmake=false",
        "format_qml=false",
        "format_vs=false",
        "clippy_needs_ffi=false",
        "clippy_needs_launcher=false",
        "rust_needs_ffi=true",
        "rust_needs_launcher=false",
        "rust_needs_fonts=true",
    ] {
        assert!(
            outputs.lines().any(|line| line == expected),
            "missing {expected} in:\n{outputs}"
        );
    }
    Ok(())
}

#[test]
fn affected_rust_benches_have_an_independent_package_scope() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let all = r#"["caret-app","caret-engine","caret-layout"]"#;
    for (path, expected) in [
        ("Cargo.toml", all),
        ("crates/caret-xtask/src/main.rs", "[]"),
        ("tests/performance/rust/cpu/layout_criterion.rs", all),
        ("crates/caret-doc/src/lib.rs", all),
        (
            "tests/performance/rust/cpu/document_view_input_criterion.rs",
            r#"["caret-app"]"#,
        ),
    ] {
        let mut bytes = Vec::new();
        make_plan(&[path.into()], &root)?.write_github_outputs(&mut bytes)?;
        let output = String::from_utf8(bytes)?;
        assert_eq!(
            output
                .lines()
                .find_map(|line| line.strip_prefix("bench_packages=")),
            Some(expected),
            "{path}"
        );
    }

    let action = parse_workflow_yaml(include_str!(
        "../../../../.github/actions/changed-paths/action.yml"
    ))?;
    let workflow = parse_workflow_yaml(include_str!("../../../../.github/workflows/ci.yml"))?;
    assert_eq!(
        action["outputs"]["bench_packages"]["value"].as_str(),
        Some("${{ steps.filter.outputs.bench_packages }}")
    );
    assert_eq!(
        workflow["jobs"]["changes"]["outputs"]["bench_packages"].as_str(),
        Some("${{ steps.filter.outputs.bench_packages }}")
    );
    let steps = workflow["jobs"]["test-rust"]["steps"]
        .as_vec()
        .ok_or("missing Rust test steps")?;
    let bench_index = steps
        .iter()
        .position(|step| step["name"].as_str() == Some("Check affected Rust benches"))
        .ok_or("missing bench step")?;
    let validation = steps[..bench_index]
        .iter()
        .find(|step| step["name"].as_str() == Some("Validate affected Rust package selection"))
        .ok_or("missing package validation before bench check")?;
    let bench = &steps[bench_index];
    assert_eq!(
        validation["env"]["BENCH_PACKAGES"],
        bench["env"]["BENCH_PACKAGES"]
    );
    assert_eq!(
        validation["env"]["TEST_PACKAGES"].as_str(),
        Some("${{ needs.changes.outputs.test_packages }}")
    );
    let command = bench["run"].as_str().ok_or("missing bench command")?;
    assert!(command.contains("$BENCH_PACKAGES") && !command.contains("$TEST_PACKAGES"));
    assert_eq!(
        bench["env"]["BENCH_PACKAGES"].as_str(),
        Some("${{ needs.changes.outputs.bench_packages }}")
    );
    assert_eq!(
        bench["if"].as_str(),
        Some("needs.changes.outputs.bench_packages != '[]'")
    );
    for name in [
        "Test affected Rust packages",
        "Build affected Rust binary targets",
    ] {
        let step = steps
            .iter()
            .find(|step| step["name"].as_str() == Some(name))
            .ok_or_else(|| format!("missing {name} step"))?;
        assert_eq!(
            step["env"]["TEST_PACKAGES"].as_str(),
            Some("${{ needs.changes.outputs.test_packages }}")
        );
    }
    Ok(())
}
