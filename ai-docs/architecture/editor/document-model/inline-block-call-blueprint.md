# Inline / Block 调用链：现状与目标蓝图

审查基线：0afd969a（#267）。下文区分源码现状和建议，不改变 CDoc 存储协议。相关：[内容职责链路](content-code-path.md)、[块宿主交互](block-interaction.md)、[数学公式](../math.md)。

## 当前调用链

```mermaid
flowchart TD
    C["命令行候选 / Session 命令"] --> B["Bold：根据有效样式决定开关"]
    C --> F["行内 Font：校验字体族"]
    B --> I["InlineEnvironment / format_flow_range"]
    F --> I
    I --> P["ParagraphContent / apply_paragraph_edits"]
    C --> S["Section：带标题与子块的 Block::Environment"]
    C --> E["Equation：带 MathTree 的 Block::Equation"]
    S --> D["有序 Block 列表 / 各自补丁 → finalize_structure_edit"]
    E --> D
    P --> T["Document"]
    D --> T
    T --> A["正文 collect_blocks / 单元格 flatten_cell_layout_blocks"]
    A --> H["正文塑形 / 数学度量 / 单元格局部布局"]
    H --> G["分页与索引 → DocumentLayoutSnapshot → FFI → Qt"]
```

- Bold 与行内 Font 是同一个强类型 InlineEnvironment 家族，共用范围改写原语和正文提交；不同的是 toggle 与 set 策略、属性和校验。格式命令在正文中仍各自编排折叠/展开选区和候选段落。文档默认字体既不在这里，也不应写成行内包装。参见 `editing/session/{command_line,formatting}.rs` 和 `editing/flow_format.rs`。
- Equation 与 Section 是同级 Block，进入相同的有序块列表；它们不是同一种源 payload。Section 的标题是独立 Paragraph，孩子是递归块；Equation 的内容是 MathTree，进出数学焦点有独立规则。块插入分别见 `editing/session/structure/environment_mutations.rs` 与 `editing/session/math_edit/entry_exit.rs`；共享模型见 `caret-doc/src/model/block.rs`。
- 真实分歧：Section 使用 `same_text_position` 判定逻辑折叠；显示公式计划比较完整 anchor/focus。应给同 Story、同偏移、不同 affinity 的输入做契约测试，再决定共享判据；这不是已复现的 GUI bug。
- 正文和单元格仍分别遍历块，重复投影环境标题、子块及继承对齐（`layout/produce.rs` 与 `layout/table_layout.rs`）。Equation/Align 已复用 `measure_math_block`。应共享可证明等价的遍历，不把单元格限制、局部裁切或正文分页合成一个算法。

## 目标蓝图：分叉只保留在语义边界

```mermaid
flowchart TD
    Q["QML / 键盘 / 命令行"] --> N["统一意图入口：确定活动宿主"]
    N --> H["统一定位：Story、选区、字素、容器路径、代际"]
    H --> K{"按意图分派处理器"}
    K --> I["Inline：Bold toggle / Font set → typed style change"]
    K --> B["Block：Section / Equation → typed block payload"]
    K --> M["Math：树结构编辑；显式源码才进行 TeX 转换"]
    I --> X["产生候选 patch、焦点和影响范围"]
    B --> X
    M --> X
    X --> V{"候选校验"}
    V -- "失败" --> R["返回诊断，保留文档、焦点与历史"]
    V -- "成功" --> T["一次提交：树、选区、历史、代际"]
    T --> L{"布局适配：共享源遍历，宿主保留局部规则"}
    L --> P["Inline → 样式区间 / 行内对象"]
    L --> S["Section → 标题段落 + 有序子块"]
    L --> E["Equation / Align → 数学度量 + 显示块"]
    P --> O["稳定顺序 → 分页与几何索引"]
    S --> O
    E --> O
    O --> W["同代快照 → FFI → Qt 绘制、命中、光标"]
```

1. 入口统一成强类型意图和已解析的宿主；不从 QML 重做语义判断，也不引入字符串万能节点。
2. Inline 复用范围准备、候选改写及提交；折叠光标更新会话待输入样式，不伪造文档补丁。数学 TextFlow 复用低层文字操作，固定数学槽位仍有各自语义。
3. Block 可共享候选插入位置和块范围提交，但保留 Section 标题、子块与 Equation 数学焦点。约束一致指事务协议一致，不是要求两者对同一个输入一律接受。
4. 共用块投影只携带身份、容器路径、顺序、Story 和继承样式；正文分页、单元格裁切以及各类型的度量继续在适配器内。数学草稿、索引和快照都是派生物；权威源仍是同一文档树。
5. 验收顺序：先锁定正反选区、同位置不同 affinity、Unicode/IME、根/嵌套/表格、一次撤销和 CDoc 重开；再提取最小公共原语。用混合文档校验分页、命中与同代快照；不要以合并 match 数为目标。

迁移顺序：先收敛 Inline 选区编排，再校准 Block 插入前置条件与事务，最后抽取块遍历的同构部分。每步单独提交，基准和行内/块级使用边界不变。
