# 182 — 三平台 sccache 零命中诊断

- 状态：in-progress
- 依赖：180、181
- 优先级：P1
- 创建 / 更新：2026-12-27 / 2026-12-27

## 目标与验收

承接 [任务 180](180-ci-sccache.md) 和 [#263](https://github.com/VibeSTEM/caret/issues/263)。区分没有远端快照、恢复到不相干对象、不可缓存调用、容量逐出和输入变化。已有 CI 和 Nightly 不降级，不通过重复正式测试来增加命中率。

- [ ] 对 Linux x64、Windows x64 和 macOS arm64 分别记录快照来源、对象分布和同输入重建；热测使用独立服务进程，保留第三方产物，明确与跨 runner 实测的区别。
- [ ] 比较小范围和代表性编译，确定调整策略；检查无快照、范围隔离、编译和缓存发布门禁。无净耗时证据不承诺整体加速。
- [ ] 复验格式、流程、选包和失败边界，完成分领域检查和终审，移除临时诊断后再合并。

## 工作记录

- b12afb2c 之前仅有两份 Linux debug 快照，#310 分支三平台先于主线首次发布。#311 的 PR 和 main 均恢复了 Linux 快照，但只测 xtask，均 0 hit / 5 miss。临时工作流只监听诊断分支 push，复用正式编译器与依赖恢复，不发布快照或 artifact，不重跑 Nightly。
- 两位 gpt-6.1-terra（medium）只读检查诊断触发、平台和测量边界。按意见分开记录 xtask run、test --no-run 和 engine build，各段停止服务；仅列符合格式的 Caret 编译产物名与大小。对象总数只计可识别 ZIP，恢复来源查 Kit 原始日志。诊断不是正式作业净耗时测量。actionlint、Bash 语法与 Python 解析通过。
- gpt-6.2-sol（medium）独立终审相对 b12afb2c 的完整诊断差异。按意见将 Windows 解释器改为 python，另两平台使用 python3。复核无阻塞，临时分支的输入树不同，优先核对实际前缀回退。
