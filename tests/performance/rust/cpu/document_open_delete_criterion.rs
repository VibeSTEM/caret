//! 测量百万字符 `.cdoc` 的打开准备和单字素删除。

use caret_app::document_session::{DocumentSessionService, OpenLayoutPoll};
use caret_app::document_storage::DocumentStorage;
use caret_doc::{
    Block, CdocFile, Document, NodeId, OpenedDocument, Paragraph, ParagraphContent, Run, TextFlow,
    open,
};
use caret_engine::{DocumentLayoutRuntime, FontCatalog};
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use std::collections::BTreeMap;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

const NOVEL_SOURCE: &str = include_str!("../../fixtures/novel-1m-multilingual.txt");
const PARAGRAPH_LANGUAGES: [&str; 7] =
    ["zh-Hans", "en-US", "fr-FR", "ar", "ru-RU", "el-GR", "ja-JP"];
const PROFILE_DOCUMENT_ENV: &str = "CARET_PERF_CDOC";
const PROFILE_ONCE_ENV: &str = "CARET_PERF_OPEN_ONCE";
const FONT_DIRECTORY_ENV: &str = "CARET_PERF_FONT_DIR";
const FONT_SMALL_LIMIT_ENV: &str = "CARET_PERF_FONT_SMALL_LIMIT";
const FONT_COMPARE_ENV: &str = "CARET_PERF_FONT_COMPARE";
const FONT_COMPARE_REPEATS_ENV: &str = "CARET_PERF_FONT_COMPARE_REPEATS";

struct OpenMeasurement {
    first: Duration,
    total: Duration,
    edit: Option<Duration>,
    pages: usize,
    progressive: bool,
    diagnostic_counts: std::collections::BTreeMap<String, usize>,
}

struct BenchmarkDocument {
    path: PathBuf,
    temporary: bool,
}

impl BenchmarkDocument {
    fn load() -> Self {
        if let Some(path) = std::env::var_os(PROFILE_DOCUMENT_ENV) {
            return Self {
                path: PathBuf::from(path),
                temporary: false,
            };
        }

        let path = std::env::temp_dir().join(format!(
            "caret-performance-novel-{}.cdoc",
            std::process::id()
        ));
        let bytes = CdocFile::new(novel_document())
            .and_then(|file| file.to_bytes())
            .unwrap_or_else(|error| panic!("无法创建长文档性能夹具：{error}"));
        std::fs::write(&path, bytes)
            .unwrap_or_else(|error| panic!("无法写入长文档性能夹具：{error}"));
        Self {
            path,
            temporary: true,
        }
    }
}

impl Drop for BenchmarkDocument {
    fn drop(&mut self) {
        if self.temporary {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn text_flow(run: Run) -> ParagraphContent {
    ParagraphContent::Text(TextFlow { runs: vec![run] })
}

fn novel_document() -> Document {
    let paragraphs: Vec<_> = NOVEL_SOURCE.lines().collect();
    assert_eq!(paragraphs.len(), 5_000, "百万字语料段落数量不符");
    let mut document = Document::blank();
    document.global_settings.default_language = Some("en-US".to_owned());
    document.body = paragraphs
        .into_iter()
        .enumerate()
        .map(|(index, text)| {
            Block::Paragraph(Paragraph {
                id: NodeId::generate(),
                language: Some(PARAGRAPH_LANGUAGES[index % PARAGRAPH_LANGUAGES.len()].to_owned()),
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
    document
}

fn prepare_session(path: &Path) -> DocumentSessionService {
    let bytes = DocumentStorage
        .read_file_bytes(path)
        .unwrap_or_else(|error| panic!("无法读取性能文档：{error}"));
    DocumentSessionService::prepare_open(&bytes, path, 1, None)
        .unwrap_or_else(|error| panic!("无法打开性能文档：{error}"))
        .0
}

fn place_caret_after_first_grapheme(
    session: &mut DocumentSessionService,
    target_paragraph_index: usize,
) -> String {
    let paragraph = match session
        .view_mut()
        .document()
        .body
        .get(target_paragraph_index)
    {
        Some(block) => match block.as_ref() {
            Block::Paragraph(paragraph) => paragraph,
            _ => panic!("性能文档目标必须是段落"),
        },
        _ => panic!("性能文档目标必须是段落"),
    };
    let text = paragraph
        .inlines
        .iter()
        .find_map(|inline| match inline {
            ParagraphContent::Text(flow) => flow.runs.first().map(|run| run.text.as_str()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("性能文档目标段落必须包含文本"));
    let (offset, grapheme) = text
        .grapheme_indices(true)
        .next()
        .map(|(offset, grapheme)| (offset + grapheme.len(), grapheme.to_owned()))
        .unwrap_or_else(|| panic!("性能文档目标段落不能为空"));
    let paragraph_id = paragraph.id.to_string();
    let endpoint = serde_json::json!({
        "paragraphId": paragraph_id,
        "offsetUtf8": offset.to_string(),
        "affinity": "downstream",
        "visualAffinity": "downstream",
    });
    let selection = serde_json::json!({ "anchor": endpoint, "focus": endpoint }).to_string();
    session
        .view_mut()
        .set_selection_json(&selection)
        .unwrap_or_else(|error| panic!("无法放置性能测试光标：{error}"));
    grapheme
}

fn measure_open_once(document: &BenchmarkDocument, mode: &str) {
    if matches!(mode, "complete" | "edit") && std::env::var_os(FONT_COMPARE_ENV).is_some() {
        let directory = std::env::var_os(FONT_DIRECTORY_ENV)
            .map(PathBuf::from)
            .unwrap_or_else(|| panic!("{FONT_COMPARE_ENV} requires {FONT_DIRECTORY_ENV}"));
        let small_limit = std::env::var(FONT_SMALL_LIMIT_ENV)
            .unwrap_or_else(|_| panic!("{FONT_COMPARE_ENV} requires {FONT_SMALL_LIMIT_ENV}"))
            .parse::<usize>()
            .unwrap_or_else(|_| panic!("{FONT_SMALL_LIMIT_ENV} must be a positive integer"));
        let all_fonts = font_files(&directory);
        assert!(small_limit > 0, "{FONT_SMALL_LIMIT_ENV} must be positive");
        assert!(
            small_limit < all_fonts.len(),
            "small font subset must be smaller than the full directory ({} files)",
            all_fonts.len()
        );
        let small_fonts = deterministic_subset(&all_fonts, small_limit);
        let repeats = std::env::var(FONT_COMPARE_REPEATS_ENV)
            .map(|value| {
                value.parse::<usize>().unwrap_or_else(|_| {
                    panic!("{FONT_COMPARE_REPEATS_ENV} must be a positive integer")
                })
            })
            .unwrap_or(5);
        assert!(repeats > 0, "{FONT_COMPARE_REPEATS_ENV} must be positive");
        eprintln!(
            "font_comparison directory={} small_limit={} repeats={} selection=evenly_spaced_sorted_paths",
            directory.display(),
            small_limit,
            repeats,
        );
        let profiles = [
            ("full", all_fonts.as_slice()),
            ("small", small_fonts.as_slice()),
        ];
        for (name, paths) in profiles {
            eprintln!("comparison_warmup profile={name}");
            let _ = measure_open_with_catalog(document, mode, name, paths);
        }
        let mut measurements = std::collections::BTreeMap::<&str, Vec<OpenMeasurement>>::new();
        for round in 0..repeats {
            let reverse = round % 2 == 1;
            for index in 0..profiles.len() {
                let (name, paths) = profiles[(index + usize::from(reverse)) % profiles.len()];
                eprintln!("comparison_sample={} profile={name}", round + 1);
                measurements
                    .entry(name)
                    .or_default()
                    .push(measure_open_with_catalog(document, mode, name, paths));
            }
        }
        for (name, samples) in measurements {
            report_open_measurements(name, &samples);
        }
        return;
    }
    measure_open_once_with_runtime(document, mode, "system", None, None);
}

fn measure_open_with_catalog(
    document: &BenchmarkDocument,
    mode: &str,
    profile: &str,
    font_paths: &[PathBuf],
) -> OpenMeasurement {
    let catalog_start = Instant::now();
    let mut catalog = FontCatalog::from_paths(font_paths)
        .unwrap_or_else(|error| panic!("无法加载 {profile} 字体目录：{error}"));
    let catalog_elapsed = catalog_start.elapsed();
    eprintln!(
        "profile={profile} font_files={} font_faces={} font_families={} catalog_ms={:.3}",
        font_paths.len(),
        catalog.face_count(),
        catalog.families().len(),
        catalog_elapsed.as_secs_f64() * 1000.0
    );
    let runtime = DocumentLayoutRuntime::with_catalog(catalog);
    measure_open_once_with_runtime(
        document,
        mode,
        profile,
        Some(runtime),
        Some(catalog_elapsed),
    )
}

fn measure_open_once_with_runtime(
    document: &BenchmarkDocument,
    mode: &str,
    profile: &str,
    runtime: Option<DocumentLayoutRuntime>,
    catalog_elapsed: Option<Duration>,
) -> OpenMeasurement {
    let start = Instant::now();
    let bytes = DocumentStorage
        .read_file_bytes(&document.path)
        .unwrap_or_else(|error| panic!("读取性能文档失败：{error}"));
    let (mut session, first) = match runtime {
        Some(runtime) => DocumentSessionService::prepare_open_frames_with_layout(
            &bytes,
            &document.path,
            1,
            runtime,
        )
        .unwrap_or_else(|error| panic!("使用 {profile} 字体目录打开失败：{error}")),
        None => DocumentSessionService::prepare_open_frames(&bytes, &document.path, 1, None)
            .unwrap_or_else(|error| panic!("打开性能文档失败：{error}")),
    };
    let first_elapsed = start.elapsed();
    let (pages, completed_metadata, edit_elapsed) = match mode {
        "complete" => {
            let mut pages = first.pages.len();
            let mut completed_metadata = None;
            if first.has_more_pages {
                loop {
                    match session
                        .view_mut()
                        .poll_open_layout()
                        .unwrap_or_else(|error| panic!("后台补页失败：{error}"))
                    {
                        OpenLayoutPoll::Complete(frames) => {
                            pages = frames.pages.len();
                            completed_metadata = Some(frames.metadata);
                            break;
                        }
                        OpenLayoutPoll::Pending => std::thread::sleep(Duration::from_millis(1)),
                        OpenLayoutPoll::Idle => panic!("首屏发布后的补页任务意外失效"),
                    }
                }
            }
            (pages, completed_metadata, None)
        }
        "edit" => {
            let edit_start = Instant::now();
            let response = session
                .view_mut()
                .insert_text_json("x".to_owned())
                .unwrap_or_else(|error| panic!("编辑首段失败：{error}"));
            black_box(response.len());
            (first.pages.len(), None, Some(edit_start.elapsed()))
        }
        _ => panic!("{PROFILE_ONCE_ENV} 必须为 complete 或 edit"),
    };
    let total_elapsed = start.elapsed();
    let metadata = completed_metadata.as_deref().unwrap_or(&first.metadata);
    let snapshot: serde_json::Value = ciborium::de::from_reader(metadata)
        .unwrap_or_else(|error| panic!("解析 {profile} 布局元数据失败：{error}"));
    let mut diagnostic_counts = std::collections::BTreeMap::<String, usize>::new();
    if let Some(diagnostics) = snapshot["textDiagnostics"].as_array() {
        for diagnostic in diagnostics {
            if let Some(code) = diagnostic["code"].as_str() {
                *diagnostic_counts.entry(code.to_owned()).or_default() += 1;
            }
        }
    }
    eprintln!(
        "profile={profile} catalog_ms={catalog_elapsed:?} first_ms={:.3} total_ms={:.3} pages={pages} progressive={} text_diagnostics={} diagnostic_codes={diagnostic_counts:?} edit_time={edit_elapsed:?}",
        first_elapsed.as_secs_f64() * 1000.0,
        total_elapsed.as_secs_f64() * 1000.0,
        first.has_more_pages,
        diagnostic_counts.values().sum::<usize>(),
    );
    OpenMeasurement {
        first: first_elapsed,
        total: total_elapsed,
        edit: edit_elapsed,
        pages,
        progressive: first.has_more_pages,
        diagnostic_counts,
    }
}

fn report_open_measurements(profile: &str, samples: &[OpenMeasurement]) {
    fn summarize(values: impl Iterator<Item = Duration>) -> (f64, f64, f64) {
        let mut values = values
            .map(|value| value.as_secs_f64() * 1000.0)
            .collect::<Vec<_>>();
        values.sort_by(f64::total_cmp);
        let middle = values.len() / 2;
        let median = if values.len() % 2 == 0 {
            (values[middle - 1] + values[middle]) / 2.0
        } else {
            values[middle]
        };
        (values[0], median, values[values.len() - 1])
    }

    let (first_min, first_median, first_max) = summarize(samples.iter().map(|sample| sample.first));
    let (total_min, total_median, total_max) = summarize(samples.iter().map(|sample| sample.total));
    let edit_summary = if samples.iter().any(|sample| sample.edit.is_some()) {
        let (edit_min, edit_median, edit_max) =
            summarize(samples.iter().filter_map(|sample| sample.edit));
        format!("edit_ms_min_median_max={edit_min:.3}/{edit_median:.3}/{edit_max:.3}")
    } else {
        "edit_ms=n/a".to_owned()
    };
    let last = samples
        .last()
        .unwrap_or_else(|| panic!("字体目录对照必须包含测量样本"));
    let diagnostic_count = last.diagnostic_counts.values().sum::<usize>();
    eprintln!(
        "profile_summary={profile} samples={} first_ms_min_median_max={first_min:.3}/{first_median:.3}/{first_max:.3} total_ms_min_median_max={total_min:.3}/{total_median:.3}/{total_max:.3} {edit_summary} pages={} progressive={} text_diagnostics={diagnostic_count}",
        samples.len(),
        last.pages,
        last.progressive,
    );
}

fn font_files(directory: &Path) -> Vec<PathBuf> {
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
            } else if is_font_file(&path) {
                paths.push(path);
            }
        }
    }
    paths.sort();
    paths.dedup();
    assert!(!paths.is_empty(), "字体目录中没有受支持的字体文件");
    paths
}

fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "ttf" | "otf" | "ttc" | "otc"
            )
        })
}

fn deterministic_subset(paths: &[PathBuf], limit: usize) -> Vec<PathBuf> {
    (0..limit)
        .map(|index| paths[index * paths.len() / limit].clone())
        .collect()
}

fn document_character_count(blocks: &[std::sync::Arc<Block>]) -> usize {
    blocks
        .iter()
        .map(|block| match block.as_ref() {
            Block::Paragraph(paragraph) => {
                paragraph.inlines.iter().map(inline_character_count).sum()
            }
            Block::Environment(environment) => {
                environment
                    .title
                    .as_ref()
                    .map(|title| title.inlines.iter().map(inline_character_count).sum())
                    .unwrap_or(0)
                    + document_character_count(&environment.children)
            }
            Block::Table(_)
            | Block::ExplicitBreak(_)
            | Block::Opaque(_)
            | Block::Equation(_)
            | Block::Align(_) => 0,
        })
        .sum()
}

fn inline_character_count(inline: &ParagraphContent) -> usize {
    match inline {
        ParagraphContent::Text(flow) => flow.runs.iter().map(|run| run.text.chars().count()).sum(),
        ParagraphContent::Environment(environment) => environment
            .children
            .iter()
            .map(inline_character_count)
            .sum(),
        ParagraphContent::SoftBreak(_) => 1,
        ParagraphContent::Opaque(_) | ParagraphContent::Math(_) => 0,
    }
}

fn benchmark_open_and_delete(criterion: &mut Criterion) {
    let document = BenchmarkDocument::load();
    if let Ok(mode) = std::env::var(PROFILE_ONCE_ENV) {
        measure_open_once(&document, &mode);
        return;
    }
    let document_bytes = DocumentStorage
        .read_file_bytes(&document.path)
        .unwrap_or_else(|error| panic!("无法读取性能文档：{error}"));
    let opened =
        open(&document_bytes).unwrap_or_else(|error| panic!("无法统计性能文档字符数：{error}"));
    let OpenedDocument::Editable(opened_file) = opened else {
        panic!("性能文档必须可编辑");
    };
    let character_count = document_character_count(&opened_file.document.body);
    assert!(character_count > 0, "性能文档必须包含文本");
    let paragraph_indices: Vec<_> = opened_file
        .document
        .body
        .iter()
        .enumerate()
        .filter_map(|(index, block)| matches!(block.as_ref(), Block::Paragraph(_)).then_some(index))
        .collect();
    let target_paragraph_index = *paragraph_indices
        .get(paragraph_indices.len() / 2)
        .unwrap_or_else(|| panic!("性能文档必须包含顶层段落"));
    eprintln!(
        "document_open_delete fixture: path={}, bytes={}, known_text_unicode_characters={character_count}",
        document.path.display(),
        document_bytes.len()
    );

    let mut group = criterion.benchmark_group("rust/cdoc_open");
    group.throughput(Throughput::Elements(character_count as u64));
    group.bench_function("decode_validate_cdoc", |bencher| {
        bencher.iter(|| {
            let opened = open(black_box(&document_bytes))
                .unwrap_or_else(|error| panic!("无法解析性能文档：{error}"));
            black_box(matches!(opened, OpenedDocument::Editable(_)));
        });
    });
    group.bench_function("open_read_validate_layout_and_snapshot", |bencher| {
        bencher.iter_custom(|iterations| {
            let mut elapsed = Duration::ZERO;
            for _ in 0..iterations {
                let start = Instant::now();
                let session = prepare_session(&document.path);
                black_box(session.document_generation());
                elapsed += start.elapsed();
            }
            elapsed
        });
    });
    group.bench_function(
        "open_read_validate_first_pages_and_binary_frame",
        |bencher| {
            bencher.iter_custom(|iterations| {
                let mut elapsed = Duration::ZERO;
                for _ in 0..iterations {
                    let start = Instant::now();
                    let bytes = DocumentStorage
                        .read_file_bytes(&document.path)
                        .unwrap_or_else(|error| panic!("无法读取性能文档：{error}"));
                    let (mut session, first) = DocumentSessionService::prepare_open_frames(
                        &bytes,
                        &document.path,
                        1,
                        None,
                    )
                    .unwrap_or_else(|error| panic!("无法准备首屏：{error}"));
                    elapsed += start.elapsed();
                    black_box((
                        first.metadata.len(),
                        first.pages.len(),
                        first.paragraph_batches.len(),
                    ));
                    let mut pending = first.has_more_pages;
                    while pending {
                        match session
                            .view_mut()
                            .poll_open_layout()
                            .unwrap_or_else(|error| panic!("后台补页失败：{error}"))
                        {
                            caret_app::document_session::OpenLayoutPoll::Complete(frames) => {
                                black_box(frames.pages.len());
                                pending = false;
                            }
                            caret_app::document_session::OpenLayoutPoll::Pending => {
                                std::thread::sleep(Duration::from_millis(2));
                            }
                            caret_app::document_session::OpenLayoutPoll::Idle => pending = false,
                        }
                    }
                }
                elapsed
            });
        },
    );
    group.finish();

    let mut group = criterion.benchmark_group("rust/cdoc_edit");
    group.bench_function("delete_one_grapheme_and_build_snapshot", |bencher| {
        let mut session = prepare_session(&document.path);
        let grapheme = place_caret_after_first_grapheme(&mut session, target_paragraph_index);
        bencher.iter_custom(|iterations| {
            let mut elapsed = Duration::ZERO;
            for _ in 0..iterations {
                let start = Instant::now();
                let response = session
                    .view_mut()
                    .delete_backward_json()
                    .unwrap_or_else(|error| panic!("删除长文档字符失败：{error}"));
                elapsed += start.elapsed();
                black_box(response.len());
                session
                    .view_mut()
                    .insert_text_json(grapheme.clone())
                    .unwrap_or_else(|error| panic!("恢复性能文档字符失败：{error}"));
            }
            elapsed
        });
    });
    group.finish();
}

criterion_group!(benches, benchmark_open_and_delete);
criterion_main!(benches);
