# 提交规范

更新日期：2026-11-08。

一次 commit 是一个可以核对的行为单元：包含这次目的所需的代码、测试、配置、锁文件、文档和 task。不提交已知损坏的中间状态。一个 task 可以分多次提交；一次提交原则上属于一个主 task。

## 提交前

1. 行为符合标题。
2. 替换实现时删掉旧调用、旧依赖和失效文档。兼容例外见[代码生命周期](code-lifecycle.md)。
3. 在即将提交的内容上运行检查。部分暂存时确认暂存内容自身成立。
4. 受影响的 task 和索引一起更新。状态没变时不必为了制造 diff 重写索引。
5. 暂存 diff 里没有无关产物。

在 `main` 分支提交或推送前，仓库 Git hook 会运行 `cargo format --check`。克隆后先运行一次 `cargo format` 供给 `.toolchain` Python，再用其安装 hook：macOS/Linux 使用 `.toolchain/tools/python/venv/bin/python tools/git-hooks/install.py`，Windows 使用 `.toolchain/tools/python/venv/Scripts/python.exe tools/git-hooks/install.py`。hook 入口由 Python 编写，并将检查交给 `.toolchain` 中的解释器执行。提交检查仅在当前分支为 `main` 时运行，推送检查在当前分支或推送目标涉及 `main` 时运行。Hook 只提供本地快速保护，CI 仍负责远端验证。

从 panta 移植时，正文写来源仓库和 commit。

## 消息

```text
<type>(<scope>): <具体行为>

说明触发条件、结果和必要取舍。简单变更可以省略这段。

Task: NNN
Validation: 实际检查及结果；不能执行时说明原因
Cleanup: 删除项，或本次无废弃项
Compat: none，或例外标记、原因与清理任务
```

type 使用 `feat`、`fix`、`refactor`、`cleanup`、`build`、`test`、`docs`、`ci`、`chore`、`revert`。scope 使用实际模块，例如 `docs`、`qml`、`ffi`、`build`。没有所属 task 时，`Task:` 写“无”，并说明原因。

破坏既有接口时，在冒号前加 `!`，正文说明调用方和迁移方法。不为了避免这个标记而加兼容层。

不改写已经共享的历史，除非当前工作明确要求。

## 分支与 GitHub

- 查询和操作 issue、PR、Actions 与仓库状态时使用已认证的 `gh` CLI。写操作前核对仓库、目标编号、当前分支和本次授权。
- 代码、测试、依赖、构建、CI，以及同时包含实现和配套文档的工作，在专用分支上完成，经 PR 合并到 `main`。
- 多个独立 Issue 合在同一 PR 时，如果任务承诺可以按 Issue 回退，按 Issue 组织提交并使用 merge commit 或 rebase 合并，保留 `main` 上的提交边界。若仓库只允许 squash，把独立改动分到各自的 PR。单一 Issue 或无需按 Issue 回退的纯文档、格式 PR 可以 squash，将整份改动作为一个回退单元。
- 只有纯文档改动，且用户明确要求直接提交到 `main` 时，才在 `main` 上提交。提交前确认没有混入其他改动。
- 提交、推送、合并或改写共享历史，都要有当前会话的明确授权。完成评审本身不是授权。获准推送实现前，先完成独立评审。

### 标准工作顺序

1. 确认目标 task、优先级、依赖和工作区状态；从最新 `main` 创建专用 `yuki/<task-or-scope>` 分支。不要在 `main` 上实现。
2. 在该分支完成实现、task/架构文档更新、对应验证和规定的独立评审，再提交并推送。
3. 创建 PR。涉及代码、构建或配置时等待本次 CI 检查完成并通过；纯 Markdown 改动不等待 CI，即使路径过滤为其创建了 run，仍按[验证与评审标准](validation-and-review.md)完成适用的审查、文档链接和差异检查。
4. 只有在用户明确要求合并（包括明确授权的任务完成工作流）后才合并；代码类 PR 先确认 CI 通过。纯 Markdown PR 按授权合并；如果仓库保护规则仍要求检查并阻止合并，说明阻塞，不绕过保护。
5. 合并成功后切回 `main`，运行 `git pull --ff-only` 同步合并提交，再删除本地和远端已合并的工作分支。若工作区有未提交改动或分支未合并，先保留并查清，不强制删除。
