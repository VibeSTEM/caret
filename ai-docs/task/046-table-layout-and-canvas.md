# 046 — M3：表格布局与画布

- 状态：implemented
- 依赖：027、043、044、045
- 优先级：P2
- 创建 / 更新：2026-10-29 / 2026-11-28
- PR：[#168](https://github.com/VibeSTEM/caret/pull/168)

## 目标与背景

把 045 的表格模型与现有 Rust 布局、Qt 画布连接起来，使网格、单元格内容、点击命中和键盘焦点使用一致的单元格几何。负责表格布局并接入已有 MathBox；044 提供正文公式布局能力，本任务负责把公式几何组合到单元格区域。总体验收见 [012 M3 表格](012-impl-table.md)。

## 必读

- [表格](../architecture/editor/tables.md)、[页面画布与命中测试](../task/027-canvas-and-hit-testing.md)、[段落排版](../task/026-paragraph-layout.md)
- [分层](../standards/layering.md)、[数值规范](../standards/numeric-values.md)、[测试规范](../standards/testing.md)、[验证与评审](../standards/validation-and-review.md)

## 范围与非目标

实现表格行/列/单元格的尺寸计算、网格绘制快照、单元格内容布局、分页/裁剪、命中测试与焦点几何，并在单元格区域组合 044 的数学快照。单元格内容保持通用块序列；布局快照须在单元格区域内承载 044 的公式几何，并提供稳定坐标变换与裁剪边界。

不实现公式解析或复制 MathBox 排版策略，不让表格布局模块直接依赖 `caret-math`；engine 布局编排复用 044 的公式快照，并提供单元格坐标变换、裁剪、命中与光标几何。对完成列宽求解和内容重排后的测量结果，优先复用 `caret-grid-layout` 的纯几何定位；该 crate 不负责列宽策略、内容重排或分页。共享行框算法也由该 crate 提供，正文表格和数学宿主消费同一基础行度量。Equation 作为单行单格、Align 作为多行多格，复用同一网格装配与行列几何；嵌套数学矩阵保留数学自身策略。编辑态使用白色虚线显示行列分割辅助线，以区别于持久化边框；虚线是导航与焦点导引，不写入文档边框样式。不实现单元格合并，也不承诺表格级增量性能门槛。

## 前置条件与待决策

045 表格结构、043 数学编辑能力、044 正文数学布局能力、027 画布命中能力和 071 宿主焦点/键盘意图协议已完成。045 交接给本任务的前置：① engine 的显示/行内公式块定位、相邻公式查找与组合公式定位仍沿环境链实现，必须统一改为容器路径感知，才能接单元格内公式编辑/导航（045 对 cell 内公式编辑显式返回 `edit.table_cell_math_unsupported`）；② `\table` 命令候选与 native/QML 表格键位保持禁用，画布就绪后统一启用；③ 整表复制/结构范围删除与单元格内多段合并当前显式拒绝或未接入；④ `caret-structure` 的 `block_list_by_table_cell(_mut)` 暂无生产消费者，收敛共享 locator 时决定删除或落地。采用的列宽/行高默认及页面溢出行为应符合现有段落排版契约，不在此任务新定义分页语义。

## 实施步骤

1. 计算单元格可用矩形、边框/网格和内容起点，使用统一整数度量。
2. 布局单元格中的多个段落和嵌套块；跨页片段保留单元格/块路径映射。
3. 将鼠标命中和焦点导航映射到同一单元格布局数据，确认滚动、缩放与分页后坐标一致。
4. 复用 044 的 MathBox 几何并放入单元格坐标/裁剪范围；命中、选区、公式内光标与高亮使用同一映射，不把公式排版策略放入表格模块。
5. 为 Equation 单格、Align 多格及普通文档表格复用 `caret-grid-layout` 行列装配；行框使用调用方提供的正文基准度量，行身份和裁剪范围贯穿绘制、命中与 caret。数学宿主不得另建专用行高实现。
6. 绘制编辑态白色虚线行列辅助线；测试不同焦点、缩放、背景与高对比度下的可见性，并确认不改变保存格式。
7. 补多列宽、多段、空单元格、跨页、命中和缓存行为测试；记录性能基线，不在没有数据时设时限门槛。
8. 更新 012、027 关联说明，独立架构与代码评审后复验。

## 预计改动

`crates/caret-layout` 表格布局；现有 Qt 画布/FFI 快照仅添加承载表格几何所需字段。具体文件边界按仓库拆分准则确定。

## 验收标准

- [x] 首版网格按整行分页，多段内容和空段保持正确映射。超高行按单页版心发布可见片段，行内分页仍待后续实现。
- [x] 点击、键盘焦点与滚动/缩放后的命中共用同一几何结果。106 已将同代单元格命中区用于跨格拖选。
- [x] 单元格内 InlineMath/Equation/Align 的布局、绘制、命中、光标和高亮与单元格坐标、分页及裁剪一致；表格基础布局不依赖 `caret-math`。（被裁剪到不可见区域的 cell 公式空高亮降级，不阻塞编辑发布）
- [x] Equation、Align 和文档表格复用共享行列装配；编辑态分隔辅助线为主题化虚线（浅色主题深灰/深色主题白），不持久化为边框。
- [x] 页面 generation 变化时旧的表格命中/绘制快照不会覆盖新结果。
- [x] 行为测试、跨层构建/lint 与独立评审通过；性能报告记录实际输入与配置。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-11-22 | Rust 表格网格和分页用例 | 单元格尺寸及页片段几何稳定 | 通过。覆盖列边距、规则线、原子行分页和续页原点。 |
| 2026-11-22 | Qt 原生 CTest 与快照用例 | 绘制和输入定位一致 | 通过。覆盖单元格命中、键盘入口和虚线投影。窗口人工验收见 012。 |
| 2026-11-22 | engine 与 app 多段、空段和跨页用例 | 单元格内容引用正确，超高行按版心裁剪 | 通过。覆盖表前后正文、长行裁剪和段落定位。 |
| 2026-11-22 | 044 公式布局与表格组合 | 公式快照有明确定位及裁剪信息 | 通过。覆盖 InlineMath、Equation 和 Align 的放置及可见几何。 |

## 风险与回退

表格与段落基线/分页耦合较强。复用现有 PageFragment、段落布局和 hit-test 契约，避免在 Qt 重写坐标或在表格里复刻段落算法。若分页复杂度超出首版，保留完整文档模型并限缩布局行为，不序列化成图片。

## 决策与工作记录

- 2026-11-08：045 引入宿主焦点协议前置；由 045 依赖 071，间接包含 073 公式内容保全，不重复登记依赖边。
- 2026-11-09：将数学宿主的表格式行列组装、正文基准行高和编辑态白色虚线分隔辅助线纳入本任务；共用几何落在已有 `caret-grid-layout`，不新建转发 crate。
- 2026-10-29：由 012 拆出表格的布局和画布职责；表格模块与公式 backend 分离，engine 复用 044 几何并在单元格坐标内组合。
- 2026-11-22：045 已合并到 main（PR #167）。开始实现（分支 `yuki/task-046-table-layout`）：先审计现有页面/段落布局、`caret-grid-layout` 行列装配、引擎快照与 Qt 画布命中链路，确定表格布局 slice 与 shared 行框复用；按“单元格几何/内容布局→绘制与命中→caret/选区→分页/裁剪→用户入口（\table、native 键位与 cell 公式定位器）”的纵向顺序推进。
- 2026-11-22：S1a：`caret-layout::table` 表格网格几何（等分列宽、行高/首基线、单元格内容盒、最小行度量），复用 `caret-grid-layout`，7 项测试。
- 2026-11-22：S1b：分页协议扩展（`FragmentClip`、段落/公式片段 x/clip、`TableFragment` 行范围/原点/完整网格），`PaginationItem::Table` 行原子分页 + 续页负原点；3 项分页测试。
- 2026-11-22：S1c：engine 接入 Table 布局（段落宽度进入塑形/复用键、cell 表格测量与网格、分页展开 cell 行位置与片段、page_glyphs 输出 cell 文本与表格边框）；hit/caret/range 使用同一行放置几何；`\table`/Alt+T/Shift+Tab/行列键/删除行列 native 意图、app 映射与 codec `table` kind；engine 954/app 354/workspace/clippy 通过。当前限制：cell 内公式/环境/嵌套表布局、cell 公式编辑/导航、整表复制与跨 cell 选择未接，遇到显式拒绝。
- 2026-11-22：架构审计（只读完整 diff）后完成 Gate0/1 收敛：表格几何单点持有（`snapshot.table_layouts`，页面片段只存放置引用）、规则线由 `caret-layout::table` 统一生成并供 painter 读取、表格测量/展开拆入 `layout/table_layout.rs`、塑形参数请求化并删除 clippy allow、默认样式集中；修复表宽超版心、边框线坐标、cell 行内公式布局拒绝、表格插入单一谓词（标题/单元格内拒绝）。engine 956/caret-layout 160/workspace/clippy 通过。
- 2026-11-22：Gate2 基础：容器定位器下沉 `caret-structure`（`BlockContainerPath`/`TableCellPath`/`block_list_by_container(_mut)`）；`DocumentNodeLocation.container` 记录环境+表格单元格真实容器；`find_block_container_path` 与 `find_block_by_id`、`find_inline_math_in_blocks` 改为容器感知，cell 内块/行内公式可解析；engine 删除私有容器解析副本，遍历状态收敛。结构测试 15/engine 957/workspace/clippy 通过。剩余：`find_block_path` 兼容投影迁移（entry_exit/range_extension/history/clipboard）、layout `LaidOutParagraph` 改持容器路径。
- 2026-11-22：Gate2 完成：`LaidOutParagraph`/塑形请求/`LayoutInput` 改持共享 `BlockContainerPath`；cell 段落可反查 table/row/cell/block，布局复用键按容器比较；engine 957/workspace/clippy 通过。下一步 Gate3（页面放置单一权威/统一 clip/host 标记）。
- 2026-11-22：Gate3：新增 `PageClip`，caret/选区/命中共享 contains/clamp；行内公式投影改从 `CaretLineLocation` 取行 x/y/clip；`ParagraphFragment.host` 标记 Body/TableCell，app 拖选只消费 Body host。cell glyph 与 caret 同源 x 有断言；workspace/clippy 通过。
- 2026-11-22：Gate4 基础：表格单元格测量升级为块级 `MeasuredCellBlock`（高度/首基线/段距），`layout_table_grid` 统一产出每块放置几何，engine 删除第二份段落偏移；多段单元格布局有测试。为 Equation/Align/环境/嵌套表接入预留同一入口。
- 2026-11-22：Gate4/5：单元格 Equation/Align/InlineMath 接入块级测量、网格放置、页面投影与 page_glyphs 绘制；移除 `edit.table_cell_math_unsupported` 门禁，cell 内内联/显示公式插入、继续输入、退出与 Undo 已工作；`measure_math_block`/`math_block_host_metrics` 与正文共用。剩余：cell 内环境/嵌套表、公式内部结构导航与命中跨 cell 限制、整表范围、辅助线、native/窗口验收与评审收口。
- 2026-11-22：单元格环境标题/正文布局接入（环境容器路径、标题 Story、块级测量复用）；表格编辑态虚线辅助线：engine `table_guidelines`（页面边界裁剪）、app 两类快照 `tableGuidelines`、native codec 严格校验、LayoutViewModel/DocumentCanvas 属性与 QSG dash 绘制、QML 绑定 `Theme.colorTableGuideline`（默认浅色主题深灰、深色主题白）。native 键位测试（Shift+Tab/Alt+T/行列键）与 C++ 辅助线校验测试通过。
- 2026-11-22：性能基线：新增 50×8（400 cell）整表布局 Criterion 场景 `rust/table_layout`，记录输入/配置，不设时限门槛。
- 2026-11-22：完成剩余实现切片：单元格环境布局、native 表格键位、编辑态虚线辅助线（engine→app→native/QML）、辅助线严格校验与 50×8 性能基线。待办：整表复制/结构删除与跨 cell 范围（当前显式拒绝，按 012 集成计划后续接入）、真实窗口人工验收、领域评审 + 独立 final review、PR/CI。
- 2026-11-22：评审修复：cell 公式块几何/高亮接入页面放置；math 进入/退出/边界停靠容器化；表格键上下文仲裁；macOS 物理 Control；辅助线主题 token/页面裁剪；超高单元格内容按版心裁剪发布，app 级回归覆盖长单元格与 cell 公式快照。
- 2026-11-22：二轮评审修复：cell 公式/Align 的 Backspace/Delete 对象删除与 Align 行结构提交改容器路径（删除单元格唯一公式时补空段落，正文不变，Undo/Redo 有测试）；被版心裁剪的 cell 公式空高亮降级；app 长单元格测试按所有页/版心断言；012/027/keyboard 文档交接更新。
- 2026-11-22：三轮评审修复：表格段落在全局段落序列中的基址偏移（表前有正文时 cell 文本不再画错格/丢 caret）；命中测试让单元格裁剪行优先于正文行；被裁剪 cell 公式无可见光标时降级为空光标；新增“正文段落在表格前”的 engine/app 回归（fragment 唯一、caret 在格内、命中 cell）。
- 2026-11-22：最终 review 修复：分页改为段落 ID 映射；表格后正文 fragment/caret/命中恢复；cell 边框/内边距命中独立 hit clip；cell Shift+方向键 no-op；bench 登记、错误码稳定性与文档收口。
- 2026-11-22：实现收口：列宽 v1 等分（最小列宽约束）、行高由块级测量决定、行原子分页、单元格内 Paragraph/Equation/Align/InlineMath/环境标题与正文布局、cell 公式编辑（插入/输入/退出/继续输入/Undo）、cell 公式块几何/高亮、表格插入/行列命令/导航入口、编辑态主题化虚线辅助线与 native 严格快照契约均已落地；50×8 布局基线 8.97–9.33 ms。

## 性能基线与验证记录

| 日期 | 场景/命令 | 输入与配置 | 实际结果 |
| --- | --- | --- | --- |
| 2026-11-22 | `cargo bench -p caret-engine --bench table_layout_criterion -- --sample-size 10 --measurement-time 2` | 50×8=400 个单元格，每格一段约 62 字符英文；1200 centipoints；默认 A4 页面与系统字体目录；Criterion `rust/table_layout/fifty_by_eight_full_layout`（release bench profile，macOS arm64） | 全表布局 **8.97–9.33 ms**（中位约 9.11 ms，43.9–44.6 Kcell/s）；仅记录基线，不设时限门槛、不对跨机器比较。 |

## 限制与明确移交

> 046 合入后的共享宿主交互和几何修复见 [106](106-table-shared-host-interaction.md#验证计划与结果)（PR #169、#171 均已合入）。

- **表格外侧停靠**：106 将表格前后接入共享块边界。输入内容时复用宿主的同级段落物化，单纯移动光标保留虚拟停靠。
- **持久化表格边框颜色**：v1 使用中性灰（`#707070`）保证浅色/深色纸张都可见，边框颜色/宽度尚未走主题 token 与布局几何单一来源。
- **整表范围**：106 支持跨格拖选成整表结构范围，并复用删除、替换与 Undo/Redo。结构剪贴板的验收归入 012。
- **单元格内嵌套表/显式分页符**：模型允许嵌套表（≤24 层），布局 v1 对单元格内嵌套表与 ExplicitBreak 显式 `layout.unsupported_content`；不做静默漏画。
- **超高单元格行**：行原子分页不拆分行内内容；超过单页版心高度的内容只发布本页可见片段并裁剪，超出部分暂不显示（行内分页属“分页细化”后续切片）。发布边界已按版心过滤，native 不会因越页 fragment/guideline 拒绝整份快照；该区域不可定位光标、cell 公式块高亮降级为空，编辑不发布可见 caret。
- **列宽策略**：v1 等分并受最小列宽约束，auto/固定列宽属后续。
- **真实窗口验收**：macOS Cocoa 通过换格、拖选、物理快捷键、窗口切换恢复，以及 70 行表格第二页真实点击后的抓帧。内置浅色和深色主题均已通过虚线与块高亮像素回归。应用间前后台切换及其他桌面平台实窗验收仍待执行。证据见 [106](106-table-shared-host-interaction.md#后续窗口验收)。
- **性能**：仅记录单机 Criterion 基线，不设 CI 门槛。

### 最终验证记录（2026-11-22）

- `cargo fmt --all -- --check`、`cargo clippy --locked --offline --workspace --all-targets -- -D warnings`、`cargo test --locked --offline --workspace`（engine 968/app 357/layout 160/structure 15，累计 2067 项）、`cargo test -p caret-tests --test native`（CTest 20/20）、`cargo lint --check`（9/9）通过；50×8 bench 复跑 8.63–8.67 ms（~46 Kcell/s）。
- 独立 final review 修复项：表格后正文分页按段落 ID→全局索引映射；cell padding/边框命中使用独立 hit clip（caret/选区仍用内容盒）；cell 内 Shift+方向键改为 no-op；dark 可读边框与 v1 限制同步文档；复验通过后进入 PR。

## 当前状态与后续切片

已完成 S1（可插入→布局→绘制→命中/光标，命令面板与 native 表键入口）：`caret-layout::table` 网格几何、分页表格片段、engine 表格测量/放置、cell 段落行位置与矩形裁剪、page_glyphs 文本与边框、hit/caret/range 同源几何、`\table` 与 Alt+T/Shift+Tab/行列插入/删除行列意图、codec `table` kind。engine 954、caret-app 354、workspace 测试与 clippy 通过。

剩余（按优先级）：
1. **单元格内公式布局与编辑/导航**（已完成）：Equation/Align/InlineMath 与块环境走容器路径测量、投影、绘制和编辑；块级公式边界光标使用单元格裁剪 x，Escape 后的继续输入留在单元格。
2. **表格几何快照与编辑辅助线**（已完成）：`tableGuidelines` 走布局/交互快照与 native 严格校验，颜色使用主题 token；长单元格超高行与嵌套表仍为记录的限制。
3. **整表剪贴板**（已完成）：106 接通结构删除和跨格选区。复制、粘贴与文本回退的测试见 [012](012-impl-table.md#验证计划与结果)。
4. **单元格内嵌套表与 ExplicitBreak**：环境标题和子块已接入布局。嵌套表和格内分页符仍在布局边界显式拒绝。
5. **分页细化**：行原子分页已可跨页并记录负原点，宽内容裁切已由 [106](106-table-shared-host-interaction.md#格内内容横向裁切) 验收。单元格内多段跨页拆分、行高/列宽策略（auto/固定）和性能基线仍待后续切片。
6. **验证**：原生键位、快照严格校验、Rust/C++/QML 测试、macOS Cocoa 窗口、独立评审和 PR CI 已通过。应用间前后台切换和其他桌面平台的实窗验收待补。
