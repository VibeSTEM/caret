# 120 — ThemeService Miri 替身与 Miri ignore 审查

- 状态：done
- 依赖：113
- 优先级：P1
- 创建 / 更新：2026-11-30 / 2026-12-01

## 目标与背景

对应 [Issue #188](https://github.com/VibeSTEM/caret/issues/188)。`caret-app` 中部分测试因 `ThemeService::builtin_theme_service` 经 `pest`/`stacker` 调用外部汇编栈指针而在 Miri 下被忽略。为 `ThemeService` 在 `cfg(miri)` 下提供预构建内置主题快照替身（不改变正常构建与测试行为），逐项审查全部 320 个 `#[cfg_attr(miri, ignore)]`（移除仅受主题加载阻塞项，纠正混合理由项，保留真实系统字体 FFI / `pest` 解析 / 子进程限制并注明精确理由），并增加 `cfg_attr(miri, ignore)` 数量防回涨检查。

## 必读

- [测试规范](../standards/testing.md)
- [验证与评审](../standards/validation-and-review.md)
- [源码署名](../standards/source-attribution.md)

## 范围与非目标

- `crates/caret-app/src/settings/theme.rs` 及 `theme/`：在 `cfg(miri)` 下为内置主题提供不走 `pest/stacker` 的构造实现，并保证其输出与正常解析结果一致性可测试。
- 审查 `crates/caret-app/src/` 中全部 320 个 `#[cfg_attr(miri, ignore)]` 注解：移除不再受阻的 ignore，修正 `document_lifecycle/tests.rs` 等混写理由的注解。
- 在测试或 `tests/src/miri.rs` 增加 `caret-app` `cfg_attr(miri, ignore)` 数量上限检查（只降不升）。
- 非目标：不引入虚假正文/CJK 字体目录篡改布局测试行为。

## 验收标准

- [x] `ThemeService` 的 Miri 替身仅在 `cfg(miri)` 下生效，正常构建与 `ThemeService::new` 解析行为不变。
- [x] `caret-app` 下 `cfg_attr(miri, ignore)` 数量下降，保留项均有核实后的精确理由（系统字体 FFI、direct pest parser、子进程）。
- [x] `cargo +nightly-2026-09-22 miri test` 在新增运行测试上全部通过。
- [x] 存在数量防回涨检查。
- [x] 独立领域评审与最终评审完成并复验。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| ---- | ----------- | ---- | -------- |
| 2026-11-30 | macOS 宿主机：`MIRIFLAGS=-Zmiri-disable-isolation CARGO_TARGET_DIR=target/miri cargo +nightly-2026-09-22 miri test --locked -p caret-app --lib` | `caret-app` 纯 Rust 与替身用例全部通过 | 108 passed, 0 failed, 306 ignored |
| 2026-11-30 | macOS 宿主机：`cargo test --locked -p caret-tests --bin caret-tests` | 多行 ignore 防回涨检查 `<= 306` 通过 | 65 passed, 0 failed |
| 2026-11-30 | macOS 宿主机：`cargo test --locked -p caret-app --lib` | `prebuilt_theme_service_matches_parsed_builtin_themes` 等常规全量测试通过 | 415 passed, 0 failed |

## 决策与工作记录

- 2026-11-30：核查全部 320 个 ignore：293 项为 `FontCatalog::system()` 系统字体 FFI，26 项为 `pest/stacker`（其中 13 项纯设置/运行时、1 项内置主题目录、4 项生命周期同时涉及文档会话系统字体、8 项直接测 `.pa` 解析器），1 项为子进程。与用户确认按此方案执行。
- 2026-11-30：通过 `crates/caret-app/build.rs` 在编译期评估内置主题并在 `cfg(miri)` 提供预构建替身，保留 `ThemeService::assemble_themes` / `validate_entries` 共享管线并移除 14 个纯主题 Miri ignore（320 -> 306），纠正 4 处生命周期测试误标原因。独立领域评审发现 `tests/src/miri.rs` 子串计数漏计 8 个被 `rustfmt` 折行的多行 `#[cfg_attr(miri, ignore = ...)]` 属性（实计 298 而非 306），已替换为跳过注释与字符串字面量的属性解析器并补充单测确认精确计数 306。

## 完成摘要

已实现仅在 `cfg(miri)` 生效的编译期内置主题替身并完成全部 320 项 Miri ignore 审查与防回涨门禁（基线降至 306）。

## 外部验收

[PR #191](https://github.com/VibeSTEM/caret/pull/191) 合入前的 Ubuntu Miri 检查通过，包含同一实现的 [Nightly Miri](https://github.com/VibeSTEM/caret/actions/runs/46601290638) 再次通过。
