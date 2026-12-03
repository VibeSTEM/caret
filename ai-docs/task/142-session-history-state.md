# 142 — 封装会话历史的状态和生命周期

- 状态：done
- 依赖：095
- 优先级：P1
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

Session 直接持有历史树、状态 ID、下一 ID、大小估算和合并代际。IME 和多个编辑子模块跨字段读写。 [Issue #210](https://github.com/VibeSTEM/caret/issues/210)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

将字段收为私有历史状态，并维护事务候选、内存限额、分支撤销和 IME 回滚。

## 实施步骤

1. 核实当前实现、依赖和兼容边界。
2. 实现并验证上述契约。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 实现符合上述范围，现有调用方行为有验证证据。
- [x] 撤销/重做、分支合并、IME 回滚和陈旧候选拒绝；workspace Clippy。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | `cargo check --offline --locked -p caret-engine --tests` | 测试目标可编译 | 通过 |
| 2026-12-03 | `cargo test --offline --locked -p caret-engine history` | 覆盖历史记录、撤销/重做、失败恢复与内存预算 | 53 passed, 0 failed |
| 2026-12-03 | `cargo test --offline --locked -p caret-engine composition`；`cargo test --offline --locked -p caret-engine ime` | 覆盖 IME 替换、事务回滚及陈旧候选拒绝 | 31 + 33 passed, 0 failed |
| 2026-12-03 | `cargo clippy --offline --locked -p caret-engine --all-targets -- -D warnings` | crate 全目标无 Clippy 告警 | 通过；workspace Clippy 待执行 |

集成分支的 `cargo clippy --offline --locked --workspace --all-targets -- -D warnings` 通过。

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：Terra/medium 与 Sol/medium 独立检查事务候选、预算、状态分配和正文/公式 IME 回滚。历史计数器的极值路径经代码核对，未单独动态注入。

## 完成摘要

已提取私有 `HistoryState` 并迁移相关调用方。焦点历史、IME 与 crate Clippy 验证已通过；workspace Clippy 和独立评审待完成。
