# Task 索引

更新日期：2026-12-27。非平凡改动先从[模板](task/_template.md)建 task，在本索引登记，然后再动代码。行为规格在[架构](architecture/README.md)和[规范](standards/README.md)。2026-10-25 删去未执行的旧队列，现行任务从 001 重新编号。

## 使用方式

1. 复制[模板](task/_template.md)为 `task/NNN-kebab-case.md`。编号取当前最大编号加一，不复用。
2. 在下方队列登记，并核对依赖没有形成环。
3. 依赖满足后标为 ready。开始实现时标为 in-progress。范围有变化，先改 task。
4. 每次 commit 更新该 task 的工作记录和验证表。验收都有证据后，task 和索引一起标为 done。
5. 已有任务范围内的小修复补进原 task。新功能另建 task。

## 状态约定

| 状态 | 含义 |
| --- | --- |
| draft | 缺少范围或验收条件，不能开始 |
| planned | 已编排，但依赖或其他明确的开始条件尚未满足 |
| ready | 可开始，尚无实现 |
| in-progress | 正在实施 |
| implemented | 仓库内验证已完成，外部验收待补 |
| blocked | 有具体阻塞和解除条件 |
| done | 验收完成且有证据 |
| deferred | 暂不排入 |
| cancelled | 已取消，保留编号与原因 |

## 规划约定

依赖列决定任务顺序；优先级和规模用于排期估算（S 不超过 1 天，M 为 2–5 天，L 超过 1 周，均为粗略估计）。产品行为以[架构文档](architecture/README.md)为准，工程与验证要求以[规范文档](standards/README.md)为准。本索引只维护任务状态、依赖和分类，不复制设计细节或进度摘要。 已实现能力的跨平台验收与回执统一见[跨平台验收台账](cross-platform-acceptance.md)。

## 任务队列

| 编号 | 分类 | 任务 | 优先级 | 依赖 | 规模 | 状态 |
| --- | --- | --- | --- | --- | --- | --- |
| 001 | 工具链 | [工具链、workspace 与基础 crate](task/001-infra-toolchain.md) | P0 | — | L | done |
| 002 | DSL | [DSL 核心与 dslc](task/002-infra-dsl.md) | P0 | 001 | M | done |
| 003 | 应用服务 | [路径、设置、语言与主题](task/003-infra-app.md) | P0 | 001、002 | M | done |
| 004 | Qt/QML | [QML 组件库与通用对话框](task/004-infra-qml-kit.md) | P0 | 001、002 | L | done |
| 005 | 桌面入口 | [launcher、CMake 与 FFI 骨架](task/005-infra-launcher.md) | P0 | 003、004 | M | done |
| 006 | CI/发布 | [CI 与打包管线](task/006-infra-ci.md) | P0 | 005 | M | done |
| 007 | 窗口 UI | [M0 窗口](task/007-ui-m0.md) | P1 | 006 | S | implemented |
| 008 | M0 集成 | [M0：基础文本编辑纵向切片](task/008-impl-document.md) | P2 | 021、022、023、024、026、027、030 | M | done |
| 009 | 命令输入 | [M1：`\` 命令](task/009-impl-commands.md) | P2 | 008 | M | done |
| 010 | 结构导航 | [M2：结构导航与结构命令](task/010-impl-structure.md) | P2 | 009、020 | M | done |
| 011 | 数学排版 | [M3：公式总体验收](task/011-impl-math.md) | P2 | 010、042、043、044、045、046、069 | M | planned |
| 012 | 表格排版 | [M3：表格总体验收](task/012-impl-table.md) | P2 | 045、046、106 | S | implemented |
| 013 | 性能 | [M4：脏段落排版](task/013-impl-layout.md) | P2 | 011、012、027 | M | planned |
| 014 | CLI | [应用命令行](task/014-impl-cli.md) | P2 | 008 | M | ready |
| 015 | 文档维护 | [文档审查修正](task/015-doc-review-fixes.md) | P0 | — | S | done |
| 016 | SDK 发布 | [独立 GoogleTest SDK 生产与发布](task/016-googletest-package.md) | P0 | 001 | S | done |
| 017 | 代码质量 | [当前代码整体审查与优化](task/017-code-review.md) | P0 | — | M | done |
| 018 | 文档生命周期 | [文档状态、关闭确认与编辑历史](task/018-document-lifecycle-history.md) | P2 | 008 | L | done |
| 019 | AutoSave | [AutoSave 策略设计](task/019-autosave-design.md) | P2 | 018 | M | done |
| 020 | 模型设计 | [Paragraph/Run 语义与文档模型细化](task/020-document-model-decision.md) | P2 | — | M | done |
| 021 | 文档存储 | [文档树与 .cdoc 持久化](task/021-document-tree-and-storage.md) | P2 | 020 | L | done |
| 022 | 输入编辑 | [文本编辑、选择与 IME](task/022-text-editing-and-ime.md) | P2 | 021 | L | done |
| 023 | 页面几何 | [页面尺寸、节与几何](task/023-page-geometry.md) | P2 | 021 | M | done |
| 024 | 字体塑形 | [字体回退与文字塑形](task/024-text-shaping.md) | P2 | 022、023 | L | done |
| 025 | 格式命令 | [字符与段落格式命令](task/025-text-formatting.md) | P2 | 009、021、022、024 | M | in-progress |
| 026 | 段落排版 | [行距、段间距与分页](task/026-paragraph-layout.md) | P2 | 023、024 | L | done |
| 027 | 画布命中 | [页面画布、命中与布局快照](task/027-canvas-and-hit-testing.md) | P2 | 022、024、026 | L | done |
| 028 | 文档治理 | [文档一致性与职责整理](task/028-documentation-consolidation.md) | P1 | — | M | done |
| 029 | 应用偏好 | [Preferences 服务与跨层常量归属](task/029-preferences-and-constants.md) | P2 | 003、027 | M | done |
| 030 | 输入交互 | [IME、键盘导航与选区交互](task/030-ime-navigation-selection.md) | P2 | 022、027 | L | done |
| 031 | 画布交互 | [当前环境背景高亮](task/031-environment-highlight.md) | P2 | 010、027、033 | M | done |
| 032 | 文档兼容 | [未知节点安全预览](task/032-unknown-node-preview.md) | P2 | 021、027 | M | in-progress |
| 033 | 排版 | [多语言共享行距网格与选区几何](task/033-open-type-baselines.md) | P2 | 024、026、027 | M | done |
| 034 | 性能 | [Qt / Rust 性能测量与热点优化](task/034-performance-profiling.md) | P2 | 024、026、027、030 | L | done |
| 035 | 文档模式 | [Editing、Review、View 模式语义与行为](task/035-document-work-modes.md) | P2 | 018 | L | planned |
| 036 | 图标与致谢 | [Icons8 图标替换与 Settings 关于页面署名](task/036-icons8-icons-and-attribution.md) | P1 | 018 | M | planned |
| 037 | AutoSave | [AutoSave 实现](task/037-autosave-implementation.md) | P2 | 018、019、029 | L | done |
| 038 | 窗口架构 | [多窗口文档会话与全局操作协调](task/038-multiwindow-document-sessions.md) | P2 | 037 | L | planned |
| 039 | Settings UI | [Settings 中的主题与界面语言](task/039-settings-theme-language-ui.md) | P2 | 003、004、029 | M | done |
| 040 | 架构治理 | [架构与结构审计整改](task/040-architecture-structure-cleanup.md) | P2 | — | M | done |
| 041 | 性能 | [性能基准补齐与热点优化](task/041-performance-benchmarks-and-optimization.md) | P2 | 024、026、027、030 | M | in-progress |
| 042 | 数学排版 | [M3：数学后端选型与验证](task/042-math-backend.md) | P2 | — | M | done |
| 043 | 数学排版 | [M3：公式模型与编辑](task/043-math-model-and-editing.md) | P2 | 010、042 | L | done |
| 044 | 数学排版 | [M3：公式布局与画布渲染](task/044-math-layout-and-rendering.md) | P2 | 027、043 | L | done |
| 045 | 表格 | [M3：表格模型与交互](task/045-table-model-and-editing.md) | P2 | 010、021、043、071 | M | done |
| 046 | 表格 | [M3：表格布局与画布](task/046-table-layout-and-canvas.md) | P2 | 027、043、044、045 | M | implemented |
| 047 | 文档交换 | [Markdown 导入导出与转换框架](task/047-markdown-interchange.md) | P2 | 008、010–012、018、021、023–027、029、050–053、092 | L | planned |
| 048 | 文档交换 | [DOCX 导入导出适配器](task/048-docx-interchange.md) | P2 | 047 | L | planned |
| 049 | 文档交换 | [TeX 文档导入导出适配器](task/049-tex-interchange.md) | P2 | 047 | L | planned |
| 050 | 文档模型 | [代码、引用与链接语义节点及编辑](task/050-document-code-links-quotes.md) | P2 | 010、021、025 | L | planned |
| 051 | 画布 | [代码、引用、链接与列表的布局和画布呈现](task/051-code-links-quotes-layout.md) | P2 | 024、027、050、071 | L | planned |
| 052 | 文档模型 | [图片节点、媒体资源与编辑](task/052-image-model-and-editing.md) | P2 | 021 | M | planned |
| 053 | 画布 | [图片布局与画布呈现](task/053-image-layout-and-canvas.md) | P2 | 024、027、052 | M | planned |
| 054 | 结构命令 | [APA 标题层级命令与默认样式](task/054-apa-heading-commands.md) | P2 | 010、024、025、026、027 | M | planned |
| 055 | 排版基线 | [OpenType BASE 脚本基线与字形溢出诊断](task/055-opentype-base-script-alignment.md) | P2 | 024、026、027、033 | L | ready |
| 056 | 字体设置 UI | [文档字体设置专用布局](task/056-font-settings-and-family-picker.md) | P2 | 024、025、039 | M | deferred |
| 057 | 结构命令 | [块环境命令作用于文本选区](task/057-block-environment-selection-commands.md) | P2 | 010、022 | M | planned |
| 058 | QML 架构 | [QML 主题令牌与固定常量分层](task/058-qml-theme-tokens-and-constants.md) | P2 | 029、039 | M | ready |
| 059 | 字体命令 | [命令字体选择器交互与布局优化](task/059-command-font-picker.md) | P2 | 024、025 | M | planned |
| 060 | 字符格式 | [字号命令与局部字号格式](task/060-font-size-formatting.md) | P2 | 022、024、026、027 | M | ready |
| 061 | 字符格式 | [字色、高亮与字符底纹](task/061-text-paint-formatting.md) | P2 | 022、024、027 | M | ready |
| 062 | 段落格式 | [段落格式命令](task/062-paragraph-formatting.md) | P2 | 022、026、027 | M | ready |
| 063 | 文档样式 | [文档排版主题与命名样式](task/063-document-typography-styles.md) | P2 | 020、021 | L | ready |
| 064 | 字体 | [内置字体角色与统一默认标记](task/064-builtin-font-roles.md) | P2 | 024、025、042 | M | done |
| 065 | 数学编辑 | [TeX 源码输入与结构化公式转换](task/065-tex-math-input-conversion.md) | P2 | 043、044、037 | M | planned |
| 066 | 架构文档 | [`.pa` DSL 架构页与进程崩溃处理器接入](task/066-dsl-architecture-page.md) | P2 | — | M | done |
| 067 | Qt 工具链 | [Qt 6.12 托管工具链升级](task/067-qt-6-12-toolchain.md) | P1 | 004、006 | M | done |
| 068 | 架构 | [共享网格几何与数学页面适配架构优化](task/068-shared-grid-layout-and-math-page-architecture.md) | P2 | 042、043 | L | done |
| 069 | 数学交互 | [数学交互与跨平台验收](task/069-math-interaction-and-platform-acceptance.md) | P2 | 043、044、071、072、074、075、083 | L | in-progress |
| 070 | CI/测试 | [Nightly 失败修复与布局测试补齐](task/070-nightly-failures-and-layout-coverage.md) | P1 | 006 | S | done |
| 071 | 架构 | [宿主焦点协议与键盘意图路由](task/071-host-focus-and-key-routing.md) | P1 | 010、021、027、030、043、044、073 | L | done |
| 072 | 数学排版 | [空公式宿主占位的视觉与几何契约](task/072-empty-math-host-placeholder.md) | P2 | 044 | S | done |
| 073 | 文档结构 | [块环境内容判定保全公式节点](task/073-environment-content-preservation.md) | P1 | 010、021 | S | done |
| 074 | 数学交互 | [数学光标候选与统一仲裁](task/074-math-caret-routing-and-geometry.md) | P1 | 071、072 | M | done |
| 075 | 数学交互 | [Equation / Align 活动块背景高亮](task/075-equation-align-active-highlight.md) | P2 | 044、072 | M | done |
| 076 | 键盘架构 | [逐键状态仲裁与键盘路由一致性](task/076-per-key-state-arbitration.md) | P1 | 071 | L | done |
| 077 | 数学交互 | [数学宿主行框与光标高度统一](task/077-stable-math-caret-height.md) | P1 | 044、074 | M | done |
| 078 | 数学输入 | [数学输入源的拉丁字符等效输出](task/078-math-latin-input-source-parity.md) | P1 | 076 | M | in-progress |
| 079 | 数学交互 | [数学多行换行与删除事务](task/079-math-multiline-break-deletion.md) | P1 | 071、074、076 | M | done |
| 080 | 架构 | [Block/Inline 共享交互底座（Paragraph 为基线）](task/080-shared-host-boundary-interaction.md) | P1 | 071、074、077、081–083、091 | L | done |
| 081 | 编辑交互 | [Block/Inline 共享三态焦点仲裁](task/081-host-three-state-caret-arbitration.md) | P0 | 071、074、077 | M | done |
| 082 | 架构 | [共享文档位置、全序与宿主定位](task/082-shared-document-position-and-order.md) | P1 | 071、074、077、081 | M | done |
| 083 | 编辑交互 | [跨宿主选区、编辑事务与几何投影](task/083-cross-host-selection-and-transactions.md) | P1 | 071、074、077、081、082 | L | done |
| 084 | 文档模型 | [行内与数学内容形状及容器边界](task/084-document-content-shapes-and-boundaries.md) | P1 | 025、032、081、082 | L | done |
| 085 | 文档存储 | [已知节点严格字段与消费者校验](task/085-strict-document-schema-validation.md) | P1 | 093 | L | done |
| 086 | 画布几何 | [行内对象边界选区几何修正](task/086-inline-box-selection-geometry.md) | P1 | 030、044、068 | S | done |
| 087 | 数学排版 | [空 InlineMath 行内推进与聚焦高亮契约](task/087-empty-inline-math-advance-and-highlight.md) | P1 | 044、072、074 | M | done |
| 088 | 数学排版 | [收敛空 InlineMath 插入槽与正文命中优先级](task/088-unify-empty-inline-math-hit-slot.md) | P2 | 087、069 | S | done |
| 089 | 行内格式 | [InlineEnvironment 普通 Backspace 清理语义](task/089-inline-environment-backspace-cleanup.md) | P1 | 031、044、075 | S | done |
| 090 | 画布交互 | [拖选跨公式块/块环境的实时预览](task/090-drag-selection-live-preview.md) | P1 | 027、031、044、083 | M | done |
| 091 | 剪贴板 | [富剪贴板与数学片段接入](task/091-rich-clipboard-integration.md) | P1 | 083、092 | M | done |
| 092 | 数学排版 | [共享数学片段转换接口](task/092-checked-math-fragment-converter.md) | P1 | 043 | M | done |
| 093 | 质量清理 | [全仓 Brooks Sweep 质量清理记录](task/093-brooks-sweep-quality-cleanup.md) | P2 | — | L | done |
| 094 | 测试 | [关闭已编辑文档事务的行为测试](task/094-close-with-unsaved-changes-tests.md) | P0 | 093 | M | done |
| 095 | 架构 | [caret-engine 会话与数学编辑模块拆分](task/095-engine-session-math-edit-split.md) | P1 | 093 | L | done |
| 096 | 架构 | [caret-engine 布局模块生产/查询拆分](task/096-engine-layout-produce-query-split.md) | P1 | 093 | L | done |
| 097 | 数学 | [跨 crate 数学符号与属性单一来源](task/097-math-symbol-single-source.md) | P1 | 093、084 | M | done |
| 098 | QML 架构 | [QML 状态机与跨语言契约收敛](task/098-qml-state-and-cross-language-contracts.md) | P2 | 093、083 | L | done |
| 099 | 测试 | [ShellLoadTest 单类按域拆分](task/099-shell-load-test-split.md) | P2 | 093 | M | done |
| 100 | 测试 | [测试确定性与诊断基础设施](task/100-test-determinism-and-diagnostics.md) | P2 | 093 | L | done |
| 101 | native 架构 | [native 边界协议与渲染期重复校验收敛](task/101-native-protocol-and-render-revalidation.md) | P2 | 093 | L | done |
| 102 | 质量清理 | [Brooks sweep 后续收敛项](task/102-sweep-followup-convergence.md) | P2 | 093、095 | M | done |
| 103 | 工具链 | [Rust 1.100 工具链升级与 Nightly sanitizer 恢复](task/103-rust-1-100-upgrade.md) | P0 | 001、006、070 | M | done |
| 104 | 工具链 | [Rust 1.100 与质量清理的后续项](task/104-rust-1-100-followups.md) | P2 | 103 | M | done |
| 105 | 剪贴板 | [剪贴板 Math 形状、错误呈现与跨平台验证](task/105-clipboard-math-range-and-platform.md) | P2 | 091 | M | planned |
| 106 | 表格 | [表格接入共享宿主交互与编辑几何](task/106-table-shared-host-interaction.md) | P1 | 045、046、076、080、082、083、027 | L | done |
| 107 | 排版 | [共享块对齐与公式对齐点](task/107-shared-block-alignment.md) | P2 | 021、026、044、062、068、080、106 | L | done |
| 108 | 质量清理 | [保存替换、拖选与历史的质量整改](task/108-brooks-health-fixes.md) | P1 | 083、099、106 | M | done |
| 109 | 质量清理 | [恢复准备、拖选安装与撤销回归](task/109-recovery-selection-history.md) | P1 | 085、108 | M | done |
| 110 | 质量清理 | [已知节点 ID 与保存恢复边界](task/110-known-node-ids-and-save-recovery.md) | P1 | 085、099、109 | M | done |
| 111 | 质量清理 | [恢复扫描、文档校验与关窗流程整改](task/111-health-recovery-validation-close.md) | P1 | 085、094、099、110 | M | done |
| 112 | 质量清理 | [自动保存队列、关窗与候选项测试整改](task/112-autosave-queue-and-window-flow.md) | P1 | 094、099、111 | M | done |
| 113 | 质量清理 | [Nightly Miri 与编辑器边界清理](task/113-nightly-miri-and-editor-cleanup.md) | P1 | 085、112 | M | done |
| 114 | 质量清理 | [恢复会话事务与定向测试调度](task/114-recovery-and-test-routing.md) | P1 | 006、109、113 | S | done |
| 115 | 质量清理 | [编辑排期、保存基线与候选行滚动测试](task/115-edit-lifecycle-and-test-cleanup.md) | P1 | 037、099、114 | S | done |
| 116 | CI | [qmllint、layering 并入 lint-native 共用构建](task/116-ci-merge-lint-jobs.md) | P1 | 006 | S | done |
| 117 | CI | [check 编译重排与单次 nextest 调用](task/117-ci-check-nextest-reorder.md) | P1 | 006 | S | done |
| 118 | CI | [CI 引入 rust-cache 与 ccache 编译缓存](task/118-ci-rust-ccache-cache.md) | P1 | 006 | M | done |
| 119 | CI/Lint | [lint-native 收窄 clang-tidy 范围与结果缓存](task/119-lint-native-clang-tidy-scope-cache.md) | P1 | 006、116、118 | M | done |
| 120 | Miri | [ThemeService Miri 替身与 Miri ignore 审查](task/120-miri-theme-stub-and-ignore-audit.md) | P1 | 113 | M | done |
| 121 | CI | [CI 前移条件 Miri、条件 Linux ASan/UBSan 与 main 全量 nextest](task/121-ci-pr-miri-asan-and-main-nextest.md) | P1 | 117、118、120 | M | done |
| 122 | 性能 | [Nightly Rust CPU 基准准备成本优化、3 分片并行与 cron 错峰](task/122-nightly-rust-cpu-perf-optimization.md) | P2 | 034、041 | M | done |
| 123 | 覆盖率与发布 | [覆盖率逐 crate 门槛、纳入 caret-build、补测与每周打包演练](task/123-coverage-ratchet-and-package-schedule.md) | P1 | 006 | M | implemented |
| 124 | 质量清理 | [主题切换验证、格式路由与保存完成](task/124-health-followup.md) | P1 | 115 | S | done |
| 125 | 质量清理 | [CI 格式计划、FFI 错误解码与滚动验证](task/125-health-followup.md) | P1 | 124 | S | done |
| 126 | 质量清理 | [公式删除、增量 lint 与行为测试](task/126-health-followup.md) | P1 | 106、125 | M | done |
| 127 | 质量清理 | [块粘贴历史、CI 全量回退与滚动验证](task/127-clipboard-ci-followup.md) | P1 | 006、018、091、126 | M | done |
| 128 | 质量清理 | [文档往返、格内粘贴与保存完成协议](task/128-health-followup.md) | P1 | 021、037、085、106、127 | M | done |
| 129 | 性能 | [长文档保存与输入法性能](task/129-editor-save-and-ime-performance.md) | P2 | 030、041、128 | S | done |
| 130 | 质量清理 | [关窗保存、交互测试代际与 IME 复制](task/130-health-followup.md) | P1 | 030、094、129 | M | done |
| 131 | 依赖 | [标准库文件锁与传递依赖审计](task/131-standard-file-locks.md) | P1 | — | S | done |
| 132 | 基准 | [收窄 Criterion 默认依赖](task/132-criterion-minimal-features.md) | P2 | 041 | S | done |
| 133 | Qt | [收窄设置对话框的 Qt StateMachine 依赖](task/133-settings-dialog-state.md) | P2 | 039 | S | done |
| 134 | 架构 | [拆分文档排版复用阶段](task/134-layout-reuse-stages.md) | P1 | 096 | M | done |
| 135 | 测试 | [按行为拆分三处超长 Rust 单测](task/135-split-large-unit-tests.md) | P2 | 093 | M | done |
| 136 | CI | [按实测耗时平衡 Nightly 基准分片](task/136-weighted-nightly-performance-shards.md) | P2 | 122 | S | done |
| 137 | 性能 | [格式命令复用没改动的段落布局](task/137-formatting-layout-reuse.md) | P1 | 041 | M | done |
| 138 | 依赖 | [运行时使用构建期主题目录](task/138-build-time-theme-catalog.md) | P1 | 120 | M | done |
| 139 | 架构 | [移除已知节点构造器里的空扩展映射](task/139-strict-known-fields-without-extra.md) | P1 | 085 | L | done |
| 140 | 架构 | [主题目录使用结构化 FFI 错误](task/140-structured-theme-ffi.md) | P1 | 125 | M | done |
| 141 | 性能 | [定位大量系统字体下的长文档排版耗时](task/141-macos-large-font-profile.md) | P1 | 041 | L | done |
| 142 | 架构 | [封装会话历史的状态和生命周期](task/142-session-history-state.md) | P1 | 095 | M | done |
| 143 | 依赖 | [统一字体读取和轮廓栅格化依赖](task/143-unify-font-reader-versions.md) | P1 | 041 | L | done |
| 144 | 架构 | [按职责拆分横向光标导航](task/144-split-horizontal-navigation.md) | P2 | 030 | M | done |
| 145 | Miri | [使用内置字体扩大 caret-app 的 Miri 覆盖](task/145-miri-builtin-font-catalog.md) | P2 | 120、138 | M | done |
| 146 | 架构 | [拆分历史补丁应用与字节估算模块](task/146-history-patch-modules.md) | P1 | 142 | M | done |
| 147 | 性能 | [将编辑与撤销的正文复制限制在受影响块](task/147-document-block-copy-on-write.md) | P1 | 129、142、146 | L | done |
| 148 | 性能 | [将单键布局维护限制在受影响的页和索引](task/148-incremental-page-layout.md) | P1 | 134、147 | L | done |
| 149 | 性能 | [先显示大文档的可见页并按页传输布局](task/149-first-page-document-open.md) | P2 | 134、137、147、148 | L | done |
| 150 | 质量清理 | [复查并处理开放 Issue #220–#234](task/150-open-issues-followup.md) | P1 | 131–149 | L | in-progress |
| 151 | 质量清理 | [修复夜间检查与文档布局的开放问题](task/151-open-issues-nightly-and-layout.md) | P1 | 136、141、145、149、150 | L | implemented |
| 152 | 工程规范 | [统一委派职责与独立评审条件](task/152-review-routing.md) | P2 | 无 | S | done |
| 153 | 架构 | [接入独立 vibestem-kit 并迁移平台、网格与 DSL crate](task/153-vibestem-kit-migration.md) | P1 | — | M | done |
| 154 | 架构 | [Caret 拆分 `caret-xtask`、接入 `vibestem-xtask` 并将 DSL 切换为 `.vs`](task/154-xtask-reuse-and-vs-dsl.md) | P1 | 153 | M | done |
| 155 | 架构 | [Caret 接入 yuki-kit 并升级至优化后的 vibestem-kit](task/155-adopt-yuki-kit-and-update-vibestem-kit.md) | P1 | 154 | S | done |
| 156 | CI/测试 | [深度优化 Rust 与原生测试并规范 GoogleTest / GoogleMock / QtTest](task/156-deep-test-optimization-and-gmock.md) | P1 | 155 | M | done |
| 157 | CI/测试 | [处理开放 CI 与测试治理 Issue（#246、#247、#248、#249）](task/157-ci-and-test-hygiene-issues.md) | P1 | 156 | S | done |
| 158 | 性能 | [归档性能基准目录、分粒度剖析并实施 #255 第一阶段段落级并行](task/158-benchmark-and-parallel-paragraph-shaping.md) | P1 | 157 | M | done |
| 159 | 质量清理 | [串行评估并修复开放 Issue（存储、恢复、复制、历史估算与 Block/Layout 收敛）](task/159-open-issues-storage-and-engine-fixes.md) | P1 | 158 | M | in-progress |
| 160 | CI/测试 | [CI/测试/Lint 缓存治理、按需触发重构与自建 GoogleTest SDK 清理](task/160-ci-cache-architecture-and-sdk-cleanup.md) | P1 | 155、156、157 | M | done |
| 161 | 性能 | [消除表格单元格纵向块流布局中的重复临时分配](task/161-table-cell-flow-zero-alloc.md) | P2 | 160 | S | done |
| 162 | 架构 | [收敛 Inline 格式范围编排与段落提交协议](task/162-inline-formatting-convergence.md) | P1 | 159 | S | done |
| 163 | 性能 | [Canvas 复用已验证字形帧并消除光标闪烁时的整页检查](task/163-canvas-reuse-parsed-frames-and-blink-skip.md) | P1 | 159 | S | done |
| 164 | 性能 | [内部受信保存快照路径（跳过重复 `open(bytes)` 与摘要重算）](task/164-trusted-save-snapshot-path.md) | P1 | 159 | S | done |
| 165 | 性能 | [跨 FFI 与桌面保存路径切换至不透明受信快照句柄](task/165-ffi-trusted-save-snapshot.md) | P1 | 164 | S | done |
| 166 | 文档存储 | [收口 CDoc v1 格式演进规则、兼容矩阵与合成夹具测试](task/166-cdoc-evolution-matrix.md) | P1 | 159 | S | done |
| 167 | 数学互操作 | [收口 TeX 互操作支持表、消费者边界与固定点验证](task/167-tex-interop-matrix.md) | P1 | 159 | S | done |
| 168 | 数学排版 | [建立 LuaLaTeX 独立视觉对照语料与数学排版门槛](task/168-math-lualatex-baseline.md) | P1 | 159 | M | in-progress |
| 169 | 性能设置 | [贯通布局线程偏好](task/169-layout-thread-preference.md) | P1 | 158 | M | in-progress |
| 170 | 数学语义 | [单式公式编号与引用契约](task/170-equation-numbering-contract.md) | P1 | 166、167 | M | in-progress |
| 171 | 文档模型 | [公式编号模型与存储兼容](task/171-equation-numbering-model-storage.md) | P1 | 170 | L | draft |
| 172 | 文档索引 | [公式编号索引与增量更新](task/172-equation-numbering-index.md) | P1 | 171 | L | draft |
| 173 | 编辑事务 | [公式标签引用编辑与复制事务](task/173-equation-reference-transactions.md) | P1 | 171、172 | L | draft |
| 174 | 数学互操作 | [公式编号与引用 TeX 互操作](task/174-equation-numbering-tex-interop.md) | P1 | 171、172、173 | L | draft |
| 175 | 数学排版 | [编号公式布局与可访问几何](task/175-equation-number-layout-accessibility.md) | P1 | 172 | L | draft |
| 176 | 数学界面 | [公式编号与引用界面集成](task/176-equation-reference-ui.md) | P1 | 173、174、175 | L | draft |
| 177 | 数学语义 | [Align 逐行与组编号](task/177-align-row-group-numbering.md) | P1 | 176 | L | draft |
| 178 | 数学语义 | [公式章节编号策略与最终验收](task/178-equation-section-numbering-acceptance.md) | P1 | 176、177 | L | draft |
| 179 | CI | [macOS Nightly 泄漏隔离](task/179-macos-lsan.md) | P1 | 006 | M | in-progress |
| 180 | CI | [三平台 Rust 编译缓存](task/180-ci-sccache.md) | P1 | 160 | M | in-progress |
| 181 | CI | [按 Cargo 基准目标收窄 CI 检查](task/181-ci-bench-scope.md) | P1 | 180 | M | in-progress |
| 182 | CI | [三平台 sccache 零命中诊断](task/182-ci-sccache-reuse.md) | P1 | 180、181 | M | in-progress |
| 183 | CI | [Rust 1.101 与跨 runner 缓存实测](task/183-ci-rust-101.md) | P1 | 182 | M | in-progress |
| 184 | CI | [工具、Qt 与三平台暖缓存流水线](task/184-ci-warm-pipelines.md) | P1 | 183 | M | in-progress |
| 185 | CI | [Windows 原生缓存诊断](task/185-windows-native-cache.md) | P1 | 184 | S | in-progress |

分类描述任务主题；里程碑和实施边界写在对应任务中。任务拆分、状态变更及执行记录以各任务文档为准。
