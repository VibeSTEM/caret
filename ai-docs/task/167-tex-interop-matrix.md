# 167 — 收口 TeX 互操作支持表、消费者边界与固定点验证

- 状态：done
- 依赖：159
- 优先级：P1
- 创建 / 更新：2026-12-23 / 2026-12-23

## 目标与背景

收口开放 issue `#270`：审计全仓 `serialize_tree` / `serialize_align` 消费者与 `MathFragment` checked 边界，更新 [math.md](../architecture/editor/math.md) 中的过时 `extra` 描述并补齐消费者边界表、TeX 互操作支持表与损失分类，在 `caret-math` 增加覆盖 `Inline` / `Equation` / `Align` 的序列化不动点测试，并用本机 `LuaHBTeX 1.24.0 (TeX Live 2026)` 交叉验证代表性输出。

## 必读

- [数学排版与编辑](../architecture/editor/math.md)
- [提交规范](../standards/commits.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

范围：
- 全仓审计 `serialize_tree` / `serialize_align` 生产调用点，确认无面向用户的绕过 `MathFragment` 误用。
- 更新 `ai-docs/architecture/editor/math.md`：
  - 修正已移除的 `extra` / `ExtraField` 过时描述，对齐 `MathLossReason` 实际 9 个变体；
  - 新增「消费者边界」表（`MathFragment` checked 入口 vs 4 处内部派生调用点）；
  - 新增「TeX 互操作支持表」（区分可回读、合法规范化、不可表达/结构化损失）；
  - 记录本机 `LuaHBTeX 1.24.0 (TeX Live 2026)` 对 `Inline` / `Equation` / `Align` 语料的交叉编译结果。
- 在 `crates/caret-math/src/tests.rs` 新增 `tex_interop_corpus_fixed_point_by_input_kind` 固定点测试（`parse → to_tex → parse → to_tex`）。

非目标：
- 不引入第二套 parser / AST。
- 不执行任意宏、宏包或外部命令。
- 不重写已有的 `MathFragment` checked 尺寸精度预算检查。

## 前置条件与待决策

无外部阻塞（已确认本机安装 `LuaHBTeX 1.24.0 / TeX Live 2026`）。

## 实施步骤

1. 创建分支 `docs/tex-interop-matrix` 与任务 167（同步任务 166 为 `done`）。
2. 完成消费者审计与 LuaLaTeX 语料交叉编译。
3. 更新 `ai-docs/architecture/editor/math.md` 并在 `crates/caret-math/src/tests.rs` 新增固定点测试。
4. 运行 `cargo fmt --check`、`cargo clippy --locked -p caret-math --all-targets -- -D warnings`、`cargo test --locked -p caret-math`。
5. 执行独立只读评审，修复后提交、推送并创建 PR（关联 `Closes #270`）。
6. 等待 CI 通过并合并 PR，同步 `main` 并清理分支。

## 预计改动

- `ai-docs/architecture/editor/math.md`
- `crates/caret-math/src/tests.rs`
- `ai-docs/task/166-cdoc-evolution-matrix.md`
- `ai-docs/task/167-tex-interop-matrix.md`
- `ai-docs/task-index.md`

## 验收标准

- [x] 列出全部 `serialize_tree` / `serialize_align` 生产消费者与 `MathFragment` checked 边界，确认无面向用户的误用。
- [x] 发布支持表并修正过时的 `extra` 描述，区分可回读、合法规范化与 `MathLossReason` 9 类结构化损失。
- [x] 新增覆盖 `Inline` / `Equation` / `Align` 的序列化不动点测试并通过。
- [x] 记录固定 `LuaHBTeX 1.24.0 (TeX Live 2026)` 的交叉编译验证结果。
- [x] 独立只读评审与 CI 全部通过。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-23 | `lualatex -interaction=nonstopmode -halt-on-error`（`LuaHBTeX 1.24.0`, TeX Live 2026） | 合成语料（`Inline` / `Equation` / `Align`）编译通过 | 通过（`exit: 0`，生成 1 页 PDF；含 `\begin{equation*} \begin{aligned}...\end{aligned} \end{equation*}` 形式） |
| 2026-12-23 | `cargo fmt --check && cargo clippy --locked -p caret-math --all-targets -- -D warnings && cargo test --locked -p caret-math -- tex_interop_corpus_fixed_point_by_input_kind` | 格式、clippy 与固定点单测通过 | 通过（`tex_interop_corpus_fixed_point_by_input_kind` 1/1 passed） |

## 风险与回退

- 仅修改架构文档与单元测试，无运行时行为变更。

## 决策与工作记录

- 2026-12-23：全仓审计确认仅 `caret-math::fragment` 负责面向外部的 checked 导出；其余 4 处生产调用点（`source_map.rs`、`reconcile.rs`、`math_validation.rs`、`demotion.rs`）均为内部签名、对账、验证或降级草稿派生用途（`metadata.rs` 为 `#[cfg(test)]`，`formula_range.rs` 的 `serialize_node` 仅用于局部选区 `selected_text()` 纯文本投影）。
- 2026-12-23：实测发现 `MathFragment::parse(..., Align)` 要求 `\begin{aligned}...\end{aligned}` 而拒绝 `\begin{align*}`（报编号命令不支持），已同步修正支持表与固定点测试。
- 2026-12-23：独立只读评审（`TeX Interop Matrix Reviewer`，模型 `flash`）指出 `task/167` 验证表待回填、`metadata.rs` 为 `#[cfg(test)]`、`#268` 应标明为 issue；已全部修正。

## 完成摘要

已完成（PR `#301` 已通过全部 CI 并以 squash 合并至 `main`，commit `77d06a3d`，关闭 `#270`）。
