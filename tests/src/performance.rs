//! 手动性能基准分发；各 suite 仅由 nightly 运行，不设置耗时门禁。

use std::error::Error;
use std::process::Command;

#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    suite: Suite,
    samples: Option<u32>,
    shard: Option<Shard>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shard {
    index: usize,
    total: usize,
}

impl Shard {
    fn parse(spec: &str) -> Result<Self, String> {
        let (index, total) = spec
            .split_once('/')
            .ok_or_else(|| format!("--shard 格式须为 <序号>/<总数>，收到：{spec}"))?;
        let index = index
            .parse::<usize>()
            .map_err(|_| format!("--shard 序号无效：{spec}"))?;
        let total = total
            .parse::<usize>()
            .map_err(|_| format!("--shard 总数无效：{spec}"))?;
        if total == 0 || index == 0 || index > total {
            return Err(format!("--shard 超出有效范围 1..={total}：{spec}"));
        }
        Ok(Self { index, total })
    }
}

/// Cargo 包名、基准目标和墙钟秒数，取自 Nightly 47078099822（2026-12-03）的目标运行日志。
/// 权重包括基准准备和 Criterion 测量时间，编译和 runner 排队另计。
const RUST_CPU_BENCHES: &[(&str, &str, u32)] = &[
    ("caret-engine", "novel_document_criterion", 65),
    ("caret-app", "document_view_input_criterion", 106),
    ("caret-app", "document_open_delete_criterion", 97),
    ("caret-layout", "layout_criterion", 91),
    ("caret-engine", "table_layout_criterion", 55),
    ("caret-app", "document_history_save_criterion", 210),
    ("caret-engine", "math_edit_criterion", 170),
    ("caret-engine", "document_position_criterion", 20),
    ("caret-dsl-core", "dsl_core_criterion", 29),
];

const MILLION_CHARACTER_BENCHES: &[&str] = &[
    "document_history_save_criterion",
    "novel_document_criterion",
    "document_open_delete_criterion",
];

fn rust_cpu_benches_for_shard(shard: Option<Shard>) -> Vec<(&'static str, &'static str)> {
    let mut benches = RUST_CPU_BENCHES.to_vec();
    let Some(Shard { index, total }) = shard else {
        return benches
            .into_iter()
            .map(|(package, target, _)| (package, target))
            .collect();
    };
    let shard_count = total.min(benches.len());
    if index > shard_count {
        return Vec::new();
    }
    // 百万字夹具先分到不同 runner，再按实测耗时将其他目标放入最短分片。
    benches.sort_by_key(|&(_, target, duration)| {
        (
            !MILLION_CHARACTER_BENCHES.contains(&target),
            std::cmp::Reverse(duration),
        )
    });
    let mut shard_durations = vec![0; shard_count];
    let mut selected = Vec::new();
    for (package, target, duration) in benches {
        let Some((shard_index, shard_duration)) = shard_durations
            .iter_mut()
            .enumerate()
            .min_by_key(|(_, elapsed)| **elapsed)
        else {
            break;
        };
        *shard_duration += duration;
        if shard_index + 1 == index {
            selected.push((package, target));
        }
    }
    selected
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Suite {
    #[default]
    RustCpu,
    QtCpu,
    QtGpu,
}

impl Options {
    fn parse(arguments: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut arguments = arguments.into_iter();
        match arguments.next().as_deref() {
            None | Some("cpu") => options.suite = Suite::RustCpu,
            Some("rust") => match arguments.next().as_deref() {
                Some("cpu") => options.suite = Suite::RustCpu,
                Some(other) => return Err(format!("未知 Rust 性能 suite：{other}")),
                None => return Err("Rust 性能 suite 必须指定 cpu".into()),
            },
            Some("qt") => match arguments.next().as_deref() {
                Some("cpu") => options.suite = Suite::QtCpu,
                Some("gpu") => options.suite = Suite::QtGpu,
                Some(other) => return Err(format!("未知 Qt 性能 suite：{other}")),
                None => return Err("Qt 性能 suite 必须指定 cpu 或 gpu".into()),
            },
            Some(other) => return Err(format!("未知性能 suite：{other}")),
        }
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "--samples" if options.samples.is_none() => {
                    let value = arguments.next().ok_or("--samples 缺少次数")?;
                    let samples = value
                        .parse::<u32>()
                        .map_err(|_| "--samples 必须为至少 10 的整数")?;
                    // Criterion 要求 sample-size 至少为 10，提前返回可定位的参数错误。
                    if samples < 10 {
                        return Err("--samples 必须至少为 10".into());
                    }
                    options.samples = Some(samples);
                }
                "--shard" if options.shard.is_none() => {
                    let value = arguments.next().ok_or("--shard 缺少分片规格")?;
                    options.shard = Some(Shard::parse(&value)?);
                }
                _ => return Err(format!("未知或重复参数：{argument}")),
            }
        }
        if options.shard.is_some() && options.suite != Suite::RustCpu {
            return Err("--shard 仅用于 Rust CPU 性能基准".into());
        }
        Ok(options)
    }
}

pub(super) fn run(arguments: Vec<String>) -> Result<(), Box<dyn Error>> {
    if arguments == ["--help"] {
        println!(
            "cargo performance [rust cpu | qt cpu | qt gpu] [--samples N] [--shard K/N]\n运行独立 CPU/GPU 基准；默认 rust cpu。Rust Criterion 样本数 N 至少为 10。"
        );
        return Ok(());
    }
    let options = Options::parse(arguments)?;
    match options.suite {
        Suite::RustCpu => run_rust_cpu(options.samples, options.shard),
        Suite::QtCpu => run_qt(options.samples, false),
        Suite::QtGpu => run_qt(options.samples, true),
    }
}

fn run_rust_cpu(samples: Option<u32>, shard: Option<Shard>) -> Result<(), Box<dyn Error>> {
    let benches = rust_cpu_benches_for_shard(shard);
    if benches.is_empty() {
        println!("当前分片未分配 Rust CPU 基准，跳过执行");
        return Ok(());
    }
    let mut command = Command::new("cargo");
    command.args(["bench", "--locked"]);
    for (package, bench) in &benches {
        command.args(["--package", package, "--bench", bench]);
    }
    command
        .arg("--target-dir")
        .arg(crate::paths::target_root())
        .current_dir(crate::paths::repository_root()?)
        .args(["--", "--noplot"]);
    if let Some(samples) = samples {
        command.args(["--sample-size", &samples.to_string()]);
    }
    crate::command::run("Rust CPU Criterion benchmarks", command)
}

fn run_qt(samples: Option<u32>, gpu: bool) -> Result<(), Box<dyn Error>> {
    let repository_root = crate::paths::repository_root()?;
    let mut launcher = Command::new("cargo");
    launcher
        .args(["build", "--locked", "--release", "-p", "caret-launcher"])
        .env("CARET_ENABLE_PERFORMANCE", "1")
        .current_dir(repository_root);
    crate::command::run("Release Qt performance prerequisites", launcher)?;
    if gpu && cfg!(target_os = "linux") {
        verify_qt_xcb_runtime_dependencies()?;
    }

    let native_dir = crate::paths::target_root().join("native").join("release");
    let target = if gpu {
        "caret_qt_gpu_benchmark"
    } else {
        "caret_qt_cpu_benchmark"
    };
    let mut build = Command::new(caret_build::resolve_cmake()?);
    build.args(["--build"]).arg(&native_dir).args([
        "--config",
        "Release",
        "--target",
        target,
        "--parallel",
    ]);
    build
        .envs(caret_build::native_test_env(env!("CARET_TEST_HOST"))?)
        .current_dir(&native_dir);
    crate::command::run("Qt headless performance benchmark build", build)?;

    let binary = native_dir
        .join("canvas")
        .join(caret_build::exe_name(target));
    if !binary.is_file() {
        return Err(format!("Qt 性能基准不存在：{}", binary.display()).into());
    }
    let mut benchmark = Command::new(binary);
    benchmark
        .arg(if gpu { "gpu" } else { "cpu" })
        .envs(caret_build::native_test_env(env!("CARET_TEST_HOST"))?)
        .current_dir(repository_root);
    if !gpu {
        benchmark.env("QT_QPA_PLATFORM", "offscreen");
    }
    if let Some(samples) = samples {
        benchmark.args(["--samples", &samples.to_string()]);
    }
    crate::command::run(
        if gpu {
            "Qt headless GPU benchmark"
        } else {
            "Qt CPU benchmark"
        },
        benchmark,
    )
}

/// 在 Linux GPU 基准启动前报告 Qt xcb 插件缺失的系统动态库。
fn verify_qt_xcb_runtime_dependencies() -> Result<(), Box<dyn Error>> {
    let plugin = caret_build::toolchain_root()?.join("qt/staging/plugins/platforms/libqxcb.so");
    if !plugin.is_file() {
        return Err(format!("Qt xcb 平台插件不存在：{}", plugin.display()).into());
    }
    let output = Command::new("ldd").arg(&plugin).output()?;
    if !output.status.success() {
        return Err(format!(
            "无法检查 Qt xcb 插件依赖：{}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let report = String::from_utf8_lossy(&output.stdout);
    if report.lines().any(|line| line.contains("not found")) {
        return Err(format!("Qt xcb 插件缺少系统动态库：\n{report}").into());
    }
    println!("Qt xcb runtime dependencies: all resolved");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        MILLION_CHARACTER_BENCHES, Options, RUST_CPU_BENCHES, Shard, Suite,
        rust_cpu_benches_for_shard,
    };
    use std::collections::BTreeSet;

    #[test]
    fn accepts_default_cpu_and_criterion_sample_count() -> Result<(), String> {
        assert_eq!(Options::parse(vec![])?, Options::default());
        assert_eq!(Options::parse(vec!["cpu".into()])?, Options::default());
        assert_eq!(
            Options::parse(["rust", "cpu"].map(str::to_owned).to_vec())?,
            Options::default()
        );
        assert_eq!(
            Options::parse(["qt", "gpu"].map(str::to_owned).to_vec())?.suite,
            Suite::QtGpu
        );
        assert_eq!(
            Options::parse(["cpu", "--samples", "31"].map(str::to_owned).to_vec())?,
            Options {
                samples: Some(31),
                ..Options::default()
            }
        );
        assert_eq!(
            Options::parse(
                ["rust", "cpu", "--shard", "2/3"]
                    .map(str::to_owned)
                    .to_vec()
            )?,
            Options {
                shard: Some(Shard { index: 2, total: 3 }),
                ..Options::default()
            }
        );
        Ok(())
    }

    #[test]
    fn rejects_unavailable_suites_and_invalid_sample_counts() {
        for arguments in [
            vec!["all"],
            vec!["support"],
            vec!["gpu"],
            vec!["cpu", "cpu"],
            vec!["qt", "cpu", "gpu"],
            vec!["rust", "gpu"],
            vec!["qt"],
            vec!["--samples", "0"],
            vec!["--samples", "9"],
            vec!["--samples", "bad"],
            vec!["--samples"],
            vec!["--samples", "10", "--samples", "20"],
            vec!["--shard"],
            vec!["--shard", "0/3"],
            vec!["--shard", "4/3"],
            vec!["--shard", "1/0"],
            vec!["--shard", "invalid"],
            vec!["--shard", "1/3", "--shard", "2/3"],
            vec!["qt", "cpu", "--shard", "1/3"],
            vec!["--project", "example.caret"],
            vec!["--presentation"],
        ] {
            assert!(Options::parse(arguments.into_iter().map(str::to_owned).collect()).is_err());
        }
    }

    #[test]
    fn three_shards_cover_all_rust_cpu_benchmarks_disjointly() -> Result<(), String> {
        let mut union = BTreeSet::new();
        for index in 1..=3 {
            let benches = rust_cpu_benches_for_shard(Some(Shard { index, total: 3 }));
            assert!(!benches.is_empty(), "shard {index}/3 不应为空");
            for bench in benches {
                assert!(union.insert(bench), "基准 {} 在多个分片重复", bench.1);
            }
        }
        assert_eq!(
            union,
            rust_cpu_benches_for_shard(None).into_iter().collect()
        );
        Ok(())
    }

    #[test]
    fn three_shards_split_the_million_character_benchmarks() {
        for index in 1..=3 {
            let benches = rust_cpu_benches_for_shard(Some(Shard { index, total: 3 }));
            assert_eq!(
                benches
                    .iter()
                    .filter(|(_, bench)| MILLION_CHARACTER_BENCHES.contains(bench))
                    .count(),
                1,
                "shard {index}/3: {benches:?}",
            );
        }
    }

    #[test]
    fn weighted_shards_keep_the_predicted_wall_times_close() {
        let weights: std::collections::BTreeMap<_, _> = RUST_CPU_BENCHES
            .iter()
            .map(|&(package, target, duration)| ((package, target), duration))
            .collect();
        let durations = [1, 2, 3].map(|index| {
            rust_cpu_benches_for_shard(Some(Shard { index, total: 3 }))
                .into_iter()
                .map(|bench| weights[&bench])
                .sum::<u32>()
        });
        let [shortest, _, longest] = {
            let mut sorted = durations;
            sorted.sort_unstable();
            sorted
        };
        assert!(longest - shortest <= 150, "{durations:?}");
    }
}
