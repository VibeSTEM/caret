# 123 — 覆盖率逐 crate 门槛、纳入 caret-build、补测与每周打包演练

- 状态：implemented
- 依赖：006
- 优先级：P1
- 创建 / 更新：2026-11-30 / 2026-12-01

## 目标与背景

对应 [Issue #189](https://github.com/VibeSTEM/caret/issues/189)。当前 `cargo coverage` 仅设全局 85% 门槛且排除了 `caret-build`，导致部分 crate/文件低覆盖被掩盖；`package.yml` 仅支持手动触发。实施各 crate 只升不降基线门槛，将 `caret-build` 纳入 Rust 覆盖率统计，为三个低覆盖重点文件补充行为测试，并为 `package.yml` 增加每周非整点定时 dry-run。

## 必读

- [测试规范](../standards/testing.md)
- [持续集成](../standards/ci.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

- `tests/src/coverage.rs`、`tests/src/coverage/tests.rs`：
  - 将 `caret-build` 从 `WORKSPACE_TEST_EXCLUSIONS` 和 `IGNORED_SOURCE_REGEX` 中移出，纳入覆盖率采集与统计。
  - 增加各 crate 函数与行覆盖率只升不降门槛表及 gate 校验，并在报告摘要中列出各 crate 门槛与实际值。
- 补充真实行为测试（不刷无意义覆盖率）：
  - `crates/caret-engine/src/editing/command.rs`（行覆盖 >= 80%）
  - `crates/caret-app/src/document_view/selection/endpoint.rs`（函数覆盖 >= 70%）
  - `crates/caret-engine/src/editing/session/clipboard_fragment.rs`（行覆盖 >= 85%）
- `.github/workflows/package.yml`：增加每周非整点 `schedule`（如 `17 19 * * 0`）执行打包 dry-run（schedule 时至少覆盖 `linux-x86_64`，`workflow_dispatch` 保持三平台全覆盖）。

## 验收标准

- [x] `caret-build` 出现在 Rust 覆盖率报告与各 crate 门槛表中。
- [x] 任一 crate 函数或行覆盖率低于配置基线时 `coverage gate` 失败，单测覆盖边界与失败分支。
- [x] 实测 `cargo coverage`：`editing/command.rs` 行 >= 80%、`selection/endpoint.rs` 函数 >= 70%、`clipboard_fragment.rs` 行 >= 85%，全部 crate 基线门禁通过。
- [x] `package.yml` 包含每周非整点定时触发配置。
- [x] 独立领域评审与最终评审完成并复验。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| ---- | ----------- | ---- | -------- |
| 2026-11-30 | macOS 宿主机：`cargo coverage` | 全局 >= 85%/85%、13 个 workspace crate 全部达标 | 通过：TOTAL functions 85.60% (5657/6609), lines 89.21% (68609/76907)；`caret-build` 49.36%/62.30% (>= 48%/57%)；`command.rs` lines 100.00% (438/438)；`endpoint.rs` functions 95.28% (101/106)；`clipboard_fragment.rs` lines 92.20% (414/449) |
| 2026-11-30 | macOS 宿主机：`cargo test --locked -p caret-tests --bin caret-tests` & `actionlint` | 覆盖率门槛与边界测试、workflow 语法全部通过 | 65 passed, 0 failed；`actionlint` 退出码 0 |

## 决策与工作记录

- 2026-11-30：创建任务。
- 2026-11-30：将 `caret-build` 纳入 Rust 覆盖率并建立 13 个被测 crate 的 `CRATE_MINIMUMS` 门禁（拒绝缺项或未登记 crate），补充 `command.rs`、`endpoint.rs`、`clipboard_fragment` 与 `caret-build` 行为测试，并在 `package.yml` 增加每周 `17 19 * * 0` Linux dry-run。独立领域评审后已修复：`caret-build` 剔除读宿主环境变量/无意义路径拼装用例，改以 `resolve_system_llvm_from` / `validate_macos_deployment_target` / Windows `split_command_tokens` 等纯隔离测试将函数覆盖率稳步提升至 49.36%（留出跨平台余量）；`command.rs` 全面采用字面量协议字符串对比；`clipboard_fragment/tests.rs` 补全 `Block::Opaque(OpaqueNode)`、`$\begin{align}...\end{align}$` 及跨段落/非折叠选区纯文本回退断言；`coverage.rs` 报告与详情统一应用 `IGNORED_SOURCE_REGEX`。

## 完成摘要

已落地 Rust 逐 crate 覆盖率防回降门禁（含 `caret-build`）、三文件与构建库核心行为测试补充及 `package.yml` 每周定时 dry-run，本地实测全部达标通过。

## 外部验收复核

2026-12-01 的 [Nightly](https://github.com/VibeSTEM/caret/actions/runs/46601290638) Rust 覆盖率门禁已通过并生成报告。打包工作流记录截至本次复核只有 11 月 21 日的手动触发，周度 Linux dry-run 等待首次定时执行的证据。
