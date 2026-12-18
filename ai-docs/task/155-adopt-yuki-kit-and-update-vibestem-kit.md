# 155 · Caret 接入 yuki-kit 并升级至优化后的 vibestem-kit

- 状态：done
- 优先级：P1
- 依赖：[154](154-xtask-reuse-and-vs-dsl.md)
- 创建 / 更新：2026-12-18 / 2026-12-18

## 目标与范围

上游 `vibestem-kit` 已将跨平台原语与工程工具迁入独立仓库 `Yuki-Nagori/yuki-kit`（`yuki-platform`、`yuki-xtask`），并对剩余 crate（`vibestem-grid-layout`、`vibestem-dsl-core`、`vibestem-dslc`）完成性能优化（PR #6，合并提交 `e64b692ac7a6a53792524f147f7f6d4db9e54e82`）。

本任务完成 Caret 的同步升级：
1. 将 `Cargo.toml`、`crates/caret-build`、`crates/caret-ffi`、`crates/launcher`、`crates/caret-xtask` 中的 `vibestem-platform` / `vibestem-xtask` 切换为 `yuki-platform` / `yuki-xtask`（锁定 `Yuki-Nagori/yuki-kit` 提交 `e286e61151b27d71b84fc888aee8e7a72a40de90`）。
2. 将 `vibestem-grid-layout` 与 `vibestem-dsl-core` 升级至 `VibeSTEM/vibestem-kit` 提交 `e64b692ac7a6a53792524f147f7f6d4db9e54e82`。
3. 同步 `deny.toml`、`crates/caret-xtask/src/layering.rs`（同时校验 `vibestem-*` 与 `yuki-*` 的来源仓库、单 rev 一致性与禁止反向依赖 `caret-*`）及分层文档。
4. 优化 Caret CI 缓存与测试前奏：收敛 `.toolchain` 缓存键（`caret-toolchain-v2`，仅哈希 LLVM/Qt/SDK 供给文件，不再被 `Cargo.lock` 或 `CMakeLists.txt` 误击穿）、为 `caret-cache-save` 与 `caret-cargo-tool-cache` 补充 `cache-hit` 判重跳过上传、移除 `changes`/`dependency-audit`/`lint-machete`/`lint-cmake`/`format`/`runner-tests` 的冗余 `linux-gl-prereqs` 与空操作缓存步骤、新增 `.github/actions/caret-miri-cache` 为 PR Miri 冒烟与 Nightly 12 分片缓存固定 nightly 工具链与 sysroot（同时为 Nightly Miri 补齐 `cargo-home` 缓存恢复）。

## 实施与验收

- [x] 更新 `Cargo.toml`、`deny.toml`、`Cargo.lock` 与各 crate 依赖及调用点。
- [x] 扩展 `crates/caret-xtask/src/layering.rs` 与单元测试，覆盖 `yuki-kit` 与 `vibestem-kit` 双上游检查。
- [x] 同步 `ai-docs/standards/layering/rust.md` 与 `ai-docs/standards/layering/dependency-graphs.md`。
- [x] 优化 `.github/actions/{caret-cache-restore,caret-cache-save,caret-miri-cache}` 与 `.github/workflows/{ci,nightly,package,sdk-googletest}.yml`：移除重复的 `caret-toolchain` 与 `caret-cargo-tool-cache`，统一切换为 `Yuki-Nagori/yuki-kit/.github/actions/{project-toolchain,cargo-tool-cache}@e286e61151b27d71b84fc888aee8e7a72a40de90`，并提升缓存命中率与作业前置速度。
- [x] 通过 `cargo fmt --check`、`cargo clippy --locked --workspace --all-targets -- -D warnings`、`cargo lint layering --check`、`cargo test --workspace --locked`（含 20/20 原生 Qt/C++/QML CTest）及独立评审。

## 验证与评审

| 日期 | 环境与命令 | 结果 |
| --- | --- | --- |
| 2026-12-18 | macOS aarch64, Rust 1.100.1, `cargo fmt --check` | 通过 |
| 2026-12-18 | macOS aarch64, Rust 1.100.1, `cargo clippy --locked --workspace --all-targets -- -D warnings` | 通过 |
| 2026-12-18 | macOS aarch64, Rust 1.100.1, `cargo lint layering --check` | 通过（双上游 Rust 依赖边 + CMake layering fixtures） |
| 2026-12-18 | macOS aarch64, Rust 1.100.1, `cargo test --workspace --locked` + `cargo test --locked -p caret-tests --test native` | 通过（全部 Rust 单测/集成测试 + 20/20 Qt/C++/QML CTest） |

### 独立评审记录

- **独立只读评审**（`Caret Independent Reviewer`，模型：宿主同款 / 推理强度：未知）：审阅全部 19 个 Rust/依赖/文档变更文件并交叉核验 `cargo tree --locked --workspace -e features`，确认 `yuki-kit` 与 `vibestem-kit` 锁文件/来源/最小 feature 一致、`layering.rs` 双上游校验完备、全仓无旧 `vibestem-platform`/`vibestem-xtask` 残留引用、文档与链接无断链。结果：**通过（无发现）**。
- **CI 变更独立只读评审**（`Caret CI Reviewer`，模型：宿主同款 / 推理强度：未知）：审阅 `.github/actions/` 与 `.github/workflows/{ci,nightly}.yml` 全部变更，发现并已全部修复：
  1. `caret-miri-cache` 补齐工具链与 `$sysroot_dir/lib` 就绪校验（`ready == 'true'`），并将保存条件从 `always()` 收窄为 `!cancelled()`，避免中途取消污染不可变缓存键。
  2. `caret-toolchain-v2` 缓存键补入 `pyproject.toml` 与 `uv.lock`，并移除仅匹配单测的 `crates/caret-build/src/install/*.rs`。
  3. `nightly.yml` 的 `full-tests` / `full-lint` / `rust-coverage` 全部接线 `tools_deps_hit` / `cache-hit`。
  4. 核实移除 `linux-gl-prereqs` 的 6 个 job（含 `qmlformat`）在 headless Linux 上均不依赖 OpenGL/Fontconfig。
  - 复验：`cargo test --locked -p caret-xtask` 全部 82 项通过。
