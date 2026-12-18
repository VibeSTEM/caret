# 069 — 数学交互与跨平台验收

- 状态：in-progress
- 依赖：043、044、071、072、074、075、083
- 优先级：P2
- 创建 / 更新：2026-11-08 / 2026-12-19

## 目标与背景

在 044 完成数学布局、快照与基础命中/光标后，继续验收多行公式的方向键、选择和鼠标拖动体验，以及复杂双向文本在数学文本岛中的交互。该任务补齐 011 的端到端交互验收，不重复实现 043 的模型事务或 044 的布局算法。

## 必读

- [数学公式](../architecture/editor/math.md)、[044 公式布局与画布](044-math-layout-and-rendering.md)、[011 数学公式总验收](011-impl-math.md)
- [验证与评审](../standards/validation-and-review.md)、[测试规范](../standards/testing.md)、[页面画布与命中测试](027-canvas-and-hit-testing.md)

## 范围与非目标

- 验收并修正数学文本的复杂 bidi caret、选择和 hit mapping；检查 mixed RTL/LTR、标点、嵌套粗斜体与空文本岛。
- 验收鼠标拖选跨 InlineMath、Equation、Align 单元格及普通正文边界的路径、焦点迁移与失败原子性。
- 验收 Align 行/单元格间上下导航、目标 x 保留、短行与空 cell 行为；检查 Shift 扩展选择及跨越不可映射数学结构边界时的安全拒绝。
- 在 071 宿主焦点/键盘意图路由和 072 空宿主几何契约完成后，在 macOS、Windows、Linux 可用桌面环境执行代表性公式输入、命中、选择和编辑验证；没有可用窗口的 runner 不能代替真实桌面证据。
- 不修改通用正文选择算法，除非行为差异经回归证明属于共享核心缺陷；不重做公式模型、布局或绘制管线。

## 前置条件与待决策

- 043 与 044 的模型、布局和文本岛 API 已完成。
- 同一逻辑文本岛内跨 TextFlow 选区已由 043 接入；本任务验收其真实桌面交互。跨越不连续或不可映射数学结构/宿主的选区，按共享文档位置契约明确映射或原子拒绝，不误报为禁止跨 TextFlow。
- 三平台人工验收环境需记录 OS 版本、构建模式、Qt 版本、显示缩放和字体资源。

## 实施步骤

1. 盘点现有 math hit map、selection range、Align 导航与 Qt 输入映射，按成功、边界、拒绝与恢复列出行为缺口。
2. 验收数学命中数值跨平台稳定性与 QML 数学文本拖选预览/提交一致性；对平台差异定位到行为或测试夹具，不将未核实根因写成本任务事实。
3. 修复已确认属于数学交互范围的 Rust 领域位置映射，再接入窗口交互验证。
4. 每个平台分别记录公式类型、输入步骤、期望焦点/选区和实际结果；不可验证项保留为未完成。
5. 更新 011 的总体验收证据，按规范完成分域与独立 final review。

## 预计改动

可能涉及 `crates/caret-engine/src/layout.rs`、`crates/caret-app/src/document_view/`、数学交互测试、Qt/QML 组件测试，以及 011/本任务文档；实现前需确认各边界的权威模块。

## 验收标准

- [ ] 复杂 bidi 数学文本的 hit、左右/上下移动、选择方向与 caret 几何在正文 shaper 行为下保持一致。
- [ ] 鼠标拖选跨公式宿主及 Align cell 的成功/拒绝行为稳定，旧 generation 或无效位置不改变会话状态。
- [ ] Align 导航在不同 cell 宽度、空 cell、行边界、目标 x 与 Shift 选择下通过黑盒回归。
- [ ] 空公式宿主保留 MathTree 命中与 caret 锚点，但不显示内部必填槽的占位框；该视觉/几何契约由 [072](072-empty-math-host-placeholder.md) 维护，本任务只验收焦点和导航行为，不复制其布局实现。
- [ ] macOS、Windows、Linux 的构建与真实桌面检查记录了可复现步骤和结果；未跑的平台明确标记。
- [ ] 011 更新总体验收结论；格式、lint、相关测试、覆盖率范围和独立评审证据完整。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-19 | macOS arm64：`cargo test --locked --offline -p caret-math -p caret-engine -p caret-app`（初轮）及修复后定向复跑 | 冗余清理、坐标校验修复与新增 069 回归通过 | 初轮 `caret-app` 435/0（1 忽略）、`caret-engine` 1029/0 + 1、`caret-math` 179/0；终审修复后复跑 `layout::tests::vertical_math_text_navigation`（3/0）与 `align_multicolumn` / `math_text_island_mixed_bidi`（2/0）通过；`cargo clippy --locked --offline -p caret-math -p caret-engine -p caret-app --all-targets -- -D warnings`、`cargo fmt --all -- --check`、`cargo lint layering --no-build --check` 通过。 |
| — | Qt Quick / 原生输入行为测试 | 输入、焦点和选择几何稳定 | 未执行 |
| — | macOS / Windows / Linux 桌面检查 | 结果与步骤可复现 | 未执行 |

## 风险与回退

数学文本可跨 Run 与双向片段，错误的位置映射可能把鼠标/方向键操作提交到错误的树路径。每次命令须校验 generation、revision、scope 和 UTF-8/字素边界；无法唯一映射时拒绝提交并保留原选区与文档。

## 决策与工作记录

- 2026-11-08：将 044 外的复杂数学 bidi、完整拖选与跨平台真实桌面验收单独跟踪；基础 Align 行导航测试仍由 044 保留。
- 2026-11-08：依赖 071/072 完成跨宿主焦点协议与空公式几何，再验收 MathTree 特有 bidi/拖选、Align 空 cell 导航和三平台行为；不在本任务复制宿主导航路由或布局占位实现。
- 2026-11-09：同一逻辑数学文本岛内跨 TextFlow 选择与 Rust 编辑事务已由 043 接入；069 验收桌面端交互及跨不可映射结构边界的安全拒绝。
- 2026-11-09：保留 Issue #126 作者报告的两项 Linux 失败为未复现待核查，不把症状或潜在根因写为已确认事实。

## 完成摘要

未完成。按本任务标准完成交互行为和三平台验收后更新状态及 011。

- 2026-11-12：PR #136 桌面测试新增 4 项发现并分流：公式内部 Shift 选区无蓝色高亮、InlineMath 上下键 no-op 属 083 补漏，已在当前 PR 修复并补回归；紧邻 InlineMath 被粉色误高亮（行内对象边界选区几何）由 [086](086-inline-box-selection-geometry.md) 跟踪；空 InlineMath 额外间隙与聚焦高亮不一致由 [087](087-empty-inline-math-advance-and-highlight.md) 跟踪。本任务继续负责三平台真实桌面复验，不复制上述实现。
- 2026-12-19：分支 `yuki/task-069-math-cleanup-and-acceptance` 完成首轮数学栈冗余清理（`caret-math` 移除零调用 `bind_*_after_validated_edit` 过渡封装与 `serialize.rs` 不可达分支，新增 `has_extra()` 统一 4 处递归检查；`caret-engine` 复用 `absolute_source_edit`、`validate_math_hit_preconditions`、`apply_math_focus_selection`、`math_position_host_for_target`、`align_cell_at`、`math_node_sequence_target`、`resolved_math_text_drag_caret`，收敛 `adjacent_math_text_hit`，跳过 `source_commit.rs` 无变更时的二次 `bind_display_projection`），并修复 3 项真实交互缺陷：
  1. `endpoint.rs` 的 `math` / `mathTree` / `blockEdge` 统一要求有限 `xPt`/`yPt`（不再把缺失/`NaN`/`Inf` 静默改为 `0.0`）；
  2. `math_navigation.rs` 的 `move_math_text_vertical_target` 在同岛移动前过滤非有限 `preferred_x`，防止多行文本岛跳过同岛垂直移动；
  3. `math_navigation::different_align_column` 统一用于 `adjacent_math_text_hit`、`nearest_math_tree_structure_hit` 与 `text`/`structure` 排序，在多列 Align `&` 接缝 `x` 完全重合时优先保持同列。
- 2026-12-19：分领域只读审查与独立终审发现并闭环了 `preferred_x` 过滤顺序、多列 Align 树/文本决胜一致性及测试提示文案问题；剩余待办为三平台真实桌面验收、跨平台证据回填，以及后续剩余较大冗余（如三处文本分组比较器合并、`math_validation` 与 `caret-math::reconcile` 的重复占位检查、以及 `078` 数学输入源拉丁字符等效输出）。
