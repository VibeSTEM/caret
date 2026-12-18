# 156：深度优化 Rust 与原生测试并规范 GoogleTest / GoogleMock / QtTest

- 状态：done
- 分类：CI/测试
- 优先级：P1
- 依赖：155
- 规模：M

## 背景与目标

参考 `panta` 的原生测试可读性改造（Task 289）与测试耗时优化（Task 287），在不引入 `panta` 内部 Forgejo CI 整合的前提下（CI 继续遵循 `yuki-kit` 的 GitHub Actions 模式），深度优化 Caret 的 C++/QML 与 Rust 测试体系：

1. **规范使用 GoogleTest、GoogleMock 与 QtTest**：
   - 更新 [原生测试设计规范](../standards/gtest.md) 与 [依赖获取规范](../standards/dependency-acquisition.md)。
   - 将 `native/cmake/sdk-provision.cmake` 与 `native/cmake/googletest-sha256.json` 切换至 `Yuki-Nagori/yuki-kit` 发布的 `sdk-googletest-1.18.0` 预编译静态包，验证 `yuki-sdk.json`、许可证文件及全部四个 CMake target（`GTest::gtest`、`GTest::gtest_main`、`GTest::gmock`、`GTest::gmock_main`）。
   - 更新 `native/cmake/sdk-config-check/CMakeLists.txt`、`native/cmake/tests/sdk/consumer/CMakeLists.txt` 与 `native/cmake/tests/check-sdk-provision.cmake`，确保缺失 `gmock` 目标、平台不匹配或配置失败时均拒绝并保留原 SDK。
   - 在 `caret_shell_load_test` 链接 `GTest::gmock`（遵循 QtTest 单一报告框架原则，纯匹配器通过 `testing::ExplainMatchResult` + `QVERIFY2` 输出诊断），并以 `QTest::newRow` 数据行与 GoogleMock `UnorderedElementsAre` 匹配器重构 `tests/cpp/i18n/qm_load_test.cpp` 与 `tests/cpp/shell/shell_theme_catalog_test.{hpp,cpp}`。
2. **并行化 CTest 原生测试瓶颈**：
   - `Qml.ShellLoad` 原将 `tests/cpp/shell/main.cpp` 中 12 个测试类串行执行于单个 CTest 进程（本地 macOS 约 19.1s）。扩展 `caret_add_qml_test` 支持多参数透传，利用 `--caret-test-class <0..11>` 拆分为 12 个按类并行的 CTest 项，保留 `"qml;qt-qml-runtime"` 标签（确保 `crates/caret-xtask/src/sanitize.rs` 排除规则和 `test-scope` 标签过滤完全兼容），并将 60s 非 sanitizer 超时余量迁移至 `Qml.DocumentInteraction`。
3. **深度优化 Rust 侧测试**：
   - 在 `crates/caret-xtask/src/test_scope.rs` 为当前仓库 `#[cfg(test)]` 单测复用 `OnceLock<Packages>` 缓存的不可变工作区包清单（保留临时目录、错误注入与生产路径的真实 `cargo metadata` 调用）。
   - 在 `crates/caret-layout/src/tests.rs`、`crates/caret-engine/src/layout/produce.rs`（及各测试模块）与 `crates/caret-app/src/document_view.rs` 的测试路径通过 `OnceLock` 复用不可变初始系统字体目录（每次测试克隆获得独立 `FontContext`、`SourceCache` 与 `cached_default_fallbacks`；不改变生产 `FontCatalog::system()` / `refresh()` 与 Miri 路径，保留 `font_catalog_generations_are_unique_across_instances` 直接调用 `FontCatalog::system()`）。
   - 核查全仓库 `#[ignore]` 与 Miri ignore 状态，不削弱任何断言或覆盖范围。

## 验收标准

1. `ai-docs/standards/gtest.md` 明确区分 GoogleTest / GoogleMock / QtTest 边界、单一报告框架原则、匹配器选择与 `QSignalSpy` + `QTRY_*` 异步等待规范。
2. `native/cmake/sdk-provision.cmake` 成功消费 `Yuki-Nagori/yuki-kit` 的 `sdk-googletest-1.18.0` 并导出全部 4 个 target，`Build.SdkProvision` 全部用例通过。
3. C++/QML 测试经并行拆分与 GoogleMock / `QTest::newRow` 重构后，`cargo test --locked -p caret-tests --test native` 全部通过且墙钟耗时显著下降。
4. Rust 测试优化后，`caret-app`、`caret-engine`、`caret-layout`、`caret-xtask` 单线程与默认并行耗时均显著下降，测试总数与断言覆盖不减少。
5. `cargo format --changed --check`、`cargo lint --changed --check`、`cargo test --workspace --locked` 与 `cargo test --locked -p caret-tests --test native` 全部通过，并完成分领域只读审查与最终独立审查。

## 优化前后性能对比（Apple Silicon macOS，warm build，3 轮中位数）

| 测试目标 | 优化前 | 优化后（3 轮中位数） | 变化 | 用例数 |
| --- | --- | --- | --- | --- |
| `caret-app --lib`（单线程） | 14.71s | 1.25s（纯测试 1.13s） | **-91.5%**（11.8x） | 429 passed, 1 ignored |
| `caret-engine --lib`（单线程） | 7.84s | 1.51s（纯测试 1.28s） | **-80.7%**（5.2x） | 1025 passed |
| `caret-layout --lib`（单线程） | 7.74s | 0.89s（纯测试 0.77s） | **-88.5%**（8.7x） | 183 passed |
| `caret-xtask --bins`（单线程） | 2.04s | 0.18s（纯测试 0.12s） | **-91.2%**（11.3x） | 82 passed |
| `caret-app --lib`（并行） | — | 0.54s（纯测试 0.44s） | — | 429 passed, 1 ignored |
| `caret-engine --lib`（并行） | — | 0.74s（纯测试 0.65s） | — | 1025 passed |
| `caret-layout --lib`（并行） | — | 0.67s（纯测试 0.57s） | — | 183 passed |
| `caret-xtask --bins`（并行） | 0.54s | 0.14s（纯测试 0.07s） | **-74.1%**（3.9x） | 82 passed |
| `caret-tests --test native`（CTest 并行） | 19.11s（20/20） | 8.84s–9.22s（31/31） | **-51.8% ~ -53.7%** | 31/31 passed |

### `#[ignore]` 审计

- `crates/caret-app/src/document_view/open_layout.rs:600`：`#[ignore = "连贯输入的实机性能采样"]`（手工实机采样用例，合理保留）
- `crates/caret-app/src/document_recovery/tests.rs:484`：`#[cfg_attr(miri, ignore = "Miri 不支持启动该用例所需的子进程")]`（正常测试仍执行，合理保留）

## 验证与独立评审记录

- `cargo format --changed --check`：通过（Rust / C++ / CMake 全部变更文件）。
- `cargo lint --changed --check`：通过（Clippy、Rust/CMake 分层、cmake-lint、LLVM clang-tidy 3/3、include-cleaner 3/3、cppcheck）。
- `cargo test --workspace --locked --exclude caret-tests && cargo test --locked -p caret-tests --bins --test document`：全部通过。
- `cargo test --locked -p caret-tests --test native -- --nocapture`：31/31 通过（含 `Build.SdkProvision`、`I18n.CompiledQmLoads`、`Qml.ThemeCatalog` 及拆分后的 12 个 `Qml.*` 并行测试类）。
- **分领域只读审查**（`Domain Test Reviewer`）：无阻塞项；按非阻塞建议同步更新了 `native/cmake/build-policy.cmake` 与 `crates/caret-xtask/src/sanitize.rs` 注释。
- **最终独立评审**（`Final Independent Reviewer`）：无阻塞项；确认文档、SDK 契约、CTest 并行拆分、测试隔离与断言完整性均符合规范；Caret 旧自建 SDK 生产脚手架（`.github/workflows/sdk-googletest.yml`、`crates/caret-xtask/src/sdk.rs`）留作后续独立清理任务。
