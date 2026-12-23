# 160 — CI/测试/Lint 缓存治理、按需触发重构与自建 GoogleTest SDK 清理

- 状态：done
- 依赖：155、156、157
- 优先级：P1
- 创建 / 更新：2026-12-23 / 2026-12-23

## 目标与背景

线上核查暴露出三类工程效率与可靠性问题：

1. **旧自建 GoogleTest SDK 脚手架遗留**：[sdk-provision.cmake](../../native/cmake/sdk-provision.cmake) 早已切换为消费 `Yuki-Nagori/yuki-kit` 的 `sdk-googletest-1.18.0` Release，但仓库仍保留 `.github/workflows/sdk-googletest.yml`、`tools/sdk/` 与 `crates/caret-xtask/src/sdk.rs`（见任务 [156](156-deep-test-optimization-and-gmock.md) 遗留项）。
2. **缓存击穿与 10 GB 配额爆满（实测 10.06 GiB / 65 条）**：
   - `check` 设置了 `CMAKE_GENERATOR=Ninja` 而 5 个只读 `ci-check` job 未设置，导致 `Swatinem/rust-cache@v2` 环境哈希分叉（`deabe3e0` vs `3cb36fcd`），`changes`、`format`、`math-backend`、`runner-tests`、`main-full-tests` 每次 100% miss；
   - `hendrikmuhs/ccache-action@v1` 每次合并 `main` 附加时间戳键，累积 39 条 / 2.24 GiB 并挤占配额触发 LRU 淘汰；
   - Rust 编译缓存分散在 16+ profile（4.66 GiB）且各自重复打包 `~/.cargo/registry`；
   - `.toolchain/` 整包 891 MiB–1.45 GiB 在纯 Rust PR 的 `format`、`lint-clippy`、`check` 中白白下载。
3. **非按需触发与长耗时任务阻塞日常 PR**：
   - 仅改 `Cargo.toml` 时 `layering == true` 进入 `lint-native` 触发完整 C++/Qt launcher 构建；
   - `check` 混绑 Rust 与 native，`math-backend` 与 `test-rust` 重复；
   - `windows-desktop-link`（~5m）、`sanitize-asan`（~3.5m）、`miri`（~2m）、`main-full-tests`（~5–7.5m）在 Nightly 已有完整对应项，仍拖慢日常 PR/push。

上游通用能力先在 `yuki-kit`（任务 015）沉淀，再经 `vibestem-kit` 传递至本仓库。

## 必读

- [持续集成](../standards/ci.md)
- [测试目录与入口](../standards/testing.md)
- [依赖获取与主平台环境](../standards/dependency-acquisition.md)
- [提交规范](../standards/commits.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

**包含：**
- PR 1（本切片）：迁移 `native/cmake/tests/sdk/consumer/main.cpp`，清理 `.github/workflows/sdk-googletest.yml`、`tools/sdk/`、`crates/caret-xtask/src/sdk.rs` 及过时文档。
- PR 2（后续切片）：升级 `yuki-kit` 与 `vibestem-kit` 锁定提交，全面切换至 `yuki-kit` 共享缓存/安装 Actions，拆分按需 `test-rust` / `test-native` / `lint-layering`，按资产拆包缓存 `.toolchain/`，将 4 项长耗时作业归口至 Nightly，保留轻量按需 `push: main` 刷新缓存。

**非目标：**
- 不更改 Qt 6.12.0、LLVM 22.1.7、GoogleTest 1.18.0 或业务代码语义。
- 不降低 Nightly 三平台测试、Sanitizer、Miri、覆盖率门槛或性能基准覆盖度。

## 实施步骤

1. PR 1：独立清理自建 GoogleTest SDK 生产脚手架，保留 `Build.SdkProvision` 消费测试与 `yuki-kit` Release 消费契约。
2. PR 2：待 `yuki-kit` 与 `vibestem-kit` 升级合入后，同步更新 `Cargo.toml` / `Cargo.lock` 与 `.github/workflows/{ci,nightly,package}.yml`、`.github/actions/*`、`crates/caret-xtask/` 及工程规范文档。
3. 核验 PR CI 实际触发集合与缓存命中率，合并后核验 `main` push 缓存刷新。

## 验收标准

- [x] PR 1：`.github/workflows/sdk-googletest.yml`、`tools/sdk/`、`crates/caret-xtask/src/sdk.rs` 清理干净，`native/cmake/tests/sdk/consumer/CMakeLists.txt` 指向本地 `main.cpp`，`caret-xtask` 与相关文档同步且 PR #293 CI 全绿合并（`6d5798cd`）。
- [x] PR 2：Rust 缓存收敛为 5 个 profile（`ci-check`/`ci-lint`/`ci-bench`/`ci-release`/`nightly-coverage`）+ 每宿主单份 `cargo-downloads-v1`，`ccache` 改为 5 个内容键 profile（`ci-native`/`coverage`/`sanitize`/`release`/`release-perf`）零冗余上传，`.toolchain/` 按 5 个资产按需恢复，纯 Rust PR 不再下载 Qt/LLVM/GL/ccache。
- [x] PR 2：`windows-desktop-link`、`sanitize-asan`、`miri`、`main-full-tests` 归口 Nightly，`lint-layering` 与 `test-rust`/`test-native` 按需分离，冗余 `math-backend` 移除。
- [x] 完成对应验证与独立评审，记录结果并更新索引。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-23 | PR 1（macOS arm64）：`cargo format --changed --check`、`cargo lint cmake --changed --check`、`cargo lint layering --no-build --check` | 零格式与分层违规 | 全部通过 |
| 2026-12-23 | PR 1（macOS arm64）：`cargo clippy --locked -p caret-xtask --all-targets -- -D warnings`、`cargo test --locked -p caret-xtask` | 零警告、全量通过 | 通过（74 passed, 0 failed） |
| 2026-12-23 | PR 1（macOS arm64）：`CARET_TEST_CTEST_LABELS='^build$' CARET_TEST_QML_LINT=false cargo test --locked -p caret-tests --test native` | `Build.SdkProvision` 消费本地 `main.cpp` 通过 | 通过（2/2，`Build.SdkProvision` 1.96s），PR #293 12/12 通过合并（`6d5798cd`） |
| 2026-12-23 | PR 2（macOS arm64）：`cargo fmt --check`、`cargo clippy --locked -p caret-xtask -p caret-build --all-targets -- -D warnings`、`cargo test --locked -p caret-xtask`、`cargo lint layering --no-build --check` | 零格式/警告/分层违规、全量单测通过 | 通过（75/75，`layering` 含 CMake 夹具全过） |
| 2026-12-23 | PR 2（macOS arm64）：`cargo audit`（复用 `yuki-xtask` `cargo-deny 0.22.3`） | 依赖/许可/来源审计通过 | 通过（advisories/bans/licenses/sources 全部 ok） |
| 2026-12-23 | PR 2（macOS arm64）：全部 7 个 `.github/**/*.yml` YAML 语法、`/bin/bash -n` 与零旧 Action/SHA 校验 | 零语法错误与残留引用 | 通过 |

## 决策与工作记录

- 2026-12-23：创建任务 160，拆分为 PR 1（GoogleTest SDK 遗留清理）与 PR 2（接入新版 `yuki-kit` / `vibestem-kit` 并重构 CI 缓存与按需调度）。
- 2026-12-23（PR 1 评审）：独立只读评审子代理（角色 `Caret PR1 Independent Reviewer`，模型与推理强度沿用宿主配置 / 未知）审查 `yuki/cleanup-sdk-googletest` 全部差异与跨仓引用，0 阻塞项，指出 2 处残留文案（`crates/caret-xtask/src/package.rs:1` 与 `ai-docs/standards/ci.md:28`），已全部修复并复验通过。未覆盖限制：仅验证 macOS arm64 本地构建与 CTest，Linux/Windows 覆盖由 PR CI 承担。
- 2026-12-23（PR 2 上游与分领域评审）：上游 `yuki-kit` PR #19（`68cf9869e3d59fe74c8d3a3da5dca7ac5ece9ed1`）与 `vibestem-kit` PR #8（`a2c9917c0228280c860728b6074fb271a163e171`）均已合并。本仓 PR 2 执行 2 路只读分领域评审（角色 `Caret Workflows & Cache Reviewer` 与 `Caret xtask & Docs Reviewer`，模型与推理强度沿用宿主配置 / 未知），0 阻塞、10 项中风险（`lint-native` 补 `python_uv` 与 `tidy-cache` 门控/跨工作流隔离、`ci-bench`/`ci-release` 与 `release`/`release-perf` 拆分、`ci.yml` `rust-deps-cache` 保存条件、`format_*` 改由路径/显式空集合驱动、排除单包 `caret-tests` 误触发 `caret-app --lib`、`command.rs` 去死分支、`is_cmake_path` 对齐 `format.rs`、规范文档修正）及轻微项已全部修复并复验。
- 2026-12-23（PR 2 最终独立评审）：子代理角色 `Caret PR2 Final Independent Reviewer`（模型与推理强度沿用宿主配置 / 未知）审查全部 26 个改动文件，结论 **APPROVED**（0 阻塞 / 0 中风险），仅提示 3 处注释/文档计数措辞（已同步修正）。未覆盖限制：远端 Ubuntu/macOS/Windows 实际 runner 缓存命中与 `push: main` 发布由 PR 2 CI 及合并后 `main` push 运行验证。

## 完成摘要

已完成 PR 1（清理自建 GoogleTest SDK）与 PR 2（接入 `yuki-kit@68cf986` / `vibestem-kit@a2c9917`，重构 11 作业按需 CI、5+5 缓存 profile 与 5 项按资产 `.toolchain/` 缓存，将 4 项长耗时作业归口 Nightly）。待 PR 2 远端 CI 与合并后 `main` push 缓存刷新核验。
