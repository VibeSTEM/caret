# 依赖获取与主平台环境

更新日期：2026-11-30。版本选择见[技术基线](baseline.md)。供给程序在 `caret-build`：固定 URL 与 SHA256、安装到仓库根的 `.toolchain/`、缺包即失败。不把工具装进 `target/`。

## 目录

`.toolchain/` 只放下载和解包后的依赖。Cargo 编译产物、native 构建树和 `OUT_DIR` 仍在 `target/`。`cargo clean` 不清 `.toolchain/`。要重装工具时单独删除对应子目录。

默认根是仓库根下的 `.toolchain/`。`CARET_TOOLCHAIN_ROOT` 可以把它指到别处；普通相对路径始终以仓库根解析，Windows 的带盘符相对路径和仅带根前缀的路径会拒绝，避免随子进程工作目录改变含义。未设置时不回退到 `target/`。

```text
.toolchain/
├── tools/<name>/<id>/                 # CMake、Ninja、LLVM、uv、hyperfine、Python
├── qt/staging/                        # Qt 与 Linux ICU，各 profile 共用
├── sdk/<name>/<version>/<triple>/     # GoogleTest 等静态 SDK
├── archives/                          # 下载校验时的临时压缩包，发布成功后删除
└── locks/                             # 安装锁
```

`<id>` 包含版本、平台、架构和摘要，避免不同资产共用一个目录。整个 `.toolchain/` 不提交。

成功发布后删除归档，避免和已解包的工具长期各存一份。安装树损坏时删掉对应的 `tools/<name>/<id>/` 再下载。不靠常驻压缩包离线重装。

## 托管原则

- 普通构建不编译这些第三方的源码，也不把它们写进源码树或 `target/`。
- 资产必须匹配平台、架构和 ABI。个人机器上的同名编译器或 Qt 不构成基线。
- 只有显式设置 `CARET_USE_SYSTEM_TOOLS=1` 时，才读取 `CMAKE`、`CC`、`CXX` 或 `PATH` 里的本机工具。这条旁路只选择工具，不表示该平台的 Qt 已验收。
- rustup 按 `rust-toolchain.toml` 管理 Rust 编译器，不复制进 `.toolchain/`。crates.io 的源码缓存仍用 Cargo 自己的 registry。

## 宿主前置

| 平台 | 开发者安装的能力 |
| --- | --- |
| 全部 | git、rustup。Rust 版本由根 `rust-toolchain.toml` 固定。首次供给需要网络，校验过的缓存可以离线构建 |
| macOS | Apple 命令行工具、SDK 和系统运行库。托管 LLVM 使用这份 SDK 作为 sysroot |
| Linux | glibc、链接用的 C 编译器、OpenGL 开发文件，以及 QML 所需的 EGL、xkbcommon 和软件渲染驱动 |
| Windows | MSVC Build Tools、Windows SDK 和 CRT。项目编译器是托管 clang-cl |

## 固定清单

精确 URL 和摘要放在供给代码里，本页不复制第二份。移植时一并带走来源仓库里的这些入口：

| 依赖 | 来源中的入口 | Caret 中的消费方式 |
| --- | --- | --- |
| CMake / Ninja / LLVM / uv / hyperfine | 构建 crate 的资产表 | 官方预编译包。格式化和 clang-tidy 使用其中的 LLVM |
| Qt | native 的 Qt 供给脚本；`caret-build::ensure_qt` 调用它 | 官方模块包，安装到 `.toolchain/qt`。启用界面桥时再查找 StateMachine |
| Linux ICU | 同一 Qt 供给 | 与 Qt Linux 工具 ABI 匹配，不替换成系统 ICU |
| GoogleTest | SDK 清单 | `find_package(GTest CONFIG)`，仅测试构建 |

Qt 放在 `.toolchain/qt/staging`（或 `$CARET_TOOLCHAIN_ROOT/qt/staging`），跨 profile 共享。kit 中所有主模块、附加模块和平台运行库摘要共同生成缓存指纹；升级或回退时会清空 staging 与解包标记，再重新强校验和解包，避免混用版本文件。若回退到尚未使用该指纹机制的旧版供给脚本，先删除对应生成目录 `.toolchain/qt`（或 `$CARET_TOOLCHAIN_ROOT/qt`），再运行旧脚本。官方源失败时可以尝试来源仓库已有的镜像策略；每个来源都做强校验。SDK 放在 `.toolchain/sdk/<name>/<version>/<triple>/`，用限制搜索路径的 `find_package` 消费。

## GoogleTest 生产与消费

GoogleTest 与 GoogleMock 1.18.0 静态 SDK 由 [yuki-kit](https://github.com/Yuki-Nagori/yuki-kit) 的 `sdk-googletest-1.18.0` Release 统一生产和发布，提供 `GTest::gtest`、`GTest::gtest_main`、`GTest::gmock` 与 `GTest::gmock_main` 四个目标。三平台已发布资产经下载复算后固定在 [GoogleTest 摘要清单](../../native/cmake/googletest-sha256.json)，供给不在运行时下载校验文件充当信任来源。升级时逐一核验并更新清单，不使用本机临时归档的摘要。

`native/cmake/sdk-provision.cmake` 只有在真实测试消费者调用 `caret_require_googletest()` 且 `BUILD_TESTING=ON` 时才供给 SDK。`include` 本身不下载。消费端按[原生测试设计规范](gtest.md)链接 `GTest::gtest` / `GTest::gtest_main` / `GTest::gmock` / `GTest::gmock_main`，QtTest 目标亦可链接 `GTest::gmock` 使用纯匹配器。

本地可显式设置 `CARET_GTEST_ROOT` 指向已生产的 SDK 安装树。默认归档消费使用清单内的平台摘要，URL 指向 `Yuki-Nagori/yuki-kit` 的 `sdk-googletest-1.18.0`。用 `CARET_GTEST_URL` 指定其他 HTTPS 或本地 `file:` 归档时，必须同时提供固定的 `CARET_GTEST_SHA256`；不隐式沿用另一来源的校验文件。这些值经 launcher 传给 CMake，下载校验后安装至 `.toolchain/sdk/googletest/1.18.0/<sdk-triple>/`，校核 `yuki-sdk.json` 与四个目标，限定 CONFIG 搜索，不回退系统 GTest。SDK triple 为 `macos-arm64`、`linux-x86_64`、`windows-x86_64`，由 Cargo 目标映射；版本、平台和 ABI 不符时拒绝。

## 下载预算

工具下载由父进程限制含重试在内的总时间，解包和 Windows 安装另有上限。超时不发布完成标记。不能只用单次传输的超时代替总预算，因为重试会重置那次计时。

## 缓存

CI 统一将 `CARGO_HOME` / `RUSTUP_HOME` 指向工作区 `.toolchain/{cargo,rustup}` 并复用上游 `Yuki-Nagori/yuki-kit` 的共享缓存 Actions，分开缓存以下内容：

- Cargo 下载与 Rust 第三方依赖编译产物：通过 `rust-deps-cache`（`rust-deps-v2` + 单份 `cargo-downloads-v1`）仅缓存工作空间外部依赖，收敛为 `ci-check`、`ci-lint`、`ci-bench`、`ci-release`、`nightly-coverage` 五个 profile（`ci-bench` 与 `ci-release` 分离避免基准与打包依赖集互锁），PR 支持前缀回退恢复、`main` 保存保持精确键并自动补齐 `target/CACHEDIR.TAG`。
- `.toolchain/` 托管资产：通过 `.github/actions/caret-asset-cache`（封装 `path-cache`）按 `llvm`、`cmake_ninja`、`qt`、`gtest`、`python_uv` 五个独立资产按需恢复与保存；`cargo-deny`（`0.22.3`）、`cargo-machete`、`cargo-nextest`、`cargo-llvm-cov` 统一复用 `yuki_xtask::tools` 与 `caret-cargo-tool`，以 Linux 发行版、版本、架构和工具版本为成品键，先准备工具再启用工作区 sccache（注意：这 4 个由 `yuki_xtask::tools` 管理的 Cargo 质量工具始终位于仓库根 `<repo>/.toolchain/tools/`，不随 `CARET_TOOLCHAIN_ROOT` 重定向）。
- `ccache` 编译器缓存与 `clang-tidy` 结果缓存：通过 `compiler-cache`（`ccache-v1` 内容键，收敛为 `ci-native`、`coverage`、`sanitize`、`release`、`release-perf` 五个 profile，区分打包与 Qt 性能基准编译选项）注入 `CMAKE_*_COMPILER_LAUNCHER=ccache`（不改变 `compile_commands.json` 内托管 LLVM 编译器身份校验）；CI 中的 `clang-tidy` 缓存经内容键 `path-cache` 存放在 runner 临时目录并通过 `CARET_CLANG_TIDY_CACHE_DIR` 传递（仅全量扫描发布），避免在 Cargo 运行前预创建 `target/` 破坏 `CACHEDIR.TAG`。

上述 Rust 编译缓存、`ccache`、资产缓存与分析缓存在 PR 中只恢复不保存，仅可信 `main` 事件保存且精确命中跳过上传；`.toolchain/` 命中缓存后仍核对目录里的版本和摘要。

### CI 专用 sccache

[三平台 Rust 编译缓存](ci.md#rust-编译复用)使用 [Mozilla sccache v0.23.0](https://github.com/mozilla/sccache/releases/tag/v0.23.0) 的 Linux x86_64 musl、Windows x86_64 MSVC 和 macOS arm64 归档。版本和三个 SHA-256 固定在 [caret-sccache](../../.github/actions/caret-sccache/action.yml)。升级时同步核对三份摘要和归档路径。Kit path-cache 在 runner 临时目录恢复压缩包及本地对象缓存（仅选中 caret-xtask 时上限 32 MiB，其余 256 MiB，安装包另计）。缺包时下载，每次解压前校验，下载重试耗尽或摘要不符时停止。此工具仅供指定 CI 作业使用，本地开发无需安装。
