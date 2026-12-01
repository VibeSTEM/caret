//! 验证变更路径选择测试范围和检查任务。

use super::*;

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
        "tools/sdk/toolchain.cmake",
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
    let plan = make_plan(&["crates/caret-foundation/Cargo.toml".into()], &root)?;
    assert!(plan.packages_l1.contains("caret-foundation"));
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
    let path = "tests/src/lint.rs";
    let plan = make_plan(&[path.into()], &root)?;
    assert!(!plan.full, "{path}: {plan:?}");
    assert!(!plan.qml_lint, "{path}: {plan:?}");
    assert!(!plan.cpp_lint && !plan.cpp_lint_all, "{path}: {plan:?}");
    assert!(plan.packages_l1.contains("caret-tests"), "{plan:?}");
    assert!(!plan.native, "{path}: {plan:?}");
    Ok(())
}

#[test]
fn rust_test_harness_sources_stay_scoped_to_the_runner() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    for path in [
        "tests/Cargo.toml",
        "tests/src/coverage.rs",
        "tests/src/layering.rs",
    ] {
        let plan = make_plan(&[path.into()], &root)?;
        assert!(plan.rust, "{path}: {plan:?}");
        assert!(plan.packages_l1.contains("caret-tests"), "{path}: {plan:?}");
        assert!(!plan.full, "{path}: {plan:?}");
        assert!(!plan.native, "{path}: {plan:?}");
        assert!(
            plan.layering == (path == "tests/src/layering.rs" || path == "tests/Cargo.toml"),
            "{path}: {plan:?}"
        );
    }
    let build = make_plan(&["tests/src/build.rs".into()], &root)?;
    assert!(build.native, "{build:?}");
    assert!(build.native_labels.contains("qml"), "{build:?}");
    assert!(!build.full, "{build:?}");
    let selector = make_plan(&["tests/src/test_scope.rs".into()], &root)?;
    assert!(!selector.full && selector.rust, "{selector:?}");
    assert!(selector.packages_l1.contains("caret-tests"), "{selector:?}");
    assert_eq!(
        selector.rust_lint_packages,
        BTreeSet::from(["caret-tests".into()]),
        "{selector:?}"
    );
    assert!(selector.native_labels.is_empty(), "{selector:?}");
    assert!(!selector.cpp_lint, "{selector:?}");
    assert!(!selector.qml_lint, "{selector:?}");
    Ok(())
}

#[test]
fn dslc_and_app_changes_select_their_packages() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let dslc = make_plan(&["crates/caret-dslc/src/main.rs".into()], &root)?;
    assert!(dslc.packages_l1.contains("caret-dslc"), "{dslc:?}");
    assert!(dslc.packages_l2.is_empty(), "{dslc:?}");
    assert!(!dslc.native);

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
            "tests/performance/rust/cpu/dsl_core_criterion.rs",
            "caret-dsl-core",
        ),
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

#[test]
fn qt_benchmark_format_signal_reaches_the_ci_format_job() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let plan = make_plan(
        &["tests/performance/qt/cpu/software_canvas_benchmark.cpp".into()],
        &root,
    )?;
    let mut outputs = Vec::new();
    plan.write_github_outputs(&mut outputs)?;
    let outputs = String::from_utf8(outputs)?;
    assert!(outputs.lines().any(|line| line == "format=true"));
    assert!(outputs.lines().any(|line| line == "code=false"));

    let action: Vec<_> = include_str!("../../../.github/actions/changed-paths/action.yml")
        .lines()
        .collect();
    let action_format = ci_mapping(ci_mapping(&action, "outputs:")?, "  format:")?;
    assert!(action_format.contains(&"    value: ${{ steps.filter.outputs.format }}"));
    let steps = ci_mapping(ci_mapping(&action, "runs:")?, "  steps:")?;
    let filter = ci_mapping(steps, "    - id: filter")?;
    assert!(
        ci_mapping(filter, "      run: |")?.iter().any(|line| line.trim() ==
            r#"printf '%s\n' "$files" | cargo run --quiet --locked --package caret-tests -- test-plan --ci >> "$GITHUB_OUTPUT""#),
        "the filter must publish the selector's outputs"
    );

    let workflow: Vec<_> = include_str!("../../../.github/workflows/ci.yml")
        .lines()
        .collect();
    let jobs = ci_mapping(&workflow, "jobs:")?;
    let changes = ci_mapping(jobs, "  changes:")?;
    assert!(
        ci_mapping(changes, "    outputs:")?
            .contains(&"      format: ${{ steps.filter.outputs.format }}")
    );
    assert!(changes.windows(2).any(|step| step
        == [
            "      - id: filter",
            "        uses: ./.github/actions/changed-paths",
        ]));
    let format_job = ci_mapping(jobs, "  format:")?;
    assert!(format_job.contains(&"    needs: [changes]"));
    assert_eq!(
        format_job
            .iter()
            .find_map(|line| line.strip_prefix("    if: ")),
        Some("needs.changes.outputs.format == 'true'"),
        "the format-only path must use the format output to enable the job"
    );
    Ok(())
}

// 按现有 YAML 缩进限定检查范围，避免匹配其他任务或 action 输出中的同名字段。
fn ci_mapping<'a>(lines: &'a [&'a str], heading: &str) -> Result<&'a [&'a str], String> {
    let start = lines
        .iter()
        .position(|line| line.trim_end() == heading)
        .ok_or_else(|| format!("Missing CI mapping: {heading}"))?;
    let indent = heading.len() - heading.trim_start().len();
    let rest = &lines[start + 1..];
    let end = rest
        .iter()
        .position(|line| {
            let trimmed = line.trim_start();
            !trimmed.is_empty() && !trimmed.starts_with('#') && line.len() - trimmed.len() <= indent
        })
        .unwrap_or(rest.len());
    Ok(&rest[..end])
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
        "tests/src/layering.rs",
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
fn dsl_build_dependency_selects_native_translation_tests() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let plan = make_plan(&["crates/caret-dsl-core/Cargo.toml".into()], &root)?;
    assert!(plan.packages_l1.contains("caret-dsl-core"));
    assert!(plan.packages_l2.contains("caret-dslc"), "{plan:?}");
    assert!(plan.packages_l2.contains("caret-app"), "{plan:?}");
    assert!(plan.native_labels.contains("i18n"));
    assert!(plan.native_labels.contains("qml"));
    Ok(())
}

#[test]
fn theme_sources_select_the_app_package_and_qml_tests() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    for path in [
        "qml/Themes/gui-default.pa",
        "qml/Themes/dark.pa",
        "qml/Themes/light.pa",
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
            "crates/caret-foundation/src/lib.rs".into(),
        ],
        &root,
    )?;
    assert!(mixed.runner_tests && mixed.rust, "{mixed:?}");
    assert!(mixed.rust_lint_packages.contains("caret-foundation"));
    assert!(!mixed.cpp_lint && !mixed.qml_lint, "{mixed:?}");

    for path in ["resources/i18n/caret-en.pa", "qml/Themes/gui-default.pa"] {
        let plan = make_plan(&[path.into()], &root)?;
        assert!(plan.rust, "{path}: {plan:?}");
        assert!(plan.rust_lint_packages.is_empty(), "{path}: {plan:?}");
    }
    Ok(())
}

#[test]
fn conditional_miri_and_sanitize_asan_follow_affected_domains() -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;

    // 1. 纯 caret-app 或传递依赖（caret-doc）触发 Miri，不触发 ASan。
    for path in [
        "crates/caret-app/src/document_storage.rs",
        "crates/caret-doc/src/lib.rs",
    ] {
        let plan = make_plan(&[path.into()], &root)?;
        assert!(plan.miri, "{path}: 应触发条件 Miri: {plan:?}");
        assert!(
            !plan.sanitize_asan,
            "{path}: 不应触发 native ASan: {plan:?}"
        );
    }

    // 2. caret-dsl-core 同时被 native i18n/QML 与 Miri 检查覆盖。
    let dsl_core = make_plan(&["crates/caret-dsl-core/src/lib.rs".into()], &root)?;
    assert!(dsl_core.miri && dsl_core.sanitize_asan, "{dsl_core:?}");

    // 3. native C++/QML/FFI 触发条件 ASan+UBSan，不触发无关的 Miri。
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

    // 4. 不相关改动（caret-dslc CLI、workflow）两者均跳过。
    for path in ["crates/caret-dslc/src/main.rs", ".github/workflows/ci.yml"] {
        let plan = make_plan(&[path.into()], &root)?;
        assert!(!plan.miri && !plan.sanitize_asan, "{path}: {plan:?}");
    }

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
