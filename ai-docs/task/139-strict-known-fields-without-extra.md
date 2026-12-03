# 139 — 移除已知节点构造器里的空扩展映射

- 状态：done
- 依赖：085
- 优先级：P1
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

当前严格 DTO 中的额外映射只允许为空。维护者已确认方案 A，并已在 issue 中记录。 [Issue #214](https://github.com/VibeSTEM/caret/issues/214)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

移除已知节点、文档和信封的空映射及调用方搬运，保留已知字段拒绝、真正未知节点的 Opaque 规则和未来主题的既有只读契约，同步 Rust 源码迁移。

## 实施步骤

1. 核实当前实现、依赖和兼容边界。
2. 实现并验证上述契约。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 实现符合上述范围，现有调用方行为有验证证据。
- [x] 模型和存储往返及无效输入、编辑历史和布局消费者测试、workspace Clippy 与覆盖率。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | `cargo test --offline --locked --workspace` | 模型拒绝未知字段、文件往返、编辑历史、布局及 Qt 行为 | 工作区通过。模型 crate 130 项、数学 179 项、引擎 1,015 项、文档集成 26 项，Qt CTest 20/20 项。 |
| 2026-12-03 | `cargo clippy --offline --locked --workspace --all-targets -- -D warnings` | 所有 Rust 调用方和基准编译通过 | 通过。 |
| 2026-12-03 | `cargo coverage` | 全局与逐 crate 门槛通过 | 通过。全局函数 86.14%、行 89.34%，doc 行 93.41%，engine 行 89.40%，FFI 行 85.31%。 |

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：维护者选择方案 A，已[写回 issue](https://github.com/VibeSTEM/caret/issues/214#issuecomment-7360555223)。Rust 构造器迁移记录在[存储格式](../architecture/editor/document-model/document-storage.md#rust-构造器迁移)。
- 2026-12-03：Terra/medium 检查 `.cdoc` 解码、未知字段、Opaque 和公式源映射边界。Sol/medium 复核合并后的 diff，已清理遗留的 `MathLossReason` 注释。

## 完成摘要

已知持久结构改为严格解码并移除空扩展映射。未知节点继续按 Opaque 处理，未来主题快照保留只读预览所需字段。工作区测试、Clippy、覆盖率和独立评审均通过。
