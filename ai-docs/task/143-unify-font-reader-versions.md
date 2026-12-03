# 143 — 统一字体读取和轮廓栅格化依赖

- 状态：done
- 依赖：041
- 优先级：P1
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

当前依赖树中 read-fonts 0.41 和 0.45 并存，swash 的 skrifa 版本约束挡住布局库升级。 [Issue #207](https://github.com/VibeSTEM/caret/issues/207)

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)。

## 范围与非目标

先替换旧栅格化依赖并保持轮廓、彩色/位图、合成和偏移语义，再统一字体依赖，删除版本例外。

## 实施步骤

1. 核实当前实现、依赖和兼容边界。
2. 实现并验证上述契约。
3. 独立评审后记录实际结果和剩余验证。

## 验收标准

- [x] 生产移除 Swash，正文和公式共用一份 read-fonts 与 skrifa。删除依赖审计的 read-fonts 重复例外。
- [x] 运行字形栅格、正文与公式布局测试和基准，检查依赖树与 `cargo deny`。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | Workspace 测试、Clippy 和 Rust 覆盖率 | 保留布局和交互契约 | caret-engine 1019、caret-app 424、caret-ffi 26 项通过。增加 COLRv1 用例后 caret-layout 181 项通过，函数覆盖率 91.30%，行覆盖率 92.97%。Workspace Clippy 及变更测试的全目标 Clippy 通过。 |
| 2026-12-03 | macOS 栅格专用测试、Miri 字体目录 | 保留彩色、合成与相位 | 栅格测试覆盖 sbix、TTC、BGRA、单色遮罩、损坏彩色资源回退、COLRv1 合成和裁切、合成粗体和正负倾角。内置 Miri 字体目录通过。 |
| 2026-12-03 | `cargo tree --workspace --target all -d` 与 `cargo deny --offline check` | 统一读取版本并通过审计 | 锁文件仅有 read-fonts 0.46 和 skrifa 0.49，Swash 已移除。依赖审计通过。 |
| 2026-12-03 | Apple M4，最终提交与基线，Criterion release，交替顺序、每组 10 样本 | 检查正文排版和栅格热点 | 两轮都有相同的方向。100k 拉丁正文排版由 31.06 → 28.47 ms、23.84 → 20.97 ms，缓存未命中由 2.89 → 2.75 µs、2.30 → 2.13 µs，缓存命中由 64.27 → 67.88 ns、49.86 → 51.69 ns。 |

## 风险与回退

通过新 PR 按该任务范围还原 #219 的相关改动，并重跑相应验证。只有整批回退时才撤销合并提交 `ff591cad`。

## 决策与工作记录

- 2026-12-03：核实两个 read-fonts 构建单元。轮廓使用 skrifa 与 zeno，彩色和位图字形由 Glifo/Vello CPU 绘制。Vello CPU 0.4 与 Parley/Fontique 0.13 使用同一 skrifa/read-fonts。
- Parley 0.13 要求每个行内盒对应 U+FFFC。文档的公式对象保留原有逻辑坐标，额外对齐盒只进入塑形输入，行、caret 和选区用按占位稀疏记录的映射恢复源字节位置。
- 断行按 Parley 的两次回调顺序消费，重复对象和强制换行有回归用例。普通字形的合成粗体走 Vello；应用合成斜体前按倾角扩展栅格边界。
- 嵌入位图直接解码所选 strike。当 COLR 或 PNG 数据损坏时，依次尝试剩余资源，保留可用的字形。

## 栅格化依赖维护

`caret-layout` 使用 `vello_cpu` 绘制彩色图层与合成粗体，使用 `glifo` 将字体字形数据交给 Vello，并使用 `zeno` 生成轮廓遮罩。三个版本在 workspace `Cargo.toml` 中精确固定，使 `skrifa` 和 `read-fonts` 的兼容组合可复现。

遇到相关安全公告、上游兼容性变化或 1.0 版本时，从根 `Cargo.toml` 和 `crates/caret-layout/src/glyph_raster.rs` 检查兼容组合。更新锁文件后运行 `cargo tree --workspace --target all -d` 和 `cargo deny check`，核对生产依赖仍共用一套字体读取器且没有引回 Swash。按公告影响决定升级时限。

`glyph_raster::tests` 仍属于 `caret-layout` 的普通 CI 测试，涵盖 COLRv1、嵌入位图、合成和裁切；检查更新前后的 `cargo bench --locked -p caret-layout --bench layout_criterion -- 'rust/glyph_raster'`，同时复测本任务表中的正文排版场景，记录相同机器、字体集和构建配置下的数字。

## 完成摘要

已统一读表版本并替换栅格化。正文、公式、光标、合成和依赖审计已复验。
