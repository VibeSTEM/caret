# 179 — macOS Nightly 泄漏隔离

- 状态：in-progress
- 依赖：006
- 优先级：P1
- 创建 / 更新：2026-12-26 / 2026-12-26

## 目标与范围

按 [#303](https://github.com/VibeSTEM/caret/issues/303)、[测试规范](../standards/testing.md)与[隔离记录](../research/2026-12-23-macos-lsan-isolation.md)核对 #305 后的 Nightly。先用系统 API 独立复现，再仅匹配有所有权证据的系统函数。保留应用泄漏检测和全部用例，不改变键盘实现，不代替 #269。需在 macOS 26 runner 补证 CoreAnalytics。

## 验收与回退

- [x] macOS ASan/UBSan 和定向重复通过，故意泄漏仍失败。
- [ ] 核实同一候选的三平台 workspace、sanitizer 与 macOS ObjC++。
- [ ] 完成分领域检查和独立终审。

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
