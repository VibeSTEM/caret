# 184 — 工具、Qt 与三平台暖缓存流水线

- 状态：in-progress
- 优先级：P1
- 依赖：183
- 创建 / 更新：2026-12-27 / 2026-12-27

## 目标与验收

- [x] 四个 Cargo 工具复用锁定成品，升级工作区 Rust 不触发相同宿主、相同版本工具重新安装。工具安装不写入工作区 sccache。
- [x] 按各自触发条件保留原生检查和测试，Qt CPU/GPU 保持独立环境、各 31 样本和两个报告。核对第二次 Cargo 调用是否复用构建。
- [ ] 仅绕过 caret_ffi 的静态库编译。在同一 main 提交不同 runner 上先填充、再测三平台完整 workspace 和桌面打包。分别记录快照、Rust 命中与未命中、主要步骤和含恢复上传的作业时间。排队时间单列，首次运行可能已有第三方依赖和 ccache。

## 设计与证据

- [旧主线 CI](https://github.com/VibeSTEM/caret/actions/runs/51989827961) 升级 Rust 后重新安装 nextest，test-rust 记录 2 次 Rust 命中、682 次未命中。GitHub 上已有四项 Kit 成品。仅在迁移时以同宿主、工具、版本及当前工具链的 Kit 键回退，缺失按锁定规格安装。任务 184 在 CI 与 Nightly 四项新键确认发布后移除回退。发布始终经 Kit path-cache 限制在可信 main。
- [旧 Nightly](https://github.com/VibeSTEM/caret/actions/runs/51994941597) 两项 Qt 作业分别 169、171 秒。共享工作树、资产和 release 构建，各自采样。日常 native 共用 debug 目录，检查失败后保留测试。保护规则无旧作业名称要求。
- 任务 182 中两份 FFI 对象占 Linux 快照约 70%。macOS arm64、Rust 1.101、sccache 0.23.0 独立 target 保留依赖，只清理 caret-ffi 后重编，直接 sccache 占 78396 KiB，绕过后没有写入对象，两次均生成静态库。另一次全新构建检查归档成员，未发现 libcaret_ffi。Cargo 将 rlib 和 staticlib 放在同一次调用，二者一并绕过，单独 rlib 与测试仍可缓存。

## 验证与评审

- 三位 gpt-6.1-terra（medium）分领域调查，三位 gpt-6-luna（medium）分别实施 CLI、原生作业与 Qt 基准。另三位 gpt-6.1-terra（medium）只读检查 e7572aaa 以来的工具、FFI 与信任边界、Qt 调度和测试。已按反馈核对 GitHub 规则与作业名，更新规范。远端需区分快照与编译命中。
- macOS arm64 本地 cargo test --workspace --locked --offline 通过，含 32 项 CTest、84 项 xtask。工作区全目标 Clippy -D warnings、cargo format --check、actionlint、两个 action 的 ShellCheck、六组系统与 profile 键、空目录保存边界、包装器进程退出码均通过。加入迁移回退后已再次运行 84 项 xtask，通过。缓存评审复核了 Kit 目录和旧键，restore-keys 有前缀语义，传入包含完整工具链哈希的旧键。
- gpt-6.2-sol（medium）独立终审 e7572aaa 以来 16 文件，无阻塞。复核包装器含空格参数与退出码透传、跨工作流失败路径与缓存边界。按建议明确 Qt 共用构建目录，第二次调用的实际开销与启用 sccache 前准备 xtask 的时间需从远端记录。

## 主线实测与迁移清理

- [PR 314](https://github.com/VibeSTEM/caret/pull/314) 对应主线 39667b97。PR 的 nextest 准备 4 秒，Rust 2179 项通过、1 项跳过，FFI 两次绕过，本地 sccache 对象 93 MiB。原生六项、QML 25 项通过。检查与测试共用工作树，第二次测试目标准备 0.05 秒。
- [主线 CI](https://github.com/VibeSTEM/caret/actions/runs/51997313660) 和 [Nightly](https://github.com/VibeSTEM/caret/actions/runs/51997349172) 发布了 Linux X64 Ubuntu 26.04 的四个 caret-cargo-tool-v1 键，合计约 17.34 MiB，满足删除回退的条件。后续变更删除 Kit 键构造和 restore-keys。工具成品缺失仍由锁定的安装器补齐。
- Qt 在同一个作业只编译一次 launcher。CPU、GPU 步骤 102、5 秒，第二次 release 检查 0.07 秒，两个报告均上传。总计 173 runner 秒，原两个作业共 340 runner 秒。合并前并行，最长作业 171 秒，本次 runner 消耗下降约 49%。各观察一次，机器和缓存状态可能不同。
- 清理分支相对 39667b97 删除三行临时配置。两位 gpt-6.1-terra（medium）复核缓存清单、清理条件和性能证据，未发现阻塞。actionlint、git diff --check、xtask 84 项通过。
- gpt-6.2-sol（medium）独立终审清理分支两文件并核对本地保存的运行证据，无阻塞。ShellCheck 通过。完整暖缓存对照将在后续 PR 记录，固定为上述主线提交，避免混用快照。
