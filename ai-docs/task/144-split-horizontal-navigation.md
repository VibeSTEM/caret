# 144 — 按职责拆分横向光标导航

- 状态：done
- 依赖：030
- 优先级：P2
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

move_visual_caret_json 仍把普通正文、公式源码、结构边界和选择提交写在一个 320 行函数中。 [Issue #215](https://github.com/VibeSTEM/caret/issues/215)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

拆出可独立阅读的候选或导航阶段，保留左/右、Esc 停靠和选择扩展语义。

## 实施步骤

1. 核实当前实现、依赖和兼容边界。
2. 实现并验证上述契约。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 实现符合上述范围，现有调用方行为有验证证据。
- [x] 方向键、退格及布局测试；workspace Clippy。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | `cargo test --offline --locked -p caret-app --lib document_view::tests::navigation` | 方向、结构停靠、选区、退格与垂直相关行为 | 120 项通过；workspace 全目标 Clippy 通过。 |

## 风险与回退

发现回归后回退该 issue 的独立提交，并重跑相应验证。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：Terra/medium 与 Sol/medium 核对分支优先级、代际校验、选择扩展和错误上下文，未发现行为变化。

## 完成摘要

横向导航入口从约 320 行缩至 164 行；独立计算行内公式选区扩展，使用同一接口提交左键或右键候选。
