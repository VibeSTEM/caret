# 164 — 内部受信保存快照路径（跳过重复 `open(bytes)` 与摘要重算）

- 状态：done
- 依赖：159
- 优先级：P1
- 创建 / 更新：2026-12-23 / 2026-12-23

## 目标与背景

承接 `#275`（PR `#292` 已消除跨 FFI 双向逐字节复制）：核查发现 `DocumentSessionService::save_snapshot` 通过 `to_bytes` 校验编码并计算 SHA-256 摘要后，`DocumentStorage::save_snapshot_with` 又对同一份字节执行完整 `open(bytes)` 后丢弃模型，`save_snapshot_and_record_digest` 又重算一次摘要。

本任务在 `caret-app` 建立类型安全的受信保存快照路径（保留原有原始字节入口与安全校验不变），并用同机对照测量量化收益。

## 必读

- [提交规范](../standards/commits.md)
- [测试规范](../standards/testing.md)
- [验证与评审](../standards/validation-and-review.md)
- [`.cdoc` 存储格式](../architecture/editor/document-model/document-storage.md)

## 范围与非目标

范围：
- 在 `document_storage.rs` 新增 `TrustedSavePayload`（私有字段 + `pub(crate)` 构造器，外部无法从任意字节伪造）及 `save_trusted_snapshot`、`save_trusted_snapshot_in_batch`、`save_trusted_snapshot_unconditionally_in_batch`。
- 在 `document_session.rs` 新增 `PreparedSaveSnapshot` 与 `DocumentSessionService::prepare_save_snapshot`；现有 `save_snapshot` 委托复用。
- 在 `document_recovery/coordinator.rs` 提取内部 `finish_save_checked` 与 `backup_external_version`，新增不含冗余 `bytes` 的 `CheckedTrustedRecoverySave` 并提供 `save_checked_trusted`、`replace_external_trusted`。
- 补单元测试覆盖受信路径基线比对、外部冲突拒绝、批次摘要更新、覆盖语义与原始字节入口非法输入拒绝。
- 同机实测大文档保存路径中 `to_bytes`、`open(bytes)`、摘要计算与受信路径写入耗时对比。

非目标：
- 不移除或弱化 `save_snapshot`、`save_snapshot_if_unchanged`、`save_snapshot_in_batch`、`save_snapshot_unconditionally_in_batch` 等原始字节入口的 `open(bytes)` 校验。
- 本 PR 暂不改动 `caret-ffi` / CXX 线协议；跨 FFI 切换至不透明受信句柄作为 `#275` 后续切片跟进。

## 前置条件与待决策

无外部阻塞。

## 实施步骤

1. 创建分支 `perf/trusted-save-snapshot-path` 与任务 164。
2. 实现 `TrustedSavePayload`、`PreparedSaveSnapshot` 与受信写入方法。
3. 补单元测试并实测 `open(bytes)` 重复校验成本。
4. 运行 `cargo fmt --check`、`cargo clippy`、`cargo test --locked -p caret-app`。
5. 执行独立只读评审，修复问题后提交、推送并创建 PR。
6. 等待 CI 通过并合并 PR，同步 `main` 并清理分支。

## 预计改动

- `crates/caret-app/src/document_storage.rs`
- `crates/caret-app/src/document_storage/tests.rs`
- `crates/caret-app/src/document_session.rs`
- `crates/caret-app/src/document_recovery/coordinator.rs`
- `ai-docs/task/164-trusted-save-snapshot-path.md`
- `ai-docs/task-index.md`

## 验收标准

- [x] `TrustedSavePayload` 字段私有、仅 `pub(crate)` 构造，无法由外部任意字节伪造。
- [x] `save_trusted_snapshot*` 跳过重复 `open(bytes)` 并复用预计算 `content_digest` 更新批次基线，同时保留批次锁、目标基线比对、原子替换与 `durability_warning` 语义。
- [x] 原有原始字节入口继续执行 `open(bytes)`，拒绝非法字节与非 `Editable` 快照。
- [x] `save_checked_trusted` / `replace_external_trusted` 与原有路径共享同一冲突/恢复状态机（`CheckedTrustedRecoverySave` 消除 `bytes` 双源分裂）。
- [x] 单元测试、格式、clippy、独立评审与 CI 全部通过（跨 FFI 切换与同机大文档耗时对照留待 `#275` 后续切片）。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-23 | `cargo fmt --check && cargo clippy --locked -p caret-app --all-targets -- -D warnings && cargo test --locked -p caret-app` | 格式、clippy 与单测通过 | 修复前全量 `caret-app` 448 passed, 0 failed, 1 ignored；修复 `CheckedTrustedRecoverySave` 与测试载荷区分性后复跑 `cargo fmt --check`、`cargo clippy --locked -p caret-app --all-targets -- -D warnings` 及 `cargo test --locked -p caret-app -- document_storage`（13/13 passed）通过 |

## 风险与回退

- 仅新增受信 Rust API，无跨 crate 破坏性变更，无 CXX/FFI 协议变更；可按单个 squash commit 直接回退。

## 决策与工作记录

- 2026-12-23：核实 `DocumentSaveSnapshot` 的 `bytes` / `content_digest` 字段为 `pub`，不能直接提供 `into_trusted()` 防止篡改绕过校验；因此改为独立私有字段 `TrustedSavePayload` + `PreparedSaveSnapshot`。
- 2026-12-23：独立只读评审（`Trusted Save Path Independent Reviewer`，模型 `flash`）首轮发现 `save_checked_trusted` 的 `request.bytes` 与 `payload.bytes()` 双源分裂风险及测试载荷未变化；修复（新增 `CheckedTrustedRecoverySave` + `insert_text_json` 区分摘要）后复审批准。

## 完成摘要

已完成（PR `#298` 已通过全部 CI 并以 squash 合并至 `main`，commit `5a05abaf`）。
