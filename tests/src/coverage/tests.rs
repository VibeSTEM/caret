//! 验证覆盖率报告解析和门槛计算。

use super::*;

fn fixture(functions: u64, lines: u64) -> Value {
    let totals = json!({
        "functions": {"count": 100, "covered": functions},
        "lines": {"count": 100, "covered": lines}
    });
    let files: Vec<Value> = CRATE_MINIMUMS
        .iter()
        .map(|minimum| {
            json!({
                "filename": format!("/repo/crates/{}/src/lib.rs", minimum.name),
                "summary": {
                    "functions": {"count": 100, "covered": functions.max(minimum.functions)},
                    "lines": {"count": 100, "covered": lines.max(minimum.lines)}
                }
            })
        })
        .collect();
    json!({
        "type": "llvm.coverage.json.export",
        "version": "3.1.0",
        "data": [{
            "totals": totals,
            "files": files
        }]
    })
}

#[test]
fn coverage_scope_tracks_workspace_members_and_excludes_only_infrastructure()
-> Result<(), Box<dyn Error>> {
    let metadata = json!({
        "workspace_members": ["app-id", "build-id", "future-domain-id", "tests-id"],
        "packages": [
            {"id": "app-id", "name": "caret-app"},
            {"id": "build-id", "name": "caret-build"},
            {"id": "future-domain-id", "name": "caret-future-domain"},
            {"id": "tests-id", "name": "caret-tests"},
            {"id": "external-id", "name": "serde"}
        ]
    });
    assert_eq!(
        coverage_packages_from_metadata(&metadata)?,
        ["caret-app", "caret-build", "caret-future-domain"]
    );
    Ok(())
}

fn parse(value: &Value) -> Result<Report, Box<dyn Error>> {
    Report::parse(&serde_json::to_vec(value)?, Path::new("/repo"))
}
#[test]
fn gate_accepts_boundary_and_rejects_either_deficit() -> Result<(), Box<dyn Error>> {
    parse(&fixture(85, 85))?.check_gate()?;
    assert!(parse(&fixture(84, 100))?.check_gate().is_err());
    assert!(parse(&fixture(100, 84))?.check_gate().is_err());
    let rounded = Metric {
        covered: 84_999,
        count: 100_000,
    };
    assert_eq!(rounded.percent(), "85.00%");
    assert!(!rounded.reaches(FUNCTIONS_MINIMUM));
    Ok(())
}

#[test]
fn native_product_coverage_gate_checks_function_and_line_thresholds() -> Result<(), Box<dyn Error>>
{
    let summary = serde_json::to_vec(&json!({
        "type": "llvm.coverage.json.export",
        "version": "2.0.0",
        "data": [{"totals": {
            "functions": {"count": 100, "covered": 85},
            "lines": {"count": 100, "covered": 85}
        }}]
    }))?;
    let coverage = NativeCoverage::parse(&summary)?;
    coverage.check_gate(NATIVE_COVERAGE_MINIMUM)?;
    assert!(coverage.summary().contains("85.00%"));

    let below_gate = serde_json::to_vec(&json!({
        "type": "llvm.coverage.json.export",
        "version": "2.0.0",
        "data": [{"totals": {
            "functions": {"count": 100, "covered": 100},
            "lines": {"count": 100, "covered": 84}
        }}]
    }))?;
    assert!(
        NativeCoverage::parse(&below_gate)?
            .check_gate(NATIVE_COVERAGE_MINIMUM)
            .is_err()
    );

    let below_function_gate = serde_json::to_vec(&json!({
        "type": "llvm.coverage.json.export",
        "version": "2.0.0",
        "data": [{"totals": {
            "functions": {"count": 100, "covered": 84},
            "lines": {"count": 100, "covered": 100}
        }}]
    }))?;
    assert!(
        NativeCoverage::parse(&below_function_gate)?
            .check_gate(NATIVE_COVERAGE_MINIMUM)
            .is_err()
    );
    Ok(())
}

#[test]
fn native_product_coverage_gate_rejects_empty_or_malformed_reports() {
    for bytes in [
        br#"{"type":"other","data":[]}"#.as_slice(),
        br#"{"type":"llvm.coverage.json.export","data":[]}"#.as_slice(),
        br#"{"type":"llvm.coverage.json.export","data":[{"totals":{"lines":{"count":1,"covered":1}}}]}"#.as_slice(),
        br#"{"type":"llvm.coverage.json.export","data":[{"totals":{"functions":{"count":1,"covered":1}}}]}"#.as_slice(),
        br#"{"type":"llvm.coverage.json.export","data":[{"totals":{"functions":{"count":1,"covered":1},"lines":{"count":0,"covered":0}}}]}"#.as_slice(),
        br#"{"type":"llvm.coverage.json.export","data":[{"totals":{"functions":{"count":1,"covered":1},"lines":{"count":10,"covered":11}}}]}"#.as_slice(),
    ] {
        assert!(NativeCoverage::parse(bytes).is_err());
    }
}

#[test]
fn rejects_missing_empty_and_invalid_statistics() -> Result<(), Box<dyn Error>> {
    assert!(Report::parse(b"not json", Path::new("/repo")).is_err());
    for version in [json!(null), json!("2.0.1"), json!("4.0.0")] {
        let mut value = fixture(100, 100);
        value["version"] = version;
        assert!(parse(&value).is_err());
    }
    let mut value = fixture(100, 100);
    value["data"][0]["totals"]["lines"] = json!(null);
    assert!(parse(&value).is_err());
    for replacement in [json!([]), json!([{}]), json!([{}, {}])] {
        let mut value = fixture(100, 100);
        value["data"] = replacement;
        assert!(parse(&value).is_err());
    }
    let mut value = fixture(100, 100);
    value["data"][0]["files"] = json!([]);
    assert!(parse(&value).is_err());
    assert!(parse(&fixture(101, 100)).is_err());
    let mut value = fixture(0, 0);
    value["data"][0]["totals"]["functions"]["count"] = json!(0);
    value["data"][0]["totals"]["lines"]["count"] = json!(0);
    assert!(parse(&value)?.check_gate().is_err());
    Ok(())
}
#[test]
fn crate_summary_combines_files_and_preserves_zero_denominator() -> Result<(), Box<dyn Error>> {
    let mut value = fixture(100, 100);
    let file = value["data"][0]["files"][0].clone();
    value["data"][0]["files"]
        .as_array_mut()
        .ok_or("files")?
        .push(file);
    let report = parse(&value)?;
    assert!(
        report
            .summary()
            .contains("caret-app: functions 200/200 (100.00%)")
    );
    assert_eq!(Metric::default().percent(), "n/a");
    let mut metric = Metric {
        covered: u64::MAX,
        count: u64::MAX,
    };
    assert!(
        metric
            .add(Metric {
                covered: 1,
                count: 1
            })
            .is_err()
    );
    Ok(())
}

#[test]
fn per_file_report_orders_the_weakest_behavior_coverage_first() -> Result<(), Box<dyn Error>> {
    let value = json!({
        "type": "llvm.coverage.json.export",
        "version": "3.1.0",
        "data": [{
            "totals": {
                "functions": {"count": 10, "covered": 7},
                "lines": {"count": 100, "covered": 90}
            },
            "files": [
                {
                    "filename": "/repo/crates/caret-app/src/document.rs",
                    "summary": {
                        "functions": {"count": 5, "covered": 1},
                        "lines": {"count": 50, "covered": 49}
                    }
                },
                {
                    "filename": "/repo/crates/caret-doc/src/model.rs",
                    "summary": {
                        "functions": {"count": 5, "covered": 5},
                        "lines": {"count": 50, "covered": 41}
                    }
                }
            ]
        }]
    });
    let report = parse(&value)?;
    let summary = report.file_summary();
    let weakest = summary
        .find("caret-app/src/document.rs")
        .ok_or("缺少低覆盖源文件")?;
    let strongest = summary
        .find("caret-doc/src/model.rs")
        .ok_or("缺少高覆盖源文件")?;
    assert!(weakest < strongest);
    assert!(summary.contains("functions 1/5 (20.00%)"));
    assert!(summary.contains("lines 49/50 (98.00%)"));
    Ok(())
}

#[test]
fn per_crate_gate_accepts_exact_minimums_and_rejects_any_crate_deficit()
-> Result<(), Box<dyn Error>> {
    let mut exact = fixture(100, 100);
    let exact_files: Vec<Value> = CRATE_MINIMUMS
        .iter()
        .map(|minimum| {
            json!({
                "filename": format!("/repo/crates/{}/src/lib.rs", minimum.name),
                "summary": {
                    "functions": {"count": 100, "covered": minimum.functions},
                    "lines": {"count": 100, "covered": minimum.lines}
                }
            })
        })
        .collect();
    exact["data"][0]["files"] = Value::Array(exact_files);
    let report = parse(&exact)?;
    report.check_gate()?;
    let summary = report.summary();
    assert!(summary.contains(
        "caret-build: functions 48/100 (48.00%), lines 57/100 (57.00%) [gate >= 48%/57%]"
    ));

    for (index, minimum) in CRATE_MINIMUMS.iter().enumerate() {
        let mut fn_drop = exact.clone();
        fn_drop["data"][0]["files"][index]["summary"]["functions"]["covered"] =
            json!(minimum.functions - 1);
        let err = parse(&fn_drop)?
            .check_gate()
            .err()
            .ok_or("函数低于门槛的 crate 应被拒绝")?
            .to_string();
        assert!(err.contains(minimum.name), "{err}");

        let mut line_drop = exact.clone();
        line_drop["data"][0]["files"][index]["summary"]["lines"]["covered"] =
            json!(minimum.lines - 1);
        let err = parse(&line_drop)?
            .check_gate()
            .err()
            .ok_or("行覆盖低于门槛的 crate 应被拒绝")?
            .to_string();
        assert!(err.contains(minimum.name), "{err}");
    }
    Ok(())
}

#[test]
fn per_crate_gate_rejects_missing_or_unregistered_crates() -> Result<(), Box<dyn Error>> {
    let mut missing = fixture(100, 100);
    missing["data"][0]["files"]
        .as_array_mut()
        .ok_or("files")?
        .pop();
    assert!(parse(&missing)?.check_gate().is_err());

    let mut unregistered = fixture(100, 100);
    unregistered["data"][0]["files"]
        .as_array_mut()
        .ok_or("files")?
        .push(json!({
            "filename": "/repo/crates/caret-unregistered/src/lib.rs",
            "summary": {
                "functions": {"count": 100, "covered": 100},
                "lines": {"count": 100, "covered": 100}
            }
        }));
    let err = parse(&unregistered)?
        .check_gate()
        .err()
        .ok_or("未登记 crate 应被拒绝")?
        .to_string();
    assert!(err.contains("caret-unregistered"), "{err}");

    let registered: Vec<String> = CRATE_MINIMUMS
        .iter()
        .map(|minimum| minimum.name.to_owned())
        .collect();
    check_registered_packages(&registered)?;
    let mut with_unregistered = registered;
    with_unregistered.push("caret-unregistered".to_owned());
    assert!(check_registered_packages(&with_unregistered).is_err());
    Ok(())
}
