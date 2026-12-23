# 078 — 数学输入源的拉丁字符等效输出

- 状态：in-progress
- 依赖：076
- 优先级：P1
- 创建 / 更新：2026-11-09 / 2026-12-19

## 目标与背景

在 MathTree 数学编辑中，用户可能保留中文等输入源，但希望按键产生与对应拉丁输入源相同的字符。macOS 实测已确认字母输入保持 Latin，但反斜线键在中文输入源下仍可能产生中文顿号 `、`。这是输入源的标点映射差异，不能通过将物理键位硬映射为美式键盘字符来解决，否则会破坏 UK、德语等布局。

当前 MathTree/Source 的输入法上下文是 `enabled=false`、`preferLatin=false`，C++ 画布因此不报告 Latin hint。`ImhPreferLatin` 目前用于允许组合输入的 MathText 状态。Qt 6.12 另定义 `Qt::ImhLatinOnly`，语义为仅允许拉丁类输入；但 hints 是发给平台输入法的提示，平台实现可以忽略。任务首先要确认禁用 IME 的 MathTree 是否能收到并遵循该 hint，不能单凭 hint 查询证明目标行为。参见 [Qt 6.12 `Qt::InputMethodHint`](https://doc.qt.io/qt-6.12/qt.html#InputMethodHint-enum) 和 [QWidget 输入法提示说明](https://doc.qt.io/qt-6/qwidget.html#inputMethodHints-prop)。

本任务定义并实现数学结构输入的 Latin 输出策略：字符应匹配同一键盘布局下相应拉丁输入源的结果，而不是固定映射到 US 键盘；`\text` 等普通文本区域保留其输入法组合输入行为。

## 必读

- [验证与评审](../standards/validation-and-review.md)、[测试规范](../standards/testing.md)、[分层规范](../standards/layering.md)、[076](076-per-key-state-arbitration.md)
- [快捷键管理架构](../architecture/interface/keyboard-shortcut-architecture.md)及相关 IME 状态文档
- Qt 6.12 [`Qt::InputMethodHint`](https://doc.qt.io/qt-6.12/qt.html#InputMethodHint-enum)，查阅日期：2026-11-09

## 范围与非目标

- 评估 MathTree 状态下使用 `ImhLatinOnly`（可与 `ImhPreferLatin` 组合）对字母、数字、标点和反斜线的实际影响；明确 Qt hint 的平台遵循差异。
- 先确认 IME disabled 时 hint 是否可达并生效；若 hints 无法满足标点等效输出，设计平台适配，使键值来自用户对应的拉丁键盘布局；不得将物理扫描码写死映射到 US 布局，也不得仅依据最终 Unicode 值把中文标点替换为反斜线。
- 在 macOS、Windows、Linux 验证中文输入源与相应拉丁输入源下字母、数字、常见标点及 `\` 的对应输出；MathTree Unicode 符号通过粘贴或数学命令等显式路径验证，并检查字体缺字恢复。
- 保持 `\text` 普通文本区域的输入法组合输入，不改变其字符策略。
- 不在本任务中改变输入源切换、系统输入法偏好或全局键盘布局。

## 前置条件与待决策

- 明确各平台“对应拉丁输入源”采用同一键盘布局的比对方式；至少包含 US 与一个非 US 布局，避免把布局差异误判为 IME 差异。
- 确认 MathTree 的 IME disabled 契约能否与 Latin-only hint 共存；不得未经验证打开组合输入，因为 MathTree 不接受 IME composition。
- 优先验证 Qt `ImhLatinOnly`，只有实测不能满足契约时才引入平台专用路径，并说明 API、维护成本与回退行为。
- 如系统不能可靠识别用户对应的拉丁布局，须提供清晰的限制或可配置布局来源；不可假定英文必然等于 US QWERTY。

## 实施步骤

1. 检查 MathTree 的 `ImHints`、按键事件和输入法 commit 路径，区分输入源转换、键盘布局转换与 Qt 文本事件。
2. 验证 IME disabled 时的 hint 查询与平台实际行为；为可行的 Latin-only 路径和标点输出增加可观察测试，覆盖 `\`、字母、修饰键和 `\text` composition。
3. 在目标平台手测中文输入源与同布局拉丁输入源；若通用 hint 不足，再实现范围最小的平台适配并增加平台回归。
4. 更新键盘/输入法权威架构文档，记录保证范围、例外和平台矩阵。
5. 按验证标准完成分域审查与独立最终审查，并将实测结果写入本文。

## 预计改动

`native/canvas/document_canvas/input.cpp`、其输入法上下文状态源、对应 Rust/native 测试及相关键盘/输入法架构文档。平台专用实现范围由前置调查决定；不预先引入 US 键位表。

## 验收标准

- [ ] MathTree 在中文输入源下的字母、数字、标点和 `\` 输出，与同键盘布局的拉丁输入源逐项一致；记录平台、输入源和布局。
- [ ] 至少在 macOS、Windows、Linux 各完成一组实机验证；Qt hint 单元测试不替代实机验证。
- [ ] US 与至少一个非 US 布局均未被错误映射为 US 键位。
- [ ] MathTree 的 Unicode 字符通过粘贴或数学命令等显式路径输入，缺字显示与恢复有验证证据；`\text` 仍支持 IME composition。
- [ ] 不切换系统输入源；不按收到的 Unicode 标点值进行硬替换。平台若需按当前键盘布局映射，必须基于布局/输入源语义并记录限制。
- [ ] 失效实现、重复映射和过期说明已清理；独立评审完成并复验。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-19 | macOS 27.2.1 (26B131) / Qt 6.12.0：`nm` / `strings` 检查 `libqcocoa.dylib` | 检查 Cocoa 插件是否具备 ASCII 布局翻译或输入源限制调用 | `libqcocoa.dylib` 仅引用 `TISCopyCurrentKeyboardInputSource`、`TISGetInputSourceProperty`、`kTISPropertyInputSourceLanguages`，未引用 `allowedInputSourceLocales`、`TISCopyCurrentASCIICapableKeyboardLayoutInputSource` 或 `UCKeyTranslate`（注：`ImhLatinOnly` 为内联枚举位掩码，符号检查不能单独排除位掩码判断） |
| 2026-12-19 | macOS 27.2.1 (26B131) / 独立 `probe_tis` 与 `probe_layouts` | 确认当前中文输入源与 US / British / German 布局的 `UCKeyTranslate` 输出 | 当前 `com.apple.inputmethod.SCIM.ITABC`（`ascii=false`）底层布局为 `com.apple.keylayout.ABC`（`ascii=true`）；`0x2A` 在 ABC/US/British 为 `\`、在 German 为 `#`，`Shift+3` 在 British 为 `£`，`Option+Shift+7` 在 German 为 `\`，`0x06`/`0x10` 在 German 为 `y`/`z` |
| 2026-12-19 | `cargo fmt --all -- --check`、`cargo format --check`、`cargo clippy --locked --offline -p caret-math -p caret-engine -p caret-app --all-targets -- -D warnings`、`cargo lint layering --no-build --check` | 格式、静态检查与分层无违规 | 全部通过 |
| 2026-12-19 | `cargo test --locked --offline -p caret-math -p caret-engine -p caret-app` | 数学、引擎及应用单测全部通过 | `caret-math` 179/0、`caret-engine` 1032/0 + 1、`caret-app` 441/0（1 ignored） |
| 2026-12-19 | `cargo build --locked --offline -p caret-launcher` 与 `ctest --test-dir target/native/debug` | 验证 `latinOnly` 契约、`Qt::ImhLatinOnly` / `Qt::ImhPreferLatin`、macOS 多布局翻译及 `\text` IME | `Qml.DocumentCanvas`、`Qml.DocumentInteraction`（含 `latinKeyTranslationPreservesNonUsLayouts` 验证 US/British/German）、`Qml.LayoutSnapshotValidation`、`Qml.MathTextDrag` 全部通过；`App.HeadlessWindowLoads` 在沙箱内返回 `69`（`AppConfigLocation` 不可写，待非沙箱环境复核） |
| 2026-12-23 | macOS 27.2.1 (26B131)：`cargo lint clang-tidy --objcxx-only --check`、`cargo lint includes --objcxx-only --check`、`ctest --test-dir target/native/debug -R '^Qml\.DocumentInteraction$' --output-on-failure` | #303 的 Objective-C++ lint 与布局翻译回归 | 两项 lint 各 2/2 单元通过；`Qml.DocumentInteraction` 通过。自动化结果不替代真实输入法窗口验收。 |
| 2026-12-23 | macOS 27.2.1 / Qt 6.12.0，沙箱内 `cargo sanitize --profile asan-ubsan` | 检查 #303 的 sanitizer 现象 | 5/31 CTest 通过；26 项失败，包含 LSan 报告，外部 symbolizer 启动失败。使用同一 profile 的构建与 LSan 配置定向运行 `Qml.DocumentInteraction`，测试函数 55/55 通过但 LSan 报 979571 bytes / 1041 allocations；该沙箱结果不能确定泄漏归属，也不能代替 Nightly runner 复现。 |
| 2026-12-23 | 同机沙箱外，使用上述 profile 的构建与 LSan 配置定向运行 `Qml.DocumentInteraction` | 排除沙箱符号化限制 | 测试函数 55/55 通过，LSan 报 1152 bytes / 2 allocations：1128 bytes 的 CoreFoundation TLS / SkyLight 设备回调栈与 Nightly 一项相似，另 24 bytes 来自 CoreGraphics 字形绘制路径。仅一次运行，尚无独立最小复现或所有权结论。 |
| — | macOS、Windows、Linux 桌面实机手测 | 比对各自相同键盘布局的 Latin 与非 Latin 输入源输出 | 待实机验收（macOS 交互窗口、Windows、Linux 均未完成） |

## 风险与回退

输入法 hint 的实际语义受操作系统和输入法实现影响；MathTree 当前禁用 IME，hint 是否能到达平台尚待确认。平台适配若不能在不假定 US 布局的前提下可靠获取对应拉丁字符，应明确报告无法完全保证的场景，并保留可解释的系统输入行为；不得默默吞掉输入或仅根据收到的 Unicode 值硬替换字符。

## 决策与工作记录

- 2026-12-23：针对 #303 移除布局翻译局部返回值的 `const`，消除 clang-tidy 的 `performance-no-automatic-move`，保留空值与控制字符检查。分领域只读检查和独立终审未发现行为问题；两位评审代理的模型与推理强度无法确认。sanitizer 和三平台 Nightly 验收仍独立跟踪。
- 2026-11-09：从 076 拆出跨平台验收与数学标点 Latin 等效输出。用户确认中文输入源下数学内容应输出相应拉丁输入源字符；此前 macOS 字母输入通过，但 `\` 仍输出 `、`。
- 2026-12-19：在 macOS 27.2.1 / Qt 6.12.0 上检查 `libqcocoa.dylib` 未引用 `allowedInputSourceLocales`、`TISCopyCurrentASCIICapableKeyboardLayoutInputSource` 或 `UCKeyTranslate`（不执行 ASCII 键盘布局回译）。引入 `inputMethodContext.latinOnly`（`!enabled`），在 `DocumentCanvas::inputMethodQuery(Qt::ImHints)` 报告 `Qt::ImhLatinOnly`（保留 MathText 的 `Qt::ImhPreferLatin` 与 IME 组合），并在 macOS 画布路径新增 `native/canvas/document_canvas/latin_key_translation_mac.mm`：仅在 `enabled=false && latinOnly=true`、原生自发按键、非命令修饰键（含显式拦截 Command 掩码）、非小键盘、非控制字符且当前输入源非 ASCII 兼容时，通过 `TISCopyCurrentKeyboardLayoutInputSource`（回退 `TISCopyCurrentASCIICapableKeyboardLayoutInputSource`）与 `UCKeyTranslate` 解析等效字符。不切换系统输入源、不硬编码 US 键位表、不替换 Unicode 标点值。实机验收时需额外留意非 US 死键布局（如德语 `^`/`´`）若 Qt 将 `event->text()` 送为空字符串，当前路径会跳过 `latinTextForKey`；Windows/Linux 与桌面实机交互验收待补齐。

## 完成摘要

未完成。
