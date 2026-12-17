# Task 154: Caret 拆分 `caret-xtask`、接入 `vibestem-xtask` 并将 DSL 切换为 `.vs`

状态：done

## 目标

完成 Issue #257 剩余工作（同步解决 #250 的 `serde_json` 安全公告），并参照 Panta 架构拆分 `caret-xtask` 与 `caret-tests`：

1. **拆分 `crates/caret-xtask` 与纯集成测试 `tests/`（`caret-tests`）**：将原 `tests/src/` CLI 迁出为独立零业务依赖的 `crates/caret-xtask`，`tests/` 仅保留 `[[test]] native` 与 `[[test]] document`；同步更新 `.cargo/config.toml`、`Cargo.toml`、分层表、覆盖率排除项、选测路径与 `.github/` 工作流。
2. **接入复用 `vibestem-xtask`**：将 `vibestem-kit` 升级到最新固定 `rev`（`14902fcd34339e6a668d3120fc1d88f0d1087ef8`），在 `caret-xtask` 引入默认最小 feature 的 `vibestem-xtask`（不引入 `download`/`sha2 0.11`），复用 `paths::Project`、`metadata::load_resolved_locked` 与 `command::{run_named, output_named}`；同步将 `serde_json` 升级至 `1.0.157`（修复 #250）。
3. **DSL 统一切换为 `.vs`**：将 Caret 的 `qml/Themes/*.pa`、`resources/i18n/*.pa`、`tests/fixtures/dsl/artifacts*.pa` 重命名为 `.vs`，同步更新 `qml/CMakeLists.txt`、`crates/caret-app/build.rs`、`crates/caret-app/src/settings/{language.rs,theme/tests.rs}`、`crates/launcher/build.rs`、`crates/caret-xtask/src/{format.rs,test_scope.rs,test_scope/tests.rs}` 与 CI 注释。

## 验收与验证

- [x] `cargo tree --locked --workspace -e features -i vibestem-xtask` 与 `cargo tree --locked --workspace -i sha2` 确认统一 `rev`、`sha2` 保持单一 `0.10.9`、`serde_json` 升级至 `1.0.157`。
- [x] `cargo format --check`、`cargo clippy --locked --workspace --all-targets -- -D warnings` 零告警通过。
- [x] `cargo test --locked -p caret-xtask --bin caret-xtask`（82/82）、`cargo lint layering --check`、`cargo test --locked -p caret-app --lib -- settings::`（32/32）与 `cargo test --locked -p caret-tests --test document`（26/26）全部通过。
