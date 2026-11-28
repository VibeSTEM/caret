//! 对齐布局中使用的 Parley 辅助处理。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

mod inline;

pub(crate) use inline::{InlineAlignmentSpacer, has_alignment_environment, spacers_for_paragraph};
