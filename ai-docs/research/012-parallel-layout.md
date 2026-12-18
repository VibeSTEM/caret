# 012：整篇并行排版的并发原语选型（`std::thread::scope` vs `rayon`）

更新日期：2026-12-18。对应 [多核并发与线程模型](../architecture/core/concurrency.md) 与 [整篇排版基准](../benchmark/layout/full-document-layout.md)。

## 背景

1M 字多语言文档整篇排版中，`shape_paragraphs` 占总耗时约 94.4%，且各顶层段落与表格在塑形阶段互不依赖。需要在不引入超额订阅、不破坏确定性、且兼容跨平台与 WASM 串行回退的前提下选择并发原语。

## 方案对比

| 维度 | 方案 A：`std::thread::scope` + 连续分块（采用） | 方案 B：`rayon` 独立受控 `ThreadPool` |
| --- | --- | --- |
| 新增第三方依赖 | **0**（纯 Rust 标准库） | 引入 `rayon` + `rayon-core` 等依赖 |
| 线程预算控制 | 显式按 `resolve_layout_workers` 控制每轮线程数，无全局池争用 | 必须禁用全局池并手动维护专用 `ThreadPool` |
| 缓存局部性 | 连续大块分配给每个 worker，每线程仅初始化一次 `FontCatalog` 克隆、`LayoutContext` 和 ICU `thread_local` | 工作窃取细粒度切块会增加冷缓存与跨核迁移次数 |
| 取消语义 | 共享 `AtomicBool`，错误/取消立即在段落边界收敛，`scope` 保证退出前全部 join | 需额外桥接取消与 panic 传播 |
| 跨平台 / WASM | 三平台原生支持；WASM 下 `workers = 1` 自动回退串行 | 需条件编译或特性门控 |

## 结论

第一阶段采用 **`std::thread::scope` + 连续分块**：零新依赖、精确服从 AMD/Intel/Apple Silicon 预设与进程预算，实测 Apple Silicon 4 线程达到 **2.97×** 加速（360.24 ms → 121.40 ms），且与串行结果逐字节一致。未来若出现高度不均衡的异构工作负载（如稀疏超大表格/复杂公式与大量短段混排），可在基准证明负载不均衡显著时再评估工作窃取队列或受控 `rayon` 池。
