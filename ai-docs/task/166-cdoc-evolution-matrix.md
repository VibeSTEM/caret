# 166 — 收口 CDoc v1 格式演进规则、兼容矩阵与合成夹具测试

- 状态：done
- 依赖：159
- 优先级：P1
- 创建 / 更新：2026-12-23 / 2026-12-23

## 目标与背景

收口开放 issue `#277`：消除 [document-storage.md](../architecture/editor/document-model/document-storage.md) 中“新增可选字段不加版本”与已知对象严格拒绝未知字段（`open_raw` 先反序列化再决定 `SafePreview`）之间的表述矛盾，固化 v1 演进规则、四条独立版本轴、兼容矩阵、重复 JSON 成员现状与 `Opaque` 语义保留边界，并补一组覆盖全部矩阵行的无害合成夹具测试。

## 必读

- [`.cdoc` 存储格式](../architecture/editor/document-model/document-storage.md)
- [提交规范](../standards/commits.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

范围：
- 更新 `ai-docs/architecture/editor/document-model/document-storage.md`：
  - 区分四个版本轴：文档 `version`、主题 `formatVersion`、`requiredFeatures`、`MathTree.schemaVersion`；
  - 明示已知对象演进规则、预留扩展位与何时必须提升主版本；
  - 补齐 `Editable` / `SafePreview` / `Reject` 兼容矩阵；
  - 明确当前重复 JSON 成员的 `Value` last-wins 现状与 `Opaque` 的 JSON 语义保留（不承诺原始字节保留）；
  - 明确区分写入规范化断言与打开只读不覆盖原文件。
- 在 `crates/caret-doc/src/storage_format/tests.rs` 新增 `cdoc_v1_compatibility_matrix_matches_spec` 与 `duplicate_json_members_and_opaque_semantics_are_explicit` 合成夹具测试。

非目标：
- 不改变现有 `.cdoc` schema 或主版本。
- 不实现新的重复 JSON 键拒绝器或流式解析器（在文档中如实记录现状与后续演进方向）。
- 不混入桌面安全预览 UI（仍由任务 032 跟踪）或 `#276` 扫描优化。

## 前置条件与待决策

无外部阻塞。

## 实施步骤

1. 创建分支 `docs/cdoc-evolution-matrix` 与任务 166（同步任务 165 为 `done`）。
2. 更新 `ai-docs/architecture/editor/document-model/document-storage.md`。
3. 在 `crates/caret-doc/src/storage_format/tests.rs` 增加覆盖兼容矩阵全部行的合成测试。
4. 运行 `cargo fmt --check`、`cargo clippy --locked -p caret-doc --all-targets -- -D warnings`、`cargo test --locked -p caret-doc`。
5. 执行独立只读评审，修复后提交、推送并创建 PR（关联 `Closes #277`）。
6. 等待 CI 通过并合并 PR，同步 `main` 并清理分支。

## 预计改动

- `ai-docs/architecture/editor/document-model/document-storage.md`
- `crates/caret-doc/src/storage_format/tests.rs`
- `ai-docs/task/165-ffi-trusted-save-snapshot.md`
- `ai-docs/task/166-cdoc-evolution-matrix.md`
- `ai-docs/task-index.md`

## 验收标准

- [x] `document-storage.md` 明确区分四条版本轴、已知对象严格字段与预留扩展位演进规则。
- [x] 兼容矩阵固定每例的 `Editable` / `SafePreview` / `Reject`，并与 `storage_format.rs` 实测行为一致。
- [x] 记录重复 JSON 成员现状（`Value` 阶段 last-wins）、`Opaque` 语义保留与原始字节保留边界，并区分写入规范化与只读打开。
- [x] 新增合成夹具测试全部通过，独立评审与 CI 全部通过。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-23 | `cargo fmt --check && cargo clippy --locked -p caret-doc --all-targets -- -D warnings && cargo test --locked -p caret-doc` | 格式、clippy 与单测通过 | 通过（`caret-doc` 133 passed, 0 failed） |

## 风险与回退

- 仅修改架构文档与单元测试，无运行时行为变更。

## 决策与工作记录

- 2026-12-23：核实 `open`（`storage_format.rs:410`）通过 `Value::deserialize` 解码，重复 JSON 键在 `Value` 阶段按 last-wins 合并；`open_raw` 在反序列化 `CdocFile` 阶段严格拒绝未知字段，先于 `SafePreview` 判定。
- 2026-12-23：独立只读评审（`CDoc Evolution Matrix Reviewer`，模型 `flash`）：批准（Approved），确认四条版本轴、8 行兼容矩阵、重复键现状与新增测试与代码完全一致。

## 完成摘要

已完成（PR `#300` 已通过全部 CI 并以 squash 合并至 `main`，commit `45f46a87`，关闭 `#277`）。
