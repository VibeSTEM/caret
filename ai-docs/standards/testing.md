# 测试目录与入口

更新日期：2026-12-27。断言风格见 [GTest](gtest.md)、[Rust](rust.md) 和 [QML](qml.md)。CI 范围见[持续集成](ci.md)。

`caret-tests` 已接入。下面是测试目录约定，不因目录树而提前建立空文件。现有 native 聚合入口为 `tests/integration/native.rs`，`cargo test --workspace --locked` 会同时执行 Rust 测试、qmllint 和 CTest；Qt 相关用例使用 Qt Test。GoogleTest 的生产与消费见[依赖获取](dependency-acquisition.md#googletest-生产与消费)。

## 测试设计

测试的主要目的是保护用户、调用方和其他模块可以观察到的行为：给定输入后得到的结果、公开状态变化、发出的信号/事件、持久化内容、文件或系统副作用，以及对无效输入的错误处理。测试名称应描述这些行为或契约。

- 优先从稳定边界验证完整行为。Rust 公共 API、C++/Qt 公共接口、QML 交互或 CLI 集成测试应像真实调用方一样操作并观察结果。
- 不把私有方法调用顺序、内部数据结构、缓存布局、实现所用算法或“调用了某个 helper”当作产品契约。重构内部实现后，行为不变的测试应继续通过。
- 单元测试可以覆盖私有域算法，但断言仍应描述该算法对外可见的语义结果、错误或副作用；只有当内部性质本身是明确的不变量（例如数据结构不变量、并发安全约束）时，才直接验证它，并在测试中说明原因。
- 需要验证副作用时，检查调用方真正依赖的结果，例如最终文件内容、信号负载、命令输出、状态转换或外部资源恢复；不要仅验证某个内部函数被调用。
- 按风险和契约选取正常、边界、失败与恢复场景，不要求每个函数、分支或参数组合都机械地配一条测试。不要为达到覆盖率数字添加没有行为意义的测试。
- 测试应独立、可重复，并清理创建的文件、全局状态和资源；不可依赖测试顺序、当前时间、机器语言或未声明的环境状态。
- 异步行为优先等待完成信号或可观察状态，不用固定睡眠猜时序；截图比较只用于无法用属性、文本、几何或事件验证的视觉契约。
- QML 用 Qt Quick Test / Qt Test 验证用户可见交互、属性变化、信号和组件装配行为；不要用测试内部 `id`、对象树细节或绑定执行次数代替组件契约。测试应能独立运行，异步断言使用 `tryCompare` / `SignalSpy` 等事件或条件等待。

Rust 官方指南区分可访问私有项的单元测试与通过公开 API 验证模块集成的集成测试；Qt 建议使用信号或条件等待异步结果，并优先检查对象属性而非脆弱的截图；GoogleTest 也将测试定义为给定输入并验证行为结果。参考：[Rust 测试指南](https://doc.rust-lang.org/book/ch11-00-testing.html)、[Rust 测试组织](https://doc.rust-lang.org/book/ch11-03-test-organization.html)、[Qt Test 最佳实践](https://doc.qt.io/qt-6/qttest-best-practices.html)、[GoogleTest Primer](https://google.github.io/googletest/primer.html)。

## 原生测试的泄漏检查

默认保留 LSan 的进程退出检查。先在同一构建上取消抑制，按直接分配栈追查对象创建、借用、释放和异步回调。应用持有的资源应在其生命周期内释放。外部库有明确清理接口时，在最后一个使用者析构后调用。例如 Linux 独立字体回滚测试先析构测试对象与 Qt 应用，再调用 `FcFini()`，之后不再访问 Fontconfig。

仅当独立测试进程的受测生命周期已经完整结束、退出阶段的系统回调可单独辨认，且该进程不承担静态析构验证时，才考虑在 ASan 构建中调用一次 `__lsan_do_leak_check()`。让持有资源的函数先返回，完成检查后保留原测试退出码。首次调用会取代默认退出检查，之后新建或才失去引用的对象都可能漏检。当前仅 [macOS 键盘布局测试](../../tests/cpp/shell/mac_key_translation_test.cpp) 使用。窗口测试和桌面进程仍检查到退出。

调整检查时点或抑制规则的验证步骤如下。

1. 在相同工具链与目标系统上对照原始栈、最小复现和完整测试。保留真实行为断言，确认失败仍能阻断 CTest。
2. 在受测路径临时注入已知大小的泄漏，确认 LSan 指向该处且进程失败。撤销注入，定向重复并运行完整 profile。负控只能证明该路径仍能检出。
3. 只为有所有权证据的外部路径保留具体函数匹配。LSan 按任意栈帧子串匹配，可能遮住同栈应用泄漏。规则旁写触发条件、持有边界与复查原因，任务号、运行编号和日志写入相应调查记录，例如 [macOS 隔离记录](../research/2026-12-23-macos-lsan-isolation.md)。系统、Qt 或 LLVM 升级后撤去相关规则复测。

## 目录

```text
tests/
├── Cargo.toml
├── integration/native.rs        # 触发 CTest 和 qmllint
├── rust/<domain>.rs             # 公共 API 黑盒测试
├── cpp/<module>/*_test.cpp
├── qml/*_test.cpp
├── support/
├── fixtures/
└── performance/
    ├── rust/cpu/
    └── qt/{cpu,gpu}/
```

- 需要私有项的单元测试留在被测模块的 `#[cfg(test)]` 子模块；较大的测试集在 `module.rs` 中声明 `#[cfg(test)] mod tests;`，内容放到同级 `module/tests.rs`。这样保持私有访问与模块归属，也使覆盖率工具将测试源码排除在生产函数门槛之外。模块文件组织遵循[仓库文件结构](repository-hygiene.md#模块文件结构)。
- 公共行为放 `tests/rust/`，由所属 crate 的 `[[test]]` 显式注册。
- `integration/native.rs` 只检查构建树、qmllint 和 CTest 的退出码，不写领域断言。
- C++ 和 QML 功能测试在 `BUILD_TESTING=ON` 时注册。源文件列表写在 CMake 里，不用宽泛的 `GLOB`。
- 性能基准按 `rust|qt` 与 `cpu|gpu` 分目录；不进入默认 CTest、默认 workspace 测试或 PR/push CI，只由 nightly 手动 suite 执行。Rust 性能范围限 CPU，支持按 `--shard <1..N>/<N>` 分为 3 个稳定分片在 nightly 并行执行并保持基准名称与 31 样本统计口径；Qt CPU 与 Qt GPU 分别位于对应目录。源码仍参加格式检查；实际注册的手动基准目标也由 nightly 编译和运行。
- Nightly 性能 artifact 应保存 suite 输出和可比较的 Criterion `new/*.json` 统计，保留期与 runner/构建环境记录明确；Criterion HTML 报告不作为必要产物，以控制体积。artifact 供趋势诊断，不作为跨机器耗时门槛。
- 夹具放 `tests/fixtures/<module>/`。日志和覆盖率放构建树或 `artifacts/`。

## 命令

工作目录为仓库根；前置为 git、rustup 和[平台宿主能力](dependency-acquisition.md#宿主前置)。首次使用会按锁定版本供给工具，需联网。完整检查与 panta 共用相同调度方式，只裁掉不属于 Caret 的领域目标。`format`、`lint` 在 CI 中带 `--check`，省略时可能修复源码。`cargo quality` 聚合只读格式、完整 lint、依赖审计和完整 workspace 测试。

```text
cargo caret-package [新的输出目录]
cargo test --locked --workspace
cargo test-plan
cargo test-scope l1
cargo test-scope l2
cargo test-scope all
cargo verify-changed
cargo format
cargo lint
cargo audit
cargo coverage
cargo coverage native
cargo sanitize
cargo ub-check
cargo hyperfine <command> [options]
cargo performance
cargo quality
```

`cargo audit` 委托给 `yuki_xtask::diagnostics::dependency_audit`（使用统一锁定的 `cargo-deny 0.22.3`）；`cargo-machete`、`cargo-nextest`、`cargo-llvm-cov` 也统一复用 `yuki_xtask::tools` 规格与 `.toolchain/tools/<tool>/<ver>-<os>-<arch>` 目录布局。

`cargo ub-check` 在单个作业中定向解释执行 `caret-app` 全部核心模块的代表性用例与内置字体目录检查（对齐 `yuki-kit` / `vibestem-kit` 的按需/定向 Miri 策略，不再维护 12 分片矩阵或权重表）。Miri 与 `sanitize` 已归口 Nightly（分别运行 `cargo ub-check` 定向套件与三平台 sanitizer 矩阵）；本地如需快速烟测或全量解释执行可分别使用 `cargo ub-check --smoke` 或 `cargo ub-check --all`。`ThemeService` 在所有构建中都使用构建期从内置 `.vs` 解析并生成的主题目录，再通过同一校验管线创建快照；Miri 与普通运行时共享这一路径。Miri 下 `FontCatalog` 不枚举宿主系统字体，只装载内置 JetBrains Mono 与 STIX Two Math；普通构建仍加载系统字体目录。其余确实必须调用 Miri 不支持的启动子进程等用例使用 `#[cfg_attr(miri, ignore = "具体原因")]` 标记并保留普通测试执行，且受 `caret-app` Miri ignore 数量只降不升防线约束。

`cargo lint` 包含 Clippy、未使用依赖、CMake 格式与 lint、Rust/CMake 分层、qmllint、clang-tidy、include-cleaner 和 cppcheck。Objective-C++ 仅在 macOS 检查。`clang-tidy` 与 `include-cleaner` 对增量改动按反向 include 依赖和生成头消费者收窄翻译单元，启用预处理与配置哈希结果缓存（`CARET_CLANG_TIDY_CACHE_DIR`，PR 只读、`main` 保存），并按 `available_parallelism()` 并发执行。`cargo sanitize --profile asan-ubsan|asan|tsan` 支持本地定向执行（无参数时保留 Nightly 完整矩阵）。`cargo test --locked -p caret-tests --test native` 是单独的 native 聚合；CI 可通过 `CARET_TEST_CTEST_LABELS` 选择 CTest 标签，空匹配会失败。`CARET_TEST_QML_LINT=false` 仅供同 job 内先跑独立 qmllint 步骤后再调 `native` 测试时跳过重复扫描，本地默认仍检查。

`l1` 是直接受影响的 Rust package，`l2` 是它们的消费者以及相关 native / QML 测试。这两个名字不是[分层](layering.md)里的层号。未知路径和公共构建边界扩大到完整范围。

本地范围验证和 PR CI 共用 Rust 测试目标调度。CI `changes` 作业运行 `cargo test-plan --ci --base <sha>`（基线不可用时回退 `--ci` 空输入）；`dependencies` 按分层开关运行纯 Rust `--no-build` 检查；`test-rust` 先对 `test_packages` 中 Cargo metadata 含 `kind = bench` 目标的包（`bench_packages`）执行 `cargo check --benches`，只有明确的空数组才跳过此步，再用单次 `cargo nextest run`（`test-scope` 输出 `test_packages`）覆盖选中的 L1/L2（选中 `caret-tests` 时包含其单测与 `document` 公共 API 集成目标，始终排除 `native` 集成目标）；`native` 与原生 lint 共用准备步骤，按标签独立运行受影响 C++/native 与 QML CTest，全量三平台 `cargo test --locked --workspace` 由 Nightly 承担。

`cargo hyperfine <command> [options]` 将参数转交给锁定版本的 hyperfine；没有被测命令时不调用。

日常改动用 `cargo verify-changed`。完整聚合用于范围无法缩小的验收和夜间任务。选择器默认比较工作树和 `origin/main` 的 merge-base。

Nightly 覆盖率是回归信号和最低门槛，不是测试目标：Rust 覆盖率纳入全部 workspace 产品与构建 crate（含 `caret-build`，仅排除 `caret-launcher`、`caret-xtask` 与 `caret-tests` 调度框架），除全局函数与行覆盖率各至少 85% 外，还对全部 9 个被测 crate 执行逐 crate 函数/行基线门槛（未登记新 crate 将阻断）；native C++ 产品源码的全局函数和行覆盖率也各至少 85%。native 门槛排除测试源码、生成/构建产物、第三方和系统源码。Qt Quick Test 执行 QML 行为测试，并可能覆盖其调用的 C++ 产品代码；QML/JavaScript 源码不计入 C++ 覆盖率。当前仓库的锁定 Qt 测试工具没有提供 QML 源码覆盖率门槛；Qt 文档所列 QML 覆盖分析依赖单独安装的 Coco 工具，因此 QML 以行为测试和静态 `qmllint` 检查为准，不伪装成 C++ 85% 覆盖率。按 LLVM 可执行源码统计定义计算；模板实例、宏展开和行/区域映射会影响报告含义，查看报告时需结合未覆盖源码判断，不能用单个数字代替质量评审。低于门槛时应补充有行为意义的测试或修复范围配置，不得通过删除功能代码、缩窄覆盖统计范围或加入无意义断言来“刷”指标。LLVM 对函数、行、区域、分支等覆盖率的定义见[Clang 源码覆盖文档](https://clang.llvm.org/docs/SourceBasedCodeCoverage.html)；Qt 的测试框架说明见[Qt Test 最佳实践](https://doc.qt.io/qt-6/qttest-best-practices.html)和[Qt Quick Test](https://doc.qt.io/qt-6/qtquicktest-index.html)。

覆盖率 artifact 保存原始汇总、产品源码报告和详细 HTML 供诊断；nightly 门禁以过滤后的 native 产品源码函数与行汇总为准。性能基准与优化前后量化记录统一归档至[性能基准目录](../benchmark/README.md)，每条记录写明输入、机器、配置和测量方式；没有数据时标成待验证。编辑器的帧时间和排版预算写在架构文档里，不设进这条 CI 门槛。

迁移测试时同时改 CMake、Cargo manifest 和文档，并清掉旧路径。同一用例不留两份。
