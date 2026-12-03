# 131 — 标准库文件锁与传递依赖审计

- 状态：done
- 依赖：—
- 优先级：P1
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

当前恢复与安装通过 fs4 引入 rustix 1.1.5。 [Issue #205](https://github.com/VibeSTEM/caret/issues/205)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

迁移到稳定的 std::fs::File 锁，保留竞争、恢复和安装语义，审计传递依赖的 unsound 公告。

## 实施步骤

1. 基于当前 main 核实现状，保留可复现证据。
2. 完成实现及相关行为验证。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 实现符合上述范围，现有调用方行为有验证证据。
- [x] 恢复与安装测试、依赖树及 deny/audit。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | macOS arm64，`cargo test --offline --locked -p caret-app --lib document_recovery` | 保留恢复锁语义 | 19 项通过，覆盖恢复互斥、共享锁和显式释放。 |
| 2026-12-03 | macOS arm64，`cargo test --offline --locked -p caret-build --lib install::tests` | 保留安装锁语义 | 6 项通过，覆盖并发安装与中断后重试。 |
| 2026-12-03 | `cargo deny --locked check`、`cargo audit` | 审计无拒绝项 | 均通过；项目的 audit alias 也调用 cargo-deny。 |
| 2026-12-03 | 独立 cargo-audit 0.23.0 | 扫描锁文件 | 通过，报告一条既存的 pin-project-lite 0.2.17 yanked 警告。 |

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：Terra/medium 已核对标准库锁的生命周期、竞争处理和审计配置，未发现问题。Sol/medium 独立核对 Unix 和 Windows 锁原语，并以基线验证新规则会拒绝旧 rustix 公告。其他平台由 CI 验证。

## 完成摘要

恢复租约、竞争映射与安装锁均使用标准库文件锁。Cargo.lock 与 workspace 依赖图中没有 fs4 或 rustix。
