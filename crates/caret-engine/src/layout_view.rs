//! 将 Rust 内部布局结果投影为供 FFI 与界面消费的稳定只读数据。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use crate::{
    Affinity, DocumentLayoutSnapshot, PageCaretGeometry, PageEnvironmentRange, PageHit,
    PageLayoutSnapshot, StoryId,
};
use caret_layout::VisualAffinity;
use serde::Serialize;

/// 页面、段落和修订代际组成的界面布局快照。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentLayoutView {
    pub session_id: Option<String>,
    pub document_generation: String,
    pub font_generation: String,
    pub math_font_diagnostic: Option<MathFontDiagnosticView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub text_diagnostics: Vec<TextLayoutDiagnosticView>,
    pub margins_pt: PageMarginsView,
    pub pages: Vec<PageLayoutView>,
    pub paragraphs: Vec<ParagraphLayoutView>,
    pub environment_ranges: Vec<EnvironmentRangeView>,
}

/// 单段编辑使用的增量投影；分页结果完整，段落内容只携带发生变化的段。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentLayoutDeltaView {
    pub partial: bool,
    pub session_id: Option<String>,
    pub base_document_generation: String,
    pub document_generation: String,
    pub font_generation: String,
    pub math_font_diagnostic: Option<MathFontDiagnosticView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub text_diagnostics: Vec<TextLayoutDiagnosticView>,
    pub margins_pt: PageMarginsView,
    pub page_start_index: usize,
    pub pages: Vec<PageLayoutView>,
    pub paragraphs: Vec<ParagraphLayoutView>,
    pub environment_ranges: Vec<EnvironmentRangeView>,
}

/// 文档请求数学字体不可用时供界面展示的稳定诊断。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MathFontDiagnosticView {
    pub code: String,
    pub requested_family: String,
}

/// 正文或公式的文本塑形诊断，附带其宿主节点身份。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextLayoutDiagnosticView {
    pub node_id: String,
    pub node_kind: String,
    /// 稳定诊断键，供界面本地化。
    pub code: String,
    /// 公式排版器提供的上下文。
    pub detail: String,
}

/// 页面边距，单位为 pt。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageMarginsView {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// 页面尺寸、段落行片段和显示公式片段。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageLayoutView {
    pub width_pt: f64,
    pub height_pt: f64,
    pub fragments: Vec<PageFragmentView>,
    /// 显示公式片段；偏移相对版心，边距由快照的 `margins_pt` 单独提供。
    pub math_fragments: Vec<MathFragmentView>,
}

/// 页面引用的段落与半开行范围。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageFragmentView {
    pub paragraph_id: String,
    pub first_line: usize,
    pub line_end: usize,
    pub y_offset_pt: f64,
}

/// 页面引用的显示公式 MathBox 及相对版心原点的放置矩形。
///
/// `x_offset_pt` 和 `y_offset_pt` 均为版心局部坐标；转换为页面坐标时，分别加左边距和上边距。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MathFragmentView {
    /// 显示公式的稳定文档节点 ID。
    pub math_id: String,
    /// 相对页面版心左侧的水平偏移，单位为 pt。
    pub x_offset_pt: f64,
    /// 相对页面版心顶部的垂直偏移，单位为 pt。
    pub y_offset_pt: f64,
    /// MathBox 宽度，单位为 pt。
    pub width_pt: f64,
    /// MathBox 高度，单位为 pt。
    pub height_pt: f64,
}

/// 块环境在指定页面上的范围，坐标与页面段落几何同源，单位为 pt。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentRangeView {
    pub environment_id: String,
    pub page_index: usize,
    pub x0_pt: f64,
    pub y0_pt: f64,
    pub x1_pt: f64,
    pub y1_pt: f64,
}

/// 段落原文及其 Parley/Caret 共用的行框数据。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParagraphLayoutView {
    pub paragraph_id: String,
    pub text: String,
    pub lines: Vec<LayoutLineView>,
}

/// 一行引用的 UTF-8 源范围及页面排版所需度量。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutLineView {
    pub source_start: usize,
    pub source_end: usize,
    pub consumed_start: usize,
    pub consumed_end: usize,
    pub top_pt: f64,
    pub baseline_pt: f64,
    pub height_pt: f64,
    pub advance_pt: f64,
    pub overflows_width: bool,
}

/// 与具体屏幕坐标分离的稳定 UTF-8 文档位置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentPositionView {
    pub story: StoryView,
    pub paragraph_id: String,
    pub offset_utf8: String,
    pub affinity: String,
}

/// 正文或环境标题所在的文档故事。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StoryView {
    Body,
    EnvironmentTitle {
        #[serde(rename = "environmentId")]
        environment_id: String,
    },
    TableCell {
        #[serde(rename = "tableId")]
        table_id: String,
        #[serde(rename = "rowId")]
        row_id: String,
        #[serde(rename = "cellId")]
        cell_id: String,
    },
}

/// 文字命中位置，同时保留逻辑亲和性、视觉亲和性和输入代际。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageHitView {
    pub session_id: Option<String>,
    pub document_generation: String,
    pub position: DocumentPositionView,
    pub visual_affinity: String,
    pub caret: PageCaretView,
}

/// 页面局部坐标中的插入点；宽度由界面主题决定。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageCaretView {
    pub page_index: usize,
    pub x_pt: f64,
    pub y0_pt: f64,
    pub y1_pt: f64,
}

impl From<&DocumentLayoutSnapshot> for DocumentLayoutView {
    fn from(snapshot: &DocumentLayoutSnapshot) -> Self {
        Self::build(snapshot, true)
    }
}

impl DocumentLayoutView {
    /// 只投影布局头部，供已经在后台编码页面和段落的调用方。
    pub fn metadata(snapshot: &DocumentLayoutSnapshot) -> Self {
        Self::build(snapshot, false)
    }

    fn build(snapshot: &DocumentLayoutSnapshot, include_pages: bool) -> Self {
        Self {
            session_id: snapshot.session_id.as_ref().map(ToString::to_string),
            document_generation: snapshot.document_generation.to_string(),
            font_generation: snapshot.font_generation.to_string(),
            math_font_diagnostic: math_font_diagnostic_view(snapshot),
            text_diagnostics: text_layout_diagnostics_view(snapshot),
            margins_pt: margins_view(snapshot),
            pages: if include_pages {
                page_views(snapshot, 0)
            } else {
                Vec::new()
            },
            paragraphs: if include_pages {
                snapshot
                    .paragraphs
                    .iter()
                    .map(ParagraphLayoutView::from)
                    .collect()
            } else {
                Vec::new()
            },
            environment_ranges: environment_ranges(snapshot, 0),
        }
    }
}

impl DocumentLayoutDeltaView {
    /// 为一个已重排段落生成增量视图，并仅投影首个受影响页及其后的分页。
    pub fn for_paragraph(
        snapshot: &DocumentLayoutSnapshot,
        paragraph_id: &caret_doc::NodeId,
        page_start_index: usize,
        base_document_generation: u64,
    ) -> Option<Self> {
        let paragraph = snapshot.paragraph_by_id(paragraph_id)?;
        if page_start_index >= snapshot.pages.len() {
            return None;
        }
        Some(Self {
            partial: true,
            session_id: snapshot.session_id.as_ref().map(ToString::to_string),
            base_document_generation: base_document_generation.to_string(),
            document_generation: snapshot.document_generation.to_string(),
            font_generation: snapshot.font_generation.to_string(),
            math_font_diagnostic: math_font_diagnostic_view(snapshot),
            text_diagnostics: text_layout_diagnostics_view(snapshot),
            margins_pt: margins_view(snapshot),
            page_start_index,
            pages: page_views(snapshot, page_start_index),
            paragraphs: vec![ParagraphLayoutView::from(paragraph)],
            environment_ranges: environment_ranges(snapshot, page_start_index),
        })
    }

    /// 找出段落重排后需要替换的最早页。打开前缀需要重新发布完整投影，
    /// 因为新增的页面可能引用此前未传输的段落。
    pub fn first_affected_page_index(
        previous: &DocumentLayoutSnapshot,
        current: &DocumentLayoutSnapshot,
        paragraph_id: &caret_doc::NodeId,
    ) -> Option<usize> {
        if previous.is_open_prefix() || current.is_open_prefix() {
            return None;
        }
        let paragraph_page = current.pages.iter().position(|page| {
            page.layout
                .fragments
                .iter()
                .any(|fragment| &fragment.paragraph_id == paragraph_id)
        })?;
        Some(page_delta_start_index(
            &previous.pages,
            &current.pages,
            paragraph_page,
        ))
    }
}

fn math_font_diagnostic_view(snapshot: &DocumentLayoutSnapshot) -> Option<MathFontDiagnosticView> {
    snapshot
        .math_font_diagnostic
        .as_ref()
        .map(|diagnostic| MathFontDiagnosticView {
            code: diagnostic.code.to_owned(),
            requested_family: diagnostic.requested_family.clone(),
        })
}

fn text_layout_diagnostics_view(
    snapshot: &DocumentLayoutSnapshot,
) -> Vec<TextLayoutDiagnosticView> {
    snapshot
        .text_diagnostics
        .iter()
        .map(|diagnostic| TextLayoutDiagnosticView {
            node_id: diagnostic.node_id.to_string(),
            node_kind: diagnostic.node_kind.to_owned(),
            code: diagnostic.code.to_owned(),
            detail: diagnostic.detail.clone(),
        })
        .collect()
}

fn page_delta_start_index(
    previous_pages: &[PageLayoutSnapshot],
    current_pages: &[PageLayoutSnapshot],
    paragraph_page: usize,
) -> usize {
    let shared_page_count = previous_pages.len().min(current_pages.len());
    let first_page_difference = previous_pages
        .iter()
        .zip(current_pages)
        .position(|(old_page, new_page)| old_page != new_page)
        .or_else(|| (previous_pages.len() != current_pages.len()).then_some(shared_page_count));
    first_page_difference.map_or(paragraph_page, |index| index.min(paragraph_page))
}

fn margins_view(snapshot: &DocumentLayoutSnapshot) -> PageMarginsView {
    let first_page = snapshot.pages.first();
    first_page.map_or(
        PageMarginsView {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        |page| PageMarginsView {
            top: page.margin_top_pt,
            right: page.margin_right_pt,
            bottom: page.margin_bottom_pt,
            left: page.margin_left_pt,
        },
    )
}

fn page_views(snapshot: &DocumentLayoutSnapshot, page_start_index: usize) -> Vec<PageLayoutView> {
    snapshot
        .pages
        .iter()
        .skip(page_start_index)
        .map(PageLayoutView::from)
        .collect()
}

impl From<&PageLayoutSnapshot> for PageLayoutView {
    fn from(page: &PageLayoutSnapshot) -> Self {
        Self {
            width_pt: page.width_pt,
            height_pt: page.height_pt,
            fragments: page
                .layout
                .fragments
                .iter()
                .map(|fragment| PageFragmentView {
                    paragraph_id: fragment.paragraph_id.to_string(),
                    first_line: fragment.line_range.start,
                    line_end: fragment.line_range.end,
                    y_offset_pt: f64::from(fragment.y_offset_pt),
                })
                .collect(),
            math_fragments: page
                .layout
                .math_fragments
                .iter()
                .map(|fragment| MathFragmentView {
                    math_id: fragment.math_id.to_string(),
                    x_offset_pt: f64::from(fragment.x_offset_pt),
                    y_offset_pt: f64::from(fragment.y_offset_pt),
                    width_pt: f64::from(fragment.width_pt),
                    height_pt: f64::from(fragment.height_pt),
                })
                .collect(),
        }
    }
}

impl From<&crate::LaidOutParagraph> for ParagraphLayoutView {
    fn from(paragraph: &crate::LaidOutParagraph) -> Self {
        Self {
            paragraph_id: paragraph.id.to_string(),
            text: paragraph.text.to_string(),
            lines: paragraph
                .layout
                .paragraph
                .lines
                .iter()
                .zip(&paragraph.layout.line_box_tops_pt)
                .map(|(line, &top_pt)| LayoutLineView {
                    source_start: line.source_bytes.start,
                    source_end: line.source_bytes.end,
                    consumed_start: line.consumed_bytes.start,
                    consumed_end: line.consumed_bytes.end,
                    top_pt: f64::from(top_pt),
                    baseline_pt: f64::from(top_pt + line.metrics.baseline_pt),
                    height_pt: f64::from(line.metrics.height_pt),
                    advance_pt: f64::from(line.advance_pt),
                    overflows_width: line.overflows_width,
                })
                .collect(),
        }
    }
}

fn environment_ranges(
    snapshot: &DocumentLayoutSnapshot,
    page_start_index: usize,
) -> Vec<EnvironmentRangeView> {
    snapshot
        .environment_ranges
        .iter()
        .filter(|range| range.page_index >= page_start_index)
        .map(environment_range_view)
        .collect()
}

fn environment_range_view(range: &PageEnvironmentRange) -> EnvironmentRangeView {
    EnvironmentRangeView {
        environment_id: range.environment_id.to_string(),
        page_index: range.page_index,
        x0_pt: range.x0_pt,
        y0_pt: range.y0_pt,
        x1_pt: range.x1_pt,
        y1_pt: range.y1_pt,
    }
}

impl DocumentLayoutSnapshot {
    /// 将页面点坐标命中结果投影为可通过 FFI 传输的稳定文档位置。
    pub fn hit_test_view(&self, page_index: usize, x_pt: f64, y_pt: f64) -> Option<PageHitView> {
        let hit = self.hit_test(page_index, x_pt, y_pt)?;
        Some(self.view_for_hit(&hit))
    }

    /// 将已有的 Rust 页面命中转换为界面 DTO。
    pub fn view_for_hit(&self, hit: &PageHit) -> PageHitView {
        PageHitView {
            session_id: self.session_id.as_ref().map(ToString::to_string),
            document_generation: self.document_generation.to_string(),
            position: DocumentPositionView::from(hit),
            visual_affinity: visual_affinity_name(hit.visual_affinity).to_owned(),
            caret: PageCaretView::from(hit.caret),
        }
    }
}

impl From<PageCaretGeometry> for PageCaretView {
    fn from(caret: PageCaretGeometry) -> Self {
        Self {
            page_index: caret.page_index,
            x_pt: caret.x_pt,
            y0_pt: caret.y0_pt,
            y1_pt: caret.y1_pt,
        }
    }
}

impl From<&PageHit> for DocumentPositionView {
    fn from(hit: &PageHit) -> Self {
        let story = match &hit.position.story {
            StoryId::Body => StoryView::Body,
            StoryId::EnvironmentTitle(environment_id) => StoryView::EnvironmentTitle {
                environment_id: environment_id.to_string(),
            },
            StoryId::TableCell {
                table_id,
                row_id,
                cell_id,
            } => StoryView::TableCell {
                table_id: table_id.to_string(),
                row_id: row_id.to_string(),
                cell_id: cell_id.to_string(),
            },
        };
        Self {
            story,
            paragraph_id: hit.position.paragraph_id.to_string(),
            offset_utf8: hit.position.offset.to_string(),
            affinity: match hit.position.affinity {
                Affinity::Upstream => "upstream",
                Affinity::Downstream => "downstream",
            }
            .to_owned(),
        }
    }
}

fn visual_affinity_name(affinity: VisualAffinity) -> &'static str {
    match affinity {
        VisualAffinity::Upstream => "upstream",
        VisualAffinity::Downstream => "downstream",
    }
}

#[cfg(test)]
mod tests;
