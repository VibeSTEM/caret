# 146 — 拆分历史补丁应用与字节估算模块

- 状态：done
- 依赖：142
- 优先级：P1
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

当前 history.rs 同时实现补丁类型、事务应用、合并和估算，长度超过 2400 行。 [Issue #211](https://github.com/VibeSTEM/caret/issues/211)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

按补丁、应用/事务和估算职责拆现有引擎模块，保持撤销重做、补丁应用、等价和预算算法。

## 实施步骤

1. 核实当前实现、依赖和兼容边界。
2. 实现并验证上述契约。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 实现符合上述范围，现有调用方行为有验证证据。
- [x] 引擎历史、合并和估算用例及 workspace Clippy。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | `cargo check --offline --locked -p caret-engine --tests` | 测试目标可编译 | 通过 |
| 2026-12-03 | `cargo test --offline --locked -p caret-engine history`；`cargo test --offline --locked -p caret-engine merge` | 覆盖历史应用原子性、撤销/重做、合并和估算 | 53 + 29 passed, 0 failed；history filter 含两项估算测试 |
| 2026-12-03 | `cargo clippy --offline --locked -p caret-engine --all-targets -- -D warnings`；`cargo clippy --offline --locked --workspace --all-targets -- -D warnings` | 引擎和整个工作区全目标无 Clippy 告警 | 均通过 |
| 2026-12-03 | 对拆分后的四个 Rust 文件执行 `rustfmt --check --edition 2024` | 格式检查通过 | 通过 |

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：Terra/medium 和 Sol/medium 对照拆分前后，核对组合应用顺序、候选回滚、共享投影估算和会话内可见性，未发现行为差异。

## 完成摘要

已拆分 `patch`、`apply` 和 `estimate` 模块。历史与合并定向测试、工作区全目标 Clippy、文件格式检查和独立评审均通过。
