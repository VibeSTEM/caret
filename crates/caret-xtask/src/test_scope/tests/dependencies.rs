//! 共享工具链准备时，三项依赖检查仍按各自的范围触发。

use super::*;

#[test]
fn dependency_checks_keep_independent_triggers() -> Result<(), Box<dyn Error>> {
    let workflow = parse_workflow_yaml(include_str!("../../../../../.github/workflows/ci.yml"))?;
    let job = &workflow["jobs"]["dependencies"];
    let steps = job["steps"].as_vec().ok_or("missing dependency checks")?;
    let condition = |step: &yaml_rust2::Yaml| {
        let value = step["if"].as_str().unwrap_or_default();
        wrapped_expression_body(value)
            .unwrap_or(value)
            .trim()
            .to_owned()
    };
    let audit = "needs.changes.outputs.cargo_deps == 'true'";
    let layering = "needs.changes.outputs.layering == 'true'";
    let machete = "needs.changes.outputs.rust_lint_packages != '[]'";
    assert_eq!(condition(job), [audit, layering, machete].join(" || "));
    let command = |name: &str| steps.iter().find(|step| step["run"].as_str() == Some(name));
    assert_eq!(
        condition(command("cargo lint layering --no-build --check").ok_or("missing layering")?),
        layering
    );
    for (trigger, tool, run) in [
        (machete, "machete-cache", "cargo lint machete --check"),
        (audit, "deny-cache", "cargo audit"),
    ] {
        let restore = steps
            .iter()
            .find(|step| step["id"].as_str() == Some(tool))
            .ok_or("missing tool restore")?;
        assert_eq!(
            condition(restore),
            format!("!cancelled() && steps.deps.outcome == 'success' && {trigger}")
        );
        assert_eq!(
            condition(command(run).ok_or("missing dependency command")?),
            format!("!cancelled() && steps.{tool}.outcome == 'success'")
        );
    }
    Ok(())
}
