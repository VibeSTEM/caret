//! 排版可独立发布的文档前缀，并为后台排版复用已有塑形。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use std::sync::atomic::AtomicBool;

use super::{
    Block, Document, DocumentLayoutError, DocumentLayoutRuntime, DocumentLayoutService,
    DocumentLayoutSnapshot, FontCatalog, LayoutReuseOptions, Session, ShapingStyle,
    resolve_paragraph_style,
};

impl DocumentLayoutSnapshot {
    /// 当前快照只包含可先发布的页面。
    pub const fn is_open_prefix(&self) -> bool {
        self.open_prefix
    }
}

impl DocumentLayoutRuntime {
    /// 对足够长的正文优先排版稳定页面，最后一页交给完整布局。
    pub fn layout_open_prefix(
        &mut self,
        session: &Session,
    ) -> Result<Option<DocumentLayoutSnapshot>, DocumentLayoutError> {
        self.layout_open_prefix_reusing(session, None)
    }

    /// 为新文档代际重建前缀，条件匹配时复用已有塑形。
    pub fn layout_open_prefix_reusing(
        &mut self,
        session: &Session,
        previous: Option<&DocumentLayoutSnapshot>,
    ) -> Result<Option<DocumentLayoutSnapshot>, DocumentLayoutError> {
        let style = ShapingStyle::new(
            session
                .document()
                .global_settings
                .default_font_size_centipoints,
        );
        self.service
            .layout_prefix(session, &mut self.catalog, &style, previous)
    }

    /// 在后台完成当前前缀之后的文档，收到取消信号后在阶段或排版项边界退出。
    pub fn complete_open_layout(
        &mut self,
        session: &Session,
        prefix: &DocumentLayoutSnapshot,
        cancelled: &AtomicBool,
    ) -> Result<DocumentLayoutSnapshot, DocumentLayoutError> {
        let style = ShapingStyle::new(
            session
                .document()
                .global_settings
                .default_font_size_centipoints,
        );
        let reuse = can_reuse_prefix(session, &self.catalog, prefix).then_some((prefix, None));
        self.service
            .layout_with_reuse(
                session.document(),
                &mut self.catalog,
                &style,
                LayoutReuseOptions {
                    document_generation: session.document_generation(),
                    reuse,
                    validate_document: false,
                    cancelled: Some(cancelled),
                    open_prefix: false,
                },
            )
            .map(|snapshot| with_session(snapshot, session))
    }
}

impl DocumentLayoutService {
    pub(super) fn layout_prefix(
        &mut self,
        session: &Session,
        catalog: &mut FontCatalog,
        style: &ShapingStyle,
        previous: Option<&DocumentLayoutSnapshot>,
    ) -> Result<Option<DocumentLayoutSnapshot>, DocumentLayoutError> {
        const PREFIX_BLOCKS: usize = 96;
        let document = session.document();
        if document.body.len() <= PREFIX_BLOCKS {
            return Ok(None);
        }
        // 分页器会从后往前计算 keep_with_next 链的高度，前缀必须止于分组边界。
        let mut end = PREFIX_BLOCKS;
        while end > 0 {
            if trailing_keep_with_next(&document.body[end - 1], &document.global_settings)?
                == Some(false)
            {
                break;
            }
            end -= 1;
        }
        if end == 0 {
            return Ok(None);
        }
        let prefix = Document {
            body: document.body[..end].to_vec(),
            global_settings: document.global_settings.clone(),
            page_sections: document.page_sections.clone(),
        };
        let reuse = previous
            .filter(|snapshot| can_reuse_prefix(session, catalog, snapshot))
            .map(|snapshot| (snapshot, None));
        let snapshot = self.layout_with_reuse(
            &prefix,
            catalog,
            style,
            LayoutReuseOptions {
                document_generation: session.document_generation(),
                reuse,
                validate_document: false,
                cancelled: None,
                open_prefix: true,
            },
        )?;
        // 首屏元数据和后续编辑都需要当前光标所在的已发布页。
        let visible_focus = snapshot
            .caret_geometry(
                &session.selection().focus,
                session.selection_visual_affinity(),
            )
            .is_some();
        Ok(visible_focus.then(|| with_session(snapshot, session)))
    }
}

fn trailing_keep_with_next(
    block: &Block,
    settings: &caret_doc::DocumentSettings,
) -> Result<Option<bool>, DocumentLayoutError> {
    let paragraph = match block {
        Block::Paragraph(paragraph) => paragraph,
        Block::Environment(environment) => {
            for child in environment.children.iter().rev() {
                if let Some(keeps) = trailing_keep_with_next(child, settings)? {
                    return Ok(Some(keeps));
                }
            }
            let Some(title) = environment.title.as_ref() else {
                return Ok(None);
            };
            title
        }
        Block::Opaque(_) => return Ok(None),
        Block::Table(_) | Block::Equation(_) | Block::Align(_) | Block::ExplicitBreak(_) => {
            return Ok(Some(false));
        }
    };
    resolve_paragraph_style(settings, paragraph.layout.as_ref())
        .map(|style| Some(style.keep_with_next))
        .map_err(|error| DocumentLayoutError::Paragraph(error.to_string()))
}

fn can_reuse_prefix(
    session: &Session,
    catalog: &FontCatalog,
    previous: &DocumentLayoutSnapshot,
) -> bool {
    previous.session_id.as_ref() == Some(session.session_id())
        && previous.font_generation == catalog.generation()
        && previous.source_document.as_ref().is_some_and(|source| {
            source.global_settings == session.document().global_settings
                && source.page_sections == session.document().page_sections
        })
}

fn with_session(mut snapshot: DocumentLayoutSnapshot, session: &Session) -> DocumentLayoutSnapshot {
    snapshot.session_id = Some(session.session_id().clone());
    snapshot.source_document = Some(session.shared_document());
    snapshot
}

#[cfg(test)]
mod tests {
    use super::*;
    use caret_doc::{
        BlockEnvironment, BlockEnvironmentKind, InlineMath, MathFlow, MathTree, NodeId, Paragraph,
        ParagraphContent, Table, TableCell, TableRow,
    };
    use std::sync::Arc;

    #[test]
    fn a_prefix_ending_in_an_unbroken_keep_group_waits_for_full_layout()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut document = Document::blank();
        document.global_settings.paragraph_layout.keep_with_next = true;
        document.body.extend(
            (0..160).map(|_| Arc::new(Block::Paragraph(Paragraph::empty(NodeId::generate())))),
        );
        let session = Session::new(document)?;
        let mut runtime = DocumentLayoutRuntime::new_system_for_test();
        assert!(runtime.layout_open_prefix(&session)?.is_none());
        assert!(runtime.layout_session(&session)?.pages.len() > 1);
        Ok(())
    }

    #[test]
    fn mixed_first_pages_match_the_complete_document() -> Result<(), Box<dyn std::error::Error>> {
        let empty = || Paragraph::empty(NodeId::generate());
        let mut paragraph = empty();
        paragraph.inlines.push(ParagraphContent::Math(InlineMath {
            id: NodeId::generate(),
            math_tree: MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root: MathFlow {
                    id: NodeId::generate(),
                    content: Vec::new(),
                },
            },
        }));
        let mut document = Document::blank();
        document.body = vec![
            Block::Paragraph(paragraph).into(),
            Block::Environment(BlockEnvironment {
                id: NodeId::generate(),
                kind: BlockEnvironmentKind::Section,
                definition_id: None,
                props: Default::default(),
                alignment: None,
                title: Some(empty()),
                children: vec![Block::Paragraph(empty()).into()],
            })
            .into(),
            Block::Table(Table {
                id: NodeId::generate(),
                alignment_ranges: Vec::new(),
                rows: vec![TableRow {
                    id: NodeId::generate(),
                    cells: vec![TableCell {
                        id: NodeId::generate(),
                        alignment: None,
                        blocks: vec![Block::Paragraph(empty()).into()],
                    }],
                }],
            })
            .into(),
        ];
        document.body.extend((0..95).map(|_| {
            Arc::new(Block::Environment(BlockEnvironment {
                id: NodeId::generate(),
                kind: BlockEnvironmentKind::Section,
                definition_id: None,
                props: Default::default(),
                alignment: None,
                title: Some(empty()),
                children: vec![Block::Paragraph(empty()).into()],
            }))
        }));
        document
            .body
            .extend((0..160).map(|_| Arc::new(Block::Paragraph(empty()))));
        let session = Session::new(document)?;
        let mut runtime = DocumentLayoutRuntime::new_system_for_test();
        let prefix = runtime
            .layout_open_prefix(&session)?
            .ok_or("需要稳定的首屏")?;
        assert!(prefix.is_open_prefix());
        assert!(!prefix.pages[0].table_cell_hit_regions.is_empty());
        assert!(
            prefix
                .environment_ranges
                .iter()
                .all(|range| range.page_index < prefix.pages.len())
        );

        let cancelled = AtomicBool::new(true);
        assert!(matches!(
            runtime.complete_open_layout(&session, &prefix, &cancelled),
            Err(DocumentLayoutError::Cancelled)
        ));
        let complete = runtime.complete_open_layout(&session, &prefix, &AtomicBool::new(false))?;
        let cold = runtime.layout_session(&session)?;
        assert!(!complete.is_open_prefix());
        assert!(complete.pages.len() > prefix.pages.len());
        assert_eq!(prefix.pages.as_slice(), &cold.pages[..prefix.pages.len()]);
        assert_eq!(complete.pages, cold.pages);
        assert_eq!(
            crate::DocumentLayoutView::from(&complete),
            crate::DocumentLayoutView::from(&cold)
        );
        Ok(())
    }
}
