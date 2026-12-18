# 运行时

更新日期：2026-11-29。`caret-engine` 已实现 `Session`、UTF-8 位置、基础文本/IME 命令及编辑历史；Session 按文本编辑、导航、IME composition 分在 `editing/session/`，外部仍通过 `Session::run` 执行命令。结构索引在结构事务提交后重建。按段落修订的增量布局缓存仍由后续任务推进。路径、设置、语言、主题和运行时上下文在 `caret-app`。

## 权威与派生

| 数据 | 谁写 | 谁读 |
| --- | --- | --- |
| `Document` | 只有文档命令 | 布局、结构索引、保存 |
| 选区、公式内光标 | 导航和编辑命令 | 画布、状态栏 |
| 命令模式查询 | `cmdline.*`，不进文档 | 补全弹窗 |
| `DocLayout` | 布局器，按缓存键 | 画布、命中、环境高亮几何 |
| `StructureIndex` | 结构索引；结构事务提交后按文档树重建 | 结构命令、状态栏 |
| 应用设置与用户偏好 | `caret-app` 中的 Rust 服务 | QML 经 ViewModel；C++ 只消费当前视图所需的临时值 |
| 应用主题、界面语言 | `ThemeService`、`LanguageService` | QML 经 ViewModel |

鼠标 hover 留在 C++ 画布。正文拖选在焦点变化时把锚点/焦点作为导航更新提交到 Rust（布局不重排，但 `Session` 与 IME 查询同步更新）；公式内 MathText 文本岛拖选为画布局部预览，鼠标释放时幂等提交最终选区。`Session` 始终保存已提交的选区。

派生数据可以整份丢掉再算。丢了 `Document` 就不能算回来。

## 崩溃处理

`caret-foundation` 提供进程级崩溃记录，不处理 Qt 的常规 `qWarning` / `qCritical` 消息。`caret-ffi` 暴露安全安装入口；native `main` 在处理参数和构造 `QGuiApplication` 之前安装处理器。安装时在系统临时目录预建日志文件；崩溃时向 `stderr` 和该文件写出进程异常信息，POSIX 尝试 best-effort 回溯，Windows 继续交给 WER。安装失败时 native 入口直接向 `stderr` 输出诊断并继续启动。Qt 的常规消息仍走 Qt 默认消息处理器。

架构整理任务 040 曾移除未使用的 workspace dependency 别名并保留崩溃能力；2026-11-06 按 issue #76 的建议将处理器接入 native 启动路径。

## 会话

`Session` 放在 `caret-engine`。界面经 `caret-ffi` 进入，`caret-cli` 经 `caret-app` 进入，测试可以直接调用。修改都走 `Session::run`。

应用设置的权威状态与持久化属于 Rust `caret-app::settings`，QML 和 C++ 不保存平行的已提交副本。Settings 是设置界面的总入口；Preferences、Theme、Language 是分类服务。`SettingsService` 组合这些服务，`SettingsRuntime` 管理加载恢复、`Ready/ReadOnly/Unavailable` 状态、持久化和诊断。PreferencesViewModel 只发布偏好投影；专用 Qt runtime bridge 持有唯一 Rust 设置运行时。设置窗口的 `SettingsDialogController` 用 `QStateMachine` 管理临时草稿、确认、取消和失败阶段，提交成功与否只由 Rust 结果决定。

界面主题的颜色、间距和控件外观属于 Theme，不属于 Preferences。`Theme.qml` 是 QML 只读 token 门面，内置主题数据位于 `qml/Themes/*.pa`，由 Rust `ThemeService` 校验、合并并经 ThemeViewModel 发布快照。当前 `themeId` 是完整 `UserSettings` 的主题分类选择值，由总设置服务持有；PreferencesViewModel 不读取或修改它。SettingsViewModel 从 Rust 获取主题与语言目录；设置对话框持有未提交草稿，确认时由 Rust 一次性校验并持久化相关设置。应用翻译资源在创建 QML 引擎前按 Rust 当前语言加载；运行中切换先预加载 QM，再提交设置，随后替换翻译器并更新主题投影。旧配置中的 `zh-CN` 读取时归一为 `zh-Hans`。若开放外部自定义主题，定义仍作为主题数据文件交给 Rust ThemeService 校验；不把可变 token 写进 `Theme.qml`。QML 不直接修改 ThemeViewModel 的投影。

```text
Session
├── document
├── selection
├── math: Option<MathEdit>
├── cmdline: Option<CmdLine>
├── undo / redo
├── layout_cache + last_layout
└── structure
```

`Session::run(command) -> Result<Effect>` 是唯一的修改入口；命令类型提供稳定 id。`Effect` 只说明这次变了文档、选区、叠加层还是插入点。QML 不保存第二份正文。

命令分两类：

- **文档命令**成功后形成一个可撤销的原子文档变更；历史记录表示、输入合并和容量由[018](../../task/018-document-lifecycle-history.md)决策。
- **纯命令**（补全移动、取消命令模式）不改文档，不产生撤销步。

连续打字如何合并、保存点如何与撤销/重做交互，由 018 定稿。M0 不预设撤销栈容量或快照实现。

关闭文档或切换文件会使这一份 `Session` 失效。迟到的回调带着旧的会话代际，必须丢掉。

## 一次按键

1. C++ 收到键或 IME 事件，先判断组字。组字中的文本不进入命令模式。
2. 若命令模式、公式或结构导航认这个键，就组成命令 id 和参数。
3. `run` 在 Rust 里执行。M0 可以让整个文档布局失效；结构索引随 M2 的结构命令更新；达到 M4 时，再按段落 `layoutRev` 做增量排版，具体布局策略见[增量排版](../editor/incremental-layout.md)。
4. Rust 交出新的页面快照。C++ 画布在后续帧里用这份快照绘制和做命中。hover 不回到 Rust；正文拖选中的指针移动在焦点变化时提交选区（公式文本岛为画布局部预览），释放时幂等再提交最终选区。
5. QML 更新补全列表、状态栏和焦点。它不解析文档字节。

长任务（打开大文件、整篇重排、以后的导出）在 worker 里做，完成时回到 GUI 线程提交结果；线程预算、CPU 架构预设与段落级并行约束见[多核并发与线程模型](concurrency.md)。失败保留用户还有效的文档。

## 保存

保存走 `.cdoc`，格式和原子写入见[存储格式](../editor/document-model/document-storage.md)。路径由应用服务解析后再交给引擎，引擎不调用 Qt。保存开始时捕获文档 revision；worker 只写这个快照。同一 Session 对同一已解析目标路径的保存请求按发起顺序串行写入。完成时回报该请求的写入结果并更新对应保存点，不替换当前 `Session`。若期间产生较新的 revision，它仍是未保存修改。

### AutoSave

AutoSave 的策略与文档生命周期分开管理。全局开关是 Rust `PreferencesService` 持久化的用户偏好，默认关闭；`caret-app::document_lifecycle::DocumentLifecycleService` 组合每文档 AutoSave 与恢复快照刷新策略，负责 deadline 选择、会话代际重置和写入完成推进。每份文档会话分别维护是否可自动保存、待触发 revision、deadline generation、写入状态和外部文件基线。QML 只呈现开关并提交开关意图；Rust 决定偏好提交、路径选择需求、触发策略、状态迁移和错误。Qt GUI 事件循环可设置单次唤醒 deadline，不能维护另一份 AutoSave 策略或周期轮询。FFI 只转换 deadline 与保存快照 DTO 并转发到应用服务。

开关启用时，已绑定可写 `.cdoc` 路径的文档直接进入 AutoSave。未命名文档立即请求另存为；只有当该次路径选择发出的保存写入成功并绑定路径后，才提交开启偏好。普通保存不会完成这笔开启事务；取消或保存失败时撤销开启，会话更替时使旧路径请求失效。偏好写入失败时保留最近一次有效设置。应用在开启偏好下启动为未命名文档时也请求另存为；打开已有 `.cdoc` 不弹路径窗口。AutoSave 不会把未命名文档静默写入用户未选择的路径。

全局开关在多窗口下仍按文档会话隔离路径和运行状态。用户从关闭切开启时，Rust 依次请求所有未命名文档的路径，活动窗口优先，不同时显示多个模态窗口；全部成功才提交全局偏好。任一请求取消或失败会回滚本次开启，已成功另存的文档保留其绑定路径，但不会在偏好关闭时继续自动保存。

成功的文档编辑设置一秒尾沿安静期，持续编辑最多等待三十秒触发一次保存。Rust 使用单调时钟和 generation 标识 deadline；Qt 的单次唤醒返回 Rust 校验，过期事件无操作。无待办编辑时不保留周期 timer。AutoSave 和手动保存共用同文档的有序保存队列；写入期间继续编辑时，只更新待保存的最新 revision。另存到新路径尚未完成时，AutoSave 保留到期待办，待保存批次结束后按实际绑定路径执行。保存结果只推进对应 revision 的保存点，继续编辑的当前 revision 仍显示 `Edited`。文档标题仍只使用 018 定义的 `Edited`、`Saving`、`Saved`。

应用层在文档命令执行后检查实际修订和公式源码草稿状态，并更新 AutoSave、恢复刷新及相关代际。若文档修改已经提交，后续视图投影失败仍保留这次修改的排期。

已有文件在 AutoSave 替换前重新读取并比对基线摘要。同一待完成写入批次按路径记录最近一次成功写入，后续优先使用此摘要；写入失败保留基线，外部恢复成更早的内容仍视为冲突。批次结束后，下次保存从会话捕获的基线开始。摘要变化、目标删除或不可读时禁止自动覆盖，进入冲突/失败状态并保留本地恢复 envelope。已有恢复绑定时，冲突快照沿用其原始路径与摘要。手动保存遇到外部变化时，提供另存副本、确认替换或取消；替换前先保存外部原始字节，备份失败不得覆盖。

恢复文件由 `caret-app` 独立的 `DocumentRecoveryStorage` 管理，放在 `app-local-data:/recovery/`，由宿主映射到 Qt `QStandardPaths::AppLocalDataLocation`。它复用底层原子文件工具，不耦入普通 `DocumentStorage`；该本机持久目录避免 Windows roaming data 同步大型恢复副本。恢复 envelope 包含本地 `.cdoc` 快照或外部原始字节、原路径、基线摘要、创建时间和 schema 版本。启动时提供恢复选择，保留三十天。恢复到临时会话后继续保留 envelope，另存成功或明确丢弃后才删除；再次编辑时原子更新同一条目。由于通用文件系统不提供可移植的内容 compare-and-swap，外部检查和原子替换之间仍存在窄竞争窗口，不能承诺绝对无丢失。

启动恢复扫描由应用协调器执行。它先在存储允许时清理过期条目，再为当前恢复目录持有进程共享租约，最后列举轻量条目元数据。切换目录时释放旧租约。

`caret-app` 协调冲突恢复副本的创建和复用、等待会话接管的租约、快照写入与绑定代际。用户确认替换后，应用协调器负责备份外部版本并写入文档。worker 完成时由应用层核对捕获的会话、修订和恢复身份，再推进生命周期。FFI 转换请求、完成结果和错误投影。

手动保存和 AutoSave 完成后，应用协调器只在成功写入的修订和历史状态仍匹配当前会话时清理已绑定恢复项。显式丢弃共用删除和解绑事务。删除成功才释放租约、注销更新入口并停用恢复刷新。删除失败保留绑定，保存成功时的文件写入结果仍有效，显式丢弃则返回错误。

应用恢复协调器持有来源租约并创建独立的候选会话恢复项，完成快照生成及绑定后交给 FFI 登记一次性打开票据。GUI 线程消费票据后，由应用层校验会话身份和修订。成功安装后用来源租约清理原条目，新会话接管候选条目的租约并重置文档生命周期。准备失败、取消或票据过期时，应用层尝试删除候选条目并释放来源租约，原条目仍可再次恢复。清理遇到存储忙或写入错误时，相应条目仍留在恢复区。

AutoSave I/O 失败不推进保存点、不丢弃内存内容，也不进行无界重试；下一次编辑、显式重试或关闭时再尝试。启用状态下关闭 dirty 的已命名文档会先保存当前 revision；失败、冲突或仍有较新 revision 时回到 018 的 Save / Don't Save / Cancel 流程。未命名文档必须先走另存为。关闭开关不会中断已经开始的原子写入。
