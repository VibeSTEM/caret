# 116 — qmllint、layering 并入 lint-native 共用构建

- 状态：done
- 依赖：006
- 优先级：P1
- 创建 / 更新：2026-11-30 / 2026-12-01

## 目标与背景

对应 [Issue #183](https://github.com/VibeSTEM/caret/issues/183)。PR CI 中 `lint-native`、`lint-qmllint`、`lint-layering` 各自从零执行 `build_launcher()` 构建 launcher/quality 树。将 `qmllint` 与 `layering` 并入同一个 native/QML/layering lint job，共享一次 `build_launcher()`，各项使用 `if: always()` 独立执行，确保任一子项失败不掩盖其余诊断。

## 必读

- [持续集成](../standards/ci.md)
- [验证与评审](../standards/validation-and-review.md)
- [提交规范](../standards/commits.md)

## 范围与非目标

- 调整 `.github/workflows/ci.yml`：移除独立的 `lint-qmllint`、`lint-layering` job，在合并后的 lint job 中按 `qml_lint`、`layering`、`cpp_lint` 条件运行各自步骤并复用单次 `build_launcher()`。
- 视需要在 `tests/src/lint.rs` 提供或复用不重复构建的步骤/入口。
- 核对仓库规则集（`main-locked`）是否引用旧 job 名。
- 非目标：不改变各 lint 工具自身的规则配置。

## 实施步骤

1. 核对 `main-locked` ruleset（无 pinned status check 名）及 `tests/src/lint.rs`、`tests/src/layering.rs` 的构建行为。
2. 修改 `.github/workflows/ci.yml`（以及 `tests/src/lint.rs` / `tests/src/test_scope.rs` 若需适配），合并 job 并确保各步骤使用 `if: always()` 和清晰命名。
3. 验证 `cargo test -p caret-tests`、`actionlint` 及受影响路径触发条件。

## 验收标准

- [x] PR CI 中只有一个 job 构建 lint 用的 launcher/quality 树。
- [x] `qmllint`、`layering`、`clang-tidy`、`includes`、`cppcheck` 任一项失败都能独立报告并展示，不阻塞其他已触发步骤。
- [x] job 名称清晰反映所包含的检查项；分支保护/ruleset 已核对。
- [x] 独立领域评审与最终评审完成并复验。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| ---- | ----------- | ---- | -------- |
| 2026-11-30 | macOS 宿主机：`actionlint` | workflow 语法无报错 | 通过（退出码 0） |
| 2026-11-30 | macOS 宿主机：`cargo test --locked -p caret-tests --bin caret-tests` | `test_scope` 与 `lint` 单测通过 | 65 passed, 0 failed |
| 2026-11-30 | macOS 宿主机：`cargo lint layering --no-build --check && cargo format --check` | 格式与分层无报错 | 通过 |

## 决策与工作记录

- 2026-11-30：创建任务并核查 GitHub `main-locked` ruleset（无必填 status check 名称限制）。
- 2026-11-30：在 `.github/workflows/ci.yml` 中将原 `lint-qmllint` 与 `lint-layering` 合并进 `lint-native`，共享单次 `cargo lint native-prepare --changed --check` 构建，并通过 `!cancelled()`（以及 `steps.prepare.outcome == 'success'` 前置）独立报告 `layering`、`qmllint`、`clang-tidy`、`includes`、`cppcheck`。独立领域评审指出 `ci.md` 对 `!cancelled()` 的表述偏差及 `caret-clang-tidy-cache` save 缺少 `if: ${{ !cancelled() }}` 的问题，已修复。待合入前完成最终只读评审与 PR CI 远端验证。

## 完成摘要

已合并 `lint-qmllint`、`lint-layering` 至 `lint-native`，实现共享单次构建且互不阻塞的诊断报告；同步更新 `ai-docs/standards/ci.md` 与 `testing.md`。

## 外部验收

[PR #191](https://github.com/VibeSTEM/caret/pull/191) 的合并门禁通过。后续 [main CI](https://github.com/VibeSTEM/caret/actions/runs/46651866226) 的 `lint-native` 在一次构建准备后分别通过分层、qmllint、clang-tidy、include-cleaner 与 cppcheck。
