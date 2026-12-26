//! 核对 Rust 编译缓存范围、工作流接线与保存边界。

use super::*;

#[cfg(unix)]
#[test]
fn sccache_setup_scopes_selected_jobs() -> Result<(), Box<dyn Error>> {
    let action = parse_workflow_yaml(include_str!(
        "../../../../../.github/actions/caret-sccache/action.yml"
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

    let setup_for_job =
        |selection: &str, os: &str, arch: &str, measurement: &str, job: &str, run_id: &str| {
            let output = action_outputs(
                script,
                &[
                    ("MEASUREMENT", measurement),
                    ("PROFILE", "debug"),
                    ("TOOLCHAIN", "toolchainhash"),
                    ("RUNNER_OS", os),
                    ("RUNNER_ARCH", arch),
                    ("GITHUB_JOB", job),
                    ("GITHUB_RUN_ID", run_id),
                    ("SELECTION", selection),
                ],
            )?;
            Ok::<_, Box<dyn Error>>(
                output
                    .lines()
                    .filter_map(|line| line.split_once('='))
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect::<BTreeMap<_, _>>(),
            )
        };

    let run_setup = |selection: &str, os: &str, arch: &str| {
        setup_for_job(selection, os, arch, "false", "test-rust", "100")
    };
    let regular_a = run_setup("caret-app", "Linux", "X64")?;
    let regular_b = run_setup("caret-tests", "Linux", "X64")?;
    let xtask = run_setup("caret-xtask", "Linux", "X64")?;
    let mixed = run_setup("caret-tests,caret-xtask", "Linux", "X64")?;
    let full = run_setup("", "Linux", "X64")?;
    for values in [&regular_a, &regular_b, &xtask, &mixed, &full] {
        assert!(values["scope_prefix"].starts_with(&values["prefix"]));
        assert!(values["key"].starts_with(&values["scope_prefix"]));
    }
    assert_eq!(regular_a["prefix"], regular_b["prefix"]);
    assert_eq!(mixed["prefix"], regular_a["prefix"]);
    assert_eq!(full["prefix"], regular_a["prefix"]);
    assert_ne!(regular_a["scope_prefix"], regular_b["scope_prefix"]);
    assert_eq!(regular_a["size"], "256M");
    assert_eq!(xtask["size"], "32M");
    assert_eq!(mixed["size"], "256M");
    assert_eq!(full["size"], "256M");
    assert_ne!(xtask["prefix"], regular_a["prefix"]);

    for (os, arch) in [("macOS", "ARM64"), ("Windows", "X64")] {
        let platform = run_setup("", os, arch)?;
        assert_ne!(platform["prefix"], full["prefix"]);
        assert!(platform["prefix"].contains(&format!("-{os}-{arch}-")));
    }
    for (profile, toolchain) in [("invalid", "toolchainhash"), ("debug", "")] {
        assert!(
            action_outputs(
                script,
                &[
                    ("MEASUREMENT", "false"),
                    ("PROFILE", profile),
                    ("TOOLCHAIN", toolchain),
                    ("RUNNER_OS", "Linux"),
                    ("RUNNER_ARCH", "X64"),
                    ("GITHUB_JOB", "test-rust"),
                    ("GITHUB_RUN_ID", "100"),
                    ("SELECTION", ""),
                ],
            )
            .is_err()
        );
    }

    let measured_cold = setup_for_job("", "Linux", "X64", "true", "cold", "200")?;
    let measured_warm = setup_for_job("", "Linux", "X64", "true", "warm", "200")?;
    let other_run = setup_for_job("", "Linux", "X64", "true", "cold", "201")?;
    assert_eq!(measured_cold["key"], measured_warm["key"]);
    assert_eq!(measured_cold["scope_prefix"], measured_warm["scope_prefix"]);
    assert!(measured_cold["prefix"].starts_with("measure-200-caret-sccache-v2-"));
    assert!(!measured_cold["prefix"].starts_with(&full["prefix"]));
    assert_ne!(measured_cold["key"], other_run["key"]);
    assert_ne!(measured_cold["prefix"], other_run["prefix"]);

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
    let ci = parse_workflow_yaml(include_str!("../../../../../.github/workflows/ci.yml"))?;
    let nightly =
        parse_workflow_yaml(include_str!("../../../../../.github/workflows/nightly.yml"))?;
    let package =
        parse_workflow_yaml(include_str!("../../../../../.github/workflows/package.yml"))?;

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
    assert_eq!(
        inputs["selection"]
            .as_str()
            .and_then(wrapped_expression_body),
        Some("join(fromJSON(needs.changes.outputs.test_packages), ',')"),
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
