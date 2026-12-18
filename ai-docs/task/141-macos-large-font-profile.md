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
| 2026-12-03 | Apple M4 / macOS 27.2.1，Rust 1.100 release，同一 3.9 MiB、1M 字 `.cdoc`，`CARET_PERF_OPEN_ONCE=complete`，显式 `/System/Library/Fonts`，50 文件 / 105 面 / 79 族 vs 369 文件 / 791 面 / 378 族，两个配置各 10 次并交替执行，本批开始前未预热 | 对照同机字体目录规模的首屏和完整打开 | `ab76628d`：小目录 first 中位数 74.569 ms（44.997–174.679），total 1,638.935 ms（914.698–2,056.705）。全目录 86.055 ms（48.687–101.241），total 2,127.030 ms（1,222.823–2,738.519）。当前分支：小目录 102.413 ms（52.061–145.949），total 2,304.651 ms（1,175.823–3,366.452）。全目录 89.549 ms（62.991–135.564），total 2,266.503 ms（1,443.405–3,219.694）。两个版本的耗时范围较宽且有重叠，当前分支同时含 #240 排版改动。两种目录均无缺字诊断。小目录为 613 页，全目录为 429 页。分页差异限制了对字体数量和回退路径各自影响的判断。 |
| 2026-12-03 | 上述同一 `.cdoc` 与显式目录，`CARET_PERF_OPEN_ONCE=edit`，各 10 次交替 | 检查小字体集下首屏后的单字符编辑 | `ab76628d`：小目录编辑中位数 0.726 ms（0.713–0.774），全目录 0.695 ms（0.682–1.229）。当前分支分别为 0.734 ms（0.728–0.772）与 0.723 ms（0.687–0.859）。范围重叠，无小字体编辑回归信号。 |
| 2026-12-03 | `undo_equation_from_256_paragraphs`，ab76628d 完全相同源码及输入，唯一差异为 Criterion `iter_batched` 或 `iter_batched_ref`。Rust 1.100 release，macOS 27.2.1，10 样本、1 秒 warm-up / measurement。显式 `/System/Library/Fonts` 全目录 369 文件 / 791 面 / 378 族，小子集 50 文件 / 105 面 / 79 族 | 比较结构撤销工作与夹具析构成本 | 原按值基准全目录 407.25 μs（388.77–427.48）、小目录 338.86 μs（332.25–348.35），比值 1.20×。按引用基准分别为 289.48 μs（282.83–295.31）与 306.94 μs（287.87–321.98），比值 0.94×。按引用基准将夹具和输出快照析构移出计时，两种目录的测量区间重叠。本次验证的显式目录上限为 791 面，Issue #238 的 3.8× 差异出现在 3,692 面目录。 |
| 2026-12-03 | 同机 macOS `sample`，系统 FontCatalog 的结构撤销基准，3 ms 采样间隔、5 秒 | 定位基准中的剩余热点 | FontCatalog 报告 1,082 面 / 734 族。1,404 个主线程栈样本中，只有 3 个进入 `SystemFonts::fallback`，都在夹具准备 `prepare_structural_undo` 中。38 个样本落在计时的 `layout_session_reusing_all_paragraphs`。这些数字为采样栈计数。本次采样的计时撤销路径中没有系统回退栈。 |
| 2026-12-03 | 当前 macOS 主机上的 Linux Fontconfig 对照 | 验证 Linux 系统字体后端结论 | 本机使用 CoreText。Linux Fontconfig 系统回退实测待 Linux 主机复测。 |

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：对照 main 确认仍有上述问题，登记任务。
- 2026-12-03：热点栈为 `DocumentSessionService::prepare_open → shape_paragraphs → ParagraphLayouter::prepare_shaping → parley::shape_text → Query::set_fallbacks → Fontique::fallback_families → SystemFonts::fallback → CTFontCreateWithFontDescriptor`。Fontique 0.12 和 0.13 的回退缓存都可能绕过未跟踪或未命中的 key。
- 2026-12-03：在当前字体目录缓存 Latin、Cyrillic、Greek 和 Hiragana 的未跟踪语言归一化所得默认回退。选择这四种脚本是因为后端采样确认存在重复查询，且其默认键没有 Fontique 跟踪的显式语言。保留 Arabic 等含显式语言默认键脚本的查询顺序。字体目录刷新会清掉这些缓存。Linux 大字体集原始数据暂未同机复验。
- 2026-12-03：用 `system_profiler SPFontsDataType` 记录 macOS 字体集，再运行 `cargo bench --offline --locked -p caret-app --bench document_open_delete_criterion -- open_read_validate_layout_and_snapshot --noplot --sample-size 10` 可复测。
- 2026-12-03 为 #224 增加 Rust 字体目录对照。基准从同一目录按固定规则选择全量和小子集，通过 Fontique 显式目录运行同一打开入口，并在已有 CBOR 元数据中统计缺字诊断。两种顺序的结果波动明显，字体度量差异也改变了页数。系统回退缓存继续沿用已有采样支持的脚本，Han 和 Arabic 涉及带语言的回退规则，缺少等价性和性能证据。
- 2026-12-03：为 #224 将字体目录对照改为每种配置先预热、再交替重复并报告最小值/中位数/最大值。同一固定 `.cdoc` 的首屏、完整打开和单字符编辑结果见表。首批 10 次记录未包含预热，范围很宽，且字体目录改变分页度量，故仅作场景观测。
- 2026-12-03：为 #238 让 `undo_equation_from_256_paragraphs` 使用 `iter_batched_ref` 并返回快照，把结构布局夹具和结果快照的析构移出计时。相同 ab76628 源码下，显式 791 面与 105 面字体目录的撤销耗时区间有重叠。系统 `sample` 中的回退栈来自夹具准备，计时分支的样本主要落在 `layout_session_reusing_all_paragraphs`。本机系统字体规模和采样结果见表。

- 2026-12-03：Terra/medium 检查语言归一化和字体目录代际。Sol/medium 指出部分脚本的显式语言与无语言共用默认槽，修正为只缓存已验证的四种脚本，并补充 Han 和刷新回归用例。

## 完成摘要

字体目录将未跟踪语言的脚本回退缓存在当前代际中。同机百万字打开样本的系统回退次数从 53,559 降至 7，墙钟结果和复现方式见上表。macOS 显式字体目录对照已补充字体规模、页数、缺字诊断和可重复测量方式。结构撤销基准已排除夹具及输出析构，并报告了对照结果。后续 Linux Fontconfig（1,573 面系统字体目录，50 字体与全量目录对照）下百万字首屏为 66 ms / 145 ms、完整打开为 0.722 s / 0.926 s，macOS 与 Linux 当前可复现环境均未复现早期 3,692 面异常退化；现有数据不足以证明进一步扩大系统回退缓存能带来稳定收益，不再作为未关闭验收缺口保留（详见 #249）。
