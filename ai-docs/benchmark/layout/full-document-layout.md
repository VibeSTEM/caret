# 整篇排版与并发扩展性基准

更新日期：2026-12-18。追踪长文档首次打开、整篇冷排、字体目录规模及多线程段落塑形（`#255`）的量化演进。

## 1. 多核段落级并行扩展性实测（`#255` 第一阶段，2026-12-18）

- **环境**：Apple Silicon macOS（arm64），Release profile（`cargo bench --locked -p caret-engine --bench novel_document_criterion -- rust/novel_1m_parallel_scaling --sample-size 10 --warm-up-time 1 --measurement-time 3 --noplot`）。
- **语料**：`tests/performance/fixtures/novel-1m-multilingual.txt`（5,000 段、1,000,000 字符、7 种语言）。
- **计时边界**：包含完整 `DocumentLayoutService::layout`（输入收集、并行段落塑形、串行分页、索引构建），不含文档解析与 Qt 渲染；系统字体目录在基准组外加载一次。

| 线程档位 | Criterion 估计（95% 置信区间） | 吞吐量 | 相对 1 线程加速比 | 相对上一档边际收益 | 并行效率（加速比 / 线程） |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 线程（串行基线） | **360.24 ms**（357.07–363.89 ms） | 2.78 M chars/s | 1.00× | — | 100.0% |
| 2 线程 | **194.88 ms**（193.33–197.80 ms） | 5.13 M chars/s | **1.85×** | **-45.9%**（-165.4 ms） | 92.4% |
| **4 线程（Apple Silicon Auto 预设）** | **121.40 ms**（120.47–122.80 ms） | **8.24 M chars/s** | **2.97×** | **-37.7%**（-73.5 ms） | **74.2%** |
| 6 线程 | 113.63 ms（112.34–115.18 ms） | 8.80 M chars/s | 3.17× | -6.4%（-7.8 ms） | 52.8% |
| 8 线程 | 102.36 ms（101.42–103.56 ms） | 9.77 M chars/s | 3.52× | -9.9%（-11.3 ms） | 44.0% |

- **结论**：
  - 1 → 4 线程接近线性加速（**2.97×，-66.3%**）；超过 4 线程后在 Apple Silicon 上溢出到能效核且冷缓存/内存带宽争用加剧，收益明显递减（4 → 6 仅快 7.8 ms）。
  - 因此参考 `panta`，在 `crates/caret-engine/src/layout/cpu_presets/` 按宿主架构分别配置内置 Auto 预设：**Apple Silicon = 4，AMD = 6，Intel = 6**；进程预算上限为 `max(1, available_parallelism - 1)`，并支持通过 `UserPreferences.layout_threads` 自定义覆盖。
  - 单段增量编辑基准（`single_paragraph_edit_and_relayout`）保持串行快路径，实测 184 µs → 197 µs（Criterion `p = 0.79 > 0.05`，无退化）。

## 本机复测（2026-12-23，#263）

Apple M4（4 性能核、6 能效核，10 逻辑核），macOS 27.2.1，Release；基于 main `56cf8271` 的线程偏好工作区，使用上述相同语料和 Criterion 命令，每档 10 个样本。1 / 2 / 4 / 6 / 8 worker 的估计耗时分别为 **369.13 / 205.21 / 151.13 / 129.70 / 117.03 ms**（区间分别为 368.36–369.93、201.98–210.31、143.15–160.26、125.43–136.71、112.66–121.64 ms）。本轮 8 线程在测量档位中最快；4、6 线程有离群样本。测试未涵盖 Qt 首屏、输入延迟、内存或 9 线程，也未控制其他桌面进程，不能据此断言产品 Auto 的最优档位。现有 Apple Silicon Auto 仍为 4，并受进程预算裁剪。

## 2. 历史演进记录

### 大字体目录回退缓存与渐进打开（Task 141、149，2026-12-03）

| 指标 | 优化前 | 优化后 | 变化 | 环境与复现 |
| --- | --- | --- | --- | --- |
| 1M 字系统字体回退次数 | 53,559 次 | 7 次 | **-99.99%** | macOS arm64，未跟踪语言脚本回退代际缓存（[Task 141](../../task/141-macos-large-font-profile.md)） |
| 1M 字 Rust 首帧数据准备 | 1.68 s（全量 JSON） | 162.43 ms（首批二进制 CBOR 帧） | **-90.3%** | macOS arm64，Criterion release 10 样本（[Task 149](../../task/149-first-page-document-open.md)） |
| 1M 字 Qt 离屏软件窗口打开到首帧 | 7.66 s（520 页） | 1.04 s（9 页稳定前缀） | **-86.4%** | macOS arm64 / Qt 6.12，交替 3 轮中位数（[Task 149](../../task/149-first-page-document-open.md)） |
| Linux Fontconfig（1,573 面）1M 字打开 | — | 首屏 66 / 145 ms；完整打开 0.722 / 0.926 s | 基线对照 | Linux x86_64，50 字体 vs 全量系统目录，Criterion 10 样本（#249） |

### 整篇排版分阶段占比基线（Linux x86_64 8 vCPU，#255 原型剖面）

- 语料：1M 字 / 5,000 段 / 7 语言 / 613 页，release 预热 5 次均值 708 ms：
  - `collect_layout_inputs`：0.3 ms（<0.1%）
  - `shape_paragraphs`：668.6 ms（**94.4%**；其中 `builder.build` 433.4 ms / 61.2%、段落准备 ≈168 ms / 23.7%、`ranged_builder` 35.9 ms / 5.1%、`break_all_lines` 19.5 ms / 2.8%）
  - `paginate_and_index`：6.4 ms（0.9%）
  - `build_layout_indexes`：31.8 ms（4.5%）
