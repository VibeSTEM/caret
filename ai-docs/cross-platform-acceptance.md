# 跨平台验收台账

更新日期：2026-12-26。首次盘点基线：`ed1aaaabd4839e2d7f048f53fa4b78d7147d7476`（main，#302）。

本页集中维护 **已实现能力的跨平台验收证据与缺口**，不另造行为规格，也不把未实现功能迁成等待验收的事项。行为与完成标准仍由 [任务索引](task-index.md)、各任务、[测试规范](standards/testing.md)和[验证与评审](standards/validation-and-review.md)定义；此处是执行入口与证据索引。不要为同一平台缺口横跨多个 issue 重复登记。

## 1. 状态与证据

- **待验**：未执行或无可核实回执。**部分**：已有特定版本/场景的证据，仍有未验子项。**通过**：指定提交、平台、场景与预期完整匹配。**失败**：有可复现失败日志；附问题单和解除条件。**不适用**：明确记录原因。
- 分离三类证据：A = 自动化（Rust、C++、QML、offscreen、sanitizer）；B = 已构建/已打包产物的实际启动；C = 有真实桌面、实际键盘/系统输入法及跨进程交互的验收。A/B 通过不自动意味着 C 通过；Linux 的 X11 与 Wayland 互不替代，Windows 原生与 Wine 互不替代。
- 每行回执标明 build SHA、OS/版本/架构、Qt/工具链、构建类型、显示后端/QPA、DPR/缩放、键盘布局与输入法（如适用）、步骤、预期、实际及日志或裁剪截图。版本不同不得伪造当前通过。实际只测过一个平台时保持其他列待验。
- 平台差异先采证，再决定是否需要适配；测试失败和实现缺口关联相应 issue。完成验证后，将证据回链相关 task 与 issue，并按其验收条件更新状态。

## 2. 已有自动化与打包证据（不要重复把历史绿勾当作最新验收）

| 证据 | macOS | Windows | Linux | 说明 |
| --- | --- | --- | --- | --- |
| [2026-12-22 Nightly](https://github.com/VibeSTEM/caret/actions/runs/51182785609)（`89749c1`）workspace | 通过 | 通过 | 通过 | 已执行三平台全量测试，旧版本证据 |
| 同轮 sanitizer | **失败** | 通过 | 通过 | macOS Qml.DocumentInteraction 55/55 通过但 LSan 1192 bytes，CTest 30/31；[#303](https://github.com/VibeSTEM/caret/issues/303) |
| 同轮 macOS Objective-C++ lint | **失败** | 不适用 | 不适用 | 当时的 const 返回值告警已由 #305 修复；#303 |
| [2026-12-23 main CI](https://github.com/VibeSTEM/caret/actions/runs/51341625191)（`ed1aaaab`） | 未运行 | 未运行 | 通过 | Ubuntu test-rust、test-native 等作业成功，按需跳过作业不记为通过 |
| [2026-12-25 Nightly](https://github.com/VibeSTEM/caret/actions/runs/51854084317)（`70f96050`）workspace | 通过 | 通过 | 通过 | #294 后实际执行，同轮 [macOS Objective-C++](https://github.com/VibeSTEM/caret/actions/runs/51854084317/job/160313499422) 通过 |
| 同轮 sanitizer | **失败** | 通过 | 通过 | [macOS](https://github.com/VibeSTEM/caret/actions/runs/51854084317/job/160313499410) 30/31，见 [#303 隔离记录](research/2026-12-23-macos-lsan-isolation.md) |
| [2026-12-26 分支 Nightly](https://github.com/VibeSTEM/caret/actions/runs/51949961782)（`e8c4f8f7`）sanitizer | 通过 | 通过 | 通过 | [macOS 两组各 32/32](https://github.com/VibeSTEM/caret/actions/runs/51949961782/job/160619443705)，[Linux 已移除字体例外](https://github.com/VibeSTEM/caret/actions/runs/51949961782/job/160619443914)，合并后仍需 main 回执 |
| 同一分支提交 workspace | 通过 | 通过 | 通过 | [macOS 重试](https://github.com/VibeSTEM/caret/actions/runs/51949961782/job/160624908460)取得 runner 后通过 |
| 周度 Linux 打包（任务 [123](task/123-coverage-ratchet-and-package-schedule.md)） | 不适用 | 不适用 | **历史通过** | [2026-12-20 schedule 50688352237](https://github.com/VibeSTEM/caret/actions/runs/50688352237)，package (linux-x86_64) 成功；123 中“等待首次定时执行”已过时，回填时不需重跑以证明首次成功 |
| [三平台 package 手动演练](../.github/workflows/package.yml) | 待当前版本 | 待当前版本 | 待当前版本 | 新 Kit/CI 变更后同 commit 验证安装树、运行资源、移除开发环境变量后启动；签名/PE 检查按现行工作流，不把 Linux 定时 dry-run 当三平台验收 |

在各台机器的干净 checkout（同一候选 SHA）先按仓库规范运行：

```sh
cargo test --locked --workspace
cargo build --locked -p caret-launcher
cargo run --locked
```

`cargo run` 是真实桌面入口，人工验收不设置 offscreen，不借无交互的 headless runner 判定 IME。已经有同一 SHA 对应的完整 CI 回执时可复用 A 类结果，无需每台实机重复全量 Rust 测试。隔离临时文档/恢复目录，使用自建夹具，避免覆盖真实文档或改变用户系统输入源；人工切换由验收人员自主进行。

## 3. 真实桌面统一执行矩阵

下列仅提取现有任务的外部验收，编号是台账定位键，不替代 task 编号。macOS “部分”仅指已有历史 Cocoa/定向回归，不判定完整本轮通过。

| ID | 场景 | macOS | Windows | Linux | 归属／当前证据 |
| --- | --- | --- | --- | --- | --- |
| CP-01 | 真实窗口入口、标题栏、窄窗口、Settings 齿轮及与现有 HTML 样式对照 | 部分 | 待验 | 待验 | [007](task/007-ui-m0.md) 历史实窗通过部分；UI 外观暂停，不作为其他任务阻塞 |
| CP-02 | 数学宿主进入/退出，方向键、Esc、Enter、点击、拖选、跨正文/公式 | 部分 | 待验 | 待验 | [#269](https://github.com/VibeSTEM/caret/issues/269)、[069](task/069-math-interaction-and-platform-acceptance.md)、[011](task/011-impl-math.md)；自动化已验证多个行为，069 完整实窗表待回填 |
| CP-03 | MathTree/Source 与同布局 Latin 输入源等效；MathText/正文 IME 保真 | 部分 | 待验 | 待验 | [078](task/078-math-latin-input-source-parity.md)，macOS TIS/US/British/German 定向及 CTest 通过；完整物理键、死键与候选窗实测仍缺 |
| CP-04 | 表格、格内公式、跨页命中及应用前后台切换 | 部分 | 待验 | 待验 | [012](task/012-impl-table.md)、[046](task/046-table-layout-and-canvas.md)、[106](task/106-table-shared-host-interaction.md)；Cocoa 过四类定向用例和 70 行第 2 页点击，应用间切换/其他平台待验 |
| CP-05 | 已交付剪贴板形状的真实跨进程 MIME 与纯文本外部应用 | 待验 | 待验 | 待验（X11、Wayland 分列） | [091](task/091-rich-clipboard-integration.md)、[105](task/105-clipboard-math-range-and-platform.md)；只提取平台验收；105 的 Math 局部片段、主题迁移和错误呈现仍是功能工作 |
| CP-06 | Save/Save As、已有目标外部变更、自动保存、恢复副本与关闭 | 部分 | 待验 | 待验 | [018](task/018-document-lifecycle-history.md)、[037](task/037-autosave-implementation.md)、[164](task/164-trusted-save-snapshot-path.md)、[165](task/165-ffi-trusted-save-snapshot.md)，并复验 #298/#299 后受信快照；自动化不替代系统对话框 |
| CP-07 | 打包产物冷启动、资源与字体、依实际 OS 验证 | 待当前版本 | 待当前版本 | 待当前版本 | [006](task/006-infra-ci.md)、[123](task/123-coverage-ratchet-and-package-schedule.md)；同时记 A/B 两层，不能推导 C |
| CP-08 | 多核布局及首屏/补页/键入，使用系统字体的大/小目录 | 有历史 M4 基准 | 待同机数据 | 待同机数据 | [#263](https://github.com/VibeSTEM/caret/issues/263)、[158](task/158-benchmark-and-parallel-paragraph-shaping.md)、[150](task/150-open-issues-followup.md)；只验收现有路径，不把未接线的手动线程选择标记通过，不为复现不同机器绝对时延设置统一阈值 |

### CP-02 / CP-03 数学与输入法一轮脚本

1. 使用固定字体，创建正文（含 InlineMath）、Equation、两行多列 Align（含空 cell/不同宽度）、表格内 InlineMath/Equation/Align、嵌套分式和混合 RTL/LTR 的数学 TextFlow。空宿主单独检查。
2. 用物理键和鼠标先走宿主进入/离开、横纵导航、Shift 扩选、跨 Align 的 `&`、目标 x、拖选跨宿主及复制粘贴；检查光标/选区/绘制的一致几何，失败的跨槽位编辑必须原子拒绝。
3. 中文与相应拉丁输入源，在同一布局比较字母/数字/标点/反斜线；US + 至少一个非 US（British/German），检查德语刻音/死键、AltGr/Option/Command、空 event text。区分平台真实布局映射与美式硬编码，不能仅凭 ImHints 查询通过。MathTree/Source 不接受预编辑，MathText `\text{...}` 与正文可组合和提交 Unicode；验证候选窗、取消、焦点返回。Unicode 数学符号通过允许的命令/粘贴，缺字诊断后恢复。
4. 输入非法 TeX 草稿、切换文档、验证旧 generation 结果不能提交；撤销一次、重开、核对有效树内容及焦点/历史。检查既有 [#126](https://github.com/VibeSTEM/caret/issues/126) Linux 报告（069 中标为未复现）而非假定当前仍存在。
5. 桌面 bug 先记录稳定步骤、预期/实际和平台差异；能确定复现则加领域/Qt 回归。平台无问题时仅回填证据，不额外添加平台实现。

### CP-04 / CP-05 / CP-06 文档与桌面集成

- 表格：Tab/Shift+Tab、键位、虚线、主题、双向跨格拖选、纯公式格、裁剪、第二页命中、DPR/缩放、与其他应用切换后恢复焦点；保持 Rust 宿主规则，不另做 Qt 业务模型。
- 剪贴板：两个独立 Caret 进程与一个纯文本外部应用，用当前支持的 Inline/Blocks、完整公式/表格、Unicode 与 TeX 回退；Linux 分别记录 xcb 和 wayland、选择所有权和延迟读取、源进程退出；Windows 检查系统剪贴板 MIME 与 Unicode fallback。尚未交付的 Math 局部片段等走 105，不当作现有功能通过。
- 保存恢复：对临时文件检查非 ASCII 路径、合法长总路径与文件名分量、另存为、同路径别名、外部修改冲突、自动保存与关闭交错、失败回执及恢复；按实际文件系统语义检查，不对真实文件做破坏操作。

### CP-08 性能

同一机器、同 SHA、同 Release、同语料，分别测 1/2/4/Auto（无法通过现有产品 UI 选择时只用引擎支持的基准入口并明确限制），冷暖、首屏、完整补页、输入延迟 p50/p95、RSS、取消以及线程实际数量；工程 CI 与产品性能分开。先复用 [158](task/158-benchmark-and-parallel-paragraph-shaping.md) 的单机对照，不把 Apple Silicon 的绝对耗时当其他机型门槛。对于 105/263 仍需实施的功能，优化计划不挂作纯验收。

## 4. 开放 issue 分流与非平台堵塞

2026-12-23 初次查询仅三条原开放 issue；本轮又登记一条已证实的 Nightly 阻塞 #303：

| Issue | 分类 | 下一步／解除条件 |
| --- | --- | --- |
| [#269](https://github.com/VibeSTEM/caret/issues/269) | 主要是外部真实窗口/输入法验收 | 使用 CP-02/03/04/05 中当前已实现能力；三平台实窗以及任务 069/078 明确回执后再闭环。macOS 定向通过不等于完整手测；不要仅凭 Linux CI/Windows 链接关单 |
| [#263](https://github.com/VibeSTEM/caret/issues/263) | 实现与基准路线图 | 第一阶段剩余线程偏好接线，第二阶段帧编码/后台打开及后续阶段按实测热点推进；不是纯平台验收。源码 `crates/caret-app/src/settings/preferences.rs` 仅校验 `layout_threads`；`crates/caret-engine/src/layout/produce.rs` 提供 setter 但没有 app/FFI/native/QML 调用；[concurrency](architecture/core/concurrency.md) 明确透传及设置控件待后续。先将有效偏好贯通完整布局及 background 服务，确认 1/2/4/Auto 实际 worker count、预算裁剪、选择保存/重开、小文档/单段快路、稳定顺序；不再重做段落并行本体 |
| [#271](https://github.com/VibeSTEM/caret/issues/271) | 新功能与 schema 决策 | [math](architecture/editor/math.md) 明确当前只支持无编号公式；[166](task/166-cdoc-evolution-matrix.md) 已冻结兼容规则。前置为 M1 独立视觉门槛与 M3 互操作契约；先确定单式 Equation 的稳定目标身份、编号/抑制、label/ref、重名/未解析和版本策略，前置满足后再更改 schema 并实现正文引用和撤销/重排/持久化。Align 行级、TeX 对应语义后续另分阶段，不把当前未实现形式标记为验收通过 |
| [#303](https://github.com/VibeSTEM/caret/issues/303) | 待主线复验 | 分支三平台 sanitizer 已通过，见[隔离记录](research/2026-12-23-macos-lsan-isolation.md)。合并后核对 main 同轮 workspace、sanitizer 与 macOS ObjC++ 后再关闭。与 #269 真实输入法门槛独立 |

补充核查：#268 已关闭的是独立数学度量测试基础，不代表 LaTeX 视觉完全对齐。任务 [168](task/168-math-lualatex-baseline.md) 的 13 个固定字体样本有 11 个达目标容差；`matrix_pmatrix` ΔW=-0.592em、`cases_piecewise` ΔW=+2.388em、ΔH=ΔD=-0.561em 是显式 `knownGap` 护栏，属于布局算法后续验证，不是 Windows/Linux 验收。不要提高正常容差或删掉已知缺口来消掉问题。也不要把已关闭的 #273/#275/#277–#283 重新作为无条件外部堵塞；若后续复测发现独立新缺陷，提供最新 commit 和可重现证据另行跟进。

## 5. 回执与维护

| 日期 | CP-ID／子场景 | SHA | OS / Qt / 后端 / DPR / 输入源 | 级别 | 命令或人工步骤 | 预期与实际 | 状态／证据／问题 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-26 UTC | 分支 Nightly | e8c4f8f7 | 三平台 runner / Qt 6.12.0 / offscreen，DPR 未核实 | A | 手动执行 | 三平台 workspace 和 sanitizer 通过 | 见第 2 节，待合并后主线复验 |
| 2026-12-25 UTC | Nightly | 70f96050 | 三平台 runner / Qt 6.12.0 / offscreen，DPR 未核实 | A | 定时执行 | 三平台 workspace、ObjC++、Windows/Linux sanitizer 通过，macOS sanitizer 失败 | 见第 2 节，#303 |
| 待执行 | CP-02 / CP-03 — Windows 真窗口 | — | — | C | — | — | 待验 |
| 待执行 | CP-02 / CP-03 — Linux X11 / Wayland 分开 | — | — | C | — | — | 待验 |
| 待执行 | CP-02 / CP-03 — macOS 完整物理键与 IME | — | — | C | — | — | 待验 |

每轮先填回执，再更新矩阵；同一日志只链接一次，保留原提交证据。将通过/失败证据回链原 task、issue；纯验收缺口可在本文件集中跟踪，避免重复登记。若环境不可用只记待验，不标 blocked 的实现工作；真正失败的行有对应 issue 和可操作解除条件。

2026-12-23 初次整理仅检查仓库公开 issue/评论、任务文档、源码 grep、实际 Actions job 日志以及本机 `actionlint .github/workflows/nightly.yml`（退出 0）；未进行三平台构建、手动 IME 实验或 benchmark。后续 Nightly 结果见第 2 节，真实窗口仍待验。
