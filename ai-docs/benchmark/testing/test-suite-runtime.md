# 测试套件与 CI 运行耗时基准

更新日期：2026-12-18。记录 Rust 单元测试、CTest 并行化及 CI / Nightly 检查耗时的量化演进。

## 1. Rust 与 CTest 深度优化（Task 156，PR #261，2026-12-18）

环境：Apple Silicon macOS，warm build，Rust 3 轮中位数；原生测试为 `cargo test --locked -p caret-tests --test native`。

| 测试目标 | 优化前 | 优化后 | 变化 | 手段 |
| --- | --- | --- | --- | --- |
| `caret-app --lib`（单线程，429 passed） | 14.71 s | 1.25 s（并行 0.54 s） | **-91.5%**（11.8×） | 测试路径 `OnceLock<DocumentLayoutRuntime>` 模板 + `clone_for_worker()` |
| `caret-engine --lib`（单线程，1025 passed） | 7.84 s | 1.51 s（并行 0.74 s） | **-80.7%**（5.2×） | 测试路径 `OnceLock<FontCatalog>` 克隆复用 |
| `caret-layout --lib`（单线程，183 passed） | 7.74 s | 0.89 s（并行 0.67 s） | **-88.5%**（8.7×） | 测试路径 `OnceLock<FontCatalog>` 克隆复用 |
| `caret-xtask --bins`（单线程，82 passed） | 2.04 s | 0.18 s（并行 0.14 s） | **-91.2%**（11.3×） | `#[cfg(test)]` 缓存当前仓库 `cargo metadata` |
| `caret-tests --test native`（CTest 并行） | 19.11 s（20/20） | 8.84–9.22 s（31/31） | **-51.8% ~ -53.7%** | `Qml.ShellLoad` 按 `--caret-test-class 0..11` 拆分为 12 个并行 CTest |

## 2. CI 与 Nightly 优化（PR #260、#262，2026-12-18）

| 指标 | 优化前 | 优化后 | 说明 |
| --- | --- | --- | --- |
| `CI/detect changed paths` | ~60–90 s | 34–43 s | 移除非必要的 `linux-gl-prereqs`，复用 `yuki-kit` 共享 action |
| `CI/cargo check and build` | 12m 58s（PR #261） | 6m 01s（PR #262） | 缓存键收窄至 `caret-toolchain-v2` 命中稳定 |
| Nightly Miri 作业成本 | 12 分片 × 23–44 分钟（≈6.4 runner-hours） | 单作业定向套件（≈2–5 分钟） | `caret` 手写 `unsafe` 为 0，对齐 `yuki-kit` 定向策略（PR #262） |
