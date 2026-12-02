# 129 — 长文档保存与输入法性能

- 状态：done
- 依赖：030、041、128
- 优先级：P2
- 创建 / 更新：2026-12-02 / 2026-12-02

## 目标与背景

长文档生成保存快照时会复制正文及媒体，并重复推导当前正文的必需能力。输入法预编辑及提交的回滚检查点会复制基线与预览的布局快照，以及上一次预览会话。沿现有入口减少这些工作，并用相同负载比较前后耗时。

## 必读

- [性能基准与热点优化](041-performance-benchmarks-and-optimization.md)
- [验证与评审](../standards/validation-and-review.md)、[测试规范](../standards/testing.md)、[提交规范](../standards/commits.md)

## 范围与非目标

- 保存快照从会话借用已提交正文及原始文件元数据，沿用 `.cdoc` 编码和校验。
- 输入法处理共享不可变布局快照，将上次预览会话移交给回滚点，保留预编辑、提交、取消及失败回滚的状态语义。
- 测量 Rust 应用层操作，Qt 窗口、磁盘写入和 GPU 延迟另需测量。

## 前置条件与实施步骤

1. 在同机、相同 Criterion 配置下运行 100k / 1M 保存和 100k IME 提交与预编辑基线。
2. 修改 `caret-doc` 文件编码和 `caret-app` 保存及布局快照持有方式。
3. 运行相关 Rust 与桌面端回归检查，复测基准并记录限制。
4. 完成独立领域检查，处理发现后进行完整 diff 评审。

## 验收标准

- [x] 保存字节及失败代码保持兼容；能力声明据当前正文生成，媒体可往返。
- [x] 输入法预览及失败恢复使用正确代际，提交和取消保持现有行为。
- [x] 候选改动以现有 Criterion 场景对照，记录输入、构建配置和实际效果。
- [x] 相关验证及独立评审完成，并记录未覆盖项。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-02 | macOS 27.2.1 arm64，Rust 1.100.0，release Criterion | 保存和 IME 前后可比 | 保存采用负载较稳定的反向复测，IME 分别按先旧后新和先新后旧测量。详见下表。 |
| 2026-12-02 | `CARGO_NET_OFFLINE=true cargo verify-changed` | 变更范围格式、Clippy 和测试通过 | 格式、Clippy 通过；测试调度缺少锁定的 `cargo-nextest 0.9.152`，改用 workspace Cargo 测试。 |
| 2026-12-02 | `cargo fmt --all -- --check`、`git diff HEAD --check`、`cargo clippy --locked --offline -p caret-doc -p caret-app -p caret-ffi --all-targets -- -D warnings` | 修改源码及直接消费者通过格式与静态检查 | 通过。任务页相对链接及索引条目已核对。 |
| 2026-12-02 | `cargo test --locked --offline --workspace` | 保存兼容、IME 成功与失败状态、Rust 消费者及桌面集成通过 | 通过。包括 `caret-app` 415 个测试、公开文档集成 26 个测试，以及原生聚合中的 20 个 CTest 场景和 qmllint。Rust 崩溃子进程测试入口按既有设计由父测试启动。 |
| 2026-12-02 | `CARGO_NET_OFFLINE=true cargo coverage` | Rust 覆盖率门槛通过 | 通过。全局函数 85.77%，行 89.40%，13 个受测 crate 均达到各自门槛。 |
| 2026-12-02 | `CARGO_NET_OFFLINE=true cargo coverage native` | 原生覆盖率门槛通过 | 通过。20 个 CTest 场景通过，产品函数 91.80%，行 87.05%。LLVM 报告 8 个函数数据不匹配，与 [128](128-health-followup.md) 的记录一致。 |
| 2026-12-02 | `cargo test --locked --offline -p caret-doc -p caret-app -p caret-ffi` 及三包 Clippy | 补测活动预编辑失败恢复后通过 | 通过。测试共 566 个，包含活动预编辑发布失败与重试。 |

### 本机性能对照

以 `2c2ce4a0` 为基线，与本分支使用相同 Rust release 配置编译。保存基准为 `cargo bench --locked -p caret-app --bench document_history_save_criterion -- serialize_save_snapshot`，IME 及普通输入基准为 `cargo bench --locked -p caret-app --bench document_view_input_criterion -- 'one_character_edit_and_ui_delta|ime_candidate_commit_and_ui_snapshot|ime_fast_preedit_update_and_ui_snapshot'`。对照各取 15 个样本，预热 1 秒，目标采样 3 秒。反向复测先运行优化版本并保存 Criterion baseline，再运行原版本对照。CPU 型号受本机权限限制未读取。

保存夹具分别包含 500 和 5,000 段多语言正文，不含媒体。计时包含保存快照编码、保存检查点与 SHA-256 摘要，排除打开、排版和磁盘写入。输入夹具包含 500 段、计入换行共 100,499 个 Unicode 字符。计时包含 Rust 事件处理与 UI JSON，排除会话准备、Qt、字形栅格化和 GPU。表中数字取 Criterion 的每操作均值估计，百分比按原版本为分母计算。

| 场景 | 优化前 | 优化后 | 观察结果 |
| --- | ---: | ---: | --- |
| 10 万字符保存快照 | 2.193 ms | 2.057 ms | 减少 6.2%，反向复测 p < 0.05 |
| 100 万字符保存快照 | 23.910 ms | 21.330 ms | 减少 10.8%，反向复测 p = 0.01 |
| IME 候选提交 | 1.683 / 2.021 ms | 1.481 / 1.495 ms | 两轮分别减少约 12% / 26%，各 p < 0.05 |
| IME 预编辑更新 | 1.786 / 2.147 ms | 1.639 / 1.733 ms | 两轮分别减少约 8% / 19%，各 p < 0.05 |
| 普通单字输入 | 1.212 / 1.478 ms | 1.287 / 1.285 ms | 一轮增加约 6%，一轮减少约 13%，未得到稳定方向 |

前两轮保存对照跨越了主机高负载变动，分别显示大幅变慢和变快，均未用于估计收益。普通单字输入对照也随轮次波动。以上是单机诊断，收益幅度和真实窗口延迟仍需在稳定环境复测。

## 风险与回退

文件编码保留原有校验顺序及格式，布局快照在发布后只读。两个模块的改动可独立回退。

## 决策与工作记录

- 2026-12-02：根据既有基准与代码路径，选取保存编码和输入法布局快照作为本轮优化范围。
- 2026-12-02：三项独立领域检查覆盖存储兼容与保存点、IME 状态与回滚、性能和测试证据。独立完整 diff 评审以 `2c2ce4a0` 为基线，未发现待修复问题。评审读取测试及基准证据，未独立重复运行；真实窗口延迟不在此次检查范围内。
- 2026-12-02：Brooks 复查发现活动预编辑的后续发布失败缺少直接断言。补测错误后继续发布旧预览、保持原代际并可重试更新。

## 完成摘要

保存快照借用正文与元数据，减少两次深复制和一次能力推导。IME 检查点共享布局并接管旧预览会话。本机基准、测试、覆盖率和评审均已完成。
