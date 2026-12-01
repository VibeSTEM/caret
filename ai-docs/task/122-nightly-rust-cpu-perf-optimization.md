# 122 — Nightly Rust CPU 基准准备成本优化、3 分片并行与 cron 错峰

- 状态：done
- 依赖：034、041
- 优先级：P2
- 创建 / 更新：2026-11-30 / 2026-12-01

## 目标与背景

对应 [Issue #186](https://github.com/VibeSTEM/caret/issues/186)。Nightly `rust-cpu-performance` 中位耗时 44.5 分钟，7 个 1M 规模基准因每次迭代重新构造/打开/全量排版 1M 文档占据 76% 时间；同时 `nightly.yml` 整点 cron `0 18 * * *` 队列延迟严重。优化大型基准每次迭代准备成本（保留各自被测热路径语义与 31 样本口径），为 `cargo performance rust cpu` 增加稳定 3 分片并行支持，并将 Nightly cron 改为非整点 `23 17 * * *`。

## 必读

- [持续集成](../standards/ci.md)
- [测试规范](../standards/testing.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

- `tests/performance/rust/cpu/*.rs`：在不改变基准名与核心测量操作语义的前提下消除 1M 基准每次迭代冗余全量构造/冷打开成本（如复用已打开/布局会话执行往返 undo/redo、复用字体目录等；若测量纯 `open_read_validate_layout_and_snapshot` 仍保留其真实打开语义）。
- `tests/src/performance.rs`：支持 `--shard <1..N>/<N>`（或 `--shard K --shards N`），将 criterion bench 目标稳定分片至 3 组并补充解析单测。
- `.github/workflows/nightly.yml`：`rust-cpu-performance` 改为 3 分片并行 matrix 并上传/汇总 Criterion `new/*.json` artifact；cron 改为 `23 17 * * *`。

## 验收标准

- [x] 基准名称与 31 样本统计口径不变。
- [x] `cargo performance rust cpu` 支持固定 3 分片执行且本地 bench 编译与单组验证通过。
- [x] `nightly.yml` 3 分片均收集 `target/criterion/**/new/*.json` 并修改 cron 为非整点 `23 17 * * *`。
- [x] 独立领域评审与最终评审完成并复验。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| ---- | ----------- | ---- | -------- |
| 2026-11-30 | macOS 宿主机：`cargo test --locked -p caret-tests --bin caret-tests` | `--shard` 解析与 3 分片互斥完备覆盖单测通过 | 65 passed, 0 failed |
| 2026-11-30 | macOS 宿主机：`cargo bench --locked -p caret-engine --bench novel_document_criterion --bench document_position_criterion -- --test` & `-p caret-app --bench document_history_save_criterion --bench document_open_delete_criterion -- --test` | 优化后的 1M 基准可运行且各自基准组通过 | Success（全部通过） |

## 决策与工作记录

- 2026-11-30：创建任务。
- 2026-11-30：优化 `document_history_save_criterion`、`document_open_delete_criterion`、`novel_document_criterion` 每次迭代准备成本，`tests/src/performance.rs` 增加 `--shard <K/N>` 并拆分 `nightly.yml` `rust-cpu-performance` 为 3 分片，将 cron 调整为 `23 17 * * *`。独立领域评审发现 3 项重要改进点并已修复：1) `novel_document_criterion` `single_paragraph_edit_and_relayout` 原未复用同一 `session` 导致 `session_id` 不匹配回退全量 5,000 段排版，已改为直接从被测 `session` 计算 `baseline` 触发真实单段增量重排；2) 将已注册但遗漏的 `document_position_criterion` 纳入 `RUST_CPU_BENCHES`；3) `nightly.yml` 3 个 Rust CPU 分片拆分独立 `caret-rust-cache` profile 防止并行覆盖。

## 完成摘要

已完成 1M 基准准备开销消除与 `novel_document` 同会话复用修复、3 分片并发架构及 `nightly.yml` `23 17 * * *` 错峰调度。

## 外部验收

[Nightly 46601290638](https://github.com/VibeSTEM/caret/actions/runs/46601290638) 的三个 Rust CPU 分片均通过且生成产物。下载核对的 `sample.json` 分别有 28、16、12 份，56 份均保留 31 个样本。
