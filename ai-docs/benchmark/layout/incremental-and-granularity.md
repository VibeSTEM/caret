# 增量重排与编辑粒度基准

更新日期：2026-12-18。追踪单键编辑粒度（短段 vs 超长单段、跨页 vs 不跨页）、增量分页、格式复用以及公式/表格布局的量化数据。

## 1. 单段长度粒度实测（2026-12-18，Apple Silicon macOS Release）

复现命令：`cargo bench --locked -p caret-engine --bench novel_document_criterion -- --sample-size 10 --warm-up-time 1 --measurement-time 3 --noplot` 与 `cargo bench --locked -p caret-layout --bench layout_criterion -- rust/paragraph_layout --sample-size 10 --warm-up-time 1 --measurement-time 2 --noplot`。

| 场景 | 单段规模 | Criterion 估计（95% 置信区间） | 相对 16.6 ms（60 fps）预算 | 结论 |
| --- | --- | ---: | --- | --- |
| 1M 字文档内单段单键编辑并重排 | 200 字符 | **184.32 µs**（166.90–200.40 µs） | ~1.1% | 段级增量远低于帧预算 |
| 1M 字文档 10 段跨度选区几何 | 10 段 | **35.46 µs**（33.51–38.35 µs） | ~0.2% | 无瓶颈 |
| 长单段塑形与断行（`latin_8k`） | ~8 KB | **1.73 ms**（1.66–1.89 ms） | ~10.4% | 段级粒度仍充裕 |
| 混合脚本长单段（`mixed_scripts_8k`） | ~8 KB | **1.66 ms**（1.66–1.67 ms） | ~10.0% | 段级粒度仍充裕 |
| 极端超长单段（`space_dense_100k`） | ~100 KB | **18.22 ms**（17.88–18.86 ms） | ~110% | 仅极端 10 万字不断行单段逼近帧预算 |
| 极端超长单段（`latin_spaces_100k`） | ~100 KB | **19.55 ms**（19.29–20.25 ms） | ~118% | 当前无需为普通文档引入段内行级复杂度 |

## 2. 历史演进记录

### 块 CoW + 增量分页（Task 147、148，2026-12-03）

| 场景 | 优化前 | 优化后 | 变化 | 环境与复现 |
| --- | --- | --- | --- | --- |
| 1M 字单段编辑并重排 | 59.59 ms | 2.96 ms（区间 1.66–3.84 ms） | **-95.0%** | macOS arm64，Criterion release 10 样本，`novel_document_criterion`（[Task 148](../../task/148-incremental-page-layout.md)） |
| 256 段正文撤销 Equation `BlockRange`（布局更新） | 22.184 ms（19.57–25.20 ms） | 1.161 ms（0.85–1.65 ms） | **-94.8%** | macOS arm64，Criterion release 10 样本，`document_history_save_criterion` |

### 数学与混合文档基线（2026-11-07）

| 场景 | 基线区间 | 环境与命令 |
| --- | --- | --- |
| 100k 字混合文档（500 段 + InlineMath + Equation + Align）首次布局 | 55.37–56.72 ms | macOS arm64，`cargo bench --locked -p caret-engine --bench math_edit_criterion -- rust/math_mixed_document_100k` |
| 同文档 Math TextFlow 编辑（段落复用重排） | 1.36–1.60 ms | 同上 |
| 同文档 Math TextFlow 编辑（强制完整重排） | 53.98–58.48 ms | 同上 |
| 4×4 嵌套分数 `bmatrix` 首次布局 / 单字符重排 | 650–696 μs / 920–958 μs | macOS arm64，`math_edit_criterion -- rust/math_structured_formula` |
| 512 根段 + 16 层 Section 位置父链查询 / 跨父链比较 | 180–187 ns / 6.15–6.24 μs | macOS arm64，`document_position_criterion` |
