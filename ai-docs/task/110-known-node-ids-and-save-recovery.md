# 110 — 已知节点 ID 与保存恢复边界

- 状态：done
- 依赖：085、099、109
- 优先级：P1
- 创建 / 更新：2026-11-29 / 2026-11-29

## 目标与背景

`01564f3a` 的 Brooks 审查复现了 `.cdoc` 预览中的已知节点重复 ID。保存完成后的恢复清理策略仍在 FFI 中，现有 AutoSave 测试未验证较旧回报对已绑定恢复项的影响。模式选择测试通过按钮内部对象名定位绘制组件，内部重命名会阻断行为验收。

## 范围

统一已知结构的文档级 ID 校验。将保存完成后的恢复清理和显式丢弃共用事务归入应用层。补齐 AutoSave 恢复项断言，并用稳定接口验证模式按钮交互和外观。保持 `.cdoc` 版本、CXX 签名及用户操作契约。

相关契约见[存储格式](../architecture/editor/document-model/document-storage.md)、[运行时](../architecture/core/runtime.md)、[模式按钮交互记录](018-document-lifecycle-history.md)、[测试规范](../standards/testing.md)与[验证与评审](../standards/validation-and-review.md)。

## 验收标准

- [x] 公式含未知节点时，已知载体与已知后代的 ID 仍在文档范围内唯一。真正未知的数据保留原样且可只读预览。
- [x] 手动保存和 AutoSave 共用清理条件。仍有较新的已提交修订或删除恢复项失败时保留绑定。成功删除后统一释放租约并停用恢复刷新。
- [x] AutoSave 回归验证较旧成功回报后仍有原恢复项，当前修订成功写入后才清理。
- [x] 模式选择测试经稳定接口检查模式、几何、按压背景和键鼠交互。
- [x] 适用检查及独立评审通过。

## 验证与评审记录

- 修复前，公开 `open` 在普通 Equation 中拒绝与段落重复的 ID。加入未知数学兄弟节点后，同一 ID 进入 `SafePreview`。
- 修复前，在临时副本中放宽 AutoSave 清理条件，现有 FFI 用例通过。带恢复绑定的探针观察到旧写入回报清空 `recoveryId`。
- 修复后，macOS arm64 上 `caret-doc` 130 项、公开文档 22 项通过。FFI 定向用例通过两次 AutoSave 验证绑定、恢复条目和磁盘字节。Qt `Qml.ShellLoad` 通过。
- macOS arm64 上 `cargo test --locked --workspace`、`cargo format --check` 和 `cargo lint --changed --check` 通过。Rust 主测试框架 2,206 项通过、1 项忽略。CTest 20 项通过，并检查了 qmllint。
- `cargo coverage` 与 `cargo coverage native` 通过。Rust 产品函数 86.18%、行 89.34%，Native 产品函数 91.59%、行 86.94%。LLVM 仍报告 4 个函数的覆盖率数据不匹配，与任务 108 记录的数量一致。
- Terra 分别复核文档编解码与模型、恢复生命周期与 FFI、Qt/QML 组件测试。根据复核将 Opaque ID 扫描限定在 `.cdoc` 解码入口，并分别暴露主图标与下拉箭头的外观几何。已复查上述修复及 AutoSave 的双向行为断言。
- Sol 独立复核了相对 `01564f3a` 的完整差异。未发现合并阻断项。新的 AutoSave 回归直接验证 FFI 完成回报及真实文件、副本状态，外部文件冲突与写入失败由现有专门用例验证。

## 风险与回退

关注 Opaque 公开路径的原始数据保留，以及迟到保存回报、删除失败和租约释放的顺序。按改动域回退并重跑公开存储、恢复和窗口测试。
