# 085 — 已知节点严格字段与消费者校验

- 状态：done
- 依赖：093
- 优先级：P1
- 创建 / 更新：2026-11-10 / 2026-11-29

## 目标与背景

已知 DTO 字段、数学节点参数、Run/Paragraph/环境属性和布局消费者必须采用同一套当前 schema 规则。已定兼容策略为：已知节点及信封结构遇到未知字段立即报错；只有未知节点类型作为 Opaque 保留；不做向前兼容，不写旧格式兼容代码。`Run.props.underline` 只接受 `true` 或缺省，读到 `false` 时规范化为删除该键。实现前先把这些决定写入 `.cdoc` 权威契约，再按当前 schema 收敛 DTO、消费者和测试。

## 必读

- [`.cdoc` 存储格式](../architecture/editor/document-model/document-storage.md)
- [文档树与结构](../architecture/editor/document-model/document-structure.md)
- [数学公式架构](../architecture/editor/math.md)
- [文字格式语义](../architecture/editor/text-formatting.md)
- [任务 032：未知节点安全预览](032-unknown-node-preview.md)、[任务 084：内容形状与容器边界](084-document-content-shapes-and-boundaries.md)
- [验证与评审标准](../standards/validation-and-review.md)

## 范围与非目标

- 统一已知数学 kind 的操作数个数、槽主类型和属性验证；当前 schema 内结构损坏必须报错，未来未知 kind 仅按 032 的可定位 Opaque/SafePreview 契约处理。
- 对 Run、Paragraph、InlineEnvironment、MathNode、主题/模板及其他持久化 `props` 定义允许键、值类型和值域，并保证 validator、能力推导、序列化和实际布局/编辑消费者一致。
- 复核 `Paragraph.markStyle` 与 `ExplicitBreak.kind`：只接受布局真正实现的值；若应删字段，先证明没有 DTO、测试夹具或外部构造消费者。
- 按既定策略拒绝已知节点和信封结构中的未知字段；仅未知节点类型保留为 Opaque。未知 `requiredFeatures` 仍按 `.cdoc` 契约进入只读安全预览，这与未知字段策略分开处理。
- `Run.props.underline` 只接受 `true` 或缺省；读入 `false` 即规范化删除，不在保存时保留。其他非布尔值作为当前 schema 非法值拒绝。
- 不删除模型字段候选（由 082 证据审计）；不把 `.cdoc` version、MathTree schemaVersion、theme formatVersion 与 `requiredFeatures` 合并为一层。若接受的不兼容变更要求升级 `.cdoc` 主版本，按其独立格式语义处理。
- 不把紧凑 JSON 或字节级输出一致当作文档语义；序列化体积优化须有独立用户价值和测量依据。

## 前置条件与待决策

- 既定契约已同步到 `.cdoc` 权威文档。本任务当时保留了已知 DTO Rust 构造器的空 `extra` 映射。后续 Rust API 迁移见[任务 139](139-strict-known-fields-without-extra.md)。
- 确认 `.cdoc` 是否已有发布/外部生成消费者；枚举 MathTree、主题版本和能力 ID 的独立兼容责任。
- 进入共享 validator 与消费者改造前，逐项核对 025 的格式值域、032 的未知 kind SafePreview 边界、084 的容器及数学空槽形状；这些语义未稳定的部分不得提前实现。

## 实施步骤

1. 更新 `.cdoc` 权威兼容契约：删除“同版本未知可选字段往返保留”规则，明确已知结构未知字段报错、未知节点类型保留为 Opaque、未知必需能力仍只读安全预览；同步 `underline: false` 读入即删除的语义。
2. 绘制每个当前 schema 节点的字段、类型、值域、布局/编辑消费者和保留边界矩阵；统一四处数学槽主类型判定。
3. 实现共享模型验证入口，使打开、编辑事务、feature 推导与布局消费同一有效规则；畸形已知结构不得退化为未知节点预览。
4. 按验证结果更新/删除 DTO 字段或 `extra`，同步审计 Rust 公共构造器、测试 fixture 和跨 crate 调用方；有 source breaking change 时提供明确迁移和编译验证。
5. 为已知/未知字段、错误类型、非法值、未知 kind、SafePreview、序列化往返及布局拒绝补固定回归用例。
6. 更新格式文档与相关 task；完成 Terra/medium 分域评审，修复后由未参与实现的 Sol/medium 独立评审最终完整 diff。

## 预计改动

可能涉及 `caret-doc` 的 DTO/codec/validation/features/storage_format、`caret-engine` 的布局输入校验、`caret-app` 打开/保存边界、外部 Rust 构造调用方、测试夹具和 `.cdoc` 权威文档。实际目录以消费者调查为准。

## 验收标准

- [x] 已知结构上的未知字段在 `.cdoc` 权威文档、模型结构和测试中一致报错。未知节点和未知必需能力继续按契约进入只读安全预览。
- [x] 当前 schema 已知数学节点缺字段、参数个数错误、槽位类型错误或属性值非法时返回格式错误。未知 kind 保留为 Opaque。
- [x] 数学槽主类型判定由 codec、validator、feature 推导与能力检查共用。
- [x] 每个允许的 `props` 键具有类型和值域。Paragraph、Run、环境、MathNode、markStyle 与 ExplicitBreak 的校验和布局、编辑能力一致。
- [x] `Run.props.underline` 只接受 `true` 或缺省，读入 `false` 时删除该键，非布尔值拒绝。局部编辑和保存符合该规则。
- [x] `storage_format/tests.rs` 中的数学载体用例逐层覆盖节点、Run 和 MathTree 上未知字段的拒绝行为。
- [x] 已审计仓库内公开构造及跨 crate 调用方并完成 workspace 编译。早期文件及调用方的迁移方式有记录。
- [x] `.cdoc` 主版本、MathTree schema、theme formatVersion 和 requiredFeatures 各自保持独立语义。
- [x] 错误文件打开失败时保留当前会话，写入校验失败时保留原文件。SafePreview 与存储往返测试已通过。
- [x] 架构文档同步当前契约，验证和独立评审均已通过。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-11-29 | macOS arm64，`cargo test -p caret-doc --locked` | 文件、DTO 与数学槽位遵循同一字段契约 | 130 项通过，覆盖未知字段、未来主题、Opaque、数学能力和下划线归一化。 |
| 2026-11-29 | macOS arm64，`cargo test -p caret-tests --test document --locked` | 验证公开打开和保存入口 | 21 项通过。 |
| 2026-11-29 | macOS arm64，`cargo test --workspace --locked` | 编译所有仓库内 DTO 调用方，验证布局、编辑、保存以及 native 消费者 | Rust harness 2,206 项通过。1 项受控崩溃子进程入口由上层测试调用。CTest 20 项通过。 |
| 2026-11-29 | macOS arm64，`cargo format --check`、`cargo lint --check` | 格式和全量 lint | 均通过。 |
| 2026-11-29 | macOS arm64，`cargo coverage`、`cargo coverage native` | Rust 和 native 产品覆盖率门禁 | 均通过。Rust 函数 86.20%、行 89.32%。Native 函数 91.59%、行 86.94%，LLVM 报告 4 个函数的数据不匹配。 |
| 2026-11-29 | Terra/medium 与 Sol/medium 独立评审 | 兼容边界与 validator 共享规则正确 | 相对 `3dd3e93c` 的完整差异已复核，发现的问题已修复，终审无阻断项。 |

## 风险与回退

早期 `.cdoc` 文件或 Rust 调用方若给已知结构提供扩展字段，须将数据迁移到已登记字段才能通过校验。检查回退时同时覆盖已知结构、未知节点、未知必需能力和独立版本的主题预览。

## 决策与工作记录

- 2026-11-17：Issue #140 同步已定决策：已知结构拒绝未知字段，仅未知节点类型保留为 Opaque；不向前兼容、不写旧格式兼容代码。`underline: false` 读入即规范化删除。先更新 `.cdoc` 权威契约，再实施 schema 收敛。
- 2026-11-17：为落实 ready 状态，依赖缩为已完成的 093；兼容契约与 schema 盘点可立即开始。025、032、084 的未定格式语义作为共享 validator 和消费者改造阶段的 gates，未核对完成前不得实现对应规则。
- 2026-11-29：任务 021 记录 `.cdoc` v1 未发布，仓库内的夹具和构造调用方按当前格式验证。文档信封、MathTree 和主题仍分别使用版本 1、3、1。保留公开 Rust 构造器的 `extra` 字段，已知结构只接受空映射。未来主题版本的未知字段随只读快照保留。命名样式和未启用模板沿用快照字典，启用的行内模板继续按已登记属性校验。
- 2026-11-29：Terra 分别复核存储行为和 schema 边界，发现未来主题元数据会过早被拒绝、直接 Rust 构造的部分节点可延迟到写入才报错。已修复并补充主题快照、对齐行、行距和媒体用例。
- 2026-11-29：Sol 终审发现错放的已知节点、含未知子树的 InlineMath 根流和显式声明的行内模板可绕过校验。为三条路径补充回归，修复后的完整差异通过复核。

## 完成摘要

已知结构的字段和属性在打开、编辑、布局和保存入口统一校验。数学操作数共享槽类型判定。下划线关闭在读入与编辑时使用缺省表示。未知节点与未知必需能力按契约进入只读预览，未来主题快照按独立版本保留。
