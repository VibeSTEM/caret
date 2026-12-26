//! 检查共享准备后的测试范围和缓存边界。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::*;
use yaml_rust2::Yaml;

fn steps<'a>(workflow: &'a Yaml, job: &str) -> &'a [Yaml] {
    workflow["jobs"][job]["steps"]
        .as_vec()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

#[test]
fn pinned_tools_are_prepared_outside_the_workspace_cache() -> Result<(), Box<dyn Error>> {
    let ci = parse_workflow_yaml(include_str!("../../../../../.github/workflows/ci.yml"))?;
    let nightly =
        parse_workflow_yaml(include_str!("../../../../../.github/workflows/nightly.yml"))?;
    let tool = parse_workflow_yaml(include_str!(
        "../../../../../.github/actions/caret-cargo-tool/action.yml"
    ))?;
    let identity = tool["runs"]["steps"][0]["run"]
        .as_str()
        .ok_or("missing tool key")?;
    assert!(!identity.contains("rust-toolchain"));
    for input in [
        "RUNNER_OS",
        "RUNNER_ARCH",
        "VERSION_ID",
        "$TOOL",
        "$version",
    ] {
        assert!(identity.contains(input));
    }
    for (workflow, job, expected) in [
        (&ci, "dependencies", &["cargo-machete", "cargo-deny"][..]),
        (&ci, "test-rust", &["cargo-nextest"]),
        (&nightly, "full-lint", &["cargo-machete", "cargo-deny"]),
        (&nightly, "rust-coverage", &["cargo-llvm-cov"]),
    ] {
        let tools = steps(workflow, job)
            .iter()
            .take_while(|step| step["uses"].as_str() != Some("./.github/actions/caret-sccache"))
            .filter(|step| step["uses"].as_str() == Some("./.github/actions/caret-cargo-tool"))
            .filter_map(|step| step["with"]["tool"].as_str())
            .collect::<Vec<_>>();
        assert_eq!(tools, expected);
    }
    Ok(())
}

#[test]
fn shared_qt_jobs_keep_independent_suites() -> Result<(), Box<dyn Error>> {
    let ci = parse_workflow_yaml(include_str!("../../../../../.github/workflows/ci.yml"))?;
    let nightly =
        parse_workflow_yaml(include_str!("../../../../../.github/workflows/nightly.yml"))?;
    for (workflow, job) in [(&ci, "native"), (&nightly, "qt-performance")] {
        let shared = steps(workflow, job);
        for action in [
            "project-toolchain@",
            "linux-gl-prereqs",
            "caret-asset-cache",
            "compiler-cache@",
        ] {
            assert_eq!(
                shared
                    .iter()
                    .filter(|step| step["uses"]
                        .as_str()
                        .is_some_and(|name| name.contains(action))
                        && step["with"]["mode"].as_str() != Some("save"))
                    .count(),
                1
            );
        }
    }
    for (id, selector) in [("cpp-test", r#". != "qml""#), ("qml-test", r#". == "qml""#)] {
        let test = steps(&ci, "native")
            .iter()
            .find(|s| s["id"].as_str() == Some(id))
            .ok_or("missing native suite")?;
        assert!(
            test["if"]
                .as_str()
                .unwrap_or_default()
                .contains("!cancelled()")
        );
        assert!(test["run"].as_str().unwrap_or_default().contains(selector));
    }
    let qt = steps(&nightly, "qt-performance");
    for (suite, platform) in [("cpu", "offscreen"), ("gpu", "xcb")] {
        let command = format!("cargo performance qt {suite} --samples 31");
        let step = qt
            .iter()
            .find(|s| s["run"].as_str().is_some_and(|run| run.contains(&command)))
            .ok_or("missing benchmark")?;
        assert_eq!(step["env"]["QT_QPA_PLATFORM"].as_str(), Some(platform));
        if suite == "gpu" {
            assert!(
                step["if"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("!cancelled()")
            );
            assert!(
                step["run"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("xvfb-run")
            );
        }
        assert!(qt.iter().any(|s| {
            s["with"]["path"]
                .as_str()
                .is_some_and(|p| p.ends_with(&format!("/qt-{suite}.log")))
                && s["if"].as_str() == Some("always()")
        }));
    }
    assert!(nightly["jobs"]["full-tests"]["if"].is_badvalue());
    assert!(
        steps(&nightly, "full-tests")
            .iter()
            .any(|s| s["run"].as_str() == Some("cargo test --locked --workspace"))
    );
    Ok(())
}
