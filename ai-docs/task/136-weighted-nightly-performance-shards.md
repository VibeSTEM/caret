# 136 — 按实测耗时平衡 Nightly 基准分片

- 状态：done
- 依赖：122
- 优先级：P2
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

当前 Rust CPU suite 按列表位置取模。Nightly 46903416414 三个 job 分别为 14 分 33 秒、5 分 34 秒、20 分 21 秒。 [Issue #218](https://github.com/VibeSTEM/caret/issues/218)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

维护各目标耗时权重，重型 1M 基准分居各片，记录 schedule 实际启动观察方式。

## 实施步骤

1. 基于当前 main 核实现状，保留可复现证据。
2. 完成实现及相关行为验证。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 分片分配完整、互斥，三个 1M 目标分居各片，并记录了 cron 偏差观察方式。
- [x] 分片测试通过，已在工作分支运行 Nightly 并记录实际用时。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | macOS arm64，`cargo test --offline --locked -p caret-tests --bin caret-tests performance::tests` | 分片分配完整、互斥并均衡 | 旧算法的重型场景分片用例失败，改动后五项通过。 |
| 2026-12-03 | GitHub Nightly workflow_dispatch | 三片实测差距缩小 | [Nightly 46984918698](https://github.com/VibeSTEM/caret/actions/runs/46984918698) 三片均成功，20 分 03 秒、14 分 28 秒、12 分 17 秒。 |

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：Terra/medium 已核对极大分片数、空片、覆盖完整性和 Nightly 调度变化。Sol/medium 独立检查权重与历史日志、调度命令和回归用例，无阻断项。
- 2026-12-03：同基线比，三片最长与最短差距由 14 分 47 秒降至 7 分 46 秒。最长分片只缩短 18 秒，整体 Nightly 时长还受其他作业影响。

## 完成摘要

按照 Nightly 46903416414 的基准目标持续时间从长到短分配给当前最轻分片，预估基准主体分别为 739、614、624 秒。
