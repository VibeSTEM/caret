# 119 — lint-native 收窄 clang-tidy 范围与结果缓存

- 状态：done
- 依赖：006、116、118
- 优先级：P1
- 创建 / 更新：2026-11-30 / 2026-12-01

## 目标与背景

对应 [Issue #190](https://github.com/VibeSTEM/caret/issues/190)。当前 `native_scope_for_paths` 对 `crates/caret-ffi/` 任意 `.rs` 或任意头文件改动都升级为全量扫描 55 个翻译单元，且 `tests/src/lint.rs` 并发上限硬编码为 8。收窄 clang-tidy / include-cleaner 扫描范围，加入基于预处理内容与配置哈希的结果缓存（仅 `main` 保存），并按实际可用核数调度。

## 必读

- [持续集成](../standards/ci.md)
- [测试规范](../standards/testing.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

- `tests/src/test_scope.rs`、`tests/src/lint.rs`、`crates/caret-build/src/database.rs`：
  - 基于 `compile_commands.json` + clang `-MM`/depfile 反向 include 依赖图确定头文件或 `caret-ffi` 生成头（`caret_ffi.h`）影响的自有翻译单元；无法确定或影响面无法收窄时保守退回 `All`。
  - 只改 `caret-ffi` Rust 侧而不改变生成头时（或仅命中引用生成头的 TU 时）不扫无关 TU，日志打印实际扫描数量与选择原因。
  - 实现 clang-tidy / include-cleaner 结果缓存（预处理后 TU + `.clang-tidy` + 版本 + 规范化编译参数），`.github/workflows/ci.yml` 仅在 `main` 保存、PR 恢复。
  - 并发数按 `available_parallelism()` 设定，不硬编码上限 8。
- 单测覆盖头文件反例（漏扫依赖 TU 时失败）和保守回退路径。

## 验收标准

- [x] 只改 `caret-ffi` Rust 侧不影响生成头时（或按生成头消费者收窄时）不再全量扫描，日志输出实际扫描 TU 数与原因。
- [x] 头文件改动按反向 include 关系选择消费 TU；无法确定依赖时退回全量；有缺失依赖反例测试。
- [x] 结果缓存命中可跳过未受影响 TU，PR 仅恢复、`main` 保存。
- [x] 并发数按主机 CPU 数设定。
- [x] 独立领域评审与最终评审完成并复验。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| ---- | ----------- | ---- | -------- |
| 2026-11-30 | macOS 宿主机：`cargo test --locked -p caret-tests --bin caret-tests` | 反向依赖选择、反例、缓存与 `clang-cl` driver 参数测试通过 | 65 passed, 0 failed |
| 2026-11-30 | macOS 宿主机：`CARET_CHANGED_PATHS_JSON='["native/adapters/icon_provider.hpp"]' cargo lint includes --changed --no-build --check` | 首次仅扫 6/56 个受影响 TU，二次命中 6/6 缓存 | 通过（首次 0 cached / 6 ran，二次 6 cached / 0 ran） |

## 决策与工作记录

- 2026-11-30：创建任务。
- 2026-11-30：实现 `NativeLintScope::Targeted`、`clang -MM -MG` 消费 TU 收窄、基于 `-E -C -dD` 预处理与 `.clang-tidy` / 版本 / 编译参数 SHA-256 的缓存及 `available_parallelism()` 并发调度。独立领域评审发现两项问题并已修复：1) 将 CI 缓存目录由 `target/clang-tidy-cache` 迁至 `${{ runner.temp }}/caret-clang-tidy-cache` 并导出 `CARET_CLANG_TIDY_CACHE_DIR`，彻底避免在 Cargo 写 `CACHEDIR.TAG` 前预创建 `target/`；同时为 workflow 保存步骤补全 `if: ${{ !cancelled() }}`；2) 修复 `tests/src/lint.rs` `build_driver_args` 跳过已有 `--`、正确识别 Windows `clang-cl` 驱动名并收窄 `-o` 过滤避免误删 `-objcmt-*` 标志。
- 2026-12-01：Nightly `46455001115` 在 `windows-2022` 暴露 `lint::tests::driver_args_strip_existing_separator_and_keep_obj_flags` 断言硬编码 `/` 而非宿主 `entry.source()` 分隔符；已改为对照 `entry.source()` 并复验 `caret-tests`（65 passed）。

## 完成摘要

已落地基于 `-MM` 反向依赖的 `clang-tidy` / `include-cleaner` 范围收窄、跨配置结果缓存及按主机核数并发调度，并通过冒烟实跑与反例单测验证。

## 外部验收

[PR #191](https://github.com/VibeSTEM/caret/pull/191) 已合入，Windows 路径断言后续修复 `ea14240c` 在 [Nightly](https://github.com/VibeSTEM/caret/actions/runs/46601290638) 通过。后续 [main CI](https://github.com/VibeSTEM/caret/actions/runs/46651866226) 的缓存、clang-tidy 与 include-cleaner 步骤均通过，定向范围和命中数量见上文冒烟记录。
