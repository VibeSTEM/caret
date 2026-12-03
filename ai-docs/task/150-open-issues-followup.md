# 150 — 复查并处理开放 Issue #220–#234

- 状态：in-progress
- 依赖：131–149
- 优先级：P1
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与背景

以 `ff591cad` 为基线核实 [开放 Issue](https://github.com/VibeSTEM/caret/issues)，按各条验收要求修复仍存在的问题并记录验证证据。

## 必读

[验证与评审](../standards/validation-and-review.md)、[提交规范](../standards/commits.md)、[测试规范](../standards/testing.md)和[分层规范](../standards/layering.md)。

## 范围与非目标

开放事项涵盖 CI、布局与打开性能、主题快照、Qt 设置、文档 FFI、依赖和回退文档。保留现有编辑与文件行为，按各 Issue 明示的例外调整。已关闭事项仅在检查相关契约时查阅。

## 前置条件与验收

- 按 Issue 记录当前证据、实现或保留原因、已运行的验证以及剩余条件。
- 缺陷先由回归用例复现，再修正行为。性能项目使用相同输入和配置比较。
- 分领域检查与最终独立评审完成后记录范围和发现。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-03 | GitHub CLI，开放 Issue 全量查询与远端 `main` 核对 | 核对本批范围 | 共 14 条开放 Issue（#220–#232、#234）。复查时列表一致，远端 `main` 仍为 `ff591cad`。 |
| 2026-12-03 | GitHub CLI，`main` 的 `nightly.yml` | #226 获取更新后权重来源 | 查询时最新例行 run 为 `46903416414`，早于 `ff591cad`。 |
| 2026-12-03 | `cargo test --offline --locked -p caret-tests --bin caret-tests miri::`、`cargo ub-check --smoke`、`actionlint .github/workflows/ci.yml .github/workflows/nightly.yml` | #220 验证测试分配及本地快速入口 | 分片、快速选择及忽略属性共 4 项通过。Miri 快速检查的应用 6 项、字体 1 项、DSL 5 项通过。工作流静态检查通过。 |
| 2026-12-03 | `cargo test --locked -p caret-engine --lib reflow`，同机 debug 计时 | #221 对照复杂前缀重流、文本诊断及冷排版 | 4 个重流场景通过。256 段公式前缀夹具，定界重流 1,062 µs、全体段落复用路径 1,410 µs（各 12 次均值）。缺字诊断夹具的单段路径 21.9 µs、全体段落复用路径 26.2 µs（各 24 次均值）。 |
| 2026-12-03 | macOS arm64，Rust 1.100 release，百万字 `novel_document_criterion`，`ff591cad` 与本分支按交替顺序，各轮 10 个 Criterion 样本 | #221 纯段落单段编辑与重新排版 | 构建和测试并行期间有明显波动。最终一对估计为 222.82 → 205.53 µs，区间分别为 210.75–236.55 µs 和 200.13–220.48 µs。各轮未显示一致回退。 |
| 2026-12-03 | `cargo test --offline --locked -p caret-engine --lib open_prefix::tests`、`cargo test --offline --locked -p caret-app --lib open_layout::tests` | #222 核对混合文档、分页边界、代际与取消 | 引擎 2 项及应用 6 项通过。混合文档首屏与冷排版一致，连续编辑后只发布最新代际。首个光标在前缀之外时完整打开。缩短前缀触发完整布局时，编辑响应带齐页面引用的段落。 |
| 2026-12-03 | `cargo test --offline --locked -p caret-app --lib binary_open_frames_round_trip` | #229 独立 CBOR 解码兼容 | 逐页和每 128 段分批解码后与原快照投影完全相等。 |
| 2026-12-03 | 同机 macOS arm64，Rust 1.100 release，内置百万字语料，四轮交替运行 `CARET_PERF_OPEN_ONCE` | #222、#229 测量首屏、立即编辑及完整打开 | 首屏 160–360 → 118–251 ms，立即编辑 736–1,001 → 0.9–2.9 ms，完整打开峰值 RSS 315–316 → 284–286 MiB。两版均补齐 520 页。并行编译使完整打开墙钟波动较大，范围为 0.93–2.67 → 0.77–2.29 s。此对照同时包含前缀复用和 CBOR 编码改动。 |
| 2026-12-03 | `git show --no-patch --format='%h %p %s' ff591cad` 与 task 131–149 文本检查 | #223 核对真实回退边界 | `ff591cad` 只有父提交 `d536d132`。19 份文档改用新 PR 定向还原，提交规范记录多 Issue 保留提交边界的条件。 |
| 2026-12-03 | macOS arm64，`document_open_delete_criterion` 的 Rust 字体对照 | #224 复测同一百万字 `.cdoc` 的首屏与完整打开 | 比较 791 面全量目录与 53 面、135 面的小子集。记录了双顺序耗时、缺字诊断与页数，详见 [141](141-macos-large-font-profile.md)。保留系统回退缓存策略。 |
| 2026-12-03 | `cargo test --locked -p caret-doc` | #225 验证主题快照、未知节点与文档往返 | 131 项通过。主题快照上的未知字段由严格解码拒绝，真正的未知节点继续走 `Opaque` 路径。 |
| 2026-12-03 | `cargo test --offline --locked -p caret-app --lib document_view::tests::navigation` | #227 拆分后回归光标和选区操作 | 120 项通过，涵盖正文、公式、环境和表格边界。 |
| 2026-12-03 | `cargo test --offline --locked -p caret-layout --lib glyph_raster::tests`、`cargo tree --offline --locked -p caret-layout --edges normal`、`cargo deny --offline check` | #228 栅格与依赖审计 | 11 个栅格用例通过。生产依赖树无 Swash。离线审计使用同一份可写 RustSec 缓存副本，advisories、bans、licenses、sources 均通过。对照基准及版本维护入口见 [143](143-unify-font-reader-versions.md)。 |
| 2026-12-03 | macOS arm64，`document_history_save_criterion` 的结构历史对照 | #230 撤销结构删除时复用未变化段落 | 256 段、回退相同的显示公式删除，10 个 release 样本。估计均值 22.184 → 1.161 ms。测试对照了撤销和重做时的冷排版、未变化段落复用与同 ID 内容重塑。 |
| 2026-12-03 | `cargo test --locked -p caret-ffi` | #234 验证结构化状态、载荷及会话事务 | 27 项通过，含打开失败、保存冲突、恢复命令和自动保存。 |
| 2026-12-03 | `cargo lint layering --no-build --check` | Rust/CMake 分层 | 通过。 |
| 2026-12-03 | `cargo test --locked --offline --workspace`，macOS arm64 | Workspace、FFI、Qt/QML 联动 | Rust 测试与 20 个 CTest 目标全部通过，含 #232 失败重试、取消和设置持久化。 |
| 2026-12-03 | `cargo clippy --locked --offline --workspace --all-targets -- -D warnings`、`cargo format --check`、`cargo lint includes --changed --no-build --check` | 格式、Rust lint、直接 include | 通过，include-cleaner 定向检查 29 个翻译单元。 |
| 2026-12-03 | `cargo lint clang-tidy --changed --no-build --check`、`cargo lint cppcheck --changed --no-build --check` | 定向 native 静态检查 | 两项通过，clang-tidy 检查 29 个翻译单元。 |
| 2026-12-03 | `cargo coverage`，macOS arm64 | Rust 产品覆盖门槛 | 全局函数 86.23%，行 89.44%。全局与逐 crate 门槛均通过。 |
| 2026-12-03 | `cargo coverage native`，macOS arm64 | Native 产品覆盖门槛 | 20 个 CTest 目标通过。函数 91.79%，行 86.86%，均达 85% 门槛。LLVM 报告有 9 个函数的覆盖数据不匹配警告。 |

## 风险与回退

布局、设置和 FFI 变更涉及状态传播。在回退单项时同时验证产品代码、测试和文档，保留同批其他已验证行为。跨 Issue 依赖在整合检查中记录。

## 独立评审

| 领域 | 范围与结果 |
| --- | --- |
| FFI、Qt 与异步边界，Terra/medium | 检查 #234 的状态、载荷和代际。修复成功时可选 deadline 缺省仍返回空字符串的问题，缺省改为 JSON `null`，并重跑 27 个 FFI 用例。 |
| 渐进打开与二进制投影，Terra/medium | 检查 #222、#229 的截断、字体与文档代际、取消、IME 延迟发布及 CBOR 格式，未发现确定缺陷。补充连续编辑后只发布最新代际的断言。前缀补页期间专门的 IME 和字体刷新序列仍无端到端用例。 |
| 状态迁移与 `.cdoc`，Terra/medium | 检查 #232 的失败、重试、取消、请求代际与设置通知，以及 #225 的严格字段和 `Opaque` 保留，未发现确定缺陷。已增加未来主题版本的未知字段回归。 |
| CI、模块结构、依赖、文档与注释，Terra/medium | 检查 #220、#223、#227、#228、#231 的工作流和文件边界。修复垂直导航迁移后留在视觉行首尾方法上的旧注释。核对新增核心文件的 SPDX、统一署名及中文模块职责。 |
| 性能与行为覆盖，Terra/medium | 检查 #221、#224、#230 的夹具、度量边界及复用契约，未发现确定缺陷。要求复验混合文档回流和同 ID 段落的历史重塑。 |
| 最终完整 diff，Sol/medium | 发现焦点位于前缀外时无法打开、部分与完整布局间发送单段增量时缺少段落，以及迁移后残留的注释。前两项已用失败用例复现，修复后全部 6 个打开布局用例通过。单段、撤销和输入法共用前缀增量校验。修复后复查无阻断发现。 |

## 决策与工作记录

- 2026-12-03 建立本批任务，基线 `ff591cad`。
- #220 保留条件门禁的名称与路径选择，将完整的 12 片放在 Nightly。按 [CI run 47017258569](https://github.com/VibeSTEM/caret/actions/runs/47017258569) 的逐用例耗时回放，原历史分片测试耗时范围为 19.3–61.5 分钟，按新分配估算为 30.2–33.9 分钟。回放未计入构建和排队，也未实跑新 Nightly。合入后的 PR 或 main push 墙钟、runner 分钟、最慢分片及 Nightly 对照需等对应远端运行。
- #221 更新变化段落的文本诊断，保留其他段落及公式的诊断。在所有结构片段均位于重启页之前时，从该边界处理纯文本后缀。复杂片段落在重启页或后续页、后缀含需重新投影的公式、或分页分组跨越边界时，走通用布局复用。
- #222、#229 按分页分组选择截断边界，不足一页或无法闭合的 `keep_with_next` 链回退到完整布局。编辑先发布当前前缀，过期的补页任务在收集、塑形、分页阶段或帧编码的边界响应取消。页面及段落从类型化投影直接编码为 CBOR。浮点保留 binary64，以保持原协议和 Miri 路径。
- #224 将字体目录对照接入现有 Rust 打开基准和 PowerShell 用法。显式目录用于隔离字体文件与字体面规模，Windows 和 Linux 实机数据待补充。两种顺序的耗时波动较大，子集的排版结果也不同，现有实测不足以支持扩展带特定语言规则的系统回退缓存。
- #226 已确认 Nightly Rust CPU 权重来自优化前的 `46903416414`。两次查询均未找到 `ff591cad` 或更新提交的 `main` Run，待该轮各目标实际墙钟可用后更新并复验权重。
- #227 打开前缀、段落塑形及单段分页从 `layout/produce.rs` 拆出。垂直导航拆到专用模块，并拆分块边界导航与正文视觉候选计算。
- #231 `caret-app/build.rs` 的模块注释描述构建时解析及生成运行时目录，Miri 与普通运行时共用现有读取路径。
- #232 在 Qt 事件队列中合并待处理的提交请求，取消或关闭时使旧请求代际失效。失败后的新提交继续走同一验证与持久化路径。
