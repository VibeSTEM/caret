# 113 — Nightly Miri 与编辑器边界清理

- 状态：done
- 依赖：085、112
- 优先级：P1
- 创建 / 更新：2026-11-30 / 2026-11-30

## 目标与验收

[Issue #179](https://github.com/VibeSTEM/caret/issues/179) 记录了 Ubuntu 上 Miri 运行自动保存测试时遇到的外部栈指针调用。验收以本分支 Nightly 的 `rust miri UB checks (ubuntu)` 通过为准。普通 Rust 测试继续覆盖外部库调用路径。

## 实施范围

- 将 caret-app 的 Miri 排除理由移到对应测试，核对可继续解释执行的纯 Rust 用例。
- 按职责拆分选区端点、公式源码提交、排版和剪贴板处理，整理排版与恢复操作的参数。
- 命令行快照对象中的 UTF-8 光标位置为必填字段，校验缺失字段和失败后的有效状态。
- 核对 CI 的未使用依赖扫描范围，并翻译两个测试注释。
- [任务 085](085-strict-document-schema-validation.md) 记录了公开 DTO 构造器的兼容决定。沿用空映射约束，保留对非空构造输入的检查。

## 验证与评审

按[验证与评审](../standards/validation-and-review.md)核对测试选择、Rust / Qt 行为边界、模块结构和文档，并对最终完整变更独立复审。分支验证和 Nightly 结果随执行记录。

- macOS arm64，Qt 6.12：同一条空查询命令快照缺少 `cursor` 时，基线解码成功，修改后返回 `layout.invalid_command_line`。Qt 套件新增缺字段、类型错误及保留上次发布页面的覆盖。
- PR 的 `lint-machete` 与 Nightly 的完整 lint 均从仓库根目录运行托管的 cargo-machete 0.9.2。将调试日志中的包名与 `cargo metadata --no-deps --locked --format-version 1` 核对，15 个 workspace 成员全部进入扫描。唯一包级忽略项是 launcher 通过构建元数据使用的 `caret-ffi`。沿用此检查。
- 将 `ddee0faa` 导出至独立目录，用固定 nightly 的 Miri 单独运行启动路径取消用例，复现 `rust_psm_stack_pointer` 失败。macOS 的回溯同样经过 `ThemeService::new`。
- 按基线名单逐个对比 409 个 caret-app 测试。原先整组跳过的用例中，文档会话的 Send 断言和设置运行时初始化失败后的操作测试恢复在 Miri 下执行。生命周期中的四个设置路径用例标注了 pest/stacker 限制，其余生命周期策略测试照常执行。
- Terra 分别审查了测试选择、Qt 快照错误和依赖扫描，以及选区端点、预览失效和恢复回报的 Rust/FFI 映射。未发现行为偏差。Qt 6.12 下两个快照回归通过，单独运行的 CTest 为 20/20。
- Terra 对照基线检查了排版和剪贴板模块边界，以及公式的行内根提升、块级映射、草稿和撤销历史。拆分保留原有分支行为，复用恢复绑定状态；源码提交入口按宿主分派，显示公式在保留元数据前后执行相同的校验和重绑。
- 本机已缓存的固定 nightly 直接运行 Miri，caret-app 为 92 通过、317 忽略，四组 DSL 共 5 通过。本机 `cargo ub-check` 尝试联网校验工具链时访问 static.rust-lang.org 超时，Ubuntu 仍用仓库原入口验收。
- `cargo test --workspace --locked` 通过，测试程序汇总为 2,218 通过、1 忽略，CTest 20/20。`cargo format --check`、完整 workspace Clippy 和文档相对链接核对通过。Sol 对相对 `ddee0faa` 的 35 个文件完成只读终审，未发现待修复项。变更范围 lint（`cargo lint --changed --check`）通过。
- 实现提交 `ec167773` 的 [Ubuntu Nightly Miri](https://github.com/VibeSTEM/caret/actions/runs/46352251024/job/141628218299) 运行仓库入口 `cargo ub-check`，3 分 33 秒通过，满足 #179 的验收标准。
