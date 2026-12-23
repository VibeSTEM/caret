# 162 — 收敛 Inline 格式范围编排与段落提交协议

- 状态：done
- 依赖：159
- 优先级：P1
- 创建 / 更新：2026-12-23 / 2026-12-23

## 目标与背景

收口开放 issue `#273` 的最后一项（Block 插入折叠判定与 Layout 只读块遍历已在 PR `#290` 合入）：在 `crates/caret-engine/src/editing/session/formatting.rs` 中收敛行内格式命令（`set_inline_alignment`、`set_inline_font_family`、`toggle_run_underline`、`toggle_inline_format`）的段落副本收集与提交收尾协议，不改变 CDoc schema、历史补丁语义、IME 拦截或 Math TextFlow 宿主语义。

## 必读

- [提交规范](../standards/commits.md)
- [测试规范](../standards/testing.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

范围：
- 在 `formatting.rs` 提取 `collect_inline_range_edits`，统一 `set_inline_alignment` 与 `set_inline_font_family` 的单段/跨段编辑收集，确保任意段落失败时不写入文档。
- 在 `formatting.rs` 提取 `finish_inline_paragraph_edit`，统一 `apply_paragraph_edits`、`remove_inline_environment_preserving_content` 和 `remove_run_property_preserving_inheritance` 的缓存清理、待输入样式清理、历史合并轮次推进与 `Effect` 构造。
- 复用 `finish_inline_paragraph_edit` 之外的事务边界保留在原调用方（如 `commit_alignment_paragraphs_with_pending` 显式记录 `DocumentPatch::Paragraphs` 历史）。
- 补齐或确认现有测试覆盖正反选区、Unicode、折叠/扩展、失败不改文档和焦点、一次撤销等行为。

非目标：
- 不改变 CDoc schema 或序列化格式。
- 不改变 `toggle` / `set`、折叠待输入格式、IME 与 Math TextFlow 宿主语义。
- 不重做 `#77` / `#105` / `#290` 已完成的导航与遍历协议。

## 前置条件与待决策

无外部阻塞。

## 实施步骤

1. 阅读 `formatting.rs`、`selection.rs` 中选区遍历与校验逻辑。
2. 创建 `refactor/inline-formatting-convergence` 分支、任务 162 与索引登记。
3. 重构 `formatting.rs`，消除 `set_inline_font_family` 单段/跨段重复分支并收敛编辑收集与提交收尾。
4. 运行 `cargo fmt --check`、`cargo clippy --locked -p caret-engine --all-targets -- -D warnings` 与 `cargo test --locked -p caret-engine -- formatting`。
5. 执行独立只读评审，处理发现问题后提交并创建 PR（关联关闭 `#273`）。
6. 等待 CI 通过并合并 PR，同步 `main` 并清理已合并分支。

## 预计改动

- `crates/caret-engine/src/editing/session/formatting.rs`
- `ai-docs/task/162-inline-formatting-convergence.md`
- `ai-docs/task-index.md`

## 验收标准

- [x] `set_inline_alignment`、`set_inline_font_family` 共用 `collect_inline_range_edits`，消除单段/跨段重复分支。
- [x] `apply_paragraph_edits`、`remove_inline_environment_preserving_content`、`remove_run_property_preserving_inheritance` 共用 `finish_inline_paragraph_edit`。
- [x] `toggle_inline_format` 保留未知 TextFlow 扩展拒绝与两阶段先切分后写入语义；`toggle_run_underline` 保留字形簇边界吸附。
- [x] `cargo fmt --check`、`cargo clippy`、`cargo test` 与 CI 全部通过。
- [x] 独立评审无阻塞问题。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-23 | `cargo fmt --check && cargo clippy --locked -p caret-engine --all-targets -- -D warnings && cargo test --locked -p caret-engine -- formatting` | 格式、静态检查与 formatting 单测通过 | 通过（`formatting` 53 passed, 0 failed, 0 ignored） |

## 风险与回退

- 改动严格局限在 `formatting.rs` 私有辅助方法内，无跨 crate API 或 schema 变化；若发现行为差异可直接回退单个 squash commit。

## 决策与工作记录

- 2026-12-23：核实 `ordered_text_range` 调用 `compare_positions` 已校验段落存在与偏移边界，`set_inline_font_family` 可安全移除重复的单段分支。
- 2026-12-23：独立只读评审（`Inline Formatting Independent Reviewer`，模型 `flash`，范围：`formatting.rs` diff、任务 162 与索引）：批准，无阻塞或功能问题；确认 `collect_inline_range_edits`、`finish_inline_paragraph_edit` 与原行为严格等价。

## 完成摘要

已完成（PR `#296` 已通过全部 CI 并以 squash 合并至 `main`，commit `d785618a`，关闭 `#273`）。
