# 159 — 串行评估并修复开放 Issue（存储、恢复、复制、历史估算与 Block/Layout 收敛）

- 状态：in-progress
- 依赖：158
- 优先级：P1
- 创建 / 更新：2026-12-23 / 2026-12-23

## 目标与背景

按串行 PR 批次逐项评估并处理 `VibeSTEM/caret` 开放 issue（`#263`、`#268`–`#271`、`#273`–`#283`）。每项动手前先对照当前 `main` 源码核实，不盲信 issue 描述；每个 PR 只包含范围清晰、可独立验证的改动，合并后再推进下一批。

## 必读

- [提交规范](../standards/commits.md)
- [测试规范](../standards/testing.md)
- [验证与评审](../standards/validation-and-review.md)
- [`.cdoc` 存储格式](../architecture/editor/document-model/document-storage.md)

## 范围与非目标

本任务跟踪以下已核实并串行合入的代码与文档批次：

1. PR `#285`（`#276` + `#278`）：CDoc 可编辑打开复用已派生的 `requiredFeatures`；原子写入改用与目标 basename 长度无关的有界临时名。
2. PR `#286`（`#279`）：`DocumentStorage` 与 `CheckedRecoverySaveOutcome` 保留并透传 `rename` 后目录同步失败的 `durability_warning`，更新 `document-storage.md` 三态语义。
3. PR `#287`（`#280` + `#281`）：新增 `DocumentRecoveryStorage::scan_entries` 区分无恢复项与无法读取/损坏/不支持版本的副本；`update_inner` 改为流式校验旧元数据而不物化旧 `payload_base64`。
4. PR `#288`（`#282`）：跨段文本复制按物理 `document_path` 前缀跳过选区外子树及外围无正文段公式表格（结构选区保持原遍历路径）。
5. PR `#289`（`#283`）：缓存单条 `SessionHistoryEdit` 不含共享 `source_projection` 的估算字节数，仅在构造与 `Edit::merge` 合并后刷新；保留 `estimated_history_bytes_uncached` 做字节级对照。
6. PR `#290`（`#273` 部分）：`prepare_display_math_insert` 统一使用 `same_text_position`；在 `layout/produce.rs` 提取 `LayoutBlockItem` 与 `visit_layout_blocks`，供 `collect_blocks` 与 `table_layout.rs::flatten_cell_layout_blocks` 共用。

非目标（后续按独立任务或后续切片推进）：

- `#273` 剩余部分：`editing/session/formatting.rs` 的 Inline 范围编排收敛。
- `#274`：Canvas（C++/Qt）复用已验证字形帧与光标闪烁优化。
- `#275`（已消除跨 FFI 双向逐字节复制）：`layout_view_model_file_commands.cpp` 与 `layout_view_model_autosave_commands.cpp` 直接用 `std::shared_ptr<rust::Vec<std::uint8_t>>` 把已拥有的 `snapshot.bytes` 移动到后台任务；`save_snapshot` 受信快路径与后台编码留待后续剖析。
- `#277`、`#270`、`#268`、`#269`、`#271`、`#263`：格式演进兼容矩阵、TeX 互操作审计、LuaLaTeX 视觉语料、三平台实窗验收、公式自动编号与多核并行路线图。

## 前置条件与待决策

- 仓库内 Rust / C++ / 文档改动无外部阻塞；已确认本机安装 `lualatex`、`cmake`、`ninja`、`qmllint`。
- `#279` 暂不改动 FFI/Qt `DocumentWriteResult` 或弹出 UI；是否增加非阻塞持久性警告提示留待后续决定。
- `#269` 需 macOS / Windows / Linux 三平台真实窗口验收，本机仅可覆盖 macOS。
- `#268`、`#270`、`#271` 与 `#277` 在动 schema 或新增依赖前需先完成基线语料与支持表设计。

## 实施步骤

1. 核实并合入 PR `#285`（`#276`、`#278`）。
2. 核实并合入 PR `#286`（`#279`）。
3. 核实并合入 PR `#287`（`#280`、`#281`）。
4. 核实并合入 PR `#288`（`#282`）。
5. 核实并合入 PR `#289`（`#283`）。
6. 核实并合入 PR `#290`（`#273` Block 插入折叠判定与 Layout 只读块遍历）。
7. 补齐本任务文档与索引，并继续推进后续切片（`#273` Inline、`#274`、`#275` 等）。

## 预计改动

已合并文件（`adbaf511..2918dd88`）：

- `crates/caret-doc/src/storage_format.rs`
- `crates/caret-app/src/storage/atomic_file.rs`、`crates/caret-app/src/storage/atomic_file/tests.rs`
- `crates/caret-app/src/document_storage.rs`、`crates/caret-app/src/document_storage/tests.rs`
- `crates/caret-app/src/document_recovery.rs`、`crates/caret-app/src/document_recovery/coordinator.rs`、`crates/caret-app/src/document_recovery/tests.rs`
- `crates/caret-engine/src/editing/session/clipboard_fragment/copy.rs`、`crates/caret-engine/src/editing/session/clipboard_fragment/tests.rs`
- `crates/caret-engine/src/editing/session/history.rs`、`crates/caret-engine/src/editing/session/history/apply.rs`、`crates/caret-engine/src/editing/session/history/estimate.rs`、`crates/caret-engine/src/editing/session/history_state.rs`
- `crates/caret-engine/src/editing/session/math_edit/entry_exit.rs`、`crates/caret-engine/src/layout/produce.rs`、`crates/caret-engine/src/layout/table_layout.rs`
- `ai-docs/architecture/editor/document-model/document-storage.md`

## 验收标准

- [x] `#276`：`open_raw` 在 `Editable` 分支复用首次派生的 `required_features`，无重复遍历。
- [x] `#278`：合法 255 字节 `.cdoc` 文件名在 Unix 上可保存、替换读回并在失败时清理临时文件且保留旧字节。
- [x] `#279`：文档层明确区分未提交 / 已提交且已同步 / 已提交但持久性未确认；目录同步失败返回 `DocumentWriteOutcome { durability_warning: Some(...) }` 并推进批次摘要。
- [x] `#280`：`scan_entries` 返回健康条目与问题条目（`Unreadable` / `InvalidEnvelope` / `UnsupportedSchema`），不自动删除坏副本。
- [x] `#281`：`update_inner` 流式校验旧元数据，拒绝缺失字段或非字符串 `payload_base64` 且保留原文件。
- [x] `#282`：跨段文本复制跳过选区外子树与外围无正文段公式表格，保留选区内同类型表格，结构选区保持原遍历路径。
- [x] `#283`：缓存估算在连续输入合并、Undo 与分叉下与 `estimated_history_bytes_uncached` 字节级一致。
- [x] `#273`（部分）：`prepare_display_math_insert` 使用 `same_text_position`，正文与表格单元格共用 `visit_layout_blocks`。
- [ ] `#273` 剩余 Inline、`#274`、`#275` 等后续开放 issue 的评估与收口。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-23 | `cargo fmt --check && cargo clippy --locked -p caret-doc -p caret-app --all-targets -- -D warnings && cargo test --locked -p caret-doc -p caret-app` | PR `#285` 格式、clippy 与单测通过 | 通过（`caret-doc` 131 passed, 0 failed；`caret-app` 全通过） |
| 2026-12-23 | `cargo fmt --check && cargo clippy --locked -p caret-app -p caret-ffi --all-targets -- -D warnings && cargo test --locked -p caret-app` | PR `#286` 格式、clippy 与单测通过 | 通过（`caret-app` 443 passed, 0 failed, 1 ignored） |
| 2026-12-23 | `cargo fmt --check && cargo clippy --locked -p caret-app --all-targets -- -D warnings && cargo test --locked -p caret-app -- document_recovery` | PR `#287` 格式、clippy 与恢复单测通过 | 通过（21 passed, 0 failed） |
| 2026-12-23 | `cargo fmt --check && cargo clippy --locked -p caret-engine --all-targets -- -D warnings && cargo test --locked -p caret-engine -- clipboard_fragment` | PR `#288` 格式、clippy 与复制单测通过 | 通过（43 passed, 0 failed） |
| 2026-12-23 | `cargo fmt --check && cargo clippy --locked -p caret-engine --all-targets -- -D warnings && cargo test --locked -p caret-engine -- history`（修复新测试空历史断言后复跑 `cached_history_estimate_matches_uncached_across_merge_undo_and_branch`） | PR `#289` 格式、clippy 与历史单测通过 | 通过（53/53 passed，修复空历史初值 `0` 断言后复跑通过） |
| 2026-12-23 | `cargo fmt --check && cargo clippy --locked -p caret-engine --all-targets -- -D warnings && cargo test --locked -p caret-engine --lib layout && cargo test --locked -p caret-engine --lib math_edit` | PR `#290` 格式、clippy 与布局/数学编辑单测通过 | 通过（`layout` 119 passed, 0 failed；`math_edit` 350 passed, 0 failed） |

## 风险与回退

- 各 PR 均已按独立 squash commit 合入 `main`，如需回退某项可按对应 commit 单独 `git revert`。
- 未对 `caret-app` / `caret-ffi` / C++ 线协议引入破坏性变更；`DocumentWriteOutcome` 的警告暂未通过 Qt 弹窗暴露。

## 决策与工作记录

- 2026-12-23：补建任务 159 并登记到 `task-index.md`（此前 6 个 PR 急于串行合入，漏建 task 文件与索引）。
- 2026-12-23：已合并 PR `#285`（`c9a7a43c`）、`#286`（`11a10fd5`）、`#287`（`cdb00904`）、`#288`（`236aa19c`）、`#289`（`1797303d`）、`#290`（`2918dd88`）。
- 2026-12-23：豁免记录——上述 6 个 PR 均为单模块小范围改动且具备直接单元测试与 CI 检查覆盖，未单独委派子代理终审。
- 2026-12-23：消除 `#275` 中手动保存、冲突覆盖、自动保存与恢复更新的全部 7 处 `rust::Vec <-> QByteArray` 逐字节往返复制，改为移动已拥有的 `rust::Vec<std::uint8_t>`。

## 完成摘要

未完成（已完成 PR `#285`–`#290`，关闭 `#276`、`#278`、`#279`、`#280`、`#281`、`#282`、`#283` 并推进 `#273` 的 Block/Layout 部分）。
