# 121 — CI 前移条件 Miri、条件 Linux ASan/UBSan 与 main 全量 nextest

- 状态：done
- 依赖：117、118、120
- 优先级：P1
- 创建 / 更新：2026-11-30 / 2026-12-01

## 目标与背景

对应 [Issue #187](https://github.com/VibeSTEM/caret/issues/187)。当前 Miri、sanitizer 与 workspace 全量测试只在 Nightly 运行。在 PR CI 中为受 `caret-app`/`caret-dsl-core` 影响的变更增加条件 Miri job，为受 `native`/`cpp`/`native_labels` 影响的变更增加条件 Linux ASan+UBSan job（TSan 仍留 Nightly），并在 `main` push 时运行一次 Linux 全量 `cargo nextest run --workspace`（排除由 CTest 负责的 `caret-tests::native` 或与策略一致）。

## 必读

- [持续集成](../standards/ci.md)
- [测试规范](../standards/testing.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

- `tests/src/sanitize.rs`、`tests/src/main.rs`：支持 `--profile asan-ubsan`（并保留默认全矩阵行为供 Nightly 使用），补充单测。
- `tests/src/test_scope.rs` 与 `.github/actions/changed-paths/action.yml`：输出条件 Miri 与条件 Linux ASan+UBSan 触发信号（如 `miri`、`sanitize_asan`），补充选择器单测。
- `.github/workflows/ci.yml`：增加条件 Miri 并行 job、条件 Linux ASan+UBSan 并行 job，以及 `main` push 全量 `cargo nextest run --workspace`。
- 更新 `ai-docs/standards/ci.md` / `testing.md`。

## 验收标准

- [x] 改动 `caret-app` 或 `caret-dsl-core`（含传递依赖变更）的 PR 触发条件 Miri；不相关 PR 不触发。
- [x] 改动 `native`、`cpp` 或 `native_labels` 的 PR 触发条件 Linux ASan+UBSan；不相关 PR 不触发。
- [x] `main` push 触发 Linux 全量 `cargo nextest run --workspace`。
- [x] `sanitize.rs` 与 `test_scope.rs` 单测覆盖新增参数与触发条件。
- [x] 独立领域评审与最终评审完成并复验。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| ---- | ----------- | ---- | -------- |
| 2026-11-30 | macOS 宿主机：`cargo test --locked -p caret-tests --bin caret-tests` | `--profile` 与 `miri` / `sanitize_asan` 条件选择器单测通过 | 65 passed, 0 failed |
| 2026-11-30 | macOS 宿主机：`actionlint` + Miri 离线运行 | workflow 有效且 `caret-app` (108 passed, 306 ignored) + `caret-dsl-core` (5 passed) 通过 | 通过 |

## 决策与工作记录

- 2026-11-30：创建任务。
- 2026-11-30：新增 `cargo sanitize --profile asan-ubsan` 支持、条件 Miri / Linux ASan+UBSan PR job 与 `main-full-tests` 全量 `nextest` job。独立领域评审指出 `main-full-tests` 误带入 `tools_deps: "false"` 与重复的 `caret-cache-save` 导致跳过恢复 `.toolchain/` 且与 `check` 竞写缓存，已修复为 `main-full-tests` 正常恢复 `.toolchain/` 并由 `check` 统一执行 `caret-cache-save`；同步更新 `ai-docs/standards/ci.md` 与 `testing.md`。`sanitize-asan` Linux 实际运行将在 PR CI `ubuntu-latest` 验证。

## 完成摘要

已在 `ci.yml` 增加条件 `miri`、条件 `sanitize-asan` 并行 job 及 `main` push 全量 `nextest`，同时完善 `cargo sanitize --profile` 与对应选择器单测。

## 外部验收

[PR #195 CI](https://github.com/VibeSTEM/caret/actions/runs/46650337463) 的 Miri 与 Linux ASan+UBSan 均实际执行并通过。合入后的 [main CI](https://github.com/VibeSTEM/caret/actions/runs/46651866226) 全量 workspace nextest 通过。无关路径的选择边界由调度单测覆盖。
