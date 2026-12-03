//! 将段落行按页面高度切分为稳定节点 ID 与行范围引用。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use std::ops::Range;

use caret_doc::NodeId;

use crate::{ParagraphLayout, ResolvedParagraphStyle, TableGridLayout};

/// 参与分页的段落及其段间距策略。
#[derive(Debug, Clone, Copy)]
pub struct ParagraphPaginationInput<'a> {
    pub paragraph_id: &'a NodeId,
    pub layout: &'a ParagraphLayout,
    pub space_before_pt: f32,
    pub space_after_pt: f32,
    pub widow_orphan_control: bool,
    pub keep_with_next: bool,
    pub keep_lines_together: bool,
    pub page_break_before: bool,
}

impl<'a> ParagraphPaginationInput<'a> {
    /// 从 `.cdoc` 的全局样式与段落覆盖解析结果构建分页输入。
    pub fn with_style(
        paragraph_id: &'a NodeId,
        layout: &'a ParagraphLayout,
        style: ResolvedParagraphStyle,
    ) -> Self {
        Self {
            paragraph_id,
            layout,
            space_before_pt: style.space_before_pt,
            space_after_pt: style.space_after_pt,
            widow_orphan_control: style.widow_orphan_control,
            keep_with_next: style.keep_with_next,
            keep_lines_together: style.keep_lines_together,
            page_break_before: style.page_break_before,
        }
    }
}

/// 按文档顺序送入分页器的段落、表格或显式分页符。
pub enum PaginationItem<'a> {
    Paragraph(ParagraphPaginationInput<'a>),
    MathBlock(MathBlockPaginationInput<'a>),
    /// 表格按行原子放置；行高与单元格几何来自已测量的表格网格。
    Table(TablePaginationInput<'a>),
    ExplicitPageBreak,
}

/// 一个按行分页的表格输入。
pub struct TablePaginationInput<'a> {
    /// 文档中表格的稳定节点 ID。
    pub table_id: &'a NodeId,
    /// 表格原点相对页面内容区左边的水平偏移，单位为 pt。
    pub x_offset_pt: f32,
    /// 已测量的表格网格几何；坐标相对表格原点，单位为 pt。
    pub layout: &'a TableGridLayout,
    /// 表格前的段落间距；与正文段落使用相同的相邻间距合并策略。
    pub space_before_pt: f32,
    /// 表格后的段落间距。
    pub space_after_pt: f32,
}

impl std::fmt::Debug for PaginationItem<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Paragraph(paragraph) => formatter
                .debug_tuple("Paragraph")
                .field(paragraph.paragraph_id)
                .finish(),
            Self::MathBlock(math) => formatter
                .debug_tuple("MathBlock")
                .field(math.math_id)
                .finish(),
            Self::Table(table) => formatter
                .debug_tuple("Table")
                .field(table.table_id)
                .finish(),
            Self::ExplicitPageBreak => formatter.write_str("ExplicitPageBreak"),
        }
    }
}

/// 一个不拆分的显示公式分页输入。
#[derive(Debug, Clone, Copy)]
pub struct MathBlockPaginationInput<'a> {
    /// 文档中显示公式的稳定节点 ID。
    pub math_id: &'a NodeId,
    /// 相对页面版心左上角的水平偏移，单位为 pt。
    pub x_offset_pt: f32,
    /// 公式盒宽度，单位为 pt；必须有限且非负。
    pub width_pt: f32,
    /// 公式盒高度，单位为 pt；必须有限且非负。
    pub height_pt: f32,
    /// MathBox 基线相对宿主行框顶部的偏移，单位为 pt。
    pub baseline_pt: f32,
    /// 正文行框基线相对宿主行框顶部的偏移，用于 Math caret 对齐。
    pub caret_baseline_pt: f32,
    /// 正文基础行距下的 caret 高度，单位为 pt。
    pub caret_height_pt: f32,
    /// 是否按 Exactly 行距裁切公式墨迹。
    pub clip_ink_to_line_height: bool,
    /// 显示公式块前的段落间距；与正文段落使用相同的相邻间距合并策略。
    pub space_before_pt: f32,
    /// 显示公式块后的段落间距；与正文段落使用相同的相邻间距合并策略。
    pub space_after_pt: f32,
}

/// 一段连续行在页面上的引用；正文仍留在文档模型中。
#[derive(Debug, Clone, PartialEq)]
pub struct ParagraphFragment {
    pub paragraph_id: NodeId,
    pub line_range: Range<usize>,
    /// 相对页面内容区左边的水平偏移，单位为 pt；正文段落为零。
    pub x_offset_pt: f32,
    /// 相对页面内容区顶部的垂直偏移，单位为 pt。
    pub y_offset_pt: f32,
    /// 单元格内容等需要按矩形裁剪时的页面内容区局部裁剪框。
    pub clip: Option<FragmentClip>,
    /// 片段所属宿主；正文片段为 `Body`。
    pub host: FragmentHost,
}

/// 片段所属的排版宿主，供布局区分正文与单元格的局部几何。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FragmentHost {
    Body,
    TableCell {
        table_id: NodeId,
        row_index: usize,
        cell_index: usize,
    },
}

/// 页面内容区局部的矩形裁剪框，单位为 pt。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FragmentClip {
    pub x0_pt: f32,
    pub y0_pt: f32,
    pub x1_pt: f32,
    pub y1_pt: f32,
}

impl FragmentClip {
    /// 校验矩形有限且非空。
    pub fn is_valid(&self) -> bool {
        self.x0_pt.is_finite()
            && self.y0_pt.is_finite()
            && self.x1_pt.is_finite()
            && self.y1_pt.is_finite()
            && self.x0_pt < self.x1_pt
            && self.y0_pt < self.y1_pt
    }
}

/// 一个页面中的显示公式片段；公式以自身 MathBox 坐标绘制。
#[derive(Debug, Clone, PartialEq)]
pub struct MathBlockFragment {
    /// 文档中显示公式的稳定节点 ID。
    pub math_id: NodeId,
    /// 相对页面版心左上角的水平偏移，单位为 pt。
    pub x_offset_pt: f32,
    /// 相对页面版心顶部的垂直偏移，单位为 pt。
    pub y_offset_pt: f32,
    /// 公式盒宽度，单位为 pt。
    pub width_pt: f32,
    /// 公式盒高度，单位为 pt。
    pub height_pt: f32,
    /// MathBox 基线相对宿主行框顶部的偏移，单位为 pt。
    pub baseline_pt: f32,
    /// 正文基础行距下的 caret 度量。
    pub caret_baseline_pt: f32,
    pub caret_height_pt: f32,
    pub clip_ink_to_line_height: bool,
    /// 单元格内容等需要按矩形裁剪时的页面内容区局部裁剪框。
    pub clip: Option<FragmentClip>,
}

/// 表格在页面上的一个片段；行原子分页后同页连续行合并为一个片段。
#[derive(Debug, Clone, PartialEq)]
pub struct TableFragment {
    pub table_id: NodeId,
    /// 本片段在表格内的行范围，`end` 为开区间。
    pub row_range: Range<usize>,
    /// 表格原点相对页面内容区左边的水平偏移，单位为 pt。
    pub x_offset_pt: f32,
    /// 表格原点相对页面内容区顶部的偏移，单位为 pt；续页时可为负。
    pub y_offset_pt: f32,
}

/// 一个页面上的段落行片段及其推进高度。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PageLayout {
    pub fragments: Vec<ParagraphFragment>,
    /// 本页显示公式片段；位置相对版心，公式不跨页拆分。
    pub math_fragments: Vec<MathBlockFragment>,
    /// 本页表格片段；位置相对版心，按行原子分页。
    pub table_fragments: Vec<TableFragment>,
    pub used_height_pt: f32,
}

/// 分页输入无效时拒绝产生部分结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaginationError {
    InvalidPageHeight,
    InvalidParagraphSpacing,
    InvalidLineHeight,
    InvalidMathBlock,
    InvalidTable,
}

impl std::fmt::Display for PaginationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::InvalidPageHeight => "layout.invalid_page_height",
            Self::InvalidParagraphSpacing => "layout.invalid_paragraph_spacing",
            Self::InvalidLineHeight => "layout.invalid_line_height",
            Self::InvalidMathBlock => "layout.invalid_math_block",
            Self::InvalidTable => "layout.invalid_table",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for PaginationError {}

/// 以行推进高度分页；跨页段落只产生节点 ID 与行范围，不复制正文。
///
/// 相邻段落间距取前段段后与后段段前的较大值。新页首段忽略段前距；高于整页的行
/// 只放置一次，允许越过版心，不制造连续空页。
pub fn paginate_paragraphs(
    items: &[PaginationItem<'_>],
    page_height_pt: f32,
) -> Result<Vec<PageLayout>, PaginationError> {
    paginate_paragraphs_until(items, page_height_pt, |_| false)
}

/// 分页时允许调用方在已完成的页处停止。最后一页始终返回。
pub fn paginate_paragraphs_until(
    items: &[PaginationItem<'_>],
    page_height_pt: f32,
    mut stop_after_page: impl FnMut(&PageLayout) -> bool,
) -> Result<Vec<PageLayout>, PaginationError> {
    if !page_height_pt.is_finite() || page_height_pt <= 0.0 {
        return Err(PaginationError::InvalidPageHeight);
    }

    let mut pages: Vec<PageLayout> = Vec::new();
    let mut current = PageLayout::default();
    let mut previous_space_after_pt = 0.0_f32;
    let keep_group_heights = build_keep_group_heights(items);

    let mut finish_page = |page: PageLayout| {
        let should_stop = stop_after_page(&page);
        pages.push(page);
        should_stop
    };

    for (item_index, item) in items.iter().enumerate() {
        let paragraph = match item {
            PaginationItem::ExplicitPageBreak => {
                if finish_page(std::mem::take(&mut current)) {
                    return Ok(pages);
                }
                previous_space_after_pt = 0.0;
                continue;
            }
            PaginationItem::MathBlock(math) => {
                if !math.x_offset_pt.is_finite()
                    || !math.width_pt.is_finite()
                    || !math.height_pt.is_finite()
                    || !math.baseline_pt.is_finite()
                    || !math.caret_baseline_pt.is_finite()
                    || !math.caret_height_pt.is_finite()
                    || !math.space_before_pt.is_finite()
                    || !math.space_after_pt.is_finite()
                    || math.width_pt < 0.0
                    || math.height_pt < 0.0
                    || math.caret_height_pt <= 0.0
                    || math.space_before_pt < 0.0
                    || math.space_after_pt < 0.0
                {
                    return Err(PaginationError::InvalidMathBlock);
                }
                // 不让换页分支掩盖版面累计值与新公式相加时的浮点溢出。
                if !(current.used_height_pt + math.height_pt).is_finite() {
                    return Err(PaginationError::InvalidMathBlock);
                }
                let pending_space_pt = if page_has_content(&current) {
                    previous_space_after_pt.max(math.space_before_pt)
                } else {
                    0.0
                };
                if page_has_content(&current)
                    && current.used_height_pt + pending_space_pt + math.height_pt > page_height_pt
                    && finish_page(std::mem::take(&mut current))
                {
                    return Ok(pages);
                }
                let page = &mut current;
                let pending_space_pt = if page_has_content(page) {
                    pending_space_pt
                } else {
                    0.0
                };
                let y_offset_pt = page.used_height_pt + pending_space_pt;
                page.math_fragments.push(MathBlockFragment {
                    math_id: math.math_id.clone(),
                    x_offset_pt: math.x_offset_pt,
                    y_offset_pt,
                    width_pt: math.width_pt,
                    height_pt: math.height_pt,
                    baseline_pt: math.baseline_pt,
                    caret_baseline_pt: math.caret_baseline_pt,
                    caret_height_pt: math.caret_height_pt,
                    clip_ink_to_line_height: math.clip_ink_to_line_height,
                    clip: None,
                });
                page.used_height_pt = y_offset_pt + math.height_pt;
                previous_space_after_pt = math.space_after_pt;
                continue;
            }
            PaginationItem::Table(table) => {
                if !table.space_before_pt.is_finite()
                    || !table.space_after_pt.is_finite()
                    || table.space_before_pt < 0.0
                    || table.space_after_pt < 0.0
                    || !table.layout.width_pt.is_finite()
                    || !table.layout.height_pt.is_finite()
                {
                    return Err(PaginationError::InvalidTable);
                }
                if !(current.used_height_pt + table.layout.height_pt as f32).is_finite() {
                    return Err(PaginationError::InvalidTable);
                }
                let mut first_row = true;
                for row_index in 0..table.layout.rows.len() {
                    let [row_top, row_bottom] = table
                        .layout
                        .row_rule_bounds_pt(row_index..row_index + 1)
                        .ok_or(PaginationError::InvalidTable)?;
                    let row_height = (row_bottom - row_top) as f32;
                    if !row_height.is_finite() || row_height < 0.0 || !(row_top as f32).is_finite()
                    {
                        return Err(PaginationError::InvalidTable);
                    }
                    let pending_space_pt = if first_row && page_has_content(&current) {
                        previous_space_after_pt.max(table.space_before_pt)
                    } else {
                        0.0
                    };
                    if page_has_content(&current)
                        && current.used_height_pt + pending_space_pt + row_height > page_height_pt
                        && finish_page(std::mem::take(&mut current))
                    {
                        return Ok(pages);
                    }
                    let page = &mut current;
                    let pending_space_pt = if page_has_content(page) {
                        pending_space_pt
                    } else {
                        0.0
                    };
                    let y_offset_pt = page.used_height_pt + pending_space_pt - row_top as f32;
                    match page.table_fragments.last_mut() {
                        Some(fragment)
                            if fragment.table_id == *table.table_id
                                && fragment.row_range.end == row_index =>
                        {
                            fragment.row_range.end = row_index + 1;
                        }
                        _ => page.table_fragments.push(TableFragment {
                            table_id: table.table_id.clone(),
                            row_range: row_index..row_index + 1,
                            x_offset_pt: table.x_offset_pt,
                            y_offset_pt,
                        }),
                    }
                    page.used_height_pt = page.used_height_pt + pending_space_pt + row_height;
                    first_row = false;
                }
                if !table.layout.rows.is_empty() {
                    previous_space_after_pt = table.space_after_pt;
                }
                continue;
            }
            PaginationItem::Paragraph(paragraph) => paragraph,
        };
        if !paragraph.space_before_pt.is_finite()
            || !paragraph.space_after_pt.is_finite()
            || paragraph.space_before_pt < 0.0
            || paragraph.space_after_pt < 0.0
        {
            return Err(PaginationError::InvalidParagraphSpacing);
        }
        if paragraph.layout.lines.is_empty() {
            return Err(PaginationError::InvalidLineHeight);
        }
        if paragraph
            .layout
            .lines
            .iter()
            .any(|line| !line.metrics.height_pt.is_finite() || line.metrics.height_pt <= 0.0)
        {
            return Err(PaginationError::InvalidLineHeight);
        }

        if paragraph.page_break_before && page_has_content(&current) {
            if finish_page(std::mem::take(&mut current)) {
                return Ok(pages);
            }
            previous_space_after_pt = 0.0;
        }

        let mut line_index = 0;
        let mut pending_space_pt = if page_has_content(&current) {
            previous_space_after_pt.max(paragraph.space_before_pt)
        } else {
            0.0
        };

        if is_keep_group_leader(items, item_index, paragraph)
            && let Some(Some(group_height)) = keep_group_heights.get(item_index)
            && page_has_content(&current)
            && current.used_height_pt + pending_space_pt + group_height > page_height_pt
        {
            if finish_page(std::mem::take(&mut current)) {
                return Ok(pages);
            }
            pending_space_pt = 0.0;
        }

        if paragraph.keep_lines_together {
            let paragraph_height = paragraph
                .layout
                .lines
                .iter()
                .map(|line| line.metrics.height_pt)
                .sum::<f32>();
            if paragraph_height <= page_height_pt
                && page_has_content(&current)
                && current.used_height_pt + pending_space_pt + paragraph_height > page_height_pt
            {
                if finish_page(std::mem::take(&mut current)) {
                    return Ok(pages);
                }
                pending_space_pt = 0.0;
            }
        }

        while line_index < paragraph.layout.lines.len() {
            let Some(remaining_lines) = paragraph.layout.lines.get(line_index..) else {
                return Err(PaginationError::InvalidLineHeight);
            };
            let page = &current;
            let mut fitting_lines = 0usize;
            let mut fitting_height_pt = pending_space_pt;
            for line in remaining_lines {
                if page.used_height_pt + fitting_height_pt + line.metrics.height_pt > page_height_pt
                {
                    if fitting_lines == 0 && !page_has_content(page) {
                        fitting_lines = 1;
                    }
                    break;
                }
                fitting_height_pt += line.metrics.height_pt;
                fitting_lines += 1;
            }
            if fitting_lines == 0 {
                if finish_page(std::mem::take(&mut current)) {
                    return Ok(pages);
                }
                pending_space_pt = 0.0;
                continue;
            }

            let remaining_count = remaining_lines.len();
            let page_has_paragraph = page
                .fragments
                .last()
                .is_some_and(|fragment| fragment.paragraph_id == *paragraph.paragraph_id);
            let mut lines_to_place = fitting_lines;
            if paragraph.widow_orphan_control && fitting_lines < remaining_count {
                if fitting_lines == 1 && !page_has_paragraph && page_has_content(page) {
                    if finish_page(std::mem::take(&mut current)) {
                        return Ok(pages);
                    }
                    pending_space_pt = 0.0;
                    continue;
                }
                if remaining_count - fitting_lines == 1 {
                    let previous_fragment_lines = page
                        .fragments
                        .last()
                        .filter(|fragment| fragment.paragraph_id == *paragraph.paragraph_id)
                        .map_or(0, |fragment| fragment.line_range.len());
                    let candidate = fitting_lines.saturating_sub(1);
                    if candidate > 0 && previous_fragment_lines + candidate >= 2 {
                        lines_to_place = candidate;
                    } else if page_has_content(page)
                        && (!page_has_paragraph || previous_fragment_lines >= 2)
                    {
                        if finish_page(std::mem::take(&mut current)) {
                            return Ok(pages);
                        }
                        pending_space_pt = 0.0;
                        continue;
                    } else {
                        // 无法同时满足两端各两行时，放宽该约束并按页面容量分页。
                        lines_to_place = fitting_lines;
                    }
                }
            }

            for _ in 0..lines_to_place {
                let Some(line) = paragraph.layout.lines.get(line_index) else {
                    return Err(PaginationError::InvalidLineHeight);
                };
                let line_height_pt = line.metrics.height_pt;
                let page = &mut current;
                let y_offset_pt = page.used_height_pt + pending_space_pt;
                if let Some(last) = page.fragments.last_mut()
                    && last.paragraph_id == *paragraph.paragraph_id
                    && last.line_range.end == line_index
                {
                    last.line_range.end += 1;
                } else {
                    page.fragments.push(ParagraphFragment {
                        paragraph_id: paragraph.paragraph_id.clone(),
                        line_range: line_index..line_index + 1,
                        x_offset_pt: 0.0,
                        y_offset_pt,
                        clip: None,
                        host: FragmentHost::Body,
                    });
                }
                page.used_height_pt = y_offset_pt + line_height_pt;
                line_index += 1;
                pending_space_pt = 0.0;
            }
        }

        previous_space_after_pt = paragraph.space_after_pt;
    }

    pages.push(current);
    Ok(pages)
}

fn is_keep_group_leader(
    items: &[PaginationItem<'_>],
    item_index: usize,
    paragraph: &ParagraphPaginationInput<'_>,
) -> bool {
    if paragraph.page_break_before || item_index == 0 {
        return true;
    }
    !matches!(
        items.get(item_index - 1),
        Some(PaginationItem::Paragraph(previous)) if previous.keep_with_next
    )
}

fn build_keep_group_heights(items: &[PaginationItem<'_>]) -> Vec<Option<f32>> {
    let mut heights = vec![None; items.len()];
    for index in (0..items.len()).rev() {
        let PaginationItem::Paragraph(paragraph) = items[index] else {
            continue;
        };
        if !paragraph.keep_with_next {
            continue;
        }
        let Some(PaginationItem::Paragraph(next)) = items.get(index + 1) else {
            continue;
        };
        if next.page_break_before || next.layout.lines.is_empty() {
            continue;
        }

        let mut height = paragraph
            .layout
            .lines
            .iter()
            .map(|line| line.metrics.height_pt)
            .sum::<f32>();
        if let Some(PaginationItem::Paragraph(next)) = items.get(index + 1)
            && !next.page_break_before
            && let Some(next_first_line) = next.layout.lines.first()
        {
            height += paragraph.space_after_pt.max(next.space_before_pt);
            if next.keep_with_next {
                height += heights
                    .get(index + 1)
                    .copied()
                    .flatten()
                    .unwrap_or_else(|| {
                        next.layout
                            .lines
                            .iter()
                            .map(|line| line.metrics.height_pt)
                            .sum()
                    });
            } else if next.keep_lines_together {
                height += next
                    .layout
                    .lines
                    .iter()
                    .map(|line| line.metrics.height_pt)
                    .sum::<f32>();
            } else if next.widow_orphan_control && next.layout.lines.len() > 1 {
                height +=
                    next_first_line.metrics.height_pt + next.layout.lines[1].metrics.height_pt;
            } else {
                height += next_first_line.metrics.height_pt;
            }
        }
        heights[index] = Some(height);
    }
    heights
}

fn page_has_content(page: &PageLayout) -> bool {
    !page.fragments.is_empty()
        || !page.math_fragments.is_empty()
        || !page.table_fragments.is_empty()
}

#[cfg(test)]
mod tests;
