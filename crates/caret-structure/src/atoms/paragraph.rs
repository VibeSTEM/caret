//! 提供段落与大纲标题的结构语义。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use caret_doc::Paragraph;

use crate::StructureKind;

pub(crate) struct ParagraphAtom<'a> {
    paragraph: &'a Paragraph,
}

impl<'a> ParagraphAtom<'a> {
    pub(crate) fn new(paragraph: &'a Paragraph) -> Self {
        Self { paragraph }
    }

    pub(crate) fn id(&self) -> &'a caret_doc::NodeId {
        &self.paragraph.id
    }

    pub(crate) fn kind(&self) -> StructureKind {
        self.paragraph
            .outline_level()
            .map_or(StructureKind::Paragraph, |level| StructureKind::Heading {
                level,
            })
    }

    pub(crate) fn outline_level(&self) -> Option<u8> {
        self.paragraph.outline_level()
    }
}
