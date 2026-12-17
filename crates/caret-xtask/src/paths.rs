//! runner 的仓库 / Cargo / native 目录；只消费 build.rs 的真实配置。

use std::error::Error;
use std::path::Path;

const XTASK_MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");

pub(super) fn target_root() -> &'static Path {
    Path::new(env!("CARET_TEST_TARGET_DIR"))
}

pub(super) fn native_build_dir() -> &'static Path {
    Path::new(env!("CARET_TEST_NATIVE_DIR"))
}

pub(super) fn repository_root() -> Result<&'static Path, Box<dyn Error>> {
    Path::new(XTASK_MANIFEST_DIR)
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| "caret-xtask package 必须位于 crates/caret-xtask 下".into())
}

pub(super) fn project() -> Result<vibestem_xtask::paths::Project, Box<dyn Error>> {
    vibestem_xtask::paths::Project::from_root(repository_root()?.to_path_buf())
}
