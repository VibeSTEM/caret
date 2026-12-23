# 165 — 跨 FFI 与桌面保存路径切换至不透明受信快照句柄

- 状态：done
- 依赖：164
- 优先级：P1
- 创建 / 更新：2026-12-23 / 2026-12-23

## 目标与背景

承接任务 164（PR `#298`）与 `#275`：在 `caret-ffi` 暴露不透明的 `TrustedSavePayload` 句柄与 `DocumentTrustedSaveSnapshot`，将 `LayoutViewModel` 的手动保存、自动保存与冲突覆写三条路径切至受信写入（跳过后台重复 `open(bytes)` 与摘要重算，且不增加跨 FFI 字节拷贝）。

## 必读

- [提交规范](../standards/commits.md)
- [测试规范](../standards/testing.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

范围：
- 在 `crates/caret-ffi` 新增不透明类型 `TrustedSavePayload(Option<caret_app::document_storage::TrustedSavePayload>)` 与 `DocumentTrustedSaveSnapshot`（不含冗余 `bytes: Vec<u8>`）。
- 新增 `document_save_trusted_snapshot`、`auto_save_deadline_fired_trusted`、`write_document_trusted_checked_in_batch`、`write_document_trusted_in_batch`、`write_document_trusted_replace_external`。
- 更新 `native/viewmodels/document/layout_view_model_{file_commands,autosave_commands}.cpp` 与 `layout_view_model_support.hpp` 消费 `rust::Box<ffi::TrustedSavePayload>`。
- 保留全部旧原始字节 FFI 入口与 `recovery_update_deadline_fired` 不变。

非目标：
- 不改变磁盘格式、外部冲突/原子替换/恢复契约。
- 不将 GUI 端 `to_bytes` 序列化异步化（留待真实大文档剖析证实瓶颈时再评估）。

## 前置条件与待决策

无外部阻塞。

## 实施步骤

1. 创建分支 `perf/ffi-trusted-save-snapshot` 与任务 165。
2. 在 `caret-ffi` 新增不透明 `TrustedSavePayload` 与 5 个受信桥接函数。
3. 在 `native/viewmodels/document/` 切换手动保存、自动保存与冲突覆写三条路径。
4. 构建并验证 Rust（`caret-ffi`）与原生 CTest（`Qml.DocumentFile`、`Qml.DocumentAutoSave`、`Qml.Close*`、`Qml.DocumentRecovery` 等）。
5. 执行独立只读评审，修复问题后提交、推送并创建 PR（收口 `#275`）。
6. 等待 CI 通过并合并 PR，同步 `main` 并清理分支。

## 预计改动

- `crates/caret-ffi/src/lib.rs`
- `crates/caret-ffi/src/document.rs`
- `crates/caret-ffi/src/document/autosave.rs`
- `crates/caret-ffi/src/document/recovery.rs`
- `native/viewmodels/document/layout_view_model_support.hpp`
- `native/viewmodels/document/layout_view_model_file_commands.cpp`
- `native/viewmodels/document/layout_view_model_autosave_commands.cpp`
- `ai-docs/task/165-ffi-trusted-save-snapshot.md`
- `ai-docs/task-index.md`

## 验收标准

- [x] `DocumentTrustedSaveSnapshot` 不携带冗余 `bytes: Vec<u8>`，`TrustedSavePayload` 仅由 Rust 内部 `prepare_save_snapshot` 构造。
- [x] 手动保存、自动保存、外部冲突覆写全部通过受信句柄写入，跳过后台 `open(bytes)` 与摘要重算。
- [x] `write_document_trusted_*` 对空载荷（`None`）返回显式错误，不 panic、不写入空文件。
- [x] 旧原始字节 FFI 入口及所有既有 Rust/C++ 测试保持通过。
- [x] 独立只读评审与 CI 全部通过。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-23 | `cargo fmt --check && cargo clippy --locked -p caret-ffi --all-targets -- -D warnings && cargo test --locked -p caret-ffi` | Rust FFI 检查与单测通过 | 通过（全量 `caret-ffi` 27/27 passed；新增 `trusted_save_ffi_entries_reject_empty_payload_and_write_valid_snapshots` 复跑 1/1 passed） |
| 2026-12-23 | `cmake -S native -B target/native/debug ... && cmake --build target/native/debug -j 8` + `clang-format --dry-run --Werror` | 原生构建与格式通过 | 通过（3 个改动 C++/头文件格式合规） |
| 2026-12-23 | `ctest`（文件/自动保存/关闭/恢复 13 个用例） | 原生测试全部通过 | 13/13 passed（`Qml.DocumentFile` 3.06s、`Qml.DocumentClose` 1.88s、`Qml.DocumentAutoSave` 3.14s、`Qml.DocumentRecovery` 2.25s 及全部 `Qml.Close*`；前 3 个因沙箱拦截文件对话框在沙箱外复跑通过） |

## 风险与回退

- 保留旧 FFI 入口，仅切换桌面 ViewModel 调用点；如发现问题可直接回退单个 squash commit。

## 决策与工作记录

- 2026-12-23：恢复刷新（`recovery_update_deadline_fired`）走 `update_recovery_document_for_snapshot` 而非 `DocumentStorage::save_snapshot`，因此保留原路径不扩大改动面。
- 2026-12-23：独立只读评审（`FFI Trusted Save Independent Reviewer`，模型 `flash`）发现 `None` 占位与新增入口缺单测及 `TrustedSavePayload` 位置偏前；修复后复审批准（Approved）。

## 完成摘要

已完成（PR `#299` 已通过全部 CI 并以 squash 合并至 `main`，commit `903523f7`，关闭 `#275`）。
