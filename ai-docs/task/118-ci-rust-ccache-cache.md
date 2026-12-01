# 118 — CI 引入 rust-cache 与 ccache 编译缓存

- 状态：done
- 依赖：006
- 优先级：P1
- 创建 / 更新：2026-11-30 / 2026-12-01

## 目标与背景

对应 [Issue #185](https://github.com/VibeSTEM/caret/issues/185)。当前 CI 仅缓存 `~/.cargo` registry/git 与 `.toolchain/`，未缓存 Rust 编译产物和 native CMake 目标。在保持 `/target` 与 `CACHEDIR.TAG` 契约的前提下引入 `Swatinem/rust-cache`（按 OS、lockfile、toolchain 与 profile key 区分，仅 `main` 可信事件保存），并在 `caret-build` / `launcher` / `ci.yml` / `nightly.yml` 接入 `ccache`（`CMAKE_C_COMPILER_LAUNCHER` / `CMAKE_CXX_COMPILER_LAUNCHER`）与 ccache 缓存。

## 必读

- [持续集成](../standards/ci.md)
- [依赖获取](../standards/dependency-acquisition.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

- `crates/caret-build/`、`crates/launcher/build.rs`、`native/CMakeLists.txt`：支持可选 `ccache` launcher 而不破坏 `compile_commands.json` 编译器校验、MSVC/Clang 规则和 `CACHEDIR.TAG`。
- `.github/workflows/ci.yml` 与 `nightly.yml`（或封装 composite action）：接入 `rust-cache` 与 `ccache` 恢复/保存（仅 `main` push/schedule/dispatch 保存；PR 只恢复），控制体积。
- 更新 `ai-docs/standards/ci.md` / `dependency-acquisition.md` 记录缓存策略变化。

## 验收标准

- [x] `caret-build::environment::target_root` 对 `CACHEDIR.TAG` 的推算与 `caret_build::database::verify` 在启用 `ccache` launcher 时仍保持正确。
- [x] CI workflow 中 Rust 依赖缓存与 ccache 缓存按 job profile 分键，且仅 `main` 保存、PR 只恢复。
- [x] 本地常规构建在未安装或未启用 `ccache` 时保持零回归。
- [x] 独立领域评审与最终评审完成并复验。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| ---- | ----------- | ---- | -------- |
| 2026-11-30 | macOS 宿主机：`cargo test --locked -p caret-build` | 编译器启动器与数据库/Windows token 测试通过 | 31 passed, 0 failed |
| 2026-11-30 | macOS 宿主机：`actionlint && cargo format --check` | workflow、CMake 格式与语法通过 | 通过 |

## 决策与工作记录

- 2026-11-30：创建任务。
- 2026-11-30：新增 `caret-rust-cache`、`caret-ccache` composite action，更新 `caret-build` / `crates/launcher/build.rs` / `native/CMakeLists.txt` 与 workflow。独立领域评审发现 4 项重要问题并已全部修复：1) 将 `CMP0141 NEW` 与 `CMAKE_MSVC_DEBUG_INFORMATION_FORMAT` 提前至 `native/CMakeLists.txt` `project()` 之前并限定 `$<$<CONFIG:Debug,RelWithDebInfo>:Embedded>`；2) `database::split_command_tokens` 增加 Windows 反斜杠命令行解析避免 `shlex` 破坏 Windows 路径并补充单测；3) 修正 `dependency-acquisition.md` `cache-all-crates: "false"` 文档名；4) 为 `nightly.yml` `qt-cpu-performance` / `qt-gpu-performance` 与 3 个 Rust CPU 分片拆分独立缓存 profile 避免并发写竞争。最终只读评审进一步发现 `exclude_include_root` 仍直接调用 `shlex::split` 及 `.exe` 大小写/双后缀边界，已统一改用 `command_tokens_for`、大小写不敏感 `.exe` 识别并补充 Windows 反斜杠单测；Windows/Linux runner 实测将在 PR CI / Nightly 验证。

## 完成摘要

已接入外部依赖只读/main-save 的 `Swatinem/rust-cache@v2` 与按需开启的 `ccache`（保留托管 LLVM 校验与 `CACHEDIR.TAG` 契约），并完成跨平台 Windows/Unix 分词与 `CMP0141` 修正。

## 外部验收

[PR #191](https://github.com/VibeSTEM/caret/pull/191) 已合入。[main CI](https://github.com/VibeSTEM/caret/actions/runs/46651866226) 中 Ubuntu 的 rust-cache、ccache 及构建步骤成功，[Nightly](https://github.com/VibeSTEM/caret/actions/runs/46601290638) 的 Windows、Linux 和 macOS 工作区构建及测试均通过。
