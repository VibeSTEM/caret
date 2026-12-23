//! 估算历史树、补丁和其保留文档数据的内存用量。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::*;
use std::mem::{size_of, size_of_val};
use undo::History;

const HISTORY_MEMORY_LIMIT: usize = 64 * 1024 * 1024;
const ESTIMATED_BRANCH_OVERHEAD_BYTES: usize = 64;

impl LatinFontFamilyState {
    fn estimated_bytes(&self) -> usize {
        self.default_family.as_ref().map_or(0, String::capacity)
            + self
                .legacy_script_entries
                .iter()
                .map(|(script, family)| script.capacity() + family.capacity())
                .sum::<usize>()
            + size_of::<Self>()
    }
}

impl MathEditPosition {
    fn non_projection_bytes(&self) -> usize {
        size_of::<Self>()
            + match &self.branch {
                MathEditBranch::Source => 0,
                MathEditBranch::Text { path, anchor, .. } => {
                    path.estimated_bytes() + anchor.path.estimated_bytes()
                }
                MathEditBranch::Tree { path, anchor } => {
                    path.estimated_bytes() + anchor.estimated_bytes()
                }
            }
            + match &self.target {
                MathEditTarget::Inline {
                    paragraph_id,
                    math_id,
                } => node_id_bytes(paragraph_id) + node_id_bytes(math_id),
                MathEditTarget::Block { block_id, .. } => node_id_bytes(block_id),
            }
    }

    fn projection_bytes(&self, seen_projections: &mut std::collections::HashSet<usize>) -> usize {
        self.source_projection.as_ref().map_or(0, |projection| {
            if seen_projections.insert(Arc::as_ptr(projection) as usize) {
                projection.estimated_bytes()
            } else {
                0
            }
        })
    }

    #[cfg(test)]
    pub(super) fn estimated_bytes(
        &self,
        seen_projections: &mut std::collections::HashSet<usize>,
    ) -> usize {
        self.non_projection_bytes() + self.projection_bytes(seen_projections)
    }
}

impl SessionHistoryEdit {
    pub(super) fn refresh_cached_base_bytes(&mut self) {
        self.cached_base_bytes = self.compute_base_bytes();
    }

    fn compute_base_bytes(&self) -> usize {
        size_of::<Self>()
            + self.patch.estimated_bytes()
            + selection_id_bytes(&self.before.selection)
            + selection_id_bytes(&self.after.selection)
            + self
                .before
                .inline_range
                .as_deref()
                .map_or(0, inline_range_bytes)
            + self
                .after
                .inline_range
                .as_deref()
                .map_or(0, inline_range_bytes)
            + self
                .before
                .math_edit
                .as_ref()
                .map_or(0, MathEditPosition::non_projection_bytes)
            + self
                .after
                .math_edit
                .as_ref()
                .map_or(0, MathEditPosition::non_projection_bytes)
            + self
                .before
                .host_caret_position
                .as_ref()
                .map_or(0, |position| node_id_bytes(position.host_id()))
            + self
                .after
                .host_caret_position
                .as_ref()
                .map_or(0, |position| node_id_bytes(position.host_id()))
    }

    pub(in crate::editing::session) fn estimated_bytes(&self) -> usize {
        self.estimated_bytes_with_seen(&mut std::collections::HashSet::new())
    }

    fn estimated_bytes_with_seen(
        &self,
        seen_projections: &mut std::collections::HashSet<usize>,
    ) -> usize {
        self.cached_base_bytes
            + self
                .before
                .math_edit
                .as_ref()
                .map_or(0, |position| position.projection_bytes(seen_projections))
            + self
                .after
                .math_edit
                .as_ref()
                .map_or(0, |position| position.projection_bytes(seen_projections))
    }

    #[cfg(test)]
    fn estimated_bytes_uncached(
        &self,
        seen_projections: &mut std::collections::HashSet<usize>,
    ) -> usize {
        self.compute_base_bytes()
            + self
                .before
                .math_edit
                .as_ref()
                .map_or(0, |position| position.projection_bytes(seen_projections))
            + self
                .after
                .math_edit
                .as_ref()
                .map_or(0, |position| position.projection_bytes(seen_projections))
    }
}

impl DocumentPatch {
    pub fn estimated_bytes(&self) -> usize {
        match self {
            Self::PendingStyle => size_of::<Self>(),
            Self::Compound(patches) => {
                patches.capacity() * size_of::<DocumentPatch>()
                    + patches.iter().map(Self::estimated_bytes).sum::<usize>()
            }
            Self::Paragraphs { before, after, .. } => before
                .iter()
                .chain(after)
                .map(ParagraphState::estimated_bytes)
                .sum(),
            Self::ParagraphInsertion {
                parent_environment_ids,
                paragraph,
                ..
            } => {
                parent_environment_ids
                    .iter()
                    .map(node_id_bytes)
                    .sum::<usize>()
                    + paragraph_estimated_bytes(paragraph)
                    + size_of::<Box<Paragraph>>()
            }
            Self::PageGeometry { .. } => size_of::<PageGeometry>(),
            Self::LatinFontFamily { before, after } => {
                before.estimated_bytes() + after.estimated_bytes()
            }
            Self::DocumentFontFamily { before, after, .. } => {
                before.as_ref().map_or(0, String::capacity)
                    + after.as_ref().map_or(0, String::capacity)
                    + size_of::<Option<String>>() * 2
            }
            Self::EnvironmentCreation {
                container,
                paragraph_estimated_bytes,
                environment_id,
                ..
            } => {
                container.estimated_bytes()
                    + paragraph_estimated_bytes
                    + size_of::<Box<Paragraph>>()
                    + node_id_bytes(environment_id)
            }
            Self::BlockRange {
                container,
                before,
                after,
                ..
            } => {
                container.estimated_bytes()
                    + before
                        .iter()
                        .chain(after)
                        .map(Arc::as_ref)
                        .map(block_estimated_bytes)
                        .sum::<usize>()
            }
            Self::Alignment { target, .. } => alignment_target_estimated_bytes(target),
            Self::TableAlignmentRanges {
                container,
                table_id,
                before,
                after,
                ..
            } => {
                container.estimated_bytes()
                    + node_id_bytes(table_id)
                    + size_of::<TableAlignmentRange>() * (before.capacity() + after.capacity())
            }
            Self::EnvironmentInsertion {
                container,
                environment_estimated_bytes,
                ..
            } => container.estimated_bytes() + environment_estimated_bytes,
            Self::BlockBoundaryParagraphs {
                container,
                paragraphs,
                paragraphs_estimated_bytes,
                ..
            } => {
                container.estimated_bytes()
                    + paragraphs_estimated_bytes
                    + paragraphs.len() * size_of::<Paragraph>()
            }
            Self::EnvironmentDeletion {
                parent_environment_ids,
                environment_estimated_bytes,
                fallback_paragraph,
                ..
            } => {
                parent_environment_ids
                    .iter()
                    .map(node_id_bytes)
                    .sum::<usize>()
                    + environment_estimated_bytes
                    + fallback_paragraph.as_ref().map_or(0, |paragraph| {
                        paragraph_estimated_bytes(paragraph) + size_of::<Box<Paragraph>>()
                    })
            }
            Self::EnvironmentUnwrap {
                container,
                environment_estimated_bytes,
                ..
            } => container.estimated_bytes() + environment_estimated_bytes,
        }
    }
}

impl ParagraphState {
    pub(super) fn estimated_bytes(&self) -> usize {
        size_of::<Self>()
            + node_id_bytes(&self.id)
            + self
                .parent_environment_ids
                .iter()
                .map(node_id_bytes)
                .sum::<usize>()
            + self.parent_environment_ids.len() * size_of::<NodeId>()
            + self.estimated_paragraph_bytes
    }
}

fn alignment_target_estimated_bytes(target: &AlignmentTarget) -> usize {
    size_of::<AlignmentTarget>()
        + match target {
            AlignmentTarget::Environment {
                container,
                environment_id,
                ..
            } => container.estimated_bytes() + node_id_bytes(environment_id),
            AlignmentTarget::Cell {
                table_container,
                cell,
                ..
            } => {
                table_container.estimated_bytes()
                    + size_of::<caret_structure::TableCellPath>()
                    + node_id_bytes(&cell.table_id)
                    + node_id_bytes(&cell.row_id)
                    + node_id_bytes(&cell.cell_id)
            }
        }
}

pub(in crate::editing::session) fn paragraph_estimated_bytes(paragraph: &Paragraph) -> usize {
    size_of::<Paragraph>()
        + node_id_bytes(&paragraph.id)
        + paragraph.language.as_ref().map_or(0, String::len)
        + paragraph
            .inlines
            .iter()
            .map(inline_estimated_bytes)
            .sum::<usize>()
        + string_value_map_bytes(&paragraph.props)
        + string_value_map_bytes(&paragraph.mark_style)
        + paragraph.layout.as_ref().map_or(0, size_of_val)
}

pub(in crate::editing::session) fn environment_estimated_bytes(
    environment: &BlockEnvironment,
) -> usize {
    size_of::<BlockEnvironment>()
        + node_id_bytes(&environment.id)
        + environment.definition_id.as_ref().map_or(0, String::len)
        + string_value_map_bytes(&environment.props)
        + environment
            .title
            .as_ref()
            .map_or(0, paragraph_estimated_bytes)
        + environment
            .children
            .iter()
            .map(Arc::as_ref)
            .map(block_estimated_bytes)
            .sum::<usize>()
}

fn block_estimated_bytes(block: &Block) -> usize {
    size_of::<Block>()
        + match block {
            Block::Paragraph(paragraph) => paragraph_estimated_bytes(paragraph),
            Block::Environment(environment) => environment_estimated_bytes(environment),
            Block::ExplicitBreak(value) => size_of_val(value),
            Block::Opaque(value) => size_of_val(value) + value.raw.to_string().len(),
            Block::Equation(value) => equation_estimated_bytes(value),
            Block::Align(value) => align_estimated_bytes(value),
            Block::Table(table) => table_estimated_bytes(table),
        }
}

fn table_estimated_bytes(table: &caret_doc::Table) -> usize {
    size_of_val(table)
        + size_of::<TableAlignmentRange>() * table.alignment_ranges.capacity()
        + table
            .rows
            .iter()
            .map(|row| {
                size_of_val(row)
                    + row
                        .cells
                        .iter()
                        .map(|cell| {
                            size_of_val(cell)
                                + cell
                                    .blocks
                                    .iter()
                                    .map(Arc::as_ref)
                                    .map(block_estimated_bytes)
                                    .sum::<usize>()
                        })
                        .sum::<usize>()
            })
            .sum::<usize>()
}

fn inline_estimated_bytes(node: &caret_doc::ParagraphContent) -> usize {
    use caret_doc::ParagraphContent;
    size_of::<ParagraphContent>()
        + match node {
            ParagraphContent::Text(text) => {
                size_of_val(text)
                    + text
                        .runs
                        .iter()
                        .map(|run| {
                            size_of_val(run)
                                + run.language.as_ref().map_or(0, String::len)
                                + run.text.len()
                                + string_value_map_bytes(&run.props)
                        })
                        .sum::<usize>()
            }
            ParagraphContent::Environment(environment) => {
                size_of_val(environment)
                    + node_id_bytes(&environment.id)
                    + environment.definition_id.as_ref().map_or(0, String::len)
                    + string_value_map_bytes(&environment.props)
                    + environment
                        .children
                        .iter()
                        .map(inline_estimated_bytes)
                        .sum::<usize>()
            }
            ParagraphContent::SoftBreak(value) => size_of_val(value),
            ParagraphContent::Opaque(value) => size_of_val(value) + value.raw.to_string().len(),
            ParagraphContent::Math(value) => {
                size_of_val(value) + math_tree_estimated_bytes(&value.math_tree)
            }
        }
}

fn equation_estimated_bytes(equation: &Equation) -> usize {
    size_of_val(equation)
        + node_id_bytes(&equation.id)
        + math_tree_estimated_bytes(&equation.math_tree)
}

fn align_estimated_bytes(align: &Align) -> usize {
    size_of_val(align)
        + node_id_bytes(&align.id)
        + align.rows.capacity() * size_of::<caret_doc::MathAlignRow>()
        + align
            .rows
            .iter()
            .map(|row| {
                size_of::<caret_doc::MathAlignRow>()
                    + node_id_bytes(&row.id)
                    + row.cells.capacity() * size_of::<MathTree>()
                    + row
                        .cells
                        .iter()
                        .map(math_tree_estimated_bytes)
                        .sum::<usize>()
            })
            .sum::<usize>()
}

pub(in crate::editing::session) fn math_tree_estimated_bytes(tree: &MathTree) -> usize {
    size_of::<MathTree>() + math_flow_estimated_bytes(&tree.root)
}

fn math_flow_estimated_bytes(node: &caret_doc::MathFlow) -> usize {
    size_of::<caret_doc::MathFlow>()
        + node.id.as_str().len()
        + node
            .content
            .iter()
            .map(math_content_estimated_bytes)
            .sum::<usize>()
}

fn math_content_estimated_bytes(content: &caret_doc::MathContent) -> usize {
    use caret_doc::MathContent;
    match content {
        MathContent::Text(text) => {
            size_of_val(text)
                + text
                    .runs
                    .iter()
                    .map(|run| {
                        size_of_val(run) + run.text.len() + string_value_map_bytes(&run.props)
                    })
                    .sum::<usize>()
        }
        MathContent::Math(node) => math_node_estimated_bytes(node),
        MathContent::Environment(environment) => {
            size_of_val(environment)
                + node_id_bytes(&environment.id)
                + string_value_map_bytes(&environment.props)
                + environment
                    .children
                    .iter()
                    .map(math_content_estimated_bytes)
                    .sum::<usize>()
        }
        MathContent::SoftBreak(value) => size_of_val(value),
        MathContent::Opaque(value) => size_of_val(value) + value.raw.to_string().len(),
    }
}

fn math_node_estimated_bytes(node: &MathNode) -> usize {
    size_of::<MathNode>()
        + node_id_bytes(&node.id)
        + node.text.as_ref().map_or(0, String::capacity)
        + node
            .attributes
            .iter()
            .map(|(key, value)| size_of::<String>() * 2 + key.capacity() + value.capacity())
            .sum::<usize>()
        + node.children.capacity() * size_of::<caret_doc::MathFlow>()
        + node
            .children
            .iter()
            .map(math_flow_estimated_bytes)
            .sum::<usize>()
}

pub(in crate::editing::session) fn history_memory_limit() -> usize {
    HISTORY_MEMORY_LIMIT
}

pub(in crate::editing::session) fn estimated_history_bytes(
    history: &History<SessionHistoryEdit>,
) -> usize {
    let mut seen_projections = std::collections::HashSet::new();
    let current_entries = history
        .entries()
        .map(|entry| estimated_entry_bytes(entry, &mut seen_projections))
        .fold(0usize, usize::saturating_add);
    let branch_bytes = history
        .branches()
        .map(|(_, branch)| {
            branch
                .entries()
                .map(|entry| estimated_entry_bytes(entry, &mut seen_projections))
                .fold(ESTIMATED_BRANCH_OVERHEAD_BYTES, usize::saturating_add)
        })
        .fold(0usize, usize::saturating_add);
    // 额外系数覆盖分配器节点、容器容量和非 payload 的树形索引开销。
    size_of::<History<SessionHistoryEdit>>()
        .saturating_add(current_entries)
        .saturating_add(branch_bytes)
        .saturating_mul(2)
}

#[cfg(test)]
pub(in crate::editing::session) fn estimated_history_bytes_uncached(
    history: &History<SessionHistoryEdit>,
) -> usize {
    let mut seen_projections = std::collections::HashSet::new();
    let current_entries = history
        .entries()
        .map(|entry| {
            size_of::<undo::Entry<SessionHistoryEdit>>().saturating_add(
                entry
                    .as_ref()
                    .estimated_bytes_uncached(&mut seen_projections),
            )
        })
        .fold(0usize, usize::saturating_add);
    let branch_bytes = history
        .branches()
        .map(|(_, branch)| {
            branch
                .entries()
                .map(|entry| {
                    size_of::<undo::Entry<SessionHistoryEdit>>().saturating_add(
                        entry
                            .as_ref()
                            .estimated_bytes_uncached(&mut seen_projections),
                    )
                })
                .fold(ESTIMATED_BRANCH_OVERHEAD_BYTES, usize::saturating_add)
        })
        .fold(0usize, usize::saturating_add);
    size_of::<History<SessionHistoryEdit>>()
        .saturating_add(current_entries)
        .saturating_add(branch_bytes)
        .saturating_mul(2)
}

fn estimated_entry_bytes(
    entry: &undo::Entry<SessionHistoryEdit>,
    seen_projections: &mut std::collections::HashSet<usize>,
) -> usize {
    size_of::<undo::Entry<SessionHistoryEdit>>()
        .saturating_add(entry.as_ref().estimated_bytes_with_seen(seen_projections))
}

fn node_id_bytes(id: &NodeId) -> usize {
    id.as_str().len()
}

fn string_value_map_bytes(values: &std::collections::BTreeMap<String, serde_json::Value>) -> usize {
    values
        .iter()
        .map(|(key, value)| size_of::<String>() + key.len() + json_value_bytes(value))
        .sum()
}

fn json_value_bytes(value: &serde_json::Value) -> usize {
    match value {
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
            size_of::<serde_json::Value>()
        }
        serde_json::Value::String(text) => size_of::<String>() + text.len(),
        serde_json::Value::Array(values) => {
            size_of::<Vec<serde_json::Value>>()
                + values.len() * size_of::<serde_json::Value>()
                + values.iter().map(json_value_bytes).sum::<usize>()
        }
        serde_json::Value::Object(values) => {
            size_of::<serde_json::Map<String, serde_json::Value>>()
                + values
                    .iter()
                    .map(|(key, value)| size_of::<String>() + key.len() + json_value_bytes(value))
                    .sum::<usize>()
        }
    }
}

/// 数学选区可从任一端进入历史；计入两个端点各自持有的宿主标识与嵌套路径。
fn inline_range_bytes(range: &super::super::StructureSelection) -> usize {
    use super::super::DocumentRangeEndpoint::*;
    let retained = |endpoint: &super::super::DocumentRangeEndpoint| match endpoint {
        Text(pos) => node_id_bytes(&pos.paragraph_id) + story_id_bytes(&pos.story),
        BlockEdge { block_id, .. } => node_id_bytes(block_id),
        InlineMathTree {
            paragraph_id,
            position,
            ..
        } => {
            node_id_bytes(paragraph_id)
                + position
                    .estimated_bytes()
                    .saturating_sub(size_of_val(position))
        }
        InlineMathText {
            paragraph_id,
            math_id,
            position,
            ..
        } => {
            node_id_bytes(paragraph_id)
                + node_id_bytes(math_id)
                + position
                    .path
                    .estimated_bytes()
                    .saturating_sub(size_of_val(&position.path))
        }
    };
    size_of_val(range) + retained(&range.anchor) + retained(&range.focus)
}

fn selection_id_bytes(selection: &Selection) -> usize {
    node_id_bytes(&selection.anchor.paragraph_id)
        + node_id_bytes(&selection.focus.paragraph_id)
        + story_id_bytes(&selection.anchor.story)
        + story_id_bytes(&selection.focus.story)
}

fn story_id_bytes(story: &StoryId) -> usize {
    match story {
        StoryId::Body => 0,
        StoryId::EnvironmentTitle(id) => node_id_bytes(id),
        StoryId::TableCell {
            table_id,
            row_id,
            cell_id,
        } => node_id_bytes(table_id) + node_id_bytes(row_id) + node_id_bytes(cell_id),
    }
}
