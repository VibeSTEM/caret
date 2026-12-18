# 持续集成

更新日期：2026-12-01。CI 配置从 panta `ee84d95` 移植，workflow、action、缓存键和环境变量中的前缀改成 `caret`。保留质量检查机制和矩阵，裁掉不适用的领域目标。

四条 workflow 与配套 action 已在本仓库；本地验证和远程运行证据分别记录在[任务 006](../task/006-infra-ci.md)及后续任务记录中。配置存在不表示远程运行已通过。

## 要移植的工作流

| 来源 | 作用 |
| --- | --- |
| `ci.yml` | pull request 和 `main` 按影响范围构建、测试、检查、条件 Miri / Linux ASan+UBSan，并在 `main` push 运行全量 nextest |
| `nightly.yml` | 错峰定时（`23 17 * * *`）跑完整 workspace 测试、全量 lint、覆盖率、3 分片并行 Rust CPU 基准和长时动态检查 |
| `package.yml` | 每周日（`17 19 * * 0`）执行 Linux dry-run 演练；手动打三平台可搬迁的桌面包，上传 artifact |
| `sdk-googletest.yml` | 手动生产 GoogleTest 静态 SDK |

几何、网格和渲染 SDK 的生产工作流不移植。

复合 action 一并移植：工具链安装、变更路径分类、Linux GL 前置、工具与依赖缓存、质量工具缓存。Rust 组件仍从 `rust-toolchain.toml` 读取 channel。

## CI 的形状

- 纯文档变更不创建运行。`crates/`、`tests/`、`native/`、`qml/`、`resources/` 里的 Markdown 夹具仍要触发。
- 默认 `contents` 权限只读；只有显式启用 SDK 发布的独立 job 使用 `contents: write`。同一 ref 的 CI 运行可以取消；夜间和打包任务不取消已开始的运行。PR 只恢复缓存，可信 `main` 事件才保存（含 Cargo/Rust 依赖缓存、`ccache` 与 clang-tidy 结果缓存）。
- 检查按路径分成依赖审计、Rust lint、合并后的 native/QML/分层 lint（`lint-native`）、格式、受影响测试、条件 Miri 与条件 Linux ASan+UBSan。未知路径扩大到完整范围。缺失或无法读取 diff 时，CI 选择器发布空路径数组，由 `full_scope` 给增量格式与 lint 入口传递全量检查意图。
- 日常 push/PR 在 Ubuntu 运行受影响测试、格式、lint、Miri 烟测和条件 Linux ASan+UBSan。`main` push 在 Ubuntu 额外运行全量 `cargo nextest run --workspace`。`check` job 先按影响范围执行 `cargo check --benches`，再以单次 `cargo nextest run` 覆盖选中的 L1/L2（包含命中时的 `caret-tests` 单测与 `document` 目标，始终排除 `native` 集成目标，留给 CTest），再按需编译 Rust 产物。native lint（clang-tidy、include-cleaner、cppcheck、qmllint 与分层检查）合并在同一 `lint-native` job 共享一次 launcher 构建，各子项通过 `!cancelled()` 独立报错（其中 C++ 与 QML 检查前置依赖 `prepare` 成功），clang-tidy / include-cleaner 按反向 include 依赖与生成头范围收窄扫描并使用结果缓存。macOS 的手写 Objective-C++ 检查放在 nightly。
- 格式检查覆盖 Rust、C++ / CXX、CMake、QML 和 `.pa`。只更改 Qt 性能基准的 C++ 源码或头文件时，增量 CI 执行格式检查，性能基准继续由 Nightly 运行。
- `caret-tests` 的调度自测通过 Qt 基准单文件输入核对 `format=true`，并检查从 `changed-paths` action、`changes` 任务输出到 `format` 任务条件和实际执行步骤的转发。仅修改 CI 路由时也会运行这条自测。
- 夜间任务（错峰 cron `23 17 * * *`）在 macOS、Ubuntu 和 Windows 上运行 `cargo test --locked --workspace`，TSan 等完整 sanitizer 矩阵仍在夜间运行。Rust（全局 85% 及逐 crate 基线门槛，已纳入 `caret-build`）和 native C++ 覆盖率都在夜间按门槛阻断，具体范围和门槛见[测试规范](testing.md)。Rust CPU 性能基准分为 3 个分片并行执行并收集 `new/*.json` artifact，不设失败阈值。
- `windows-desktop-link` 在 Windows 2022 运行 `cargo build --locked --package caret-launcher`（单次约 6–9 分钟 Windows runner 时间），验证 Windows SDK、Qt 与 Rust FFI 能链接成 `caret.exe`。为控制日常 PR 成本，PR 仅在 `changes.outputs.native == 'true'`（涉及 native / CMake / QML / FFI / launcher 或全量回退路径）时触发，`main` push 在代码变更时始终运行。由于 `caret_ffi` 的 CMake INTERFACE 链接属性统一向桌面程序与 `caret_shell_load_test.exe` 传播 `ws2_32`、`userenv`、`ntdll` 与 `synchronization`，日常检查不再重复构建测试可执行文件；Windows 和 macOS 的完整测试构建与执行继续由 Nightly 负责。手动桌面打包和 SDK 生产发布仍是三平台矩阵。
- Miri 烟测作业在 CI 摘要中显示 `main` 最新 Nightly 的状态和运行链接。最新运行失败、取消、尚未完成或无法查询时，作业发出 warning。完整检查以 Nightly 中定向 Miri 作业的结论为准。
- Linux job 安装 QML 运行所需的系统库。工具、Qt 和 GoogleTest 仍经 Cargo 供给到 `.toolchain/`，不装成系统包，也不写入 `target/`。

## 桌面包与独立 SDK

桌面包在仓库根通过 `cargo caret-package [新的输出目录]` 安装；Release 使用 `cargo run --locked --release -p caret-tests -- package [新的输出目录]`。目录非空时拒绝覆盖。包包含运行时资源、Qt 部署依赖、Qt SBOM 和 Cargo 依赖许可证，不安装开发期静态库或头文件。`package.yml` 每周日（`17 19 * * 0`）执行一次 `linux-x86_64` 打包 dry-run，手动触发（`workflow_dispatch`）仍在三平台检查安装树、打包后移除开发环境变量启动；Windows 另检查 PE manifest，macOS 检查签名。

GoogleTest 的独立生产方式参考 [sdk-packaging](https://github.com/Jack-Lab-at-EIT/sdk-packaging) `a43519510326d26e3118b5d3f888285d4c38c955`。Caret 使用自己的源码、三平台构建、自检和归档管线，资产发布在当前仓库，不下载其他组织的 SDK。源码 commit、C++20、LLVM 和 CRT 元数据及许可说明见[SDK 发布说明](../../tools/sdk/releases/googletest-1.18.0.md)。普通应用构建不从源码生产 SDK。

`sdk-googletest.yml` 默认只上传归档及 SHA256 artifact；手动设置 `publish=true` 才发布当前仓库的 `sdk-googletest-1.18.0`。新 Release 先以 draft 上传完整三平台产物，再公开；已经发布的摘要不可覆盖。生产与发布的脚本存在不表示本次已执行远程发布。消费端仍须先固定经过核验的摘要，不能自动信任下载源旁的校验文件。

## 移植时要改的名字

环境变量和打包文件名使用 `caret`。来源中的 `PANTA_*` 在 Caret 里写成 `CARET_*`，包括系统工具旁路和界面测试用的截图变量。工具缓存指向 `.toolchain/`，不用来源仓库里 `target/` 下的工具目录。选择器比较的基线仍是 `origin/main`，可用参数改成其他 ref。
