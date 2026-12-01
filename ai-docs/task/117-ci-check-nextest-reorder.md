# 117 — check 编译重排与单次 nextest 调用

- 状态：done
- 依赖：006
- 优先级：P1
- 创建 / 更新：2026-11-30 / 2026-12-01

## 目标与背景

对应 [Issue #184](https://github.com/VibeSTEM/caret/issues/184)。当前 PR `check` job 依次执行 `cargo check --all-targets`、`cargo build`、L1 `test-rust`、L2 `test-rust`（其中又把 `caret-tests` 拆成第二次 cargo 调用），导致多次 feature 合并与重复编译。重排为 `cargo check --locked --benches <selected>` + 单次 `cargo nextest run` 覆盖 L1/L2/`caret-tests`（排除 `native` 测试目标，保留给 CTest），并评估将必要 `cargo build` 移至测试编译之后复用产物。

## 必读

- [持续集成](../standards/ci.md)
- [测试规范](../standards/testing.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

- 更新 `.github/actions/caret-cargo-tool-cache/action.yml` 支持固定版本 `cargo-nextest`。
- 更新 `tests/src/test_scope.rs`、`tests/src/command.rs` 与 `.github/workflows/ci.yml` 的 `check` 编译/测试顺序。
- 保持本地 `cargo test-scope` 可用性与 `cargo test --workspace --locked` 行为兼容。
- 非目标：不删减原有任何测试覆盖范围。

## 验收标准

- [x] `check` job 内 Rust 只编译一遍 dev/test 产物，benches 仍保留 `cargo check --benches` 检查。
- [x] 选中的 L1/L2 包（命中 `caret-tests` 时包含其单测与 `document` 目标）合并为一次 `cargo nextest run` 调用，仅排除 `caret-tests` 的 `native` 测试目标。
- [x] `tests/src/test_scope.rs` 单测同步更新并通过。
- [x] 独立领域评审与最终评审完成并复验。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| ---- | ----------- | ---- | -------- |
| 2026-11-30 | macOS 宿主机：`cargo test --locked -p caret-tests --bin caret-tests` | `test_scope` 与 `command` 调度单测通过 | 65 passed, 0 failed |
| 2026-11-30 | macOS 宿主机：`actionlint && cargo clippy --locked --workspace --all-targets -- -D warnings` | workflow 与代码零警告 | 通过 |

## 决策与工作记录

- 2026-11-30：创建任务。
- 2026-11-30：重构 `tests/src/command.rs`、`tests/src/test_scope.rs`、`caret-cargo-tool-cache/action.yml` 与 `.github/workflows/ci.yml` `check` job 顺序。独立领域评审指出 `ci.yml` `changes` job 中 `test_packages_l1`/`test_packages_l2` 成为无消费者输出、`caret-cache-save` 被下移错位、`testing.md` 对 `test_packages` 输出名描述偏差等问题，已全部修正；`cargo-nextest` 实跑将在 PR CI `ubuntu-latest` 验证。

## 完成摘要

已完成 `check` job 的 `cargo check --benches` 前置、单次 `cargo nextest run` 聚合调度及后置复用的 `cargo build`，并补充 `command` / `test_scope` 单测与文档更新。

## 外部验收

[PR #191](https://github.com/VibeSTEM/caret/pull/191) 已合入。后续 [main CI](https://github.com/VibeSTEM/caret/actions/runs/46651866226) 的 `check` job 中，benches 检查、选中包的 nextest 调度、Rust 构建与独立的 Native 测试步骤均执行成功。
