//! 测量长文档的撤销、重做、结构历史排版与保存快照。

use caret_app::document_session::DocumentSessionService;
use caret_doc::{
    Block, CdocFile, Document, Equation, MathFlow, MathTree, NodeId, Paragraph, ParagraphContent,
    Run, TextFlow,
};
use caret_engine::{
    Command, Direction, DocumentLayoutRuntime, DocumentRangeEndpoint, FontCatalog, Session,
    StructureSelection, VisualAffinity,
};
use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use std::collections::BTreeMap;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

const NOVEL_SOURCE: &str = include_str!("../../fixtures/novel-1m-multilingual.txt");
const PARAGRAPH_LANGUAGES: [&str; 7] =
    ["zh-Hans", "en-US", "fr-FR", "ar", "ru-RU", "el-GR", "ja-JP"];
const HISTORY_FONT_DIR_ENV: &str = "CARET_PERF_HISTORY_FONT_DIR";
const HISTORY_FONT_PROFILE_ENV: &str = "CARET_PERF_HISTORY_FONT_PROFILE";
const HISTORY_FONT_SMALL_LIMIT_ENV: &str = "CARET_PERF_HISTORY_FONT_SMALL_LIMIT";

struct Fixture {
    path: PathBuf,
}

impl Fixture {
    fn create(paragraph_count: usize) -> Self {
        let path = std::env::temp_dir().join(format!(
            "caret-history-save-{paragraph_count}-{}.cdoc",
            std::process::id()
        ));
        let paragraphs: Vec<_> = NOVEL_SOURCE.lines().take(paragraph_count).collect();
        assert_eq!(paragraphs.len(), paragraph_count);
        let mut document = Document::blank();
        document.global_settings.default_language = Some("en-US".to_owned());
        document.body = paragraphs
            .into_iter()
            .enumerate()
            .map(|(index, text)| {
                Block::Paragraph(Paragraph {
                    id: NodeId::generate(),
                    language: Some(
                        PARAGRAPH_LANGUAGES[index % PARAGRAPH_LANGUAGES.len()].to_owned(),
                    ),
                    layout: None,
                    inlines: vec![text_flow(Run {
                        text: text.to_owned(),
                        language: None,
                        props: BTreeMap::new(),
                    })],
                    mark_style: BTreeMap::new(),
                    props: BTreeMap::new(),
                })
                .into()
            })
            .collect();
        let bytes = CdocFile::new(document)
            .and_then(|file| file.to_bytes())
            .unwrap_or_else(|error| panic!("无法生成长文档基准夹具：{error}"));
        std::fs::write(&path, bytes)
            .unwrap_or_else(|error| panic!("无法写入长文档基准夹具：{error}"));
        Self { path }
    }

    fn open(&self) -> DocumentSessionService {
        let bytes = std::fs::read(&self.path)
            .unwrap_or_else(|error| panic!("无法读取长文档基准夹具：{error}"));
        DocumentSessionService::prepare_open(&bytes, &self.path, 1, None)
            .unwrap_or_else(|error| panic!("无法准备长文档会话：{error}"))
            .0
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn text_flow(run: Run) -> ParagraphContent {
    ParagraphContent::Text(TextFlow { runs: vec![run] })
}

fn place_caret_in_middle(session: &mut DocumentSessionService, paragraph_index: usize) {
    let paragraph = match session.view_mut().document().body.get(paragraph_index) {
        Some(block) => match block.as_ref() {
            Block::Paragraph(paragraph) => paragraph,
            _ => panic!("基准目标必须是段落"),
        },
        _ => panic!("基准目标必须是段落"),
    };
    let (paragraph_id, offset) = paragraph
        .inlines
        .iter()
        .find_map(|inline| match inline {
            ParagraphContent::Text(flow) => flow.runs.first().map(|run| {
                (
                    paragraph.id.to_string(),
                    run.text
                        .grapheme_indices(true)
                        .nth(100)
                        .map(|(offset, _)| offset)
                        .unwrap_or(run.text.len()),
                )
            }),
            _ => None,
        })
        .unwrap_or_else(|| panic!("基准段落必须包含文本"));
    let endpoint = serde_json::json!({
        "paragraphId": paragraph_id,
        "offsetUtf8": offset.to_string(),
        "affinity": "downstream",
        "visualAffinity": "downstream",
    });
    let selection = serde_json::json!({"anchor": endpoint, "focus": endpoint}).to_string();
    session
        .view_mut()
        .set_selection_json(&selection)
        .unwrap_or_else(|error| panic!("无法设置长文档基准光标：{error}"));
}

fn prepare_edited(fixture: &Fixture, paragraph_index: usize) -> DocumentSessionService {
    let mut session = fixture.open();
    place_caret_in_middle(&mut session, paragraph_index);
    session
        .view_mut()
        .insert_text_json("x".to_owned())
        .unwrap_or_else(|error| panic!("无法准备撤销基准状态：{error}"));
    session
}

fn benchmark_size(criterion: &mut Criterion, paragraph_count: usize, size_label: &str) {
    let fixture = Fixture::create(paragraph_count);
    let target_paragraph = paragraph_count / 2;
    let mut group = criterion.benchmark_group(format!("rust/history_save/{size_label}"));

    group.bench_function("undo_one_character_and_relayout", |bencher| {
        let mut session = prepare_edited(&fixture, target_paragraph);
        bencher.iter_custom(|iterations| {
            let mut elapsed = Duration::ZERO;
            for _ in 0..iterations {
                let start = Instant::now();
                let response = session
                    .view_mut()
                    .undo_json()
                    .unwrap_or_else(|error| panic!("长文档撤销失败：{error}"));
                elapsed += start.elapsed();
                black_box(response.len());
                session
                    .view_mut()
                    .redo_json()
                    .unwrap_or_else(|error| panic!("无法恢复长文档重做状态：{error}"));
            }
            elapsed
        });
    });
    group.bench_function("redo_one_character_and_relayout", |bencher| {
        let mut session = prepare_edited(&fixture, target_paragraph);
        session
            .view_mut()
            .undo_json()
            .unwrap_or_else(|error| panic!("无法准备重做基准状态：{error}"));
        bencher.iter_custom(|iterations| {
            let mut elapsed = Duration::ZERO;
            for _ in 0..iterations {
                let start = Instant::now();
                let response = session
                    .view_mut()
                    .redo_json()
                    .unwrap_or_else(|error| panic!("长文档重做失败：{error}"));
                elapsed += start.elapsed();
                black_box(response.len());
                session
                    .view_mut()
                    .undo_json()
                    .unwrap_or_else(|error| panic!("无法恢复长文档撤销状态：{error}"));
            }
            elapsed
        });
    });
    if size_label == "1m_chars" {
        group.bench_function("ime_preedit_update_and_ui_delta", |bencher| {
            let mut session = fixture.open();
            place_caret_in_middle(&mut session, target_paragraph);
            let view = session.view_mut();
            view.input_method_event_json("ni".to_owned(), String::new(), 0, 0, 2)
                .unwrap_or_else(|error| panic!("无法准备长文档输入法预编辑：{error}"));
            bencher.iter_custom(|iterations| {
                let mut elapsed = Duration::ZERO;
                for _ in 0..iterations {
                    let start = Instant::now();
                    let response = view
                        .input_method_event_json("ni hao".to_owned(), String::new(), 0, 0, 5)
                        .unwrap_or_else(|error| panic!("长文档预编辑更新失败：{error}"));
                    elapsed += start.elapsed();
                    black_box(response.len());
                    view.input_method_event_json("ni".to_owned(), String::new(), 0, 0, 2)
                        .unwrap_or_else(|error| panic!("无法恢复预编辑基准状态：{error}"));
                }
                elapsed
            });
        });
    }
    group.bench_function("serialize_save_snapshot", |bencher| {
        let mut session = fixture.open();
        bencher.iter(|| {
            let snapshot = session
                .save_snapshot()
                .unwrap_or_else(|error| panic!("无法序列化文档保存快照：{error}"));
            black_box((snapshot.bytes.len(), snapshot.content_digest));
        });
    });

    group.finish();
}

fn structural_undo_document() -> (Document, NodeId) {
    let mut document = Document::blank();
    let mut blocks = Vec::with_capacity(257);
    for index in 0..256 {
        let mut paragraph = Paragraph::empty(NodeId::generate());
        paragraph.inlines = vec![text_flow(Run {
            text: format!(
                "Structural history benchmark paragraph {index}: stable text to shape and paginate."
            ),
            language: Some("en-US".to_owned()),
            props: BTreeMap::new(),
        })];
        blocks.push(Block::Paragraph(paragraph));
    }
    let equation_id = NodeId::generate();
    blocks.insert(
        blocks.len() / 2,
        Block::Equation(Equation {
            id: equation_id.clone(),
            math_tree: MathTree {
                schema_version: caret_doc::MATH_TREE_SCHEMA_VERSION,
                root: MathFlow {
                    id: NodeId::generate(),
                    content: Vec::new(),
                },
            },
        }),
    );
    document.body = blocks.into_iter().map(std::sync::Arc::new).collect();
    (document, equation_id)
}

struct StructuralUndoFixture {
    session: Session,
    layout: DocumentLayoutRuntime,
    deleted_snapshot: caret_engine::DocumentLayoutSnapshot,
}

fn prepare_structural_undo(
    document: &Document,
    equation_id: &NodeId,
    catalog: FontCatalog,
) -> StructuralUndoFixture {
    let mut session = Session::new(document.clone())
        .unwrap_or_else(|error| panic!("无法创建结构撤销基准会话：{error}"));
    let mut layout = DocumentLayoutRuntime::with_catalog(catalog);
    let initial = layout
        .layout_session(&session)
        .unwrap_or_else(|error| panic!("无法排版结构撤销基准文档：{error}"));
    session
        .set_pointer_structure_selection(
            StructureSelection {
                anchor: DocumentRangeEndpoint::BlockEdge {
                    block_id: equation_id.clone(),
                    side: Direction::Backward,
                },
                focus: DocumentRangeEndpoint::BlockEdge {
                    block_id: equation_id.clone(),
                    side: Direction::Forward,
                },
            },
            VisualAffinity::Downstream,
            VisualAffinity::Downstream,
        )
        .unwrap_or_else(|error| panic!("无法选择显示公式：{error}"));
    session
        .run(Command::Delete(Direction::Backward))
        .unwrap_or_else(|error| panic!("无法删除显示公式：{error}"));
    let deleted_snapshot = layout
        .layout_session_reusing_all_paragraphs(&session, &initial)
        .unwrap_or_else(|error| panic!("无法排版公式删除状态：{error}"));
    StructuralUndoFixture {
        session,
        layout,
        deleted_snapshot,
    }
}

fn benchmark_structural_undo(criterion: &mut Criterion) {
    let (document, equation_id) = structural_undo_document();
    let (catalog, catalog_name) = structural_undo_font_catalog();
    let group_name = if catalog_name == "system" {
        "rust/history_save/structural_block_range".to_owned()
    } else {
        format!("rust/history_save/structural_block_range_{catalog_name}")
    };
    let mut group = criterion.benchmark_group(group_name);
    eprintln!("structural_undo_font_profile={catalog_name}");
    group.bench_function("undo_equation_from_256_paragraphs", |bencher| {
        // 借用已准备的夹具并返回新快照，使计时区间排除夹具和快照的析构。
        bencher.iter_batched_ref(
            || prepare_structural_undo(&document, &equation_id, catalog.clone()),
            |fixture| {
                let effect = fixture
                    .session
                    .run(Command::Undo)
                    .unwrap_or_else(|error| panic!("结构撤销失败：{error}"));
                let snapshot =
                    if effect.reuse_shaped_paragraphs && effect.changed_paragraph_id.is_none() {
                        fixture
                            .layout
                            .layout_session_reusing_all_paragraphs(
                                &fixture.session,
                                &fixture.deleted_snapshot,
                            )
                            .unwrap_or_else(|error| panic!("结构撤销复用排版失败：{error}"))
                    } else {
                        fixture
                            .layout
                            .layout_session(&fixture.session)
                            .unwrap_or_else(|error| panic!("结构撤销完整排版失败：{error}"))
                    };
                black_box(snapshot)
            },
            BatchSize::SmallInput,
        )
    });
    group.finish();
}

fn structural_undo_font_catalog() -> (FontCatalog, String) {
    let profile = std::env::var(HISTORY_FONT_PROFILE_ENV).unwrap_or_else(|_| "system".to_owned());
    if profile == "system" {
        let mut catalog = FontCatalog::system()
            .unwrap_or_else(|error| panic!("无法创建结构撤销系统字体目录：{error}"));
        eprintln!(
            "structural_undo_font_catalog profile=system faces={} families={}",
            catalog.face_count(),
            catalog.families().len(),
        );
        return (catalog, profile);
    }

    let directory = std::env::var_os(HISTORY_FONT_DIR_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("{HISTORY_FONT_PROFILE_ENV} requires {HISTORY_FONT_DIR_ENV}"));
    let all_fonts = history_font_files(&directory);
    let paths = match profile.as_str() {
        "full" => all_fonts,
        "small" => {
            let limit = std::env::var(HISTORY_FONT_SMALL_LIMIT_ENV)
                .unwrap_or_else(|_| {
                    panic!(
                        "{HISTORY_FONT_PROFILE_ENV}=small requires {HISTORY_FONT_SMALL_LIMIT_ENV}"
                    )
                })
                .parse::<usize>()
                .unwrap_or_else(|_| panic!("{HISTORY_FONT_SMALL_LIMIT_ENV} must be positive"));
            assert!(limit > 0, "{HISTORY_FONT_SMALL_LIMIT_ENV} must be positive");
            assert!(
                limit < all_fonts.len(),
                "small font subset must be smaller than the full directory"
            );
            (0..limit)
                .map(|index| all_fonts[index * all_fonts.len() / limit].clone())
                .collect()
        }
        _ => panic!("{HISTORY_FONT_PROFILE_ENV} must be system, small or full"),
    };
    let mut catalog = FontCatalog::from_paths(&paths)
        .unwrap_or_else(|error| panic!("无法创建结构撤销 {profile} 字体目录：{error}"));
    eprintln!(
        "structural_undo_font_catalog profile={profile} directory={} files={} faces={} families={}",
        directory.display(),
        paths.len(),
        catalog.face_count(),
        catalog.families().len(),
    );
    (catalog, profile)
}

fn history_font_files(directory: &Path) -> Vec<PathBuf> {
    let mut pending = vec![directory.to_path_buf()];
    let mut paths = Vec::new();
    while let Some(path) = pending.pop() {
        let entries = std::fs::read_dir(&path)
            .unwrap_or_else(|error| panic!("无法枚举字体路径 {}：{error}", path.display()));
        for entry in entries {
            let entry = entry.unwrap_or_else(|error| panic!("无法读取字体目录项：{error}"));
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    matches!(
                        extension.to_ascii_lowercase().as_str(),
                        "ttf" | "otf" | "ttc" | "otc"
                    )
                })
            {
                paths.push(path);
            }
        }
    }
    paths.sort();
    paths.dedup();
    assert!(!paths.is_empty(), "字体目录中没有受支持的字体文件");
    paths
}

fn benchmark_history_and_save(criterion: &mut Criterion) {
    benchmark_size(criterion, 500, "100k_chars");
    benchmark_size(criterion, 5_000, "1m_chars");
    benchmark_structural_undo(criterion);
}

criterion_group!(benches, benchmark_history_and_save);
criterion_main!(benches);
