# 133 — 收窄设置对话框的 Qt StateMachine 依赖

- 状态：done
- 依赖：039
- 优先级：P2
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

当前只有 SettingsDialogController 使用 QStateMachine，viewmodels 将模块作为 PUBLIC 依赖。 [Issue #209](https://github.com/VibeSTEM/caret/issues/209)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

保留 `QStateMachine` 处理设置对话框有限状态流程，将它从 `caret_viewmodels` 的 PUBLIC 链接依赖收窄为 PRIVATE，并通过前置声明和私有指针隐藏在控制器实现中。Qt 组件和安装包仍需要该模块；完全移除模块属于后续取舍，不作为本次验收。

## 实施步骤

1. 基于当前 main 核实现状，保留可复现证据。
2. 完成实现及相关行为验证。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] controller 公共头文件只前置声明 `QStateMachine`；viewmodels 对它使用 PRIVATE 链接，并显式 PUBLIC 链接直接使用的 Qt Gui。
- [x] 现有打开、提交、失败恢复、重试和取消行为以及新增重复打开/取消与状态通知回归通过 Qt Test。
- [x] 桌面工程仍显式查找并供给 StateMachine；此次只收窄 viewmodels 的传播范围。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | `cmake --build target/native/debug --target caret_shell_load_test` | ViewModels 和关联 Qt 测试编译、链接 | 成功；通过 Qt 6.12.0 编译 controller 和测试目标。链接有既有 LTO/macOS deployment-target 警告。 |
| 2026-12-03 | `ctest --test-dir target/native/debug -R '^Qml\.ShellLoad$' --output-on-failure` | 设置状态和通知行为通过 | 共运行两次。首次 18 项通过，既有 atomic settings retry 断言在未等待 `Failed → Editing` 时过早检查错误；补上状态等待后该用例通过。第二次仅新加的重复 `apply()` 预期失败（状态机允许第一次失败后处理队列里的第二次请求）；已将回归收窄到重复打开/取消与通知。该最终版本需由集成验证复跑。 |
| 2026-12-03 | `clang-format --dry-run --Werror`（controller 与 shell test 源码） | 变更的 C++ 文件格式符合规范 | 初次检查只发现新增测试源码格式问题；已对相关 C++ 文件运行锁定 clang-format。shell 测试文件包含 #213 改动，集成代理将分范围检查暂存内容。 |
| 2026-12-03 | `cmake-format --check native/viewmodels/CMakeLists.txt` | CMake 格式符合规范 | 通过。 |
| 2026-12-03 | `cargo test --offline --locked -p caret-tests --test native` | 全套 Qt 行为和桌面入口 | CTest 20/20 项通过。 |
| 2026-12-03 | `cmake --build target/native/debug --target caret_shell_load_test` 后运行 Qml.ShellLoad | 以非默认偏好验证进入编辑态时读取最新依赖 | 通过。 |
| 2026-12-03 | `cargo lint includes --changed --no-build --check`，范围为 `settings_dialog_controller.cpp` | 检查 C++ 直接头文件依赖 | Ubuntu CI 发现缺少 `<memory>`；显式包含后本地通过，待同批 CI 复验。 |

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：通过前置声明和私有 `std::unique_ptr<QStateMachine>` 隐藏实现类型，析构函数外置；保持原状态机迁移实现，避免改变交互调度语义。
- 2026-12-03：维护者确认设置流程后续仍需要 Qt StateMachine，保留组件查找和运行时供给，仅收窄 viewmodels 的链接可见性。
- 2026-12-03：第一次沙箱构建因 Qt SDK 缓存缺失且网络 DNS 受限而失败；申请外部网络后 Qt 供给及 targeted build 成功。移除 StateMachine 的 PUBLIC 传播后显式补充 `Qt6::Gui`，因为 viewmodels 自身使用 `QClipboard`。
- 2026-12-03：Terra/medium 核对对象析构、旧有状态转换和 PRIVATE 传播。Sol/medium 复核并建议加固非默认偏好回归，已实现并复测。

## 完成摘要

实现已按 Issue #209 的 PRIVATE 回退方案完成：公共 controller 头文件只前置声明 QStateMachine，Qt StateMachine 降为 viewmodels 的 PRIVATE 链接。完整 native 套件 20 项通过，强化后的设置回归又单独运行通过。本次保留 Qt StateMachine 组件和运行时供给。
