# 135 — 按行为拆分三处超长 Rust 单测

- 状态：done
- 依赖：093
- 优先级：P2
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

recovery、selection endpoint 和 command id 测试仍内联在生产模块，三处单个测试分别超过 300 行。 [Issue #216](https://github.com/VibeSTEM/caret/issues/216)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

移动这三处模块中的测试，按行为分组并保留原有断言与生产 API。

## 实施步骤

1. 基于当前 main 核实现状，保留可复现证据。
2. 完成实现及相关行为验证。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 实现符合上述范围，现有调用方行为有验证证据。
- [x] 目标测试、相关 crate 覆盖率及 workspace Clippy。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | caret-engine editing::command::tests | 命令 ID 一致 | 3 项通过。 |
| 2026-12-03 | caret-app document_view::selection::endpoint::tests | 端点解析和拒绝条件一致 | 4 项通过。 |
| 2026-12-03 | caret-ffi document::recovery::tests | 恢复行为与副作用一致 | 5 项通过。 |
| 2026-12-03 | `cargo coverage` | 逐 crate 门槛通过 | 通过。FFI 行覆盖率初次为 78.69%，低于 82% 门槛。增加 FFI 设置与自动保存路径测试后为 85.31%，app 为 89.74%，engine 为 89.41%，全局为 89.34%。 |
| 2026-12-03 | `cargo test --offline --locked -p caret-ffi --lib` | 真实 FFI 调用验证设置及自动保存状态 | 25 项通过。 |
| 2026-12-03 | `cargo clippy --offline --locked --workspace --all-targets -- -D warnings` | 跨 crate lint 检查 | 通过。 |

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：Terra/medium 已对照原场景与拆分后的测试及覆盖率范围，未发现断言丢失。
- 2026-12-03：Sol/medium 对照三个旧测试模块，确认生产前缀一致、既有断言保留。
- 2026-12-03：测试拆出后覆盖率报告排除了测试源码，保留原门槛与文件过滤。新增 FFI 测试检查无效设置写入的原子性、重复选路径及过期完成。Terra/medium 与 Sol/medium 复核新增断言。

## 完成摘要

拆分并移动三个测试模块。恢复用例各自建立夹具，endpoint 分成 body/block、数学树、数学文字和错误输入，命令 ID 按入口分组。
