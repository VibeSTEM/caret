# 157：处理开放 CI 与测试治理 Issue（#246、#247、#248、#249）

- 状态：done
- 分类：CI/测试
- 优先级：P1
- 依赖：156
- 规模：S

## 背景与目标

梳理仓库全部 7 个开放 GitHub Issue，清理滞后项并逐一完成可落地的工程修复：

- **已关闭的滞后项**：
  - `#251`（`caret-toolchain` 缺少 rustup 重试）：`.github/actions/caret-toolchain` 已在 PR #260 移除并迁移至 `yuki-kit/.github/actions/project-toolchain`，已关闭。
  - `#244`（Nightly Miri 分片权重波动）：3 次连续 Nightly 对比证实 0.71–1.37× 波动为 runner 速度随机漂移；叠加本任务中将 Nightly Miri 简化为单作业定向套件，12 分片本身不再存在，已关闭。
- **本任务完成项**：
  1. **`#246`**：收窄 `.github/workflows/ci.yml` 中 `windows-desktop-link` 触发条件为 `needs.changes.outputs.code == 'true' && (needs.changes.outputs.native == 'true' || github.event_name == 'push')`，避免纯 Rust PR 消耗 6–9 分钟 Windows runner 成本，并在 [持续集成规范](../standards/ci.md) 写明成本与 `caret_ffi` 链接接口覆盖理由。
  2. **`#247`**：鉴于 `caret` Rust 工作区手写 `unsafe` 数量为 0，经维护者确认采用方案 A，对齐 `yuki-kit` / `vibestem-kit` 的按需/定向 Miri 策略：将 `.github/workflows/nightly.yml` 的 12 分片 Miri 矩阵简化为单作业 `cargo ub-check`（覆盖 `caret-app` 全部 10 个核心模块的 12 条代表性用例 + `caret-layout` 内置字体目录检查，保留 `--smoke` 与手动 `--all`），并彻底移除 `crates/caret-xtask/src/miri/report.rs`、`crates/caret-xtask/src/miri_test_weights.tsv` 及相关分片权重维护路径，同步更新 [测试规范](../standards/testing.md)。
  3. **`#248`**：在 `crates/caret-app/src/document_view/open_layout.rs` 新增非 `#[ignore]` 确定性回归测试 `repeated_edits_within_quiet_window_do_not_restart_worker_per_edit`，锁住连续 8 次编辑在静默窗口内 0 次中间重启、窗口结束后仅重启 1 次并发布最终代际的行为（将 `8 -> 1` 次后台全量重排取消/重启锁进默认测试）。
  4. **`#249`**：在 [141-macos-large-font-profile.md](141-macos-large-font-profile.md) 补齐 Linux Fontconfig（1,573 面）对照结论，明确当前可复现环境均未复现 3,692 面异常退化，关闭长期“待复验”缺口。

## 验证与评审记录

- `cargo format --changed --check`：通过
- `cargo lint --changed --check`：通过
- `cargo test --locked -p caret-xtask --bins`：通过
- `cargo test --locked -p caret-app --lib open_layout::`：通过
