# 107 — 共享块对齐与公式对齐点

- 状态：done
- 依赖：021、026、044、062、068、080、106
- 优先级：P2
- 创建 / 更新：2026-11-28 / 2026-12-01

## 目标与背景

页面和单元格各自计算显示公式的居中位置。将水平放置归入共享布局，让 Section、Custom 和表格单元格可以设置内容的左对齐、居中和右对齐。将按对齐点排列纳入共享布局能力，供显示公式以及后续需要共享列位置的容器使用。

## 契约

- `\left`、`\center` / `\centered`、`\right` 共用入口。空正文进入独立对齐块，非空正文使用行内分区，Section 与单元格保存容器对齐。普通正文中的文本选区可指定局部范围。独立对齐块沿用块焦点和解除语义，Enter 离开该块，Shift+Enter 留在同一块。
- 段落直接设置优先于最近容器。表格内的显示顺序按段落、单元格、行区间、列区间和外层容器查找对齐。表格持久化零基半开区间，避免逐格重复，并在行列增删时同步区间。
- Equation 和 Align 固定采用按对齐点排列。Equation 以一格参与放置，视觉上居中。Align 的多行共用列位置，整组公式在内容区居中。独立对齐块还可从模型直接选择按对齐点排列，单段视为一格。公式源码中的命令由数学语法解析。
- 保存段落和容器的显式设置。旧文档省略该字段时沿用原有布局。使用同一份布局结果派生光标、选择、命中和绘制。

物理策略集中在 `caret-layout/src/alignment/` 下的 `left.rs`、`center.rs`、`right.rs` 和 `points.rs`。同一行分区的几何处理归入 `alignment/helpers/inline.rs`。

产品规则见[文字格式](../architecture/editor/text-formatting.md)、[命令输入](../architecture/editor/command-input.md)和[存储格式](../architecture/editor/document-model/document-storage.md)。外部对照与独立架构意见见[对齐宿主与同一行分区的独立评估](../research/011-alignment-hosts.md)。

## 验收与验证

- [x] 三种可编辑状态的目标解析、可用性、撤销和重做经过 Session 与应用入口验证，显示公式固定使用对齐点布局。
- [x] 显式设置、容器继承、旧文档默认、保存重开和剪贴板往返有回归。
- [x] 段落、显示公式和单元格的对齐、光标、命中、裁切及增量排版一致。
- [x] 扩展范围的工作区测试、格式、lint、独立分域和最终评审通过。

独立分域评审覆盖模型与兼容、布局与性能、命令与状态。终审复核了对齐块粘贴后缀的身份、相同字节不同亲和性的路由、格内 Section 段首退格、行内候选隔离以及普通段落跳过额外布局克隆。真实窗口复验了原生快照接入和 Mod+Backspace 对已输入行内节点的解除。最后一次独立复核无交付阻塞。

| macOS arm64 本地验证 | 结果 |
| --- | --- |
| `cargo test --locked --offline --workspace` | 2195 项 Rust 测试通过，1 项受控崩溃子进程入口由父测试调用。原生 CTest 20/20。 |
| `cargo coverage` | Rust 函数 86.20%，行 89.23%，通过 85% 门槛。使用 LLVM 23 读取覆盖数据。 |
| `cargo coverage native` | CTest 20/20。产品源码函数 91.59%，行 86.91%，通过 85% 门槛。LLVM 报告 4 个函数覆盖数据不匹配。 |
| macOS Cocoa 窗口 | `tableCellAlignmentMovesCanvasCaretAndUndoesWithoutTyping`、`tableBoundaryCaretAndShiftArrowsUseWholeGrid` 和 `alignmentBlockAndInlineCommandsUseTheirSharedCanvasGeometry` 通过。 |
| Qt 翻译提取、生成与加载 | Qt 6.12.0 `lupdate` 提取 3 条命令文案及 1 条块状态文案。四个语言目录各有 4 条已完成译文，`I18n.CompiledQmLoads` 通过。 |
| `cargo format --check`、`cargo lint --check` | 通过，跨语言 lint 9/9。最终编辑改动的 caret-engine all-targets Clippy 通过。 |

行内对齐绘制回归：页面字形提取跳过仅占空白的对齐推进盒。引擎用例验证行内 `\center` 和 `\right` 的两侧字形仍在同一基线，同页的普通段落也保留字形。macOS Cocoa 用例在普通段落执行 `\right` 后通过键盘输入，并验证画布两侧均出现文字像素。

本轮分域检查覆盖段落塑形、页面字形提取和画布绘制。独立终审复核了本轮修复与回归，无阻塞发现。公式绘制和折行使用原有工作区用例覆盖。新用例聚焦整页文字消失的复现路径。

合入前的完整差异复查修复了两个边界。行内对齐按实际塑形 run 测量，避免下划线拆分绘制片段时重复累计宽度。300 pt 版心中，带下划线的右对齐标签回归在修复前让行尾光标落在 170.73 pt。行内对齐的读取、写入和校验共用模型的编解码，拒绝原先误通过校验的对象形式 `{"left":null}`。

## 性能

macOS arm64，Rust 1.100，release 测量。输入是同一 50×8 表格，每格一段可折行的英文，默认页面和 12 pt 字号。命令基线来自本地预优化构建，使用整个表格的 `BlockRange` 历史补丁。以 `--save-baseline alignment-before` 保留的采样位于 `target/criterion/rust_table_alignment/change_first_cell/alignment-before/`。在当前实现上运行 `cargo bench --locked --offline -p caret-engine --bench table_layout_criterion -- --sample-size 12 --measurement-time 2 --warm-up-time 1` 可复测。以 `change_first_cell --baseline alignment-before` 只运行单格命令能对照本地留存的基线。表中为 Criterion 回归斜率估计与 95% 置信区间。

| 场景 | 基线 | 优化后 |
| --- | --- | --- |
| 设置首格右对齐 | 342.53 µs（340.02–346.23 µs） | 1.68 µs（1.64–1.72 µs） |
| 设置首列右对齐区间 | — | 1.92 µs（1.83–1.98 µs） |
| 同一份已修改文档的引擎重排 | 全量 11.65 ms（11.61–11.72 ms） | 复用塑形 0.81 ms（0.80–0.82 ms） |
| 冷整表布局的跨次测量 | 10.00 ms（9.93–10.09 ms） | 11.22 ms（11.05–11.30 ms） |

命令基线的历史补丁保存整表前后副本。优化后，补丁保存稳定容器路径、目标身份和前后对齐值，初次修改、撤销和重做共用带校验的字段写入。公开撤销和重做沿用 Session 的文档与位置校验。重排比较使用同一最终构建和同一修改后的会话。应用按有效样式复用，回归核对了相邻单元格的塑形对象身份。冷整表在两个本地构建的不同运行中测量，差异来源未定位。Qt 绘制和 JSON 传输在基准范围之外。

同一 50×8 表格通过 `CdocFile::to_bytes()` 保存时，无对齐文件为 354,063 B。逐格设置第一列的文件为 355,995 B，采用一条列区间为 354,268 B。对齐和其能力标识带来的额外体积从 1,932 B 降至 205 B，减少 1,727 B。

## 外部验收

[PR #172](https://github.com/VibeSTEM/caret/pull/172) 的[适用 CI](https://github.com/VibeSTEM/caret/actions/runs/46149788874)通过并合入 `02f98ec3`。结合上文的 Cocoa 窗口、兼容性和性能证据，完成本任务验收。
