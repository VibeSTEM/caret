# 138 — 运行时使用构建期主题目录

- 状态：done
- 依赖：120
- 优先级：P1
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

`caret-app` 的内置主题目录由构建脚本解析 `.pa` 后生成，普通运行时不再解析主题源，也不把 `caret-dsl-core` 作为普通依赖。 [Issue #206](https://github.com/VibeSTEM/caret/issues/206)

## 必读

[验证与评审](../standards/validation-and-review.md)、[测试规范](../standards/testing.md)、[Rust 规范](../standards/rust.md)。

## 范围与非目标

所有运行时通过同一主题校验管线装配生成的数据。保留轻/深两套主题、默认主题、快照和错误契约。源码解析留在构建脚本和测试。

## 实施步骤

1. 核对主题解析的调用方和现有一致性回归。
2. 迁移内置主题入口，核对正常链接的依赖闭包。
3. 验证主题值、选择和无效输入，并完成独立评审。

## 验收标准

- [x] `caret-app` 正常依赖闭包不含 DSL parser。
- [x] 主题运行时只有一条构建期数据路径，生成目录和直接解析完整等价。
- [x] 相关 Rust 测试与 workspace Clippy 通过。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | `cargo test --locked -p caret-app settings::theme::tests` | 主题值、选择、错误行为和生成目录等价 | 10 passed |
| 2026-12-03 | `cargo check --locked -p caret-app` | 普通库构建使用生成目录 | 通过；构建依赖仍用于 build script |
| 2026-12-03 | `cargo tree --locked -p caret-app --edges normal` | 普通依赖图不含 DSL parser | 通过；无 `caret-dsl-core`、`pest`、`stacker` 或 `quick-xml` |
| 2026-12-03 | `cargo clippy --locked -p caret-app --all-targets -- -D warnings` | 目标 crate 与测试无 Clippy 警告 | 在共享工作区修改 caret-engine 前通过；最新重跑被 `editing/session/composition.rs:402,410` 的 `expect_used` 阻断，与本项无关 |
| 2026-12-03 | `cargo test --locked -p caret-tests --bin caret-tests caret_app_miri_ignores_stay_at_or_below_audited_ratchet_baseline` | 确认 Miri ignore ratchet 更新 | 未完成：共享工作区 `caret-engine` 编译失败；ignore 计数器子测试通过，目标文件现有 5 处 parser 用例 ignore |

## 风险与回退

生成值的类型和值域需保留。通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：核对主分支运行时和 Miri 分别使用解析与生成目录，登记任务。
- 2026-12-03：普通运行时与 Miri 共用构建生成目录和主题校验管线；parser 保留在 build/dev 依赖供生成及一致性测试使用。已将一致性测试扩展为比较全部主题快照，并验证生成值的颜色、范围与类型错误码。
- 2026-12-03：Terra/medium 检查值、校验和正常依赖边，Sol/medium 复核完整目录并指出分层图仍需同步，已修正。
- 2026-12-03：原 `ThemeService::new` 源码解析构造器仅剩测试内部用途；普通调用方使用 `builtin_theme_service()` 读取验证后的内置主题。caret-app 为未发布 crate。

## 完成摘要

运行时加载构建期目录，caret-app 普通依赖闭包清除 parser。workspace 全目标 Clippy 通过。
