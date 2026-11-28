# 对齐宿主与同一行分区的独立评估

**Mode:** Architecture Audit

**Scope:** 任务 107 的命令、存储、布局、历史和画布投影

**Health Score:** 90/100

独立审查建议保留统一的命令路由、分宿主管理的布局和表格的稀疏继承。评分扣除两项交互可预测性的 Warning，各 5 分。评估覆盖任务涉及的模块，未依据未知的团队分工打分。

## Module Dependency Graph

```mermaid
graph TD
    App[caret-app 与 Qt 快照投影] --> Engine[caret-engine 编辑和布局编排]
    App --> Doc
    Engine --> Doc[caret-doc 宿主和存储]
    Engine --> Structure[caret-structure 结构路径和索引]
    Engine --> Layout[caret-layout 行框和物理放置]
    Engine --> Math[caret-math 公式测量]
    Structure --> Doc
    Layout --> Doc
    Layout --> Grid[caret-grid-layout]
    Math --> Doc
    Math --> Grid
    classDef healthy fill:#51cf66
    classDef warning fill:#ffd43b
    class Doc,Structure,Math,Grid healthy
    class App,Engine,Layout warning
```

依赖按 crate 的实现和调用点核对。命令与历史在 Rust 持有状态，应用只发布新版快照，Qt 使用相同几何绘制光标、选区和背景。段落/单元格、显示公式以及命令入口都有可独立测试的边界。未发现本链路的反向依赖。

## 外部对照

| 对象 | 一手资料中的机制 | 对 Caret 的判断 |
| --- | --- | --- |
| 块与容器 | Typst 的 `align` 作用于块，嵌套内容可覆盖外层。W3C CSS Text 将行盒中的文字对齐定义为块容器的可继承属性，并区分物理左右和文字方向的起始侧。 | 独立对齐块可复用结构宿主，Section 和单元格可以把对齐作为自己的状态。未设置时保留文字方向的默认行为。Caret 对显式超宽行保留物理锚点，是本项目的排版选择。[Typst Align](https://typst.app/docs/reference/layout/align/) · [CSS Text §6.1](https://www.w3.org/TR/css-text-3/#text-align-property) |
| 同一行分区 | Typst 使用弹性水平空白，Writer 用制表位，ODF 的段落制表位定义了左、中、右和字符对齐。Knuth–Plass 区分内容盒和可伸缩的间距。 | 同一行可通过生成间距实现分区，逻辑文本偏移保持稳定。与标准制表位相比，Caret 的标记由命令写在文本范围上。应明示可兑现的视觉范围，并保留 Unicode 的逻辑顺序与断行。 [Typst 同行对齐](https://typst.app/docs/reference/layout/align/#alignment-within-the-same-line) · [Writer 制表位](https://help.libreoffice.org/latest/en-GB/text/shared/guide/tabs.html) · [ODF §17.8、§19.519.3](https://docs.oasis-open.org/office/OpenDocument/v1.3/os/part3-schema/OpenDocument-v1.3-os-part3-schema.html) · [Knuth–Plass 原论文](https://doi.org/10.1002/spe.4380111102) · [Unicode UAX #9](https://www.unicode.org/reports/tr9/) |
| 显示公式 | `amsmath` 分别定义单个显示公式和共享对齐点的公式组。Typst 的数学对齐标志建立交替对齐的共享列。 | 保留 Equation 和 Align 的独立数学语义，复用测量后的网格放置。`points.rs` 管宿主放置，公式列宽由数学布局测量。独立对齐块只含一个段落，直接选择 `AlignmentPoints` 时作为单格居中。 [amsmath §3.2、§3.6](https://www.ams.org/arc/tex/amsmath/amsldoc.pdf) · [Typst 数学对齐点](https://typst.app/docs/reference/math/) |
| 表格样式 | ODF 的单元格直接样式优先于行、列和缺省样式。SpreadsheetML 能为连续列定义默认样式，覆盖后续分配的单元格。 | Caret 的格、行、列优先顺序与 ODF 一致。用半开区间保存同轴规则，增删时调整边界，避免扩展成逐格重复数据。这些规范未给 Caret 的编辑命令或区间边界插入行为设定要求。 [ODF §19.730.13](https://docs.oasis-open.org/office/OpenDocument/v1.3/os/part3-schema/OpenDocument-v1.3-os-part3-schema.html) · [SpreadsheetML Column](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.column?view=openxml-3.0.1) |

## Findings

### 🟡 Warning

**[R6] Accidental Complexity — 命令候选未预告作用范围 (Warning)**

**Symptom** 同一个 `\right` 候选在空正文创建块，在非空正文设置接下来输入的文字，在 Section 光标下修改容器，选中该节部分正文后修改行内分区。候选的显示名称相同。见[作用范围解析](../../crates/caret-engine/src/editing/session/alignment.rs)和[候选注册](../../crates/caret-engine/src/editing/command_registry.rs)。

**Source** *The Mythical Man-Month* — Conceptual Integrity。

**Consequence** 同一节里收起选区和拖出文本选区，预期的改动范围不同。用户目前只在提交后从版面或撤销结果感知范围。

**Remedy** 后续可以在命令候选的描述显示由 Rust 解析出的目标。保留统一命令与现有存储字段。

**[R4] Domain Model Distortion — 已保存的行内分区可能按自然流投影 (Warning)**

**Symptom** `helpers/inline.rs` 按行测量正向空间，双向文字、行内对象、跨行范围、竞争同一行和空间不足可能只保留原始几何。窄宽测试验证文档偏移稳定。当前候选和快照没有单独展示回退状态。见[行内布局](../../crates/caret-layout/src/alignment/helpers/inline.rs)。

**Source** *A Philosophy of Software Design* — Information Hiding。

**Consequence** 在窄表格里设置行内右对齐，命令可以保存成功，当前宽度下视觉位置仍与原来一致。只看当前画布难以辨别标记缺失和标记保留但暂时放不下。

**Remedy** 保持保守投影和单一几何来源。若界面需要解释回退，可以随有效布局提供派生状态，避免新增第二份持久化状态。

## Summary

优先保留宿主与物理策略的分层，以及独立的表格规则。后续最有价值的交互改进是让用户知道命令改到哪个对象，以及已选分区是否在当前行生效。性能与工作区验证记录在任务 107。[任务 107](../task/107-shared-block-alignment.md)
