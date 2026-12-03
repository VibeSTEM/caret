# 145 — 使用内置字体扩大 caret-app 的 Miri 覆盖

- 状态：done
- 依赖：120、138
- 优先级：P2
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

当前近 300 个 App 测试因系统字体或真实 FFI 被标记为 Miri ignore；文档视图统一调用系统字体扫描。 [Issue #217](https://github.com/VibeSTEM/caret/issues/217)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

仅在 cfg(miri) 使用现有内置字体的确定性字体目录。逐项保留真实系统字体、进程或其他 FFI 约束的测试排除。

## 实施步骤

1. 核实当前实现、依赖和兼容边界。
2. 实现并验证上述契约。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 内置字体目录仅在 Miri 使用，普通构建保留系统字体目录。
- [x] 核对 Miri 前后可执行数和真实通过数，验证同一入口可执行新增用例及普通字体目录行为。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | macOS，固定 nightly，改动前 `cargo miri test --locked -p caret-app --lib` | 记录前值 | 113 通过，305 忽略，623.53 秒。 |
| 2026-12-03 | macOS，Miri 测试列表和最新忽略属性计数 | 规模对照 | 418 项中 411 项可执行，7 项保留忽略。原先 298 项系统字体排除已移除。 |
| 2026-12-03 | 提交 `88faf8e5`，macOS 固定 nightly 的 `--list`、`--ignored --list` | 核对当前测试数与保留排除项 | 422 项中 415 项可执行，7 项保留忽略。渐进打开的正常补页和旧代际拒绝精确复验通过。 |
| 2026-12-03 | macOS，`cargo ub-check --shard 2/418` 及双用例精确过滤 | 验证分片入口 | 单用例和双用例运行都通过；完整矩阵待 CI。 |
| 2026-12-03 | Ubuntu PR CI，提交 `88faf8e5` 的九个有完整输出的 App Miri 分片 | 验证实际通过数增加 | 312 项通过、5 项忽略，已执行数高于改动前的完整 App 运行。另三片在更新分支时取消。 [分片日志](https://github.com/VibeSTEM/caret/actions/runs/47010817384) |
| 2026-12-03 | macOS，`cargo clippy --offline --locked -p caret-layout -p caret-app -p caret-tests --all-targets -- -D warnings`，`actionlint` | 生产构建和工作流验证 | 通过。 |

## 风险与回退

发现回归后回退该 issue 的独立提交，并重跑相应验证。

## 决策与工作记录

- 2026-12-03：对照 main 确认问题。内置目录静态共享字体注册，每次构造保留独立查询与来源缓存。JetBrains Mono 用于通用正文族，STIX Two Math 用于数学族。
- 一项混排垂直导航原断言固定字符偏移，同时已有最近视觉坐标检查。保留几何断言、行和块边界检查，使测试适用于内置字体度量。
- 评审指出完整解释运行时间超出现有单作业预算。PR 和 Nightly 按测试名分成 12 片，PR 保留原汇总检查，且第一片包含内置字体契约和原有 DSL 检查。
- 前一轮 CI 取消前，三个分片在长文本交互用例附近持续 42–63 分钟未推进。缩小版心和输入，使相同逻辑产生跨页重投影、短单元格文本下方的命中和软换行两侧的光标。三个用例继续纳入普通测试与 Miri。 [前一轮 CI](https://github.com/VibeSTEM/caret/actions/runs/47001293845)

## 完成摘要

内置字体和分片已实现。当前目录新增可执行用例，实际分片通过数已超过改动前的完整运行。统一分支的完整矩阵结果在 PR 记录。 [PR #219](https://github.com/VibeSTEM/caret/pull/219)
