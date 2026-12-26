# 181 — 按 Cargo 基准目标收窄 CI 检查

- 状态：in-progress
- 依赖：180
- 优先级：P1
- 创建 / 更新：2026-12-27 / 2026-12-27

## 目标与验收

跟进 [#263](https://github.com/VibeSTEM/caret/issues/263)。[主线 b55b6fac](https://github.com/VibeSTEM/caret/actions/runs/51976701804/job/160703850398) 的 Ubuntu test-rust 选中 12 个包，cargo check --benches 用时 69 秒，触发没有单独基准的 launcher 构建。后续 nextest 编译 163 秒，正式构建 65 秒。不同 profile 和目标不能按包名直接判为重复编译。

- [x] 基于现有 Cargo metadata 和受影响包交集产生 bench_packages。全量仍包含每个独立基准，空集不运行基准检查。非法或缺失数据不能静默放过。
- [x] 保持 Nextest、正式构建、原生测试和 Nightly 范围。以实际命令、构建目标和同范围 CI 步骤时间对照，未实测不推算收益。
- [x] 调度回归、格式、Clippy、actionlint 和分领域及独立终审。回退时一起撤销计划字段、工作流转发和对应测试。

## 工作记录

- 两位 gpt-6-luna（medium）分别修改工作流和测试，主代理负责 Cargo metadata 读取、计划输出与集成。先验证旧实现没有 bench_packages 导致回归测试失败。随后将两份数组在工作流入口统一校验，基准必须是测试范围的子集。
- macOS 27.2.1 arm64、Rust 1.100.0，cargo check --offline --locked --benches --message-format=json 依次指定 -p caret-app -p caret-engine -p caret-layout，输出八个独立 bench，未构建 launcher。平台、构建目录与远端基线不同，不比较本地秒数。cargo test-plan --ci 使用空输入、单个 app 基准、layout 基准、doc 源码与 xtask 源码，分别选中 3、1、3、3、0 个基准包。提取 YAML 入口脚本实测 8 组合法、缺失、空名、非数组、越界和空集合输入。
- 两位 gpt-6.1-terra（medium）只读核对 Cargo 依赖与门禁、工作流与回归。修正测试中正式构建步骤名称并要求步骤存在，增加仅 app 基准的子集断言。对实际 jq 脚本追加 6 组非法 JSON、非数组与错误成员类型负例。该脚本仅在 Ubuntu CI 使用，未将 Bash/jq 增加为本地 Rust 测试依赖，变更校验时需重跑上述脚本检查。
- cargo test --locked -p caret-xtask（77/77）、cargo clippy --locked -p caret-xtask --all-targets -- -D warnings、cargo format --check、actionlint、git diff HEAD --check 通过。未更改程序运行时或原生实现；Rust/native 覆盖率仍由 Nightly 核验。
- gpt-6.2-sol（medium）独立终审相对 b55b6fac 的九文件差异，发现前序同范围未覆盖入口校验顺序和命令实际消费变量。补齐断言后 77/77、Clippy、格式复验通过；终审复核全部差异无新增发现。实际工作树选中 caret-xtask，预期 PR 跳过基准步骤，完整范围的远端耗时仍待同类变更验证。
