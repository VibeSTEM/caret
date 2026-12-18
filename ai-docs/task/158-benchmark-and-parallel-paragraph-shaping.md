# 158：归档性能基准目录、分粒度剖析并实施 #255 第一阶段段落级并行

- 状态：done
- 分类：性能
- 优先级：P1
- 依赖：157
- 规模：M

## 背景与目标

1. 统一建立 [ai-docs/benchmark/](../benchmark/README.md) 分类基准目录（`layout/`、`editing/`、`canvas/`、`testing/`），迁移并汇总既有性能基准与优化记录。
2. 先执行分粒度与分阶段基线 Benchmark（200 字 / 8k 字 / 100k 字单段塑形、1M 字整篇排版），确认段级增量粒度已满足交互预算、整篇冷排 `shape_paragraphs` 为核心瓶颈，并识别 Qt 画布 `table_guideline_group` 无 revision 保护的问题。
3. 实施 [Issue #255](https://github.com/VibeSTEM/caret/issues/255) 第一阶段：
   - 在 `crates/caret-engine/src/layout/produce/paragraph.rs` 使用 `std::thread::scope` 实现连续分块并行塑形与按块序合并（含表内段落索引重映射、单段/短文档 `< 96` 串行快路径、共享取消标志与 panic/错误收敛）。
   - 参考 `panta`，在 `crates/caret-engine/src/layout/cpu_presets/` 新增 `apple.json`（4）、`amd.json`（6）、`intel.json`（6）宿主默认预设与 `max(1, N-1)` 进程预算，并在 `DocumentLayoutService` / `DocumentLayoutRuntime` 及 `UserPreferences.layout_threads` 暴露自定义线程数覆盖。
   - 在 `native/canvas/document_canvas/scene_graph.cpp` 为 `table_guideline_group` 补齐 `m_table_guideline_revision` 守卫，消除光标闪烁时的无条件重建。
   - 补充 [多核并发与线程模型](../architecture/core/concurrency.md) 与 [012 并发原语选型](../research/012-parallel-layout.md)。

## 实测收益（Apple Silicon macOS，Release，Criterion 10 样本）

- 1M 字多语言整篇排版（5,000 段 / 7 语言）：
  - 1 线程基线：`360.24 ms`
  - 2 线程：`194.88 ms`（**1.85×**）
  - **4 线程（Apple Silicon Auto 预设）**：**`121.40 ms`**（**2.97×，-66.3%**）
  - 6 线程：`113.63 ms`（3.17×，边际仅 -6.4%）
  - 8 线程：`102.36 ms`（3.52×）
- 单段增量编辑（1M 字文档中 200 字段落）：`184 µs`（并行改造后 `197 µs`，`p = 0.79`，无退化）。
- 详细数据与历史对照见 [full-document-layout.md](../benchmark/layout/full-document-layout.md) 与 [incremental-and-granularity.md](../benchmark/layout/incremental-and-granularity.md)。

## 验证与独立评审记录

- `cargo format --changed --check`：通过
- `cargo lint --changed --check`：通过（Clippy、Rust/CMake 分层、11/11 `clang-tidy` 与 `include-cleaner`）
- `cargo test --locked -p caret-engine --lib`（1,029 passed）与 `cargo test --locked -p caret-app --lib`（431 passed, 1 ignored）：全部通过
- `cargo test --locked -p caret-tests --test native -- --nocapture`：31/31 通过（9.95s）
- 独立只读评审（`Task 158 Independent Reviewer`）：发现 1 项阻塞（后块真实错误触发 `local_cancelled` 时可能被前块返回的 `Cancelled` 掩盖）与 4 项非阻塞建议（`contains_math` 传参、panic 立即取消守卫、`UserPreferences.layout_threads` 单测、`concurrency.md` 透传现状表述），已全部修复并复验通过。
