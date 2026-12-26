# 180 — 三平台 Rust 编译缓存

- 状态：in-progress
- 依赖：160
- 优先级：P1
- 创建 / 更新：2026-12-26 / 2026-12-26

## 范围与验收

跟进 [#263 工程并行轨](https://github.com/VibeSTEM/caret/issues/263)，按[持续集成](../standards/ci.md#rust-编译复用)和[依赖获取](../standards/dependency-acquisition.md#ci-专用-sccache)复用未变 Rust 编译。维持现有日常作业范围、三平台 Nightly 和手动打包矩阵、Kit 主线发布限制、原生缓存及测试门禁。回退可一并撤销工作流接入、action、测试和配套说明，旧快照自然淘汰。

- [x] 三种归档和校验值核实，按系统、架构和 profile 隔离；相同源码的不同选包可分别保存。
- [x] 本机分离构建目录验证重复编译命中、编译失败仍返回错误。流程自测覆盖目标命令与矩阵。
- [ ] PR、三平台 Nightly 和打包实跑，主线发布后核对快照恢复、Rust 命中和作业耗时。只在同机型、同输入多轮含传输的总耗时改善时认定提速。

## 验证与评审

- 基线 6f9bb8db，[主线 CI](https://github.com/VibeSTEM/caret/actions/runs/51953929796) Ubuntu test-rust 作业 403 秒，其中 benches 检查 75 秒、测试 162 秒、构建二进制 68 秒。不同变更范围不可直接比较。
- macOS 27.2.1 arm64、Rust 1.100.0、sccache 0.23.0，下载三个官方包，逐一核验摘要和 tar 成员。用实际 action 脚本和已下载归档、独立服务端口、CARGO_INCREMENTAL=0，执行两次 cargo build --locked --offline -p caret-font-roles，分别指定空的 target 目录，首次 1 miss、第二次新增 1 hit，故意的 compile_error! 返回非零。单 crate 冒烟不能推算 CI 收益。沙箱禁止本地服务，已在宿主机复验。
- actionlint、提取 Bash 后的 ShellCheck、六组平台与 profile 键和选包/源码回退对照、cargo format --check、cargo test --locked -p caret-xtask --bin caret-xtask（76/76）、cargo clippy --locked -p caret-xtask --all-targets -- -D warnings 通过。覆盖率留给 Nightly。
- 两位 gpt-6-luna（medium）分别接入工作流和编写调度测试。两位 gpt-6.1-terra（medium）只读检查相对 6f9bb8db 的工作流、action、测试，发现相同源码下部分选包快照无法更新、矩阵和命令断言过宽，已补选包摘要、同源回退和具体 runner/命令断言并复验。下载或校验失败按工具供给规则阻断。256 MiB 的逐出和传输成本待实测。
- gpt-6.2-sol（medium）独立终审发现前序同范围漏检了字体、协议等非 Rust 文件的嵌入输入。改用顶层 Git 树条目，临时仓库逐项验证资源、协议、夹具、工作流和 QML 会改变源码键，单独变更 ai-docs 不改变。复核相对 6f9bb8db 的九文件完整差异无新增阻塞，actionlint、ShellCheck、键对照和空白检查通过。统计和服务停止错误会阻断作业，Kit 上传按既有规则尽力执行。
- 2026-12-27：[PR #310](https://github.com/VibeSTEM/caret/pull/310) 的 [CI](https://github.com/VibeSTEM/caret/actions/runs/51971720031)、[三平台 Nightly](https://github.com/VibeSTEM/caret/actions/runs/51971720223)（16/16）与[手动打包](https://github.com/VibeSTEM/caret/actions/runs/51971728294)（3/3）全部通过。macOS 容量取消后重试。Windows sanitizer 首次 Qml.DocumentNavigation 在初始化后段错误，当次没有恢复旧快照，未确认根因，同提交重试 31/31。合并后 [b55b6fac 主线 CI](https://github.com/VibeSTEM/caret/actions/runs/51976701804) 7 分 1 秒，Linux test-rust 首次 36 miss、0 hit，上传 278627906 B（含安装包）。
- 本机独立 target，CARGO_INCREMENTAL=0，cargo build --offline --locked -p caret-engine。每次仅清除 engine、doc、layout、math、structure 和 font-roles 六个工作区包的构建产物，保留第三方依赖。交替无包装器与重启服务后的暖缓存，各三次墙钟 16.191/16.501/18.278 秒与 1.447/1.135/1.513 秒，暖缓存每轮 Rust 6 hit、0 miss。该对照不含 GitHub 传输、应用链接和完整测试。
