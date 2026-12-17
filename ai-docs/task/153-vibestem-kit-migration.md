# Task 153: 接入独立 vibestem-kit 并迁移平台、网格与 DSL crate

状态：done

## 目标

完成 Issue #252、#253、#254、#257 中涉及 `VibeSTEM/vibestem-kit` 迁移的工作：

1. **分层与规则（#252）**：更新 `ai-docs/standards/layering/rust.md`、`dependency-graphs.md` 与 `tests/src/layering.rs`，确立 `vibestem-*` / `caret-*` 前缀规则，删除虚构的 `caret-foundation` 边与不存在的 `caret-cli`，并在 Caret 侧校验所有 `vibestem-*` 包来自 `https://github.com/VibeSTEM/vibestem-kit` 的同一固定 40 位 `rev` 且不反向依赖 `caret-*`。
2. **平台接入与删除 `caret-foundation`（#253）**：`caret-ffi` 通过 `vibestem-platform`（`crash-reporting`）安装崩溃处理器并传入 `"caret-native"`；`caret-launcher` 改用 `vibestem_platform::process::forwarded_exit_code`；`caret-build` 改用 `vibestem_platform::host::executable_name` 与 `vibestem_platform::sdk::{msvc_environment, macos_sdk_path}`；删除 `crates/caret-foundation`。`atomic_file`、`atomic_directory` 与 `RootCategory` 保留在 Caret。
3. **网格与 DSL 迁出与接入（#254 / #257）**：`caret-grid-layout`、`caret-dsl-core`、`caret-dslc` 迁至 `VibeSTEM/vibestem-kit`；Caret 改为通过固定 `rev`（`44c27f632176793c2b5cffcfc76bce7160d6c962`）消费 `vibestem-grid-layout` 与 `vibestem-dsl-core`；`caret-launcher` 与 `tests/src/format.rs` 显式传入 Caret 默认上下文 `"Caret"` 与默认 catalog `"caret"`；同步更新 `deny.toml`、`.cargo/config.toml`、覆盖率/性能/Miri/选测与 CI 配置。

## 验收与验证

- [x] `cargo tree --locked -e features -i vibestem-platform` 确认所有 `vibestem-*` 包来自同一 `rev`（`44c27f632176793c2b5cffcfc76bce7160d6c962`），仅按需启用 `crash-reporting`（`caret-ffi`）与 `sdk-discovery`（`caret-build`），未启用默认凭据后端。
- [x] `cargo format --check`、`cargo clippy --locked --workspace --all-targets -- -D warnings` 零告警通过。
- [x] `cargo test --locked -p caret-tests --bin caret-tests`（82/82）、`cargo math-backend`、`cargo test --locked -p caret-build -p caret-ffi -p caret-launcher -p caret-app --lib` 全部通过。
- [x] `cargo lint layering --check` 通过（Cargo 分层、Kit 统一 `rev`/来源核验、CMake layering fixtures 及 `caret-launcher` 原生构建全部通过）。
- [x] 独立只读终审确认无阻塞问题。
