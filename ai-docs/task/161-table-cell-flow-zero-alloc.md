# 161 — 消除表格单元格纵向块流布局中的重复临时分配

- 状态：done
- 依赖：160
- 优先级：P2
- 创建 / 更新：2026-12-23 / 2026-12-23

## 目标与背景

承接 [VibeSTEM/vibestem-kit#7](https://github.com/VibeSTEM/vibestem-kit/issues/7) 的跨仓评估结论：`crates/caret-layout/src/table.rs`（`f64` 无上限原子块堆叠）与 `pagination.rs`（`f32` 带页高上限与 4 类异构项分页器）唯一共同规则仅为相邻段距 `prev_after.max(curr_before)`，不应在 `vibestem-grid-layout` 新增 API；但 `layout_table_grid` 在 Caret 本地确实对每个非空单元格调用了 **3 次** `block_tops()`（分别用于计算 grid descent、生成 `blocks` 与回填 `content_height_pt`），每次均分配一个临时 `Vec<f64>`。

本任务在 Caret 本地将 `block_tops()` 替换为无临时分配的高度计算与单遍 `layout_blocks()`，同时补充 `#7` 约定的边界回归用例，并借该纯 Rust PR 实测验证任务 160 落地的按需 CI 跳过与 `rust-deps-v2` 缓存命中。

## 必读

- [测试目录与入口](../standards/testing.md)
- [持续集成](../standards/ci.md)

## 范围与非目标

**包含：**
- `crates/caret-layout/src/table.rs`：移除 `TableCellMeasurement::block_tops`，改为无分配 `content_height_pt(&self) -> f64` 与单遍 `layout_blocks(&self) -> (Vec<TableCellBlockGeometry>, f64)`，保持完全一致的 `f64` 运算顺序。
- `crates/caret-layout/src/table/tests.rs`：补充 `(height, before, after) = (8.0, 99.0, 3.0), (0.0, 5.0, 7.0), (4.0, 2.0, 99.0)` 精确位级边界用例（首尾间距忽略、零高块保留、`tops == [0.0, 13.0, 20.0]`、`height == 24.0`）。

**非目标：**
- 不改动 `vibestem-grid-layout` 或 `pagination.rs`。
- 不改变公开 API 签名与任何几何输出。

## 验收标准

- [x] 每个非空单元格的临时 `Vec<f64>` 分配数由 3 降为 0（`cell.blocks` 布局遍历次数由 4 降为 2）。
- [x] `f64` 运算顺序与几何结果位级一致，新边界用例通过。
- [x] `cargo fmt --check`、`cargo clippy --locked -p caret-layout -p caret-engine --all-targets -- -D warnings`、`cargo test --locked -p caret-layout`、`cargo test --locked -p caret-engine -- table` 通过。
- [x] 完成独立只读评审并记录实测基准数据（待 PR CI 验收按需跳过与热缓存命中结果）。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-23 | macOS arm64：`cargo fmt --check && cargo clippy --locked -p caret-layout -p caret-engine --all-targets -- -D warnings` | 零格式/警告 | 通过 |
| 2026-12-23 | macOS arm64：`cargo test --locked -p caret-layout` | 全量通过（含新位级边界用例） | 通过（184 passed, 0 failed） |
| 2026-12-23 | macOS arm64：`cargo test --locked -p caret-engine -- table` | 表格相关测试全过 | 通过（85 passed, 0 failed, 949 filtered out） |
| 2026-12-23 | macOS arm64：`table_layout_criterion`（`fifty_by_eight_full_layout`，10 samples，2s） | 记录端到端前后对照 | 改前 `[8.2374 ms 8.3424 ms 8.5309 ms]`（47.948 Kelem/s）→ 改后 `[8.1061 ms 8.1537 ms 8.1883 ms]`（49.058 Kelem/s），Criterion 变化 `-1.19%`（`p = 0.17 > 0.05`，50×8 单块表端到端以字体塑形为主，统计不显著，不虚报提速） |

## 决策与工作记录

- 2026-12-23：关闭 `VibeSTEM/vibestem-kit#7` 后单开任务 161 落地 Caret 本地零临时分配优化。
- 2026-12-23（评审）：独立只读评审子代理（角色 `Table Flow Independent Reviewer`，模型与推理强度沿用宿主配置 / 未知）确认 `content_height_pt()` 与 `layout_blocks()` 与原 `block_tops()` 位级 `f64` 运算顺序一致、临时 `Vec<f64>` 分配 3 → 0、布局遍历 4 → 2、零公开 API 破坏，指出评审时快照中 `table/tests.rs:246` 存在 1 行格式换行问题（已执行 `cargo fmt` 修复并复验全过）与本任务文档错字（已修）。

## 完成摘要

已消除 `caret-layout/src/table.rs` 每个非空单元格 3 次临时 `Vec<f64>` 分配并补齐位级边界测试；本地验证与独立评审均已通过，待 PR CI 实测纯 Rust 按需跳过与热缓存命中。
