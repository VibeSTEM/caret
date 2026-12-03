# 文档树与结构

更新日期：2026-11-28。本文是持久化 DTO、文档树、页面层级及 Block/Inline 内容层次的唯一权威定义。Paragraph 是 `Block` 的一个具体变体，也是结构最简单的块；其他 Block 可拥有更复杂的容器或内部位置。语义草图与具体 Rust/JSON schema 分别说明概念和字段，不照搬 OOXML，也不承诺 DOCX 兼容；内容节点的职责链路见[内容节点代码链路](content-code-path.md)；块环境标题、编号、模板和结构编辑见[块环境模型](document-environments.md)；共享 Block 交互协议及 Paragraph 基线见[块宿主交互](block-interaction.md)。位置与上限见[文档位置](document-position.md)，导航投影见[结构导航](../structure-navigation.md)，载体视图见[环境视图](environment-views.md)，文件格式与写入边界见[`.cdoc` 格式](document-storage.md)。

## 持久化树

文档树形 DTO 是 `Document { body: Vec<Arc<Block>>, page_sections, global_settings }`；`Block` 包含 Paragraph、BlockEnvironment、Equation、Align、Table、ExplicitBreak 和 Opaque。`Paragraph.inlines` 是 `Vec<ParagraphContent>`，文本、行内公式、行内环境、软换行和不透明内容由不同分支承载。块环境与行内环境是不同的 Rust 类型，均没有统一的带 `scope` 字段的 `EnvironmentNode` DTO。Heading 由 Paragraph 的属性识别。Table、Figure 等领域节点由对应模型规范定义。

`ParagraphContent` 是段落和行内环境使用的有序内容项，包含 `Text(TextFlow)`、`Math(InlineMath)`、`Environment(InlineEnvironment<ParagraphContent>)`、`SoftBreak` 与 `Opaque`。正文与公式文本岛共用 `TextFlow`、Run、字素位置、IME 和行内格式语义；MathFlow 宿主负责固定槽位位置与公式事务。Code 分支由代码模型规范定义。`Paragraph` block 继续持有段落级语言、布局和直接属性；公式文本项的结构和编辑语义见[数学公式](../math.md#公式中的普通文本)。受支持的内容 schema 不为早期临时 inline/TextContent 格式提供转换器。Section 标题仍是 Paragraph block wrapper，Section 正文仍是 `Vec<Block>`。

`.cdoc` 数学内容只持久化 MathTree/Align 结构及其文本、格式和节点元数据，不保存 TeX 源码、源码区间或源码映射。TeX 是导入、导出与显式源码编辑草稿的转换格式；普通 TextFlow 编辑直接作用于文档树。旧双表示字段不得经由 `extra` 当作未知字段保留，版本或能力检查应拒绝不符合当前结构的文档，不提供旧格式迁移。

本页下文中的 `EnvironmentNode` 是语义层的统称；树形图描述规范 DTO。文档修订、布局缓存代际、焦点和选区属于运行时状态，不序列化进 `Document`。

相关设计各维护一份权威定义：本文维护持久化树、节点语义、页面角色和通用结构类别；[结构导航](../structure-navigation.md)维护索引、导航及几何投影；[多文字体系字体选择](../font-selection.md)维护字体候选与 fallback；[文字格式语义](../text-formatting.md)维护格式解析和格式命令行为。任务文档只记录实现进度与验收，不重复这些契约。

## 文档树与内容模型

### Block 与 Inline 节点

文档内容分为两层：Block 与 Inline。Block 是页面内容的块级节点类别，Paragraph 是结构最简单且规则最完整的 Block 变体；Section、Equation、Align 等其他 Block 持有各自的结构或领域内容。Inline 是 Paragraph 或显式支持行内流的其他 Block 内部可承载的内容层，不是第三种内容层，也不直接插入任意块序列。Paragraph 的文本与行内规则是共享 Block 交互行为的基准，复杂 Block 通过适配器接入共享协议，而不是复制一套状态。PageContent 组织 Block 序列，是页面容器，不是第三层文档内容节点。持久化树仍由不同强类型节点和容器表达：

| 节点层级 | 所属容器 | 内容 |
| --- | --- | --- |
| `Block` | 页面内容的有序块流或单元格块序列 | `Paragraph`、块级 `EnvironmentNode`、`Equation`、`Align`、`Table`、显式分页；块环境通过有序 `children` 持有可嵌套块内容 |
| `Table` | 块流或块环境的 `children` | 有序 `rows`，每行有序 `cells`，每个单元格通过 `blocks` 持有与正文同构的通用块序列；首版不支持单元格合并 |
| `ParagraphContent` | Paragraph block 或行内格式环境的有序子项 | `Text(TextFlow)`、`Math(InlineMath)`、`Environment(InlineEnvironment<ParagraphContent>)`、`SoftBreak`、未知行内项 |
| `TextFlow` | `ParagraphContent::Text` 或 Math `Text(TextFlow)` | 有序 Run 片段及其属性、语言；不含 Math 节点或块级布局。已知 Run 上的未知字段按 `.cdoc` 当前 schema 报错 |

页面角色组织 Block 流；Paragraph block 持有 `Vec<ParagraphContent>` 并负责段落级排版。Section 等容器 Block 持有 `Vec<Block>`，可通过 Paragraph 子项承载行内内容；其他 Block（例如 Align 或 Table/Figure 等容器块）只有在其内部模型显式提供 ParagraphContent、MathContent 或等价 inline-capable 流时才承载 Inline。Inline 可复用在 Paragraph 及这些内层流中，但不能越过宿主定义直接插进任意 Block 序列。公式文本项和正文 `ParagraphContent::Text` 共用同一种 `TextFlow`，但公式文本项不获得段落折行、段落前后间距或块级身份。`InlineEnvironment<Child>` 的子项类型由宿主流决定：正文包装使用 `ParagraphContent`，数学流包装使用 `MathContent`。正文格式树编辑与 InlineMath 根层提升由各自宿主适配器处理；共用 TextFlow 文本/格式操作、Run 范围替换和字素原语，不将两种节点枚举抹平成无类型数据。数学节点的分子、分母、上下标等固定槽位各自持有 `MathFlow`；槽内文本和 MathNode 不得提升到 Paragraph 层，只有 InlineMath 根流及其格式包装子树中的 TextFlow 可按 Paragraph 宿主规则提升为相邻 ParagraphContent。Run 边界和行内环境边界不改变宿主 UTF-8 偏移或跨节点字素分段。InlineMath 创建及从源码导入时执行根层提升；具体事务规则见[数学公式](../math.md#宿主边界与拆分)。

共享结构消除重复文本与格式语义，不自动构成性能保证。正文 TextFlow 与 MathFlow TextFlow 共用范围编辑、格式树拆分合并和字素原语；各自宿主适配器解析物理路径、校验元数据并提交对应历史事务。MathEdit 只为固定操作数槽位与公式焦点管理提供宿主策略；临时 TeX 草稿和位置映射仅用于源码编辑，不参与普通文本操作或文档持久化。实现成本是否下降、局部事务是否减少分配，需用代表性基准验证，不能据此宣称性能收益。

### 内容形状与空容器

打开和保存保留合法内容的原始形状和节点 ID。编辑事务可以在变更触及的局部范围归并无语义的空 Run 或相同样式的相邻 Run，归并条件见[文本与实现边界](#文本与实现边界)。跨 Run 和相邻 TextFlow 的拼接字素使用同一宿主停靠表。带语言、显式格式或扩展元数据的内容在判断形状等价前须保留其语义。

行内包装的类型、ID、模板引用和直接属性确定活跃宿主。合法的相邻或嵌套包装保持各自身份。重合边界按[共享光标仲裁](block-interaction.md)合并同位置的移动步骤，控制选择和格式继承仍可区分不同宿主。

| 容器 | 持久化约束 | 编辑入口 |
| --- | --- | --- |
| `Document.body` | 保存有序 Block 序列 | 新建文档含一个空 Paragraph。打开可编辑会话需要能定位到首个 Paragraph，包括标题或单元格段落。没有该落点时返回明确的文档错误。 |
| Section、Custom | `children` 可为空，标题独立可选 | 有标题时可进入该段。标题和正文都没有可达位置时，普通方向键跳过，结构范围仍可包含该块。 |
| `InlineEnvironment` | `children` 可为空 | 空包装可有内部停靠。光标、格式输入、删除由行内宿主协议决定。 |
| Equation、InlineMath、Align cell | 各自持有带稳定 ID 的 `MathFlow`，根内容可为空 | 空流根有公式内部停靠。显式 Placeholder 与空流可共用空槽几何，存储身份和必需、可选槽导航按[数学语义](../math.md)处理。 |
| Align | 行或 cell 序列可为空 | 可入位置来自首末实际 cell。整块没有 cell 时，尝试进入内部返回位置错误，块边界仍保留结构身份。 |
| Table | 至少一行一列，各行同宽，每格至少一个 Block | 清除单元格最后一个块的编辑事务用空段落补位。几何和可编辑范围见[表格](../tables.md)。 |

### 编辑命令与内容插入

“行内内容插入”描述的是编辑操作，不是第三类节点或容器。普通文本输入在光标/选区处更新 ParagraphContent；`\newline` 与 Shift+Enter 插入 `SoftBreak`，保留 Paragraph；Enter 与 `\newparagraph` 执行段落拆分，在所属块流中创建新的 Paragraph wrapper。`\section` 的段落转换和 Section title 语义见[块环境模型](document-environments.md)；Section children 仍由块流持有。命令模式、按键入口和补全规则由[命令输入](../command-input.md)定义；节点本身及其持久化语义仍由本文定义。

`Run.props` 和 `Paragraph.props` / `Paragraph.layout` 保存直接属性；Run 与 Paragraph 是属性的承载对象，不是格式环境。`ParagraphContent::Text(TextFlow)` 持有普通文字内容。粗体、斜体、局部字体和下划线的载体及语义适配见[环境视图](environment-views.md)，格式命令见[文字格式语义](../text-formatting.md)。InlineEnvironment kind、稳定存储名称和模型节点集中定义于 `caret-doc/src/model/inline_environment.rs`；Run 属性及其允许格式由文档模型校验；`caret-layout/src/shaping.rs` 将环境和 Run 直接属性投影为排版样式，文档模型不依赖 Parley，也不负责选字体或塑形。格式树及直接属性只能由 Rust 编辑会话事务修改，QML 不维护副本。

Rust 文件按数据职责和编辑职责对应：

```text
crates/caret-doc/src/model.rs           文档根 DTO 与公开导出
crates/caret-doc/src/model/block.rs     Block、块环境、显式分页
crates/caret-doc/src/model/table.rs     Table、行、单元格与单元格块序列
crates/caret-doc/src/model/paragraph.rs Paragraph 与段落直接布局覆盖
crates/caret-doc/src/model/run.rs       Run 与 Run 直接属性
crates/caret-doc/src/model/inline.rs    TextFlow、ParagraphContent / MathContent 与软换行
crates/caret-doc/src/model/inline_environment.rs 行内环境类型、kind 注册及存储能力
crates/caret-engine/src/editing/        命令会话、事务和文档编辑
crates/caret-structure/src/atoms/       段落/标题与块环境等结构原子
crates/caret-structure/src/index.rs     标题大纲语义与导航索引
crates/caret-structure/src/physical.rs  物理节点父链、slot 与文档顺序查询
```

## 页面层级与内容块形态

页面组合高于内容块形态。概念上文档按顺序包含同一种 `PageContent`，由 `role` 区分 `BodyPage` 与 `TitlePage`；两者共用有序子块。`BodyPage` 是连续正文流，`TitlePage` 从新页开始且可继续流到后续物理页。分页器产生的物理页面/片段不是逐页持久化节点。`PageSection` 只保存页面尺寸、方向、边距等版式设置。

页面组合内部使用以下通用内容块形态。它们描述结构，不代表当前视觉行数，也不替代领域节点 kind：

| 通用内容块形态 | 领域结构映射 | 说明 |
| --- | --- | --- |
| `Paragraph` | 普通段落 | 正文段落，可按宽度折行 |
| `SingleLine` | Heading、Equation；后续 `Title` | 一个语义块，不承诺视觉排版只占一行；`Title` 只表达标题，Equation 按单行公式语义处理 |
| `MultiLine` | 块环境、Align | 一个容纳多个子项或显式多行内容的语义块 |
| `Table` | Table（已实现） | 独立结构块；行/单元格见文档树与结构 |
| `Figure` | 后续 Figure | 独立的非文本结构 |

页面角色与内容块形态是正交层级。页面角色组织页级内容；Paragraph 承载行内内容并决定段落折行，`SingleLine` 只是语义分类，不保证窄页面上只有一条视觉行。

`Title` 属于 `SingleLine` 内容块；`TitlePage` 是 `PageContent` 的一种 role，不是物理页或 `PageSection`。TitlePage 与 BodyPage 共用块模型，页级约束由分页布局兑现；标题页与显式分节能力尚未接入时，不应据此宣称已经可编辑或可导航。`PageSection` 只表示纸张、方向和边距等分页配置，与用户可见的环境分开。

Heading、Section、Custom 等具体领域语义由结构索引保留，快照提供稳定语义 kind，界面按当前 UI 语言翻译；通用类别仅用于布局/导航分类，不替代状态栏的语义标签。`Title` 后续映射为 `SingleLine`；`TitlePage` 是更高层的 `PageContent` 页面角色；Equation 已映射为 `SingleLine`，Align 已映射为 `MultiLine`；Table 已进入结构索引并映射为 `Table`；Figure 在对应节点接入后映射。`InlineMath` 留在 Paragraph 内，不单独进入块结构栈。索引如何维护这些语义见[结构导航](../structure-navigation.md)。

页面组合的语义草案（不是当前 DTO 字段或 `.cdoc` JSON schema）：

```text
Document
├── 页面组合（有序语义序列）
│   └── PageContent { role: BodyPage | TitlePage, children: 有序子块 }
│       ├── BodyPage：连续正文角色，可跨多个物理页
│       └── TitlePage：从独立页开始的标题页角色，内容可延续到后续页
│           ├── Title { paragraph: Paragraph }           # 可选的单行标题内容块
│           ├── Author                                    # 可选内容；数量/元数据绑定待定
│           ├── Date                                      # 可选内容；数量/元数据绑定待定
│           └── 其他允许的通用内容块
├── globalSettings: DocumentSettings { theme, language, fonts, defaultStyles, formatOverrides, ... }
└── pageSections: Vec<PageSection>                      # 页面尺寸、方向和边距等版式设置
```

持久化 DTO 是 `Document { global_settings, body: Vec<Arc<Block>>, page_sections }`；`PageContent` / `BodyPage` / `TitlePage` 是页面组合概念，不作为文档节点持久化。是否为未来页面组合新增 DTO 字段或节点，需在实现任务里评估兼容和编辑成本，不由概念图预设。M0 的 `pageSections` 恰有一个元素，覆盖整份 `Document.body`；首版不支持在文档内部切换纸型、方向或边距，多节范围与显式分节节点以后另行设计。

`PageContent` 是统一的页面组合类型；`BodyPage` 与 `TitlePage` 是不同 `role`，不是两套节点类型。`Title` 是可放在任一页面角色中的 `SingleLine` 内容块。标题页可以自然分页，不为塞进单个物理页而强行缩放或裁切。Author/Date 是否允许重复、是否绑定文档元数据，尚未决定。

```text
Document { body: Vec<Arc<Block>>, pageSections, globalSettings }
Block = Paragraph | Environment(BlockEnvironment) | Equation | Align | Table | ExplicitBreak | Opaque
Paragraph { id, language?, layout?, inlines: Vec<ParagraphContent>, markStyle, props }
ParagraphContent = Text(TextFlow) | Math(InlineMath) | Environment(InlineEnvironment<ParagraphContent>) | SoftBreak | Opaque
TextFlow { runs: Vec<Run> }
Run { text, language?, props }  # text 保留原始 Unicode 码点序列
InlineEnvironment<Child> { id, kind, definitionId?, props, children: Vec<Child> }

BlockEnvironment { id, kind, definitionId?, props, alignment?, title?: Paragraph, children: Vec<Arc<Block>> }
Table { id, rows: Vec<TableRow>, alignmentRanges?: Vec<TableAlignmentRange> }
TableAlignmentRange { axis, start, end, alignment }
TableRow { id, cells: Vec<TableCell> }
TableCell { id, alignment?, blocks: Vec<Arc<Block>> }
Equation { id, mathTree }
Align { id, rows: Vec<MathAlignRow> }
MathAlignRow { id, cells: Vec<MathTree> }
MathTree { schemaVersion, root: MathFlow }
MathFlow { id, content: Vec<MathContent> }
MathContent = Math(MathNode) | Text(TextFlow) | Environment(InlineEnvironment<MathContent>) | SoftBreak | Opaque
MathNode { id, kind, text?, attributes, children: Vec<MathFlow> }
```

Rust 的正文、块环境子项和单元格内容共享块引用，序列化依然是原有的有序块对象数组。Rust 构造调用方可对 `Block` 使用 `.into()`，读取可用 `as_ref()` 匹配变体，修改则先定位目标槽位再调用 `Arc::make_mut`。

图中列的是目标 `caret-doc` DTO；已知 DTO 不保存未知字段载体，只有 `Opaque` 保存未知节点类型的原始数据。`CodeSpan`、`Title`、`Figure` 和页面组合仍为规划概念；`Table` 已持久化并进入文档树。每个 DTO 的可选字段默认值与 JSON 编解码细节以对应 Rust 结构定义为准。


块环境编辑规则见[块环境模型](document-environments.md)；行内载体和两层环境适配见[环境视图](environment-views.md)；格式解析和直接属性规则见[文字格式语义](../text-formatting.md)。

## 文本与实现边界

Run 文本在插入、打开和保存时保留原始 Unicode 码点序列，不隐式转成 NFC 或 NFD。搜索/比较如需规范化，使用独立的规范化视图，不回写或替换文档正文。相邻 Run 的 `language` 与 `props` 完全相同时，编辑器可在受影响的局部范围合并它们；这些边界不代表光标停靠点。没有文本且无显式属性/语言的默认 Run 是无语义占位，可在局部编辑归一化时移除；不能合并格式不同的 Run，也不在打开文档时重写整棵内容树。已知 Run 结构上的未知字段在打开边界拒绝，不进入编辑模型。

物理分页和页内片段是排版结果，引用原始文档范围；显式分页符才是文档内容。文字或度量变化使受影响布局失效，全局度量变化可触发完整分页，纯绘制属性只刷新绘制，只有影响大纲语义的变化才更新结构索引。异步布局快照携带单调 `documentGeneration`，过期结果不能覆盖新状态。布局失效与缓存策略见[增量排版](../incremental-layout.md)。

编辑会话的候选、预览和检查点可共享正文与索引。获取共享正文或段落索引的可变访问时，当前会话分离副本。因此预编辑候选更新可以只修改组字状态，预览会话在准备写入正文时才分离正文。文档 DTO 仍以 `Vec` 持有子节点，写入共享正文可能复制整棵树。超长 Paragraph 与宽子项容器的优化依据 013 基准测量决定。
