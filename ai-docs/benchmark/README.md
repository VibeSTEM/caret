# 性能基准与优化记录

更新日期：2026-12-18。本目录统一沉淀 Caret 各领域的性能基线、分阶段耗时剖析与优化前后对照数据，确保每次优化都能量化、可复现、可追溯。

## 分类索引

| 分类 | 文档 | 覆盖范围 |
| --- | --- | --- |
| 排版与并行 | [整篇排版与并发扩展性](layout/full-document-layout.md) | 1M 字多语言整篇冷排、首屏渐进打开、分阶段耗时占比、多核并行扩展性（Task 134、141、149、#255） |
| 排版与并行 | [增量重排与编辑粒度](layout/incremental-and-granularity.md) | 短段 vs 超长单段编辑、跨页 vs 不跨页重排、格式复用、公式与表格布局（Task 137、148） |
| 编辑与存储 | [历史、保存、CoW 与 IME](editing/history-save-and-ime.md) | 块级写时复制（CoW）、撤销/重做、`.cdoc` 保存快照、命令候选与 IME 预编辑（Task 129、147） |
| 画布与渲染 | [Qt 画布重绘与场景图](canvas/qt-repaint-and-scenegraph.md) | CPU/GPU 无头画布帧时间、光标闪烁、选区/高亮/表格辅助线图层更新（Task 034、041） |
| 工程与测试 | [测试套件与 CI 运行耗时](testing/test-suite-runtime.md) | Rust 单元测试、CTest 并行化、Nightly 基准分片与 CI 缓存演进（Task 122、136、156） |

## 记录规范

每次新增或更新性能优化记录时，必须写明：
1. **日期、提交/任务编号与环境**（OS、CPU 架构、Rust/Qt 版本、构建 profile）。
2. **输入规模与复现命令**（语料文件、段落数/字符数/页数、样本数或轮次）。
3. **计时边界**（包含与排除项，如是否含字体扫描、JSON/CBOR 序列化、对象析构或 Qt 渲染）。
4. **优化前后对照数据**（中位数或 Criterion 区间与变化幅度；单次基线明确标注“无前后对照”）。

Rust Criterion 基准入口说明见 [tests/performance/rust/README.md](../../tests/performance/rust/README.md)。
