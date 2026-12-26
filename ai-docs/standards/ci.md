# 持续集成

更新日期：2026-12-27。CI 配置从 panta `ee84d95` 移植，workflow、action、缓存键和环境变量中的前缀改成 `caret`。保留质量检查机制和矩阵，裁掉不适用的领域目标。

四条 workflow 与配套 action 已在本仓库；本地验证和远程运行证据分别记录在[任务 006](../task/006-infra-ci.md)及后续任务记录中。配置存在不表示远程运行已通过。

## 工作流清单

| 来源 | 作用 |
| --- | --- |
| `ci.yml` | pull request 和 `main` push 在 Ubuntu 上按影响范围运行 8 个按需作业（`changes`、`format`、`dependencies`、`lint-cmake`、`lint-clippy`、`native`、`runner-tests`、`test-rust`）；`main` push 即时刷新主干缓存（精确命中跳过上传） |
| `nightly.yml` | 错峰定时（`23 17 * * *`）跑三平台完整 workspace 测试（含 Windows 桌面链接）、全量 lint、macOS Objective-C++ 检查、覆盖率、定向 Miri、三平台 sanitizer 矩阵与 3 分片并行 Rust/Qt CPU/GPU 性能基准 |
| `package.yml` | 每周日（`17 19 * * 0`）执行 Linux dry-run 演练；手动默认打三平台可搬迁的桌面包，上传 artifact。启用 `diagnose_windows_cache` 时仅打 Windows 包并报告原生缓存决策 |
| `cache-measure.yml` | 仅手动在 main 上比较三个平台跨 runner 的 Rust 冷暖构建 |

手动 Nightly 可用 `workspace_only=true` 只测三平台全量工作区，默认和定时运行保留全部诊断。Qt CPU 与 GPU 共用 release 构建目录，各自设置平台后端并独立上传报告。

Linux 打包与 Qt GPU 基准通过 linux-gl-prereqs 同批安装 xvfb。几何、网格、渲染及 GoogleTest 静态 SDK 的生产工作流不在本仓库维护；GoogleTest 静态 SDK 由上游 `Yuki-Nagori/yuki-kit` 统一发布。

通用 CI 能力统一复用 `Yuki-Nagori/yuki-kit/.github/actions/*@<完整提交 SHA>`（`project-toolchain`、`rust-deps-cache`、`path-cache`、`compiler-cache`、`linux-apt-install`），固定提交与 `Cargo.toml` 中锁定的 `yuki-platform` / `yuki-xtask` 一致。本仓仅保留薄包装 `.github/actions/*`：`changed-paths`（调用 `cargo test-plan --ci --base`）、`caret-asset-cache`（按 5 个资产独立缓存 `.toolchain/`）、`caret-cargo-tool`、`caret-sccache`、`linux-font-prereqs` 与 `linux-gl-prereqs`。Rust 组件仍从 `rust-toolchain.toml` 读取 channel。

## CI 的形状

- 纯文档变更不创建运行。`crates/`、`tests/`、`native/`、`qml/`、`resources/` 里的 Markdown 夹具仍要触发。
- 默认 `contents` 权限只读，顶层统一设置 `CARGO_INCREMENTAL=0`、`CARGO_HOME=.toolchain/cargo`、`RUSTUP_HOME=.toolchain/rustup`。`pull_request` 并发取消旧运行；`main` push、Nightly 和打包不取消已开始的运行。PR 只恢复缓存，可信 `main` 事件才保存，精确命中时跳过上传。
- `changes` 作业通过 `yuki_xtask::test_scope::collect_diff_paths` 计算两提交间的 NUL 安全变更列表（基线缺失或不可用时以空输入回退全量 `full_scope=true`），输出细粒度开关：`format_{rust,cpp,cmake,qml,vs}`、`clippy_needs_{ffi,launcher}` 与 `rust_needs_{ffi,launcher,fonts}`。
- 8 个按需 Ubuntu 日常作业相互解耦：
  - `dependencies` 共享一次 checkout、Rust 工具链及 ci-check 恢复。分层、machete 和依赖审计分别按 layering、rust_lint_packages 和 cargo_deps 选择。任一项失败仍执行其余已选项，取消或公共准备失败时停止。
  - `format`、`lint-clippy` 与 `test-rust` 按需恢复 `.toolchain/` 单个资产与最小宿主库（纯 Rust 不下载 Qt/LLVM/GL/ccache；无需 GL 的字体测试仅装 `linux-font-prereqs`）；
  - `native` 共享单次 launcher 构建运行 `qmllint`、`clang-tidy`、`include-cleaner`、`cppcheck`，并按标签独立运行 C++ 和 QML CTest。通过原生测试和工具链核验后才发布资产与 ci-native 缓存；
  - `test-rust` 合并原 `check` 中的 Rust 测试与 `math-backend`。仅对选中且声明独立基准目标的包运行 `cargo check --benches`，单次 `cargo nextest run` 和后续 `cargo build` 仍使用完整受影响包集合。
- 格式检查覆盖 Rust、C++ / CXX、CMake、QML 和 `.vs`。只更改 Qt 性能基准的 C++ 源码或头文件时，增量 CI 仅执行 `format`（且只恢复 LLVM）。
- `runner-tests` 的调度自测通过 Qt 基准单文件输入核对 `format=true`，并检查从 `changed-paths` action、`changes` 任务输出到 `format` 任务条件和实际执行步骤的转发。仅修改 CI 路由时也会运行这条自测。
- 缓存收敛为 5 个 Rust 第三方编译 profile（`ci-check`、`ci-lint`、`ci-bench`、`ci-release`、`nightly-coverage`，基于 `rust-deps-v2` + 单份 `cargo-downloads-v1`）与 5 个内容键 `ccache` profile（`ci-native`、`coverage`、`sanitize`、`release`、`release-perf`，基于 `ccache-v1`，不含时间戳），`.toolchain/` 拆分为 5 个独立资产（`llvm`、`cmake_ninja`、`qt`、`gtest`、`python_uv`）。`ci-bench` 仅供 Nightly 3 分片 Rust CPU 基准（仅 `shard-1` 保存），`ci-release` 由 `qt-performance` 恢复并仅由 `package.yml` 保存，`release` 仅供 `package.yml`，`release-perf` 仅供 Qt CPU/GPU 基准（`qt-performance` 保存），`caret-clang-tidy-cache` 仅由全量扫描（`nightly.yml` 或 `full_scope=true`）发布，消除跨工作流不可变键冲突。
- 原日常 CI 中的长耗时作业（`windows-desktop-link`、`sanitize-asan`、`miri`、`main-full-tests`）已统一归口 Nightly（`full-tests` 覆盖三平台完整构建与测试，`sanitize` 覆盖三平台 sanitizer 矩阵，`miri` 运行定向纯 Rust 套件）；macOS 的手写 Objective-C++ 检查也在 Nightly 执行。Rust（全局 85% 及逐 crate 基线门槛）与 native C++ 覆盖率都在 Nightly 按门槛阻断，具体范围和门槛见[测试规范](testing.md)。所有上传使用 `actions/upload-artifact@v7`。
- Linux job 仅按需安装字体或 GL/QML 运行所需的系统库。工具、Qt 和 GoogleTest 仍经 Cargo 供给到 `.toolchain/`，不装成系统包，也不写入 `target/`。

## 桌面包与独立 SDK

桌面包在仓库根通过 `cargo caret-package [新的输出目录]` 安装；Release 使用 `cargo run --locked --release -p caret-xtask -- package [新的输出目录]`。目录非空时拒绝覆盖。包包含运行时资源、Qt 部署依赖、Qt SBOM 和 Cargo 依赖许可证，不安装开发期静态库或头文件。`package.yml` 每周日（`17 19 * * 0`）执行一次 `linux-x86_64` 打包 dry-run，手动触发（`workflow_dispatch`）仍在三平台检查安装树、打包后移除开发环境变量启动；Windows 另检查 PE manifest，macOS 检查签名。

GoogleTest 与 GoogleMock 1.18.0 静态 SDK 已统一迁至上游 `Yuki-Nagori/yuki-kit` 的 `sdk-googletest-1.18.0` Release 生产与发布，本仓库不再维护独立 SDK 生产工作流与 `tools/sdk/` 打包脚本。消费端通过 [sdk-provision.cmake](../../native/cmake/sdk-provision.cmake) 与固定的 [GoogleTest 摘要清单](../../native/cmake/googletest-sha256.json) 强校验下载与解包，契约见[依赖获取](dependency-acquisition.md#googletest-生产与消费)。

## 移植时要改的名字

环境变量和打包文件名使用 `caret`。来源中的 `PANTA_*` 在 Caret 里写成 `CARET_*`，包括系统工具旁路和界面测试用的截图变量。工具缓存指向 `.toolchain/`，不用来源仓库里 `target/` 下的工具目录。选择器比较的基线仍是 `origin/main`，可用参数改成其他 ref。

## Rust 编译复用

[任务 180](../task/180-ci-sccache.md) 的 `caret-sccache` 在日常 Ubuntu `test-rust`、Nightly 三平台 `full-tests` 和 `sanitize`、打包矩阵中设置 `RUSTC_WRAPPER`。包装器仅在 caret_ffi 同次生成静态库时直调 rustc，避免合并的静态库逐出其他对象。保留第三方依赖缓存和 CMake 的 ccache。Miri、覆盖率、Clippy 和性能采样不注入此包装器。

[任务 182](../task/182-ci-sccache-reuse.md) 的快照已由[任务 184](../task/184-ci-warm-pipelines.md) 升至 v3，按系统、架构、debug/release、Rust 工具链、sccache 版本和负载隔离。单独测试 `caret-xtask` 时只读取小快照，避免取回应用静态库；其他选包共用工作区快照。精确键还包含作业、选包和输入树。未精确匹配时先找同作业同选包的快照，再找同配置同负载的最近快照。版本或归档格式不兼容时更新版本或键前缀。

作业摘要区分精确恢复（exact）、前缀回退（fallback）和无快照（cold）。实际复用看 Rust hits/misses，Cargo 已跳过的编译与不可缓存的二进制链接不计入分母。只有成功的可信主线构建可通过 Kit 保存非空快照，精确命中跳过上传。sanitizer 只读共享 debug 快照。链接、构建脚本执行和测试仍按 Cargo 与现有选择器运行。

[任务 183](../task/183-ci-rust-101.md) 的测量只由维护者手动触发。冷、暖矩阵均预取锁定的宿主依赖，不恢复 Cargo target，使用相同的离线 engine 和 xtask debug 构建。冷作业经 Kit 发布以本轮 run ID 隔离的测量快照，暖作业必须精确恢复，只报告统计。新样本必须新建手动运行，整轮重跑会沿用 run ID，冷作业拒绝使用已有快照。只重试失败的暖作业可继续使用本轮快照。比较 Cargo 墙钟和不含排队的作业耗时，后者包含工具链、下载与缓存传输。此样本不包含 Qt、完整测试和打包。
