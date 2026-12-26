# 179 — macOS Nightly 泄漏隔离

- 状态：in-progress
- 依赖：006
- 优先级：P1
- 创建 / 更新：2026-12-26 / 2026-12-26

## 目标与范围

按 [#303](https://github.com/VibeSTEM/caret/issues/303)、[测试规范](../standards/testing.md)与[隔离记录](../research/2026-12-23-macos-lsan-isolation.md)核对 #305 后的 Nightly。先用系统 API 独立复现，再仅匹配有所有权证据的系统函数。保留应用泄漏检测和全部用例，不改变键盘实现，不代替 #269。需在 macOS 26 runner 验证拆分后两个进程的退出状态，CoreAnalytics 的分配归属仍待确认。

## 验收与回退

- [x] macOS ASan/UBSan 和定向重复通过，故意泄漏仍失败。
- [ ] 核实同一候选的三平台 workspace、sanitizer 与 macOS ObjC++。
- [x] 完成分领域检查和独立终审。

若系统栈改变或涉及自有对象，移除对应 fixture 项，重跑独立探针和完整 profile。

## 验证与工作记录

- 2026-12-26：main 70f96050 本机完整 profile 15/31，23 笔 24 B 和一笔 1128 B。详见隔离记录。工作流临时采集独立 Carbon 栈，取证后移除。
- 本机 macOS 27.2.1 arm64，Qt 6.12.0 offscreen，LLVM 22.1.7，Rust 1.100.0。新增三条系统函数规则后，`cargo sanitize --profile asan-ubsan` 31/31，按隔离记录的环境定向 CTest 三次各 55/55，包含 US、British、German。731 B 负控保留失败。两项 `cargo lint {clang-tidy,includes} --objcxx-only --check` 各 2/2。未修改领域或界面实现。
- `actionlint .github/workflows/nightly.yml` 通过；本机抽取临时步骤用 Bash 执行，空对照通过，枚举可见 4096 B 系统栈，未观察到 64 B。探针非零只记录，原始 cargo sanitize 的非零仍阻断。三平台候选结果与覆盖率待远端。
- 两位 gpt-6.1-terra（medium）独立检查相对 70f96050 的 fixture、工作流与证据。补记同栈遮蔽风险；采纳控制组非零仍继续和探针取消加载 suppression 的建议，仅调整临时探针，应用配置不变。
- 独立终审 gpt-6.2-sol（medium）复核完整差异，发现前序 CI 检查漏看符号器路径，已对齐 xtask 将托管编译器目录置于 PATH 首位。重新检查 actionlint、Bash 执行与文档链接。
- [首轮分支 macOS 作业](https://github.com/VibeSTEM/caret/actions/runs/51940750775/job/160590516228)（4d54bdee，macOS 26.7.3 arm64）：应用仍有一笔 CoreAnalytics 64 B。独立 Carbon 空对照、立即退出与三次等待两秒的枚举均无该函数。其他 64 B 栈经过偏好设置或 CFRunLoop，不能据大小添加规则。第二轮手动诊断改用独立 Qt 事件循环，比较空对照和三个真实布局的 TIS/UCKeyTranslate，按应用时长增加 15 秒组，使用应用同一 fixture。
- 第二轮两位 gpt-6.1-terra（medium）只读检查探针早退与抑制风险。补齐空列表和无布局数据时的释放，三布局翻译成功后才打印进入事件循环的标记；增加不加载 fixture 的 processEvents 组。没有完成标记的枚举不能用于退出栈归因。
- 第二轮 gpt-6.2-sol（medium）终审相对 70f96050 完整差异，无阻塞。actionlint 与本机实际 Bash 步骤复验，六组均进入事件循环，立即退出 4096 B、无 suppression 的 processEvents 组 1128 B，其余通过。最后一组同时修改事件循环和 suppression，仅用于判断能否脱离 Caret 复现。
- [第二轮分支作业](https://github.com/VibeSTEM/caret/actions/runs/51942365472/job/160595608657)（bb71e6f4）：六组进入事件循环，未复现应用退出栈。调整范围为把真实布局断言移到独立 macOS CTest 进程，保留全部断言和相同检测，移除临时工作流，不抑制 CoreAnalytics。验证两个进程分别退出的状态。
- 移除临时工作流差异，保留 10 条原断言，按 macOS 单独注册 Qml.MacKeyTranslation。隔离后首次 31/32，按独立复现调整两个 SkyLight 回调匹配后，完整 profile 32/32。两项 CTest 分别连续三轮 3/3 与 54/54，731 B 负控仍以 1 退出。`cargo format --check`、分层、clang-tidy 通过。未增加 CoreAnalytics 规则。回退时恢复原 QtTest 槽并同步撤销独立测试注册。
- 第三轮两位 gpt-6.1-terra（medium）相对 70f96050 分别检查平台注册与断言、工作流与抑制证据，无阻塞发现。独立进程不再覆盖真实布局枚举和窗口交互共同退出的组合，不能由此认定原 CoreAnalytics 分配已释放。四条新增规则仍有同栈遮蔽风险，未改变 Nightly 阻断条件。
- 第三轮 gpt-6.2-sol（medium）独立终审相对 70f96050 的完整差异及本机日志，无阻塞发现。沙箱 atos 启动失败（27/32 失败），宿主机重跑 `cargo sanitize --profile asan-ubsan` 32/32，两项定向 CTest 各连续三次通过；差异空白与相对链接检查通过。候选的远端验证待补。
- [第三轮 Nightly](https://github.com/VibeSTEM/caret/actions/runs/51945025550/job/160603941714)（eb99228e）15/16，三平台 workspace、Windows/Linux sanitizer、macOS ObjC++ 和两项覆盖率通过。macOS 26.7.3 DocumentInteraction 通过，MacKeyTranslation 退出报 1536 B（24 笔），包括 CoreAnalytics 退出屏障和 TIS 首次初始化时的 CFRunLoop handler。此前独立对照都在应用之后。第四轮临时改在手动 macOS sanitizer 前运行独立 Carbon 空对照及两次相同枚举，对比 runner 首次与后续请求。该轮仅作诊断，不作为最终验收；取证后撤销探针。
- 第四轮两位 gpt-6.1-terra（medium）检查所有权、触发范围和失败传播。缓存缺少 LLVM 时明确警告，探针失败不替代原检查。两次均为新进程，比较系统服务预热，不能证明单进程重复调用效果。本机 Bash 空对照通过、两次均释放一个结果，分别报告 2496/5464 B，未见目标退出屏障。actionlint 通过。
- 第四轮 gpt-6.2-sol（medium）终审完整差异，无阻塞，actionlint、Bash 语法与空白检查通过。临时步骤共用作业超时，若系统 API 挂起则本轮无效，最终需无探针重跑。
- 调整范围：仅在独立键盘测试的 ASan 构建中，使用 LLVM 的一次性泄漏检查，在 Qt 应用和测试对象析构后、系统退出处理器前执行。该进程此后的静态析构不再检测，其他 CTest 保持默认退出检查。以同一测试入口注入 731 B 验证失败状态，撤销注入后复测，不增加退出栈规则。
- 扩展复核范围：按维护者要求审计现有 LSan 排除，macOS 完整 CTest 无抑制取样、核对系统与应用所有权，复查 Linux 单测 FcInit。只在实测有效、覆盖变化可解释时调整检测时点，保留可检出泄漏的负控。有效做法回写测试规范，独立列出无法在应用层释放的外部对象和未确认项。
- 第五轮候选移除临时诊断。Linux 部分由 gpt-6-luna（medium）独立实施，字体失败测试在 Qt 和测试对象析构后执行 FcFini，删掉原 FcInit 规则，复用已有 Fontconfig 开发依赖，独立 BUILD_TESTING 也需该依赖。macOS 无抑制时 29/32 失败，提前检查窗口仍有 23/23 失败，恢复窗口默认检查。仅独立布局测试调整时点，槽内故意泄漏 731 B 令 CTest 退出 8，撤销后连续十次通过。28 条 macOS 规则缩为 14 条，本机 CTest 32/32。证据与保留风险见隔离记录。
- 两位 gpt-6.1-terra（medium）复核 macOS 检测边界和 Linux 清理。独立布局进程没有应用运行时和自有静态清理逻辑，接受该测试在 Qt 析构后结束检测的限制，不能据此推断进程退出无泄漏。其余应用与窗口测试保留默认退出检查。远端需验证两平台，历史间歇栈若复发则重新取证。
- 第五轮 gpt-6.2-sol（medium）独立终审相对 70f96050 完整差异，未发现阻塞。macOS 基线为 24 条，第三轮为 28 条，本轮为 14 条。注释只说明原因、边界和复查条件。修复 include-cleaner 指出的 Qt 直接头依赖后，`cargo format --check`、clang-tidy 与 includes（各 58/58）通过。完整 ASan/UBSan 32/32，ShellLoad、DocumentInteraction、MacKeyTranslation 各连续三轮通过。规范待实际远端效果确认后回填。
- 第四轮 0a2568e4 的两次独立 Carbon 枚举均复现偏好查询与映射缓存回调。第五轮 9886eb95 的 Ubuntu 字体测试在 ASan/UBSan 与 TSan 均通过。macOS 26 退出屏障不再出现，14 条规则下仍有 23 个 CTest 失败。第六轮按隔离记录核对 26 组直接栈，增加五个具体系统匹配，共 19 条；未恢复 Qt 对话框和文件监视器的宽匹配。需重跑三平台。
- 第六轮两位 gpt-6.1-terra（medium）检查所有权及匹配，gpt-6.2-sol（medium）独立终审完整差异，旧日志 26 组直接栈逐组核对通过。NSFont 与 FSEvents 依据系统调用栈和持有边界，未独立证明最终释放，仍有同栈遮蔽风险。本机 cargo sanitize --profile asan-ubsan 32/32，独立 Carbon 负控仅报告 731 B，退出 1。
- [第六轮分支 Nightly](https://github.com/VibeSTEM/caret/actions/runs/51949961782)（e8c4f8f7）三平台 sanitizer 均通过，macOS ASan/UBSan 和 TSan 各 32/32。测试规范已记录退出检查边界、主动清理、同栈风险及负控复验。PR 的 8 项已运行检查通过，3 项按选择规则跳过。主线 Nightly 待合并后另验。
- 首次执行时 GitHub 对两项取消作业均注明 macOS Arm64 托管容量不足，未取得 runner。已在同一提交用 `gh run rerun 51949961782 --failed` 仅重试 workspace 和 Objective-C++。两位 gpt-6.1-terra（medium）复查规范和回执边界，补充负控复验命令及插入位置。
- macOS workspace 重试已通过，三平台 workspace 齐备，Objective-C++ 尚在排队。gpt-6.2-sol（medium）独立终审完整差异，无阻塞。已注明规范中的调查记录为示例，并对齐直接执行 CTest 时的托管 LLVM 路径。相对链接及空白检查通过。
