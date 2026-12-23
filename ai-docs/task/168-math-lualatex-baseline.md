# 168 — 建立 LuaLaTeX 独立视觉对照语料与数学排版门槛

- 状态：in-progress
- 依赖：159
- 优先级：P1
- 创建 / 更新：2026-12-23 / 2026-12-23

## 目标与背景

收口开放 issue `#268`：使用仓库内置的固定 `STIXTwoMath-Regular.otf`（SHA-256 `f2076b9f1676438439dd41e23676f5ab99056e83d6b8f8c27841591ef2ccfa72`，与 TeX Live 2026 自带版本哈希不同）与 `LuaHBTeX 1.24.0 (TeX Live 2026)` 建立独立可重跑的数学盒度量基线，并在 `caret-math` 中增加逐条归一化宽高深对比与门槛测试。

## 必读

- [数学排版与编辑](../architecture/editor/math.md)
- [提交规范](../standards/commits.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

范围：
- 新增 `tests/fixtures/math-lualatex/corpus.json`、`generate_baseline.py`、`baseline-lualatex.json`（覆盖 spacing / scripts / fraction / radical / accent / delimiter / bigop / operator / matrix / cases / align）。
- 在 `crates/caret-math/tests/lualatex_baseline.rs` 读取独立基线，用 `caret-math` 排版相同字体和 `10pt` 字号，逐条对比归一化 `width_em`、`height_em`、`depth_em` 并报告差异，确保不以平均分掩盖单项偏差。
- 顺带将任务 167 同步为 `done`。

非目标：
- 不更换数学后端，不执行 TeX 宏包或把 LuaLaTeX 接入普通单测运行期。
- 不在本任务中强行修改 Typst 数学排版常量（先建立基线与门槛，发现越界样本按优先级另开任务）。

## 前置条件与待决策

无外部阻塞（已确认本机 `LuaHBTeX 1.24.0` 可在沙箱内配合临时 `TEXMFVAR` 正常生成基线）。

## 实施步骤

1. 创建分支 `feat/math-lualatex-baseline` 与任务 168（同步任务 167 为 `done`）。
2. 编写 `corpus.json`、`generate_baseline.py` 并运行生成 `baseline-lualatex.json`。
3. 编写 `crates/caret-math/tests/lualatex_baseline.rs` 运行逐条对照，实测记录每项偏差。
4. 运行 `cargo fmt --check`、`cargo clippy --locked -p caret-math --all-targets -- -D warnings`、`cargo test --locked -p caret-math --test lualatex_baseline`。
5. 执行独立只读评审，提交、推送并创建 PR（关联 `Closes #268`）。
6. 等待 CI 通过并合并 PR，同步 `main` 并清理分支。

## 预计改动

- `tests/fixtures/math-lualatex/corpus.json`
- `tests/fixtures/math-lualatex/generate_baseline.py`
- `tests/fixtures/math-lualatex/baseline-lualatex.json`
- `crates/caret-math/tests/lualatex_baseline.rs`
- `ai-docs/task/167-tex-interop-matrix.md`
- `ai-docs/task/168-math-lualatex-baseline.md`
- `ai-docs/task-index.md`

## 验收标准

- [x] 固定 `LuaHBTeX 1.24.0 (TeX Live 2026)` 与仓库内置 `STIXTwoMath-Regular.otf`（SHA-256 校验）生成独立基线 `baseline-lualatex.json`。
- [x] 语料覆盖原子间距、上下标、分式、根式、重音、可伸缩定界符、求和/积分、极限、matrix、cases、aligned。
- [x] `caret-math` 集成测试逐条对比归一化宽高深，输出逐项差异，无平均分掩盖。
- [ ] 独立只读评审与 CI 全部通过。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-23 | `python3 tests/fixtures/math-lualatex/generate_baseline.py` | 生成 13 条样本基线 | 通过（`Wrote 13 metrics to tests/fixtures/math-lualatex/baseline-lualatex.json`） |
| 2026-12-23 | `cargo fmt --check && cargo clippy --locked -p caret-math --all-targets -- -D warnings && cargo test --locked -p caret-math --test lualatex_baseline -- --nocapture` | 输出逐项偏差且在预设容差/回归护栏内 | 通过（11/13 在目标容差内，`atom_bin_rel_spacing` 与 `accent_hat_vec` Δ=0.000；2 条已显式标注 `KNOWN GAP`：`matrix_pmatrix` ΔW=-0.592em、`cases_piecewise` ΔW=+2.388em / ΔH=ΔD=-0.561em） |

## 风险与回退

- 仅新增独立夹具、生成脚本与测试，无运行时代码变更。

## 决策与工作记录

- 2026-12-23：核实 TeX Live 2026 自带 `STIXTwoMath-Regular.otf`（SHA-256 `95bc2729...`）与仓库内置版本（`f2076b9f...`）不同；生成脚本显式传入 `[Path=...]` 并校验 SHA-256。
- 2026-12-23：独立只读评审（`LuaLaTeX Baseline Reviewer`，模型 `flash`）：技术实现批准（有条件）；已补充 `fontSizePt` / 样本数一致性断言并回填验证记录。

## 完成摘要

进行中。
