//! Workspace 测试的 native 聚合入口；断言仍由 CTest 和 qmllint 负责。

use std::error::Error;
use std::path::Path;
use std::process::Command;

#[test]
fn native_tests() -> Result<(), Box<dyn Error>> {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("tests package 必须位于仓库根目录下")?;
    let status = Command::new("cargo")
        .args([
            "run",
            "-q",
            "--locked",
            "--package",
            "caret-xtask",
            "--",
            "native-test",
        ])
        .current_dir(repo_root)
        .status()?;
    if !status.success() {
        return Err(format!("native 聚合失败：{status}").into());
    }
    Ok(())
}
