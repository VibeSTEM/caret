# 原生测试设计（GoogleTest、GoogleMock 与 QtTest）

更新日期：2026-12-18。状态：项目规范；版本固定见[技术基线](baseline.md)，获取方式见[依赖获取](dependency-acquisition.md#googletest-生产与消费)。目录归属与根入口见[测试规范](testing.md)，Rust 侧测试遵循 [Rust](rust.md)。

适用于 `tests/cpp/` 与 QML 集成测试下自有代码的单元与行为测试。CMake 注册位于被测模块的 `native/**/CMakeLists.txt` 或 `qml/CMakeLists.txt`。

## 框架选择

先写出触发条件、外部可观察的结果和失败后必须保持的状态。把检查放在能观察完整契约的最小边界。领域规则留给 Rust，纯数据转换无需启动窗口或进程。每个测试程序只用一个框架汇报成败。

| 被测行为 | 入口与链接 | 断言与替身 |
| --- | --- | --- |
| C++ 数值、容器、文件解析、异常 | 无自有 main 时用 `GTest::gtest_main`，使用匹配器时用 `GTest::gmock_main` | 简单值直接比较，复合条件用 `EXPECT_THAT`。GoogleMock 随 `yuki-kit` GoogleTest SDK 一并提供，使用匹配器无需创建 mock。 |
| 适配器 / Bridge 需要 Qt 事件循环和依赖交互 | 自有 main 初始化 Qt，链接 `GTest::gmock`，调用 `InitGoogleMock` 与 `RUN_ALL_TESTS()` | 用 `MOCK_METHOD` 描述外部调用。在混用 Qt 等待断言的目标启用 `QTEST_THROW_ON_FAIL`，确保提前返回不能误报通过。 |
| QObject、QML、信号、数据行与界面生命周期 | QtTest 的 main 或 `QTest::qExec`，链接 `Qt6::Test` | 用 `QCOMPARE`、`QVERIFY`、`QTRY_*` 与 `QTest::newRow`。可额外链接 `GTest::gmock` 使用纯匹配器，通过 `testing::ExplainMatchResult` 把布尔结果与诊断交给 `QVERIFY2`。此入口禁止单独依赖 `EXPECT_CALL` 或 GTest 断言报告失败。 |

## 从行为设计用例

1. **准备独立的输入。** 每个用例只执行一次主要动作。重复输入配相同断言时，用具名参数或 [QtTest 数据行](https://doc.qt.io/qt-6/qtest.html#newRow)（`QTest::addColumn` + `QTest::newRow` + `QFETCH`），让失败报告直接定位数据行名称。
2. **按契约选匹配器。** 顺序有意义时用 `ElementsAre`，无序全集用 `UnorderedElementsAre`，允许额外项时才用 `Contains`。空集合也满足 `Each`，需要非空时先检查数量。异常同时检查类型和稳定的消息片段。见 [GoogleTest 匹配器表](https://google.github.io/googletest/reference/matchers.html)。
3. **按失败影响组织断言。** 取首项、解引用、使用解析结果前先断言前置条件。辅助函数里的致命断言只返回该函数，调用方依赖结果时用 `ASSERT_NO_FATAL_FAILURE` 或返回可检查的结果。循环保留时用 `SCOPED_TRACE`（GTest）或 `QVERIFY2`（QtTest）标出输入。失败输出应能定位哪条输入、哪个字段、实际值和期望值。
4. **只约束可观察的交互。** [GoogleMock](https://google.github.io/googletest/gmock_cook_book.html) 的 `ON_CALL` 提供默认行为，`EXPECT_CALL` 约束必须发生或禁止发生的调用。仅在次数或先后本身影响结果时使用 `Times` 或 `InSequence`。工作线程退出后再销毁替身。
5. **保留有实际行为的夹具。** 文件格式、窗口生命周期和 QML 属性绑定需要真实读写或事件传递。保留临时目录、同步门和有状态的轻量实现。可用框架表达的计数器、错误开关、逐项布尔判断优先替换；避免在替身中重写产品算法。

## Qt 信号与异步失败

先建立 [QSignalSpy](https://doc.qt.io/qt-6/qsignalspy.html) 并检查 `spy.isValid()`，再触发动作。用 `QTRY_COMPARE` / `QTRY_VERIFY_WITH_TIMEOUT` 等待可观察的完成状态，再核对次数和完整参数列表。等待表达式会被反复求值，不在里面触发动作。验证没有信号时先等相关操作确已完成。固定休眠无法证明事件已处理。

在 QtTest 入口中使用 GoogleMock 匹配器时，由 QtTest 拥有退出码，匹配器只提供布尔结果与精准失败诊断：

```cpp
testing::StringMatchResultListener listener;
QVERIFY2(testing::ExplainMatchResult(testing::Each(testing::Gt(0)), values, &listener),
         listener.str().c_str());
```

## 项目规则

- GoogleTest 用例使用框架断言（`EXPECT_*` / `ASSERT_*` / `EXPECT_THAT`），不手写 `if` + 返回码断言；需要补充语义时用 `<<` 追加说明。
- 套件名是被测类型或模块，用例名是行为短语，都用 PascalCase；用例之间不得依赖执行顺序或全局可变状态。
- 浮点比较写明容差与单位（`EXPECT_FLOAT_EQ` / `EXPECT_DOUBLE_EQ` / `ASSERT_NEAR`）。字符串用 `EXPECT_STREQ` 或 `EXPECT_EQ`。
- 参数化测试（`TEST_P`）和 QtTest 数据行只用于真正的输入矩阵。death test（`EXPECT_DEATH`）只用于确定会 abort 的路径。
- mock 只隔离模块边界外的依赖，并在对应 task 中写明边界。
- 源文件放在 `tests/cpp/<module>/`。可执行文件名为 `<被测目标>_test`，产物留在构建树，不安装。
- `BUILD_TESTING=ON` 时，GoogleTest 目标用 `gtest_discover_tests` 注册，QtTest 多测试类目标按测试类并行注册 CTest 项并保留准确标签。关闭测试时不下载 SDK，安装树里也没有测试二进制。
- 告警选项只作用于自有 target，不放宽来迁就 GoogleTest，也不把 GoogleTest 的编译选项回灌到产品代码。

编辑器如果按真实编译数据库检查，`EXPECT_*` 展开后的断言结果依赖上下文布尔转换。误报时先生成 `compile_commands.json`，再重载编辑器。
