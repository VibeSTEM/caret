# 125 — CI 格式计划、FFI 错误解码与滚动验证

- 状态：done
- 依赖：124
- 优先级：P1
- 创建 / 更新：2026-12-01 / 2026-12-01

## 目标与范围

处理 `971d8d64` 健康看板的四项发现。增量格式检查对同一批路径只计算一次计划。CI 选择器区分输入分类、依赖扩展和任务开关。Qt 在文档边界统一解码 FFI 错误，同时保留各命令的结果和通知。格式路由与候选文本滚动用例覆盖实际配置和可观察的状态变化。

## 必读

- [持续集成](../standards/ci.md)
- [FFI](../standards/ffi.md)
- [测试目录与入口](../standards/testing.md)
- [命令输入](../architecture/editor/command-input.md)
- [验证与评审](../standards/validation-and-review.md)

## 验收标准

- [x] 增量格式检查读取一批变更路径并复用一份计划。仅 Qt 基准、纯文档、混合变更和全量回退的选择结果保持一致。
- [x] 仅改 Qt 基准时格式任务启用。将 workflow 条件改回 `outputs.code` 或断开格式输出转发时，自动用例失败。
- [x] 共享文档 FFI 错误解码后，编辑、命中、保存与恢复的错误行为和完成信号通过定向验证。
- [x] 滚动用例通过位移事件验证末尾和复位后的两段暂停，并检测暂停缩短造成的行为变化。
- [x] 完成覆盖率门槛、分领域检查、独立终审与受影响范围验证。

## 验证与评审

- macOS arm64 上，`caret-tests` 的 67 项单测通过。通过临时 Cargo 包装器观察到，仅修改 Qt 基准文件时，增量格式检查对该批路径执行一次 `cargo metadata`。纯文档、混合输入与未知路径全量回退由计划用例覆盖。
- 格式路由测试捕获选择器的实际输出，并检查 action 发布及 workflow 的输出转发和门控。将门控临时改回 `outputs.code` 或移除 action 的格式输出，测试分别在对应断言失败。还原后通过。
- Qt 滚动用例记录移至末尾、复位、再次移动的单调时间戳。分别将两个生产暂停临时缩到 500 ms，断言分别报告末尾 501 ms、复位后 499 ms 并失败。恢复生产 QML 并重建后通过。两段暂停的测试容差均为 200 ms。
- Qt 定向用例通过。无效拖选页索引返回 `selection.invalid_page_index`，编辑错误保留约定的 UTF-8 前缀，过期恢复安装保留当前文档。恢复目录被同名文件占据时，`RecoveryScan` 报告 `recovery.io_error` 并保留已发布列表。既有保存、冲突与关窗用例随全量 CTest 通过。
- macOS arm64 上，`cargo test --workspace --locked --offline` 通过 2,144 项 Rust 单测、99 项 Rust 集成测试和 Native 聚合入口。1 项 Rust 测试忽略，CTest 20 项通过。`cargo format --check`、workspace Clippy、`cargo lint --changed --check`、分层检查、`actionlint` 和文档链接检查通过。
- Rust 与 Native C++ 覆盖率门槛均通过。Rust 函数 85.59%，行 89.21%，全部 13 个受测 crate 达到各自门槛。Native C++ 产品函数 91.80%，行 87.01%。LLVM Native 报告标记了 8 个函数的统计数据不匹配。
- Terra 分别复核 CI 路由、Qt/FFI 状态和 Qt 滚动验证。Sol 终审基于 `971d8d64` 的完整差异，复核了新增的 CI 依赖断言和恢复失败夹具。评审发现已修复并复验。

## 外部验收

[PR #194](https://github.com/VibeSTEM/caret/pull/194) 的[适用 CI](https://github.com/VibeSTEM/caret/actions/runs/46640363622)通过并合入 `3ad0d7d5`。`check` job 已执行受影响 Rust 测试及 C++、QML 测试，格式与相关 lint 同时通过。
