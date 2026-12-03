# 137 — 格式命令复用没改动的段落布局

- 状态：done
- 依赖：041
- 优先级：P1
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

当前历史补丁只明确允许对齐操作复用全部段落，其他格式修改走全文排版。 [Issue #200](https://github.com/VibeSTEM/caret/issues/200)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

格式变更使用现有的逐段内容、样式和环境复用判定，保护实际变化的段落。

## 实施步骤

1. 基于当前 main 核实现状，保留可复现证据。
2. 完成实现及相关行为验证。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 实现符合上述范围，现有调用方行为有验证证据。
- [x] 发布路径回归测试、100k 下划线 Criterion 前后对照、workspace Clippy。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | Apple M4 / 24 GB，macOS 27.2.1，Rust 1.100，release Criterion 100k 字单段下划线，10 样本 / 1 s warm-up / 3 s measurement | 同机显著提速 | 174.51 ms [153.55, 198.86] → 2.7295 ms [2.6496, 2.9016]，估计耗时减少 98.37%。 |
| 2026-12-03 | `cargo test -p caret-app --lib formatting_commands_reshape_the_selection_and_reuse_other_paragraphs` | 仅变化段落重新塑形 | 旧路径在下划线失败，修复后下划线、加粗、斜体均通过，撤销/重做恢复正文及选区并保留未变化段落的塑形。 |
| 2026-12-03 | `cargo clippy --offline --locked --workspace --all-targets -- -D warnings` | 跨 crate 检查 | 通过。 |

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：Terra/medium 核对失效条件、数学布局、发布和历史恢复路径，未发现问题。Sol/medium 独立复核缓存守卫、撤销范围与测试。

## 完成摘要

格式操作复用未变化段落的塑形结果，选择范围仍重排；布局入口保留字体、会话、宽度和设置的失效判定。
