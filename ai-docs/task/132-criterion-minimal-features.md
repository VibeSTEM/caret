# 132 — 收窄 Criterion 默认依赖

- 状态：done
- 依赖：041
- 优先级：P2
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

当前 workspace 依赖树显示 Criterion 0.8.2 引入 plotters，Nightly 入口传入 --noplot。 [Issue #208](https://github.com/VibeSTEM/caret/issues/208)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

只启用 Cargo bench 支持，保留现有命令和基准输出。

## 实施步骤

1. 基于当前 main 核实现状，保留可复现证据。
2. 完成实现及相关行为验证。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 实现符合上述范围，现有调用方行为有验证证据。
- [x] 依赖闭包、基准编译和实跑及 deny。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | `cargo tree --offline --workspace --target all` | 绘图和并行统计依赖移除 | 依赖图不含 plotters、rayon 或 pin-project-lite。 |
| 2026-12-03 | Apple M4，`cargo bench -p caret-dsl-core --bench dsl_core_criterion -- format --noplot --sample-size 10 --warm-up-time 1 --measurement-time 1` | 仍能编译并报告时间 | 两个用例输出约 73.6 µs 和 2.29 µs。 |
| 2026-12-03 | `cargo deny --locked check` 和独立 cargo-audit | 依赖门禁通过 | 均通过，独立审计没有告警。 |

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：Terra/medium 已检查依赖变化、选项传递和最小 feature。
- 2026-12-03：Sol/medium 已核对锁文件收缩、现有 benchmark harness 与参数。

## 完成摘要

四个基准 crate 共用的 Criterion 只启用 cargo_bench_support。调度器显式使用 --noplot，保留可选样本参数。
