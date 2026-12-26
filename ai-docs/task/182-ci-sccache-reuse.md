# 182 — 三平台 sccache 零命中诊断

- 状态：in-progress
- 依赖：180、181
- 优先级：P1
- 创建 / 更新：2026-12-27 / 2026-12-27

## 目标与验收

承接 [任务 180](180-ci-sccache.md) 和 [#263](https://github.com/VibeSTEM/caret/issues/263)。区分没有远端快照、恢复到不相干对象、不可缓存调用、容量逐出和输入变化。已有 CI 和 Nightly 不降级，不通过重复正式测试来增加命中率。

- [ ] 对 Linux x64、Windows x64 和 macOS arm64 分别记录快照来源、对象分布和同输入重建；热测使用独立服务进程，保留第三方产物，明确与跨 runner 实测的区别。
- [x] 比较小范围和代表性编译，确定调整策略；检查无快照、范围隔离、编译和缓存发布门禁。无净耗时证据不承诺整体加速。
- [x] 复验格式、流程、选包和失败边界，完成分领域检查和终审，移除临时诊断后再合并。

## 工作记录

- b12afb2c 之前仅有两份 Linux debug 快照，#310 分支三平台先于主线首次发布。#311 的 PR 和 main 均恢复了 Linux 快照，但只测 xtask，均 0 hit / 5 miss。临时工作流只监听诊断分支 push，复用正式编译器与依赖恢复，不发布快照或 artifact，不重跑 Nightly。
- 两位 gpt-6.1-terra（medium）只读检查诊断触发、平台和测量边界。按意见分开记录 xtask run、test --no-run 和 engine build，各段停止服务；仅列符合格式的 Caret 编译产物名与大小。对象总数只计可识别 ZIP，恢复来源查 Kit 原始日志。诊断不是正式作业净耗时测量。actionlint、Bash 语法与 Python 解析通过。
- gpt-6.2-sol（medium）独立终审相对 b12afb2c 的完整诊断差异。按意见将 Windows 解释器改为 python，另两平台使用 python3。复核无阻塞，临时分支的输入树不同，优先核对实际前缀回退。

## 诊断与调整

- [#310 的 Linux 全量作业](https://github.com/VibeSTEM/caret/actions/runs/51976701804/job/160703850398) 未编译 foldhash、hashbrown、hashlink、yaml-rust2。[#311 小范围作业](https://github.com/VibeSTEM/caret/actions/runs/51981645747/job/160719473473) 前缀恢复其快照，编译了这四个测试依赖和 caret-build，统计为 5 miss，二进制等调用另计。旧日志没有逐对象历史，无法确认旧 caret-build 的具体未命中原因。
- [Linux x64 诊断](https://github.com/VibeSTEM/caret/actions/runs/51982351703/job/160721503000) 从另一 runner 的 #311 主线快照恢复 16 个对象（264397796 B）。xtask run 为 1 hit，测试编译 4 hit，均无 miss。两份 FFI 静态库对象共 184778548 B，约占 70%。独立 engine 编译 41 miss；归档中原有两个 engine 变体，编译后出现第三种。不同构建输入不能互换。清理第一方产物、重启服务后 engine 6 hit、0 miss。
- [Windows Server 2022 x64 诊断](https://github.com/VibeSTEM/caret/actions/runs/51982351703/job/160721502956) 未匹配快照，初始 0 个对象。三个阶段依次 1、4、45 miss，写入 50 个对象（133798394 B）。重启后 xtask 1 hit、测试编译 0 个可缓存请求、engine 6 hit，无 miss。第三方测试依赖仍在 Cargo target。未证明 Windows 跨 runner 恢复。
- 本机 macOS 27.2.1 arm64、Rust 1.100.0、sccache 0.23.0，独立 target 和端口，离线运行相同分段脚本。初始为空，写入 130 个对象（184408885 B）。清理同组选包后分别 1、0、6 hit，无 miss。追加 FFI 构建后本地占用 255 MiB，单个 FFI 对象 80175878 B。仅运行 xtask 的两份空 target 对照，32 MiB 上限下首次 41 个 Rust miss，第二次 34 hit、7 miss，最终占用 30 MiB。不同 target 路径、依赖预热状态与 runner 不同，不能推算 CI 墙钟。
- 调整为 v2，单独选择 caret-xtask 时与工作区快照隔离，预算 32 MiB，其他仍为 256 MiB。先回退相同作业和选包，再回退同池其他输入。兼容边界使用 rust-toolchain.toml 和固定 sccache 版本，修改 action 仍改变输入树，但不再自动丢掉全部可复用快照。v1 首次迁移需冷启动，旧快照自然淘汰。摘要分列快照状态与实际编译统计。保留 Kit 发布限制，忽略仅有 CACHEDIR.TAG 的空目录。
- gpt-6-luna（medium）编写 Unix 真实 setup 脚本回归和 CI 条件断言。两位 gpt-6.1-terra（medium）只读核对工作流与权限、测试和证据，无阻塞。复查后改为 Git 自带的输入摘要，Unix 测试在 macOS 也使用非空选包。macOS Bash 3.2 上单靠 errexit 未能拒绝错误 profile，改为显式失败。六组系统/profile 键、工具链变化、选包与池隔离、非法 profile 和开关、空目录标记与非空发布条件通过。本机独立目录模拟 cold / fallback / exact，真实包装器分别 1 miss、1 hit、1 hit。cargo test --locked -p caret-xtask（78/78）、cargo clippy --locked -p caret-xtask --all-targets -- -D warnings、cargo format --check、actionlint、提取脚本的 ShellCheck 和差异检查通过。跨平台生产作业的暖缓存总耗时未测。
- gpt-6.2-sol（medium）独立终审相对 b12afb2c 的七文件完整差异，无阻塞。确认移除临时工作流、复核 Kit 68cf986 发布条件、三条正式工作流、ShellCheck、八组键和非法参数。本机保留第三方依赖、清理第一方包后重建 FFI，9 个可缓存 Rust 请求全部命中。macOS 远端诊断在提交时仍排队，不能以本机测试替代。

## 结构复查

- 按维护者要求，三位 gpt-6.1-terra（medium）复查 b12afb2c..ece5b236 的架构、测试与行为。Kit path-cache 负责存储与主线发布门禁；project-toolchain 的可选编译缓存同时替换 CMake launcher，默认关闭。Caret 保留 Rust 专用快照策略，避免与原生 ccache 重叠。不增加 crate 或通用缓存框架。
- 原方案在工作流重复判断单包并依赖紧凑 JSON，测试还会改写 Bash 重定向。改用已有有序包集合，工作流仅将 JSON 数组连接为逗号分隔的 Cargo 包名，缓存 action 独立决定预算和键。字体开关由同一选包集合推导，无需再次拼入键。
- 由 gpt-6-luna（medium）调整独立缓存测试子模块，主代理提取三个工作流测试共用的 Bash 执行与输出读取。按职责将缓存测试从路径选择用例中移出，继续共用 YAML 工具；不修改被测脚本，直接读取临时 GITHUB_OUTPUT。补测混合选包、无选包、三种平台键、非法 profile 和空工具链。三平台键的 Unix 模拟不替代 Windows 实际运行。
- 相对 b12afb2c 的八文件修正由上述三位分领域代理再次只读复核，无阻塞。保护已有两组 Bash harness 的环境覆盖，未引入新依赖。完整 xtask 78/78、Clippy、格式、actionlint、ShellCheck、六组系统与 profile、非法配置及空目录发布检查复验通过。GitHub 回执显示 macOS 首次因 Arm64 资源不足而取消，仅重试该作业。
- gpt-6.2-sol（medium）独立终审相对 b12afb2c 的八文件差异，复验 Bash 3.2 的错误传播、实际池边界及 Kit 发布条件。按建议补齐有序混合选包和空选包的工作区前缀断言，78 项测试、Clippy、格式和差异检查再次通过，终审复核无阻塞。
