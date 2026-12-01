# 126 — 公式删除、增量 lint 与行为测试

- 状态：done
- 依赖：106、125
- 优先级：P1
- 创建 / 更新：2026-12-01 / 2026-12-01

## 目标与范围

处理 `3ad0d7d5` 的健康看板发现。仅含空显示公式的合法单元格支持退格删除、撤销和重做。公式删除按行内和块级处理，共用编辑会话的段落拓扑更新。增量 lint 按选择器计划运行 CMake lint 和分层检查。候选行滚动和 CI 格式路由用例保护可观察行为，允许保持行为的重构。

对照[数学编辑](../architecture/editor/math.md#导航与编辑)、[测试](../standards/testing.md)、[持续集成](../standards/ci.md)和[验证与评审](../standards/validation-and-review.md)核对行为。

## 验收标准

- [x] 空 Equation 和 Align 作为单元格唯一块时，退格在原单元格安装空段落并恢复光标。撤销和重做恢复相应的内容与焦点。相邻段落停靠、行内公式删除及无合法停靠时的拒绝行为有回归验证。
- [x] 拆段、跨段删除和多段粘贴复用段落索引与文本映射更新，历史和位置映射继续使用当前文档。
- [x] 仅改 CMake 工具配置时，本地增量入口执行 CMake lint 与分层检查。格式路由验证接受等价 YAML，并能识别格式输出转发或门控断开。
- [x] 候选行测试验证未选中、选中滚动和取消选中复位。滚动周期由独立用例保护。
- [x] 受影响范围验证、覆盖率检查、分领域评审与独立终审有记录。

## 验证与评审

- 基线：macOS arm64 上，公共 Session API 对仅含空 Equation 或 Align 的单元格返回 `InvalidPosition`。同一场景添加相邻段落后退格成功。
- 修复后的公式回归通过公共编辑入口触发退格。用例检查空段落所在单元格、光标和历史状态，并比较撤销、重做后的文档和两端视觉亲和性。两个公式共处一个单元格且没有可停靠段落时，退格仍原子拒绝。
- 基线：仅输入 `.cmake-format.py` 时，选择器要求 CMake lint 和分层检查。本地 lint 聚合入口跳过两项并返回成功。
- 本地通过 `CARET_CHANGED_PATHS_JSON='[".cmake-format.py"]'` 向 `cargo lint --changed --check` 提供同一输入。修复后执行 CMake lint，随后通过 Cargo 分层校验和 CMake 正反夹具。
- CI 路由测试用锁定的 [yaml-rust2 0.13.2](https://crates.io/crates/yaml-rust2/0.13.2) 开发依赖读取 action 和 workflow 的结构。Unix 用例执行实际 Bash 步骤，提供隔离的 Git 和选择器输入，并验证选择器输出写入 `GITHUB_OUTPUT`。伪造回显、丢弃输出和错误命令参数均被拒绝。各支持宿主均可运行 YAML 表达式、步骤条件和事件环境映射检查。依赖审计的公告、重复版本、许可证和来源检查通过。
- Qt 定向用例通过文本项相对列的场景坐标验证位移，复核裁剪区域及未选中期间的多次采样。独立周期用例继续验证末尾和复位后的停顿。
- Rust 全局函数覆盖率 85.63%，行覆盖率 89.24%，13 个 crate 均满足各自门槛。Native C++ 产品函数覆盖率 91.80%，行覆盖率 87.05%，通过覆盖率门槛。LLVM Native 统计报告标记 8 个函数的数据不匹配。
- macOS arm64 上，`cargo test --workspace --locked --offline` 通过 2,148 项单测、99 项 Rust 集成测试和 Native 聚合入口。1 项 Rust 测试忽略，qmllint 和 CTest 20 项通过。`cargo format --check`、workspace Clippy、`cargo lint --changed --check`、`actionlint`、文档链接检查和 `git diff --check` 通过。
- Terra 分别检查公式事务与索引顺序、lint 分派与 CI 路由、Qt 裁剪与滚动行为。Sol 基于 `3ad0d7d5` 的完整差异终审。审查发现的步骤环境与执行条件、无合法停靠的状态原子性、Qt 裁剪和未选中观察缺口均已修复并复验。
