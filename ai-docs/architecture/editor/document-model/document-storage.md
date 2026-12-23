# `.cdoc` 存储格式

更新日期：2026-12-23。本文是原生文件信封、兼容和原子写入语义的权威定义。持久化节点结构见[文档树与结构](document-structure.md)。文档范围和任务状态见[架构总览](../../README.md)与[任务索引](../../../task-index.md)。

`requiredFeatures` 使用稳定的 `caret.` 命名空间。下表定义各能力的语义与声明规则；已发布的能力 ID 语义不可变。

## 能力登记

编码器始终声明 `caret.paragraph.layout-settings`、`caret.text.default-font-size` 与 `caret.paragraph.content-flow.v1`；数学树使用 MathFlow 时声明 `caret.math.content-flow.v2`。其余已知能力按文档实际内容推导。

| ID | 能力 |
| --- | --- |
| `caret.env.bold` | 行内粗体环境 |
| `caret.block.alignment.v1` | 独立对齐块、行内分区、段落与容器显式对齐，以及表格行列规则。 |
| `caret.font.family-preferences` | 文档字体族偏好 |
| `caret.paragraph.layout-settings` | 段落排版设置 |
| `caret.env.explicit-format-state` | Bold/Italic 环境中显式的 `enabled` 状态，包括局部关闭及重新开启 |
| `caret.env.font` | 行内字体族环境 |
| `caret.env.italic` | 行内斜体环境 |
| `caret.env.section` | 块级章节、层级计数和生成标签 |
| `caret.env.custom` | 块级可嵌套、可命名自定义容器 |
| `caret.env.templates` | 主题中的声明式环境模板、同 kind 变体和实例选择 |
| `caret.env.inline-text-templates.v1` | 行内文本环境主题模板的 kind 映射、默认属性、命名变体和实例覆盖解析 |
| `caret.math.align` | 多行对齐公式 |
| `caret.math.equation` | 单行显示公式 |
| `caret.math.inline` | 行内公式 |
| `caret.math.syntax.v1` | 当前数学语法子集 |
| `caret.text.default-font-size` | 文档默认字号 |
| `caret.text.language-tags` | BCP 47 文档/段落/Run 语言标签 |
| `caret.text.underline` | Run 直接下划线属性 |
| `caret.table.v1` | `Table`/`TableRow`/`TableCell` 结构与单元格通用块序列 |
| `caret.theme.snapshot` | `.cdoc` 内嵌文档排版主题快照 |

`requiredFeatures` 按字节序去重排序；除编码器始终声明的基础能力外，只列文档实际使用的能力。读取器发现未知能力时只读打开；能力 ID 的语义在发布后不可变，语义不兼容时使用新 ID 或提升 `.cdoc` 主版本。

`caret.block.alignment.v1` 的新读取器继续支持未声明该能力的旧文档。旧版严格检查表格节点和单元格字段，含 `Table.alignmentRanges` 或 `TableCell.alignment` 的文档可能在进入安全预览前被拒绝。独立对齐块保存 `kind: "alignment"` 及 `alignment`，行内对齐分区保存 `kind: "alignment"` 及 `props.alignment`。`alignmentPoints` 可以保存在独立对齐块中。Equation 和 Align 的固定策略由布局决定。

Page 与 Inline 自定义环境分别使用 scope 专属的必需能力标识；`caret.env.custom` 的语义限定为块级自定义容器。

### 行内文本环境模板

主题快照中的 `defaultInlineEnvironmentTemplates` 是 kind 到模板 ID 的映射，例如 `{"bold":"body-bold"}`。映射所指的 `environmentTemplates[templateId]` 必须是对象，且含与映射 kind 相同的 `baseKind`；可选 `props` 提供该 kind 的默认属性，`variants` 是以稳定 variant ID 为键、以属性对象为值的映射。Bold/Italic 只接受布尔 `enabled`，Font 只接受非空字符串 `fontFamily`。模板顶层只接受 `baseKind`、`props`、`variants`；不支持的字段、错误类型、缺失模板或不匹配的 `baseKind` 都使当前版本文档校验失败。

行内环境实例的 `definitionId` 指向其 kind 默认模板中的 variant ID；解析顺序为 kind 默认模板 `props` → variant `props` → 实例 `props`。未设置的字段继续继承外层环境。Bold/Italic 最终仍未设置时默认为启用；空白实例 `fontFamily` 作为未指定处理。该契约由 `caret.env.inline-text-templates.v1` 标识，读取器要求显式声明此能力；不识别它的旧程序必须按未知必需能力进入只读安全预览。Caret 初期不实现旧 `caret.env.templates` 行内语义兼容；未声明新版能力但含旧行内 `definitionId` 引用的文档会保留为 `SafePreview`，不可编辑或保存；声明了新版能力但模板无效时则拒绝打开。

### 内容流能力

| ID | 能力语义 | 声明规则 |
| --- | --- | --- |
| `caret.paragraph.content-flow.v1` | `Paragraph.inlines` 与 InlineEnvironment 子项使用 `ParagraphContent` 混合序列 | 所有文档恒定声明 |
| `caret.math.content-flow.v2` | MathTree schema v3 使用 MathFlow，包含 MathNode、TextFlow 与数学环境包装分支；TeX 草稿与源码映射不属于持久节点 | 含 MathTree 的文档声明，包括不含 TextFlow 的纯数学树 |

读取器不把旧的临时 inline、字符串 `TextContent` 或 MathTree schema v2 转换成新 schema，也不提供迁移器；这些已知废弃格式在文档打开边界拒绝加载，不能作为不透明节点或只读预览保留。未知但可安全隔离的节点仍可进入不透明预览，未知必需能力则使文档只读打开。新数学 schema 由版本与必需能力共同标识；缺少声明或仍带旧源码字段的树按格式错误拒绝，旧字段不得通过 `extra` 回写。

### 表格能力

`caret.table.v1` 覆盖 `Table`、行、单元格以及单元格 `blocks` 中的通用块序列；单元格内容与正文同构，可递归包含 Paragraph、BlockEnvironment、Equation、Align 与嵌套 Table。表格节点、行、单元格都持有 `NodeId`，并在解码时严格拒绝未知字段；行数、列数、单元格非空、矩形行列与表格嵌套上限由文档校验拒绝，不降级为 Opaque。含表格的文档必须显式声明 `caret.table.v1`；不认识的旧程序按未知节点类型进入只读安全预览。第一版不序列化单元格合并、列宽、行高、边框或布局缓存。

表格可用 `alignmentRanges: [{"axis":"column","start":1,"end":2,"alignment":"center"}]` 将第二列设为居中。`axis` 为 `row` 或 `column`，`start` 与 `end` 为零基半开区间端点。无规则时省略字段。同一轴区间不可重叠，字段不会为区间所覆盖的单元格逐个写入。

## `.cdoc`

原生文件是 UTF-8 JSON。

```json
{
  "format": "caret",
  "version": 1,
  "requiredFeatures": [
    "caret.paragraph.content-flow.v1",
    "caret.paragraph.layout-settings",
    "caret.text.default-font-size"
  ],
  "media": [],
  "document": {}
}
```

- `format` 必须是 `caret`，否则拒绝。
- `version` 是正整数。只有不兼容变化才加一：删字段、改语义、增加旧程序无法跳过的枚举，或**在已冻结的已知对象上新增字段且要求旧读取器返回明确版本错误而非字段错误**。同版本仅可在不破坏旧读取器契约（例如尚未对外发布的内部演进）或仅使用预留扩展位时演进，不为预留而开放全局未知字段，也不空升版本。
- 版本更高：拒绝打开，提示更新程序，不猜测内容。
- 已发布的较低版本：在内存里逐级迁移，保存时写成当前版本（当前有效主版本为 `1`，尚无已发布的历史正式主版本）。未发布的早期开发格式不承诺迁移；043 的临时 inline、字符串 `TextContent` 与带持久 TeX/sourceMap 的双表示 MathTree 属于已知废弃格式，按上一节拒绝打开，不转换也不进入不透明预览。
- 每个主题快照另有主题格式版本。所有版本都按已知主题结构严格解码，未知字段按格式错误拒绝。未知版本或缺失迁移器进入只读安全预览；已知字段与值保留。仅对已有完整迁移器的快照执行迁移，在临时副本上校验所有引用，成功后才替换内存快照。
- `requiredFeatures` 是可选的顶层字符串数组，缺省为空。编码器始终声明 `caret.paragraph.content-flow.v1`、`caret.paragraph.layout-settings` 与 `caret.text.default-font-size`，其他已知能力按文档内容推导；当前程序不认识其中任一项时不得宣称文档已被正确打开：若能可靠定位未知数据，则进入标注清晰的只读安全预览，未知内容原样保留并占位；若未知能力可能改变解析边界且无法可靠定位，则拒绝预览。安全预览禁用保存和会遗漏不透明内容的复制/导出。能力标识及其语义的唯一登记表由本文维护；节点语义见[文档树与结构](document-structure.md)和[环境模型](document-environments.md)。
- 已知信封与文档结构严格按当前 schema 解码；遇到未知字段即报格式错误，不提供同版本向前兼容，也不通过 `extra` 或 `flatten` 保留。`MathTree.schemaVersion` 与当前版本不匹配（含更高版本）同样按格式错误拒绝，不做向前兼容，不进入 Opaque 或只读安全预览。未知节点类型（无法解释的 `type`、`kind`、`scope` 等结构变体）仍按文档结构契约作为 Opaque 原样保留；版本与节点检查只沿当前已知结构路径进行，Opaque 载荷内部不递归解释。未知必需能力仍按本节规则进入只读安全预览。早期开发格式不构成兼容承诺。
- 已知数学载体因含未知节点而整体保留为 Opaque 时，仍将载体及其已知结构路径上的节点 ID 纳入文档级唯一性检查。未知节点的载荷内部不参与 ID 登记。
- 媒体放在 `media` 数组里，用 id 引用，内容是 base64。单个媒体超过 32 MiB 就拒绝插入。更大的外链不在第一版里。
- 读写均允许最多 512 层 JSON 对象或数组嵌套，从最外层信封起计数，也包含不透明节点的载荷。字符串内容不计入深度。读取器在重试深层解析前检查上限，并使用有界的独立线程栈。文档树、表格和数学树仍分别执行模型深度校验。

保存先写同目录临时文件，`sync_all` 同步文件内容，再通过 `rename` 原子替换目标。`rename` 是提交点，调用方必须区分三种结果：

1. **未提交（替换前失败）**：写临时文件、文件同步或 `rename` 失败时清理临时文件，原文件保持不变；不推进内存 clean 状态或保存批次摘要，也保留现有恢复副本。
2. **已提交且按平台已完成同步**：`rename` 成功且平台目录同步（Unix 下对父目录执行 `sync_all`；非 Unix 平台当前不执行父目录同步）返回成功。推进内存 clean 状态与批次摘要，并按现有规则清理对应恢复副本。
3. **已提交但持久性未确认**：`rename` 已成功，但随后的父目录同步失败。仍按“已提交”处理（返回 `DocumentWriteOutcome { durability_warning: Some(...) }`），推进批次摘要与 clean 状态，不改报未保存或自动重写；如需向用户提示崩溃持久性风险，应使用非阻塞警告而非失败对话框。

### v1 演进规则、版本轴与兼容矩阵

`.cdoc` 同时存在四条独立演进的版本轴，禁止混用：

| 版本轴 | 字段 | 当前值 | 变更触发条件 |
| --- | --- | --- | --- |
| 文档格式版本 | 顶层 `version` | `1` | 信封或已知对象发生不兼容变更，或需要在已冻结已知对象上新增字段并让旧读取器给出明确版本错误 |
| 主题快照版本 | `document.globalSettings.theme.formatVersion` | `1` | 内嵌主题快照结构或语义变更；未知版本仍严格校验已知字段，进入 `SafePreview` |
| 能力声明 | 顶层 `requiredFeatures` | `caret.*` 集合 | 标识已有结构/语义组合的使用；已发布能力 ID 语义不可变，不能单独绕过已知对象的严格字段检查 |
| 数学树版本 | `MathTree.schemaVersion` | `3` | 数学树结构或编码变更；不匹配（含更高版本）直接 `Reject` |

> **关键边界**：`open_raw` 在进入 `SafePreview` 判定之前，先将整份文档反序列化为严格拒绝未知字段的 `CdocFile`。因此，**给已冻结的 v1 已知对象新增“可选字段”，即使作者同时写入了新的 `requiredFeatures`，旧 v1 读取器仍会将其 `Reject` 而不会自动保留或预览**。可安全隔离的同版本向前扩展仅限于**预留扩展位**（未知的 `type`、`kind`、`scope` 节点变体，或不含已知对象未知字段的新 `requiredFeatures`）。

| 场景 | 打开结果 | 原因 / 说明 |
| --- | --- | --- |
| 同版本（v1）且全部已知能力与节点 | `Editable` | 正常编辑与保存；`required_features` 由文档派生 |
| 同版本 + 未知 `requiredFeatures`（无未知字段） | `SafePreview` | `PreviewReason::UnsupportedRequiredFeature` |
| 同版本 + 已知对象未知字段（无论是否可选或声明未知能力） | `Reject` | `DocumentError::InvalidDocument`（严格字段校验先于 `SafePreview`） |
| 同版本 + 未知顶层块 / 未知行内节点（可隔离） | `SafePreview` | `PreviewReason::UnsupportedNodeKind`，保留为 `Opaque`（载荷内部不参与 ID 登记） |
| 同版本 + 已知数学宿主（Equation/Align/InlineMath）内含未知节点 | `SafePreview` | 宿主整体保留为 `Opaque`（宿主及其已知结构路径参与 ID 唯一性检查） |
| 未来文档版本（`version > 1`） | `Reject` | `DocumentError::UnsupportedDocumentVersion(v)` |
| 历史开发格式或更低版本（`version < 1`、退役数学能力、`MathTree.schemaVersion != 3`） | `Reject` | `UnsupportedDocumentVersion` 或 `InvalidDocument` |
| 未知主题快照版本（`theme.formatVersion != 1`） | `SafePreview` | `PreviewReason::UnsupportedThemeVersion`（已知字段仍严格校验） |

桌面端安全预览 UI 落地仍沿用任务 032，本文只定义格式与打开边界语义。

### 重复 JSON 成员与 `Opaque` 保留语义

- **重复 JSON 成员（当前现状）**：读取边界通过 `serde_json::Value::deserialize` 解析输入。`serde_json` 的对象映射在 `Value` 阶段按出现顺序合并同名键（last-wins），后续类型与严格字段校验无法发现重复成员。若后续需要严格拒绝歧义对象成员，应在 `Value` 物化前引入流式 `serde::de::Visitor` 并统一覆盖浅/深读取路径。
- **`Opaque` 保留语义**：`OpaqueNode` 通过 `serde_json::Value` 保留 JSON **语义值**（键集合、数组顺序与值类型），**不承诺保留原始字节**（对象键顺序、空白缩进、数字字面量写法与 Unicode 转义序列）。
- **读取只读与写入规范化分离**：`open()` 是纯内存只读操作，打开后（无论 `Editable` 还是 `SafePreview`）绝不会自动覆盖原文件；“规范化往返断言”（`requiredFeatures` 按字节序去重排序、`open → write → open` 语义一致）仅适用于显式写入路径。

畸形 JSON 返回错误，不 panic。

当前直接属性按载体校验。属性映射中的键名也属于当前 schema。

| 载体 | 当前值域 | 消费方 |
| --- | --- | --- |
| `Run.props` | `underline: true` 或省略。读入 `false` 时删除该键 | 正文与公式文本的装饰和编辑 |
| `Paragraph.props` | 可省略的 `outlineLevel`，取 1 到 9 的整数 | 结构索引与大纲 |
| `Paragraph.markStyle` | 空对象或省略 | 空行的排版度量 |
| `InlineEnvironment.props` | Bold、Italic 用布尔 `enabled`，Font 用字符串 `fontFamily`，Alignment 用 `left`、`center`、`right` | 格式继承和对齐 |
| `BlockEnvironment.props` | Custom 支持不超过 128 字符的非空 `displayName`，禁止控制字符。Section、Alignment 使用空对象 | 结构索引和块布局 |
| `PageSection.props` | `paperSize` 取 `a4` 或 `a3`，`orientation` 取 `portrait` 或 `landscape`，`marginsPt` 的四个方向均为点值 | 页面几何 |
| `MathNode.attributes` | 每个 kind 各有固定键和值域，操作数须符合[数学节点结构](../math.md) | 公式布局、编辑和能力推导 |
| `ExplicitBreak.kind` | 缺省、空字符串或 `page` | 分页 |

每个发布过的版本留一份夹具：读、写、再读必须相等；更高版本必须报错。本文的版本迁移契约适用于已发布格式；未稳定发布的早期开发分支不构成兼容承诺。

### Rust 构造器迁移

更新 `caret-doc` 调用方时，从字面量及模式中移除空的 `extra` 字段。可继续用 `Document::blank()` 和 `Paragraph::empty(id)` 创建新内容。受影响的类型如下：

- 文档与存储为 `CdocFile`、`Document`、`DocumentSettings`、`PageSection` 和 `Media`。
- 正文为 `BlockEnvironment`、`ExplicitBreak`、`InlineEnvironment`、`Paragraph`、`ParagraphLayoutStyle`、`ParagraphLayoutOverrides`、`Run`、`TextFlow` 和 `SoftBreak`。
- 公式为 `MathTree`、`MathFlow`、`MathNode`、`InlineMath`、`Equation`、`Align` 和 `MathAlignRow`。

自然行距使用 `ParagraphLineSpacing::Natural {}`。`Multiple`、`AtLeast`、`Exactly` 分别只填写 `percent`、`min_centipoints`、`centipoints`。`caret-math` 的 `MathLossReason::ExtraField` 分支已移除，匹配该枚举的调用方可删除对应分支。

已知节点的业务数据使用声明的字段，例如 `Run.props` 或 `MathNode.attributes`，并遵守上表的值域。检查未知字段拒绝行为的 Rust 测试应提供原始 JSON 并断言解码错误。

现有 `.cdoc` 文件继续按原 schema 读取。未知节点走 `Opaque` 路径。主题快照的所有版本都拒绝未声明字段；未知版本的快照以已知字段保留在只读预览中。
