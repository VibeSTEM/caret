# 多核并发与线程模型

更新日期：2026-12-18。对应 [Issue #255](https://github.com/VibeSTEM/caret/issues/255) 与 [整篇排版基准](../../benchmark/layout/full-document-layout.md)。

## 现有线程清单

| 位置 | 职责 | 并行度 |
| --- | --- | --- |
| `crates/caret-engine/src/layout/produce/paragraph.rs` | 整篇排版段落塑形与断行（`std::thread::scope` 连续分块） | 受 CPU 预设与进程预算约束（第一阶段已实现） |
| `crates/caret-app/src/document_view/open_layout.rs` | `caret-document-layout` 后台线程：大文档首屏后的整篇补页与 CBOR 帧编码 | 1（可取消） |
| `native/viewmodels/document/layout_view_model.cpp` | `m_document_io_pool`：打开、保存、自动保存、恢复的异步文件 I/O | 1（串行，后续阶段可按文档隔离并发） |
| `crates/caret-doc/src/storage_format.rs` | 大栈 `thread::scope` 解析深层嵌套 JSON | 1（调用方等待完成） |

## 线程预算与 CPU 预设

核心并非越多越好：实测表明在 Apple Silicon 上 1 → 4 线程加速 2.97×，4 → 6 线程仅额外缩短 6.4%（溢出至能效核且冷缓存与内存带宽争用加剧）。参考 `panta` 的 CPU 并行策略：

- **进程总预算**：`process_layout_worker_budget() = max(1, available_parallelism() - 1)`，为 GUI 线程保留至少 1 核；WASM 目标固定返回 1。
- **宿主内置 Auto 预设**（`crates/caret-engine/src/layout/cpu_presets/`）：
  - `apple.json`（Apple Silicon）：`full_layout_workers = 4`
  - `amd.json`（AMD / 默认非 Apple）：`full_layout_workers = 6`
  - `intel.json`（Intel）：`full_layout_workers = 6`
- **用户自定义覆盖**：`UserPreferences.layout_threads`（`None` 表示 Auto，取 `min(preset, budget)`；`Some(n)` 经校验非零后裁剪至 `1..=budget`）与引擎入口 `DocumentLayoutService::set_layout_workers` / `DocumentLayoutRuntime::set_layout_workers` 均已就绪；Settings 界面控件与运行时透传作为后续界面任务接入。

## 整篇并行约束

1. **小文档与单段增量保持串行**：单段增量重排（`changed_paragraph_id.is_some()`）或可塑形输入数 `< 96` 时直接走串行快路径，避免线程启动与冷缓存开销。
2. **每线程独立缓存，按块序归并，串行分页**：每个 worker 克隆只读初始 `FontCatalog` 并创建独立的 `DocumentLayoutService`（及按需 `MathLayoutEngine`），不共享可变塑形缓存；`std::thread::scope` 结束后按原始块序拼接段落并重映射表格内局部段落下标，随后串行执行 `PageGeometries::paginate_and_index`。
3. **确定性与取消**：并行输出与串行（`workers = 1`）的 `DocumentLayoutView` 逐字段一致；任一 worker 失败或外部 `AtomicBool` 置位取消时，共享本地取消标志立即通知其余 worker 在段落边界退出，`scope` 返回前全部 join，不遗留后台线程。

## 后续路线

- **第一阶段（已完成）**：整篇排版段落级并行塑形与断行 + 按 CPU 架构预设和自定义线程数。
- **后续阶段（按需基准驱动）**：CBOR 布局帧按页/按批并行编码、多文档 I/O 并发（同文档保持有序）、全文搜索与导出并行化。
