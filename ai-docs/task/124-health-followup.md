# 124 — 主题切换验证、格式路由与保存完成

- 状态：done
- 依赖：115
- 优先级：P1
- 创建 / 更新：2026-12-01 / 2026-12-01

## 目标与范围

处理 `ea14240c` 的健康看板发现。验证设置提交后已打开的 QML 界面更新背景色，修复仅更改 Qt 性能基准时的增量格式检查，并归并手动保存与确认替换外部版本共用的完成逻辑。

保存请求和快照写入沿用各自的语义。共用完成逻辑需要保留错误和信号的顺序、旧会话检查、保存点推进及手动保存的 AutoSave 偏好流程。

## 必读

- [运行时](../architecture/core/runtime.md)
- [持续集成](../standards/ci.md)
- [QML 验证](../standards/qml.md#验证)
- [验证与评审](../standards/validation-and-review.md)

## 验收标准

- [x] 在同一个 QML 对象上验证取消主题设置保留背景色，以及提交深色主题后背景色更新。
- [x] 只更改 Qt 基准源码或头文件时触发增量格式检查，仍跳过常规构建、静态检查和测试。纯文档、混合变更和经空输入触发的全量回退路由保持预期。
- [x] 手动保存和确认替换共用完成逻辑，原有保存、冲突、写入失败和旧会话回报行为通过定向用例和调用链检查。
- [x] 完成分领域检查、独立终审和修复后健康看板复查。

## 验证与评审

- 基线 `ea14240c` 在 macOS arm64 通过全量 workspace 测试，Rust 单测 2,142 项通过、1 项忽略，Rust 集成测试 99 项通过，CTest 20 项通过。
- 基线选择器仅输入 `tests/performance/qt/cpu/software_canvas_benchmark.cpp` 时输出 `code=false`，CI 的格式任务因此跳过。
- macOS arm64 下新增主题断言通过。暂时将 `Theme.colorPanel` 改为只读取初始快照后，同一个对象在深色提交后仍为 `#ffffff`，新断言按预期失败。恢复正常绑定后，同一用例以及五个定向保存、冲突、队列和关窗用例均通过。
- 选择器回归在修复前失败，修复后通过。Rust 调度单测 65 项通过。通过 `test-plan --ci` 验证 Qt 基准源文件、共享头文件、纯文档、Qt 与 Rust 混合变更及全量回退，另运行了仅含 Qt 基准路径的增量格式检查。
- Terra 分别检查了 CI 范围与输出、Qt 主题绑定和异步保存状态。保存检查核对了 Rust 保存点、旧会话通知、信号顺序与手动保存的 AutoSave 偏好分支。
- macOS arm64 上，`cargo test --workspace --locked --offline` 通过 2,142 项 Rust 单测、99 项 Rust 集成测试及 Native 聚合入口，1 项 Rust 测试忽略，CTest 20 项通过。`cargo format --check`、workspace Clippy、`cargo lint --changed --check`、分层检查和 `actionlint` 通过。
- 双覆盖率门禁通过。Rust 函数 85.59%、行 89.21%，全部 13 个 crate 通过各自门槛。Native C++ 产品函数 91.74%、行 86.70%。LLVM 原生报告标记了 8 个函数的统计数据不匹配。
- Sol 对相对 `ea14240c` 的完整差异做了独立终审。修复后健康看板重新核对了三项发现及受影响的路径，未发现需要继续修复的问题。本轮本地验证在 macOS arm64 执行，PR 另由 Ubuntu CI 检查。
