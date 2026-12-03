# 141 — 定位大量系统字体下的长文档排版耗时

- 状态：done
- 依赖：041
- 优先级：P1
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

报告通过 Linux fontconfig 对照复现，高字体数量环境的具体热点尚无采样证据。本机 macOS 报告 2659 个 typefaces。 [Issue #203](https://github.com/VibeSTEM/caret/issues/203)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

先采样 1M 字打开与排版并确认可重复热点，再判断是否需要修改字体目录或塑形；记录可复现对照。

## 实施步骤

1. 核实当前实现、依赖和兼容边界。
2. 实现并验证上述契约。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 按字体目录缓存已归一化的脚本默认回退，保持受跟踪语言各自的查询结果。
- [x] 采样栈、实际字体数量、运行命令和前后测量。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | Apple M4 / macOS 27.2.1，Rust 1.100 release，1M 字混合语言样本，232 个字体文件 / 2,659 个字体面 | 重复打开期间定位热点 | 启动 `document_open_delete_criterion open_read_validate_layout_and_snapshot --bench --noplot --profile-time 24`，用 macOS `sample PID 12 3` 采样，打开调用中 636/2655 个样本处于 Fontique 系统回退。 |
| 2026-12-03 | 同机试验：仅预置 Latin/Greek/Cyrillic/Kana 常用脚本的系统回退 | 减少重复查询 | 10 样本的初步估计为 2.05 s → 3.17 s，未采用此候选。 |
| 2026-12-03 | 同一 release 二进制和字体集，给 Fontique 系统回退入口加临时计数，运行 1M 字打开基准一次 | 观察真实后端工作量 | 53,559 次 → 7 次。仅测量版本包含计数器。 |
| 2026-12-03 | 相同二进制、各 10 个 Criterion 样本，按两种顺序对照 | 测量打开墙钟时间 | 一组为基线 3.18 s、缓存 1.03 s，反向组为基线 2.88 s、缓存 2.85 s。本机后台构建有竞争，未得到稳定的墙钟加速幅度。 |
| 2026-12-03 | `cargo test --offline --locked -p caret-layout --lib` | 覆盖字体与布局行为 | 174 项通过，包括 Latin 默认回退、含语言 Han 回退结果对照和字体目录刷新。 |
| 2026-12-03 | `cargo clippy --offline --locked -p caret-layout --all-targets -- -D warnings` | 验证所有布局目标 | 通过。 |
| 2026-12-03 | `CARET_PERF_OPEN_ONCE=complete CARET_PERF_FONT_COMPARE=1 CARET_PERF_FONT_DIR=/System/Library/Fonts CARET_PERF_FONT_SMALL_LIMIT=16`，release Rust runner，正反顺序各一轮 | 同一 `.cdoc`、显式非系统字体目录，比较目录规模并核对覆盖诊断 | 全量 369 文件 / 791 面 / 378 族。16 文件子集有 53 面 / 31 族。Full→small 的 first/total 为 249/4,847→102/4,046 ms，small→full 为 118/4,914→141/4,323 ms。小目录产生 1,429 项 `text.glyph.missing`，页数从 full 的 429 变为 556。 |
| 2026-12-03 | 同目录、`CARET_PERF_FONT_SMALL_LIMIT=64`，同一 Rust runner，正反顺序各一轮 | 再观察较大子集 | 64 文件 / 135 面 / 87 族，无缺字诊断。Full→small 的 first/total 为 551/8,478→198/5,282 ms，small→full 为 88/4,903→320/8,625 ms。全量布局有 429 页，64 文件子集有 643 页。 |
| 2026-12-03 | 当前 macOS 主机上的 Linux Fontconfig 对照 | 验证 Linux 系统字体后端结论 | 本机使用 CoreText。Linux Fontconfig 系统回退实测待 Linux 主机复测。 |

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：热点栈为 `DocumentSessionService::prepare_open → shape_paragraphs → ParagraphLayouter::prepare_shaping → parley::shape_text → Query::set_fallbacks → Fontique::fallback_families → SystemFonts::fallback → CTFontCreateWithFontDescriptor`。Fontique 0.12 和 0.13 的回退缓存都可能绕过未跟踪或未命中的 key。
- 2026-12-03：在当前字体目录缓存 Latin、Cyrillic、Greek 和 Hiragana 的未跟踪语言归一化所得默认回退。选择这四种脚本是因为后端采样确认存在重复查询，且其默认键没有 Fontique 跟踪的显式语言。保留 Arabic 等含显式语言默认键脚本的查询顺序。字体目录刷新会清掉这些缓存。Linux 大字体集原始数据暂未同机复验。
- 2026-12-03：用 `system_profiler SPFontsDataType` 记录 macOS 字体集，再运行 `cargo bench --offline --locked -p caret-app --bench document_open_delete_criterion -- open_read_validate_layout_and_snapshot --noplot --sample-size 10` 可复测。
- 2026-12-03 为 #224 增加 Rust 字体目录对照。基准从同一目录按固定规则选择全量和小子集，通过 Fontique 显式目录运行同一打开入口，并在已有 CBOR 元数据中统计缺字诊断。两种顺序的结果波动明显，字体度量差异也改变了页数。系统回退缓存继续沿用已有采样支持的脚本，Han 和 Arabic 涉及带语言的回退规则，缺少等价性和性能证据。

- 2026-12-03：Terra/medium 检查语言归一化和字体目录代际。Sol/medium 指出部分脚本的显式语言与无语言共用默认槽，修正为只缓存已验证的四种脚本，并补充 Han 和刷新回归用例。

## 完成摘要

字体目录将未跟踪语言的脚本回退缓存在当前代际中。同机百万字打开样本的系统回退次数从 53,559 降至 7，墙钟结果和复现方式见上表。macOS 显式字体目录对照已补充字体规模和缺字诊断。Linux Fontconfig 系统实测仍待复验。
