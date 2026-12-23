# 163 — Canvas 复用已验证字形帧并消除光标闪烁时的整页检查

- 状态：done
- 依赖：159
- 优先级：P1
- 创建 / 更新：2026-12-23 / 2026-12-23

## 目标与背景

收口开放 issue `#274`：
1. `DocumentCanvas::setGlyphFrames` 解析并校验 `GlyphFrame` 后原本直接丢弃，`scene_graph.cpp::build_glyph_frames` 对新/变更页再次调用 `glyph_frame_wire::parse`，造成 double decode。
2. `DocumentCanvas::updatePaintNode` 即使只在光标闪烁时，也无条件调用 `update_page_backgrounds` 投影可见页背景，并调用 `has_retryable_missing_texture(glyph_group)` 遍历全部页和纹理。

## 必读

- [提交规范](../standards/commits.md)
- [测试规范](../standards/testing.md)
- [验证与评审](../standards/validation-and-review.md)

## 范围与非目标

范围：
- `DocumentCanvas` 缓存 `std::vector<std::shared_ptr<const glyph_frame_wire::GlyphFrame>> m_parsed_glyph_frames`，与 `m_glyph_frames` 同步安装，`build_glyph_frames` 直接复用已验证的不可变结果，不再重复调用 `glyph_frame_wire::parse`。
- 新增 `m_page_background_revision`，在 `setPageColor`、`setPageBorderColor`、`setVisiblePageRange` 时递增；`updatePaintNode` 仅在 `page_background_revision` 或 `m_glyph_geometry_revision` 变化时执行 `update_page_backgrounds`。
- 在 `GlyphGroupNode` 维护有界 `QSet<int> retryable_pages`（及 `PageGlyphNode::has_retryable_texture`）：暖态无失败纹理时 O(1) 判断跳过遍历；纹理上传失败后仅对有待重试纹理的页重试，成功后移出并停止。
- 保持无效批次原子拒绝、原帧身份去重与 FFI 线协议不变。

非目标：
- 不改变 FFI 线协议或 Rust 端字形栅格化逻辑。
- 不涉入 `#263` 的 CPU 字形并行调度。

## 前置条件与待决策

无外部阻塞。

## 实施步骤

1. 创建分支 `perf/canvas-reuse-parsed-frames-and-blink-skip` 与任务 163。
2. 修改 `document_canvas.hpp`、`document_canvas.cpp`、`glyph_frames.cpp`、`scene_graph.cpp`。
3. 运行原生构建与 `ShellDocumentCanvas` 等相关 CTest/GoogleTest/QtTest 用例验证（含构建与 clang-format 检查）。
4. 执行独立只读评审，修复问题后提交并创建 PR（关联关闭 `#274`）。
5. 等待 CI 通过并合并 PR，同步 `main` 并清理分支。

## 预计改动

- `native/canvas/document_canvas.hpp`
- `native/canvas/document_canvas.cpp`
- `native/canvas/document_canvas/glyph_frames.cpp`
- `native/canvas/document_canvas/scene_graph.cpp`
- `ai-docs/task/163-canvas-reuse-parsed-frames-and-blink-skip.md`
- `ai-docs/task-index.md`

## 验收标准

- [x] `setGlyphFrames` 校验并缓存 `std::shared_ptr<const glyph_frame_wire::GlyphFrame>`，`scene_graph.cpp` 复用该结果且不再二次调用 `glyph_frame_wire::parse`。
- [x] 无效批次（非法字段、空页尺寸、重复页索引）仍原子拒绝，不破坏已有 `m_glyph_frames` 与 `m_parsed_glyph_frames`。
- [x] 页面背景仅在 `m_page_background_revision` 或 `m_glyph_geometry_revision` 变化时重新投影；光标闪烁时不遍历背景。
- [x] `GlyphGroupNode::retryable_pages` 在暖态无缺失纹理时 O(1) 返回 `false`；有缺失纹理时仅重试受影响页，成功后停止。
- [x] 原生构建、相关测试、独立评审与 CI 全部通过。

## 验证计划与结果

| 日期 | 环境 / 命令 | 预期 | 实际结果 |
| --- | --- | --- | --- |
| 2026-12-23 | `cmake --build target/native/debug -j 8` | 原生构建无新增警告 | 通过 |
| 2026-12-23 | `clang-format --dry-run --Werror`（4 个改动文件） | 格式合规 | 通过 |
| 2026-12-23 | `ctest --test-dir target/native/debug -R "^(Qml\.DocumentCanvas\|Qml\.DocumentInteraction\|Qml\.ShellLoad)$"` | 画布与交互用例通过 | 通过（3/3 passed: `Qml.ShellLoad` 4.25s, `Qml.DocumentCanvas` 1.35s, `Qml.DocumentInteraction` 5.63s） |
| 2026-12-23 | `ctest --test-dir target/native/debug -R "^App\.HeadlessWindowLoads$"`（沙箱外运行 macOS app bundle） | 无头窗口加载通过 | 通过（0.26s） |

## 风险与回退

- 改动集中在 `native/canvas/`，无跨语言线协议变更；`std::shared_ptr<const GlyphFrame>` 由 Qt 隐式共享容器和只读引用组成，可安全跨安装/场景图同步使用。如需回退可直接 `git revert` 单个 squash commit。

## 决策与工作记录

- 2026-12-23：核实 `m_page_color`/`m_page_border_color` 仅在 `document_canvas.cpp` 写入，`m_first_visible_page`/`m_page_end_visible` 仅在 `glyph_frames.cpp` 写入，`m_page_sizes_pt` 及缩放/间距变更均经过 `updateGeometry()` 并递增 `m_glyph_geometry_revision`。
- 2026-12-23：独立只读评审（`Canvas Optimization Independent Reviewer`，模型 `flash`）：批准，无阻塞/功能性缺陷；已按低优先级建议移除 `scene_graph.cpp` 未使用的 `#include <optional>` 并同步 `task/162` 状态为 `done`。

## 完成摘要

已完成（PR `#297` 已通过全部 CI 并以 squash 合并至 `main`，commit `3ce118da`，关闭 `#274`）。
