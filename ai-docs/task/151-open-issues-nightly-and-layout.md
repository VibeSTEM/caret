# 151 — 修复夜间检查与文档布局的开放问题

- 状态：implemented
- 依赖：136、141、145、149、150
- 优先级：P1
- 创建 / 更新：2026-12-03 / 2026-12-03

## 目标与范围

在 `ab76628d` 上核对当时全部 10 条开放 Issue，恢复 Windows 构建和完整 Miri 检查，更新 Nightly 基准调度，验证大量字体和连续编辑场景，并记录打开帧编码的协议依据。此前的实现和验证记录见 [任务 150](150-open-issues-followup.md)。

相关规范见 [验证与评审](../standards/validation-and-review.md)、[测试](../standards/testing.md)、[CI](../standards/ci.md)、[分层](../standards/layering.md)和[注释](../standards/comments.md)。

## 验收与证据

| Issue | 处理与验证 |
| --- | --- |
| [#220](https://github.com/VibeSTEM/caret/issues/220) | 用相同口径比较 `main` push，运行创建到结论，runner 时间为各作业起止时间之和。[47029281368](https://github.com/VibeSTEM/caret/actions/runs/47029281368) 的 53.7 / 428.3 分钟降为 [47078041819](https://github.com/VibeSTEM/caret/actions/runs/47078041819) 的 19.0 / 36.6 分钟。其 Miri 仅烟测，用时 2.25 分钟。[PR CI](https://github.com/VibeSTEM/caret/actions/runs/47077945021) 为 11.0 / 30.2 分钟，烟测 1.95 分钟。Nightly 保留 12 片，已完成的最慢片为 44.2 分钟，第 11 片在 90 分钟上限处取消，后续复验见 #237。 |
| [#224](https://github.com/VibeSTEM/caret/issues/224)、[#238](https://github.com/VibeSTEM/caret/issues/238) | 增加大/小目录的重复测量，分别记录首屏、完整打开、编辑和结构撤销。在 791/105 面显式字体目录中，剔除夹具和快照析构后，结构撤销为 289/307 µs。同版本旧计时口径为 407/339 µs。系统目录采样的 1,404 个主线程栈中有 3 个命中系统字体回退，均在夹具准备阶段。该机器未复现 3,692 面环境。大/小显式目录改变了字体匹配和分页，本次数据不足以证明扩大系统回退缓存能够加速同版打开。 [字体对照记录](141-macos-large-font-profile.md) |
| [#226](https://github.com/VibeSTEM/caret/issues/226) | 从 [Nightly 47078099822](https://github.com/VibeSTEM/caret/actions/runs/47078099822) 的三个成功基准作业日志取各目标启动到下一目标或上传的间隔并取整。原三片作业为 6.0 / 8.1 / 8.3 分钟。以新实测回放分片时，百万字目标各占一片，分片估计为 265 / 294 / 284 秒。新分组已在首轮 Nightly 实跑，墙钟记录见远端复验。 |
| [#236](https://github.com/VibeSTEM/caret/issues/236) | 将 `synchronization` 放入 Windows 的 Rust FFI 共享链接接口，使桌面程序与 QML 测试继承同一依赖。Windows 2022 的 `cargo build --locked --package caret-launcher` 已在 PR CI 通过，两个 Nightly Windows 作业仍待复验。 [Windows SDK 接口说明](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-waitonaddress) |
| [#237](https://github.com/VibeSTEM/caret/issues/237) | 用 `ab76628d` 的 425 项 Miri 列表及原权重重放分配。第 11 片共 40 项，与 [失败日志](https://github.com/VibeSTEM/caret/actions/runs/47078099822/job/144154561746) 的前七项吻合。第八项是 `shrinking_the_open_prefix_publishes_every_newly_visible_paragraph`。原夹具在初始打开中塑形 20,800 字节的文本，中止采样栈位于字素边界处理。使用更窄的页面和 320 字节文本保留了打开前缀和补齐 97 段的断言。macOS arm64 的固定 nightly Miri 单测完成于 272.92 秒，Ubuntu runner 约 174 秒。首轮复验第 11 片用时 30 分 05 秒，完整 12 片通过，最慢一片用时 40 分 19 秒。[Linux 第 11 片日志](https://github.com/VibeSTEM/caret/actions/runs/47108413825/job/144260311017) |
| [#239](https://github.com/VibeSTEM/caret/issues/239) | Miri 烟测作业在 GitHub Actions 摘要中显示 `main` 最新 Nightly 的结论和运行链接，并对非成功状态发出 warning。用 [真实失败运行 47078099822](https://github.com/VibeSTEM/caret/actions/runs/47078099822) 验证摘要和 warning。另验证运行中、成功、无运行和 API 失败。PR/main 保留烟测范围。 |
| [#240](https://github.com/VibeSTEM/caret/issues/240) | 处理新文档或字体代际后等待 75 ms 静默窗口再启动补页。macOS arm64、Rust 1.100 debug，同一约 51 万字符的 400 段夹具，8 次输入间隔 10 ms，结束后继续每 10 ms 轮询。`ab76628d` 只移入测量用例，两个版本交替运行，各预热一轮并记录三轮。每轮取消 / 重启由 8 / 8 降至 1 / 1。最后一次输入到补齐页面的区间为 713–983 → 763–953 ms，中位数 794 → 814 ms，后台验证并行期间区间有重叠。使用 `cargo test --locked -p caret-app --lib repeated_edits_converge_after_a_quiet_window -- --ignored --nocapture` 复测。 |
| [#241](https://github.com/VibeSTEM/caret/issues/241) | 保留直接编码器。`ciborium` 0.2.2 会尝试 binary16 以缩短编码，当前公开接口无法指定 binary64，AArch64 半精度转换还会触发 Miri 不支持的内联汇编。浮点协议测试与应用层独立解码测试分别验证帧格式和完整投影。与 #224 共用的百万字打开对照中，候选版与基线的完整打开耗时区间有较大重叠。 [ciborium 的编码规则](https://docs.rs/ciborium/0.2.2/ciborium/#always-serialize-numeric-values-to-the-smallest-size) |
| [#242](https://github.com/VibeSTEM/caret/issues/242) | 每片记录测试开始及计时，成功的 Nightly 作业按尝试上传报告。导入器核对 12 个分片的身份、提交、尝试、完整测试清单和实际忽略状态，再原子替换 TSV。未实测用例沿用 26 秒估值并在日志中列名。已在原提交 `000f0797` 导入 [47108413825](https://github.com/VibeSTEM/caret/actions/runs/47108413825) 第一次尝试的 12 份完整成功报告，覆盖 419 个通过和 7 个显式忽略的用例。旧分组的逐例计时合计为每片 1,136–2,340 秒，新权重回放估计为 1,862–1,931 秒，均未计作业准备时间。 |

## 本地验证

| 环境 / 命令 | 结果 |
| --- | --- |
| macOS arm64，`cargo test --locked --offline -p caret-app --lib layout_float_wire_format_differs_from_ciborium` 和 `cargo test --locked --offline -p caret-app --lib binary_open_frames_round_trip` | 两项通过，覆盖浮点编码和完整布局帧的独立解码。 |
| `actionlint .github/workflows/ci.yml .github/workflows/nightly.yml` | 工作流静态检查通过。 |
| macOS arm64，`cargo test --locked --offline --workspace` | Rust 工作区和 20 个 CTest 目标通过。直接运行 CTest 的早期尝试有一项 `Qml.ShellLoad` 超过 60 秒，本轮复跑该项用时 20.83 秒。 |
| `cargo format --check`、`cargo lint layering --no-build --check`、`cargo clippy --locked --offline --workspace --all-targets -- -D warnings` | 跨语言格式、Rust/CMake 分层和 Clippy 检查通过。 |
| `cargo ub-check --smoke`、`cargo test --locked -p caret-tests --bin caret-tests miri::` | 应用 6 项、内置字体 1 项、DSL 5 项烟测通过。Miri 分片和报告单测 10 项通过。 |
| `cargo ub-check --shard 364/426 --report <临时目录>/shard-364.tsv --report-set local-check-20261203` | 实际运行一项 Miri 路径用例，日志显示开始、成功和 26 秒分配估值。报告写入正确的分片、提交、运行组和按实测耗时上取整的 1 秒。 |
| `cargo test --locked -p caret-tests --bin caret-tests conditional_miri_and_sanitize_asan_follow_affected_domains` | 新报告模块的独立改动会触发 Miri 烟测。回归先在旧选择器复现，加入模块目录后修复。 |
| macOS arm64，`cargo coverage` | 产品函数覆盖 86.20%，行覆盖 89.36%。全局和逐 crate 门槛均通过，完成时间早于 Miri 夹具的最后一次缩小。 |
| macOS arm64，`cargo coverage native` | 20 个 CTest 目标通过。产品函数覆盖 91.79%，行覆盖 86.89%，均通过 85% 门槛。LLVM 报告 9 个函数的覆盖数据不匹配，上一批本机复验也报告该警告。 |

## 分领域评审

- 布局与 CBOR，Terra/medium。核对文档和字体代际、IME、前缀/完整布局、FFI 状态和 Qt 轮询。保留线程启动失败时清除旧前缀的同步完整排版。仍缺少过期任务与 IME 或字体刷新组合的专门跨层用例。
- CI 与构建，Terra/medium。核对路径门控、Windows 缓存、读权限、基准分配及成功后上传策略。各平台复验状态见远端复验。
- 性能与证据，Terra/medium。发现编辑流测量有多余固定等待，已改为从最后一次编辑返回开始连续轮询。撤销样例将构造和析构移出计时区间，字体对照记录分页差异与噪声。
- Miri 报告，Terra/medium。核对分片与 libtest 事件边界，提出报告原子写入、实际忽略清单核验和耗时向上取整，已补齐实现。
- 最终完整 diff，Sol/medium。修复新报告模块路径漏触发烟测、并发写入固定临时路径，以及全部分片检查成功前发布报告的问题。复核通过。

## 风险与回退

对照分片结果、桌面链接及长文档编辑协议，按行为撤回对应变更。未收到同一次尝试的 12 份成功 Miri 报告时，保留最后一套实测权重。背景任务的取消、发布与输入法交互都需要在回退时复验。

## 远端复验

- [PR #243](https://github.com/VibeSTEM/caret/pull/243) 的首轮 Nightly 中，Windows workspace 和 ASan 在链接 `caret_shell_load_test.exe` 时均缺少 `WaitOnAddress` / `WakeByAddress*`。将平台库放到 `caret_ffi` 导入目标的链接接口，由桌面、ViewModel 和测试程序共同使用。领域检查与完整差异复审通过。[Windows workspace 日志](https://github.com/VibeSTEM/caret/actions/runs/47108413825/job/144260310222) · [Windows ASan 日志](https://github.com/VibeSTEM/caret/actions/runs/47108413825/job/144260310264)
- 同轮三个 Rust CPU 分片作业墙钟分别为 5 分 47 秒、6 分 31 秒和 7 分 15 秒，全部通过。三片时间差由原来的约 2 分 18 秒降为 1 分 28 秒。
- [PR CI 的 Miri 烟测](https://github.com/VibeSTEM/caret/actions/runs/47108391799/job/144260713330) 通过，日志发出 `main` 最新 Nightly 的失败 warning，并链接到对应运行。
- 共享链接接口改动在 macOS 通过 20 个 CTest 目标、`cargo lint layering --no-build --check` 和 `cargo format --check`。
- [Windows 修复的 PR CI 47111002351](https://github.com/VibeSTEM/caret/actions/runs/47111002351) 的 12 个适用作业全部通过，Windows 桌面链接用时 9 分 37 秒。[首轮 macOS sanitizer](https://github.com/VibeSTEM/caret/actions/runs/47108413825/job/144260310686) 因托管 runner 未分配而取消。下一轮 Nightly 复验 Windows 矩阵、macOS sanitizer 和新权重分组。
