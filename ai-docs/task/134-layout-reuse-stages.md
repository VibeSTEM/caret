# 134 — 拆分文档排版复用阶段

- 状态：done
- 依赖：096
- 优先级：P1
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

当前 layout_with_reuse 在同一函数组织收集、塑形、分页和索引。 [Issue #212](https://github.com/VibeSTEM/caret/issues/212)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

给各阶段明确数据边界，保持排版算法、布局顺序及全部复用回退条件。

## 实施步骤

1. 基于当前 main 核实现状，保留可复现证据。
2. 完成实现及相关行为验证。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 实现符合上述范围，现有调用方行为有验证证据。
- [x] 布局与增量复用测试、workspace Clippy。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | `cargo test --offline --locked -p caret-engine reuse` | 既有布局复用与回退通过 | 8 项通过。 |
| 2026-12-03 | `cargo clippy --offline --locked -p caret-engine --lib -- -D warnings` | 引擎 lint 通过 | 通过。 |
| 2026-12-03 | `cargo clippy --offline --locked --workspace --all-targets -- -D warnings` | 工作区检查 | 通过。 |

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：Terra/medium 核对布局顺序、数学重用和失效条件，未发现问题。
- 2026-12-03：Sol/medium 核对了生成顺序、复用回退和表内公式索引优先级，未发现行为偏移。

## 完成摘要

分开收集输入、正文和表格塑形、分页和索引组装。沿用原来计算顺序和全部复用回退。
