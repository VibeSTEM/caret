# Qt 画布重绘与场景图基准

更新日期：2026-12-18。汇总 Qt CPU（software）与 GPU（RHI 无头窗口）画布基准、图层更新粒度与重绘热点优化记录。

## 基准入口

- Qt CPU 软件画布基准：[software_canvas_benchmark.cpp](../../../tests/performance/qt/cpu/software_canvas_benchmark.cpp)
- Qt GPU 无头画布基准：[headless_canvas_benchmark.cpp](../../../tests/performance/qt/gpu/headless_canvas_benchmark.cpp)
- 共享画布夹具：[canvas_fixture.hpp](../../../tests/performance/qt/canvas_fixture.hpp)

## 图层重绘粒度与优化记录

- `DocumentCanvas::updatePaintNode`（[scene_graph.cpp](../../../native/canvas/document_canvas/scene_graph.cpp#L708-L865)）：
  - **光标闪烁**：仅更新 `caret_node` 几何与颜色；
  - **选区 / 环境高亮 / 字形帧**：各自独立维护 `revision`（`m_selection_revision`、`m_highlight_revision`、`m_glyph_frame_revision`），未变更图层零重建；
  - **2026-12-18 修复（Task 158）**：为 `table_guideline_group` 新增 `m_table_guideline_revision` 与 `m_glyph_geometry_revision` 双版本守卫，消除光标闪烁或无关图层更新时每帧无条件 `delete` 并重建表格辅助线节点的开销。
