//! 采集 Miri 分片计时，并只从同一提交的完整成功报告刷新权重。

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::{AppSelection, DEFAULT_MIRI_SECONDS, app_test_listing};
use crate::paths::repository_root;

pub(super) struct ShardReport {
    pub(super) path: String,
    pub(super) run_id: String,
}

#[derive(Debug)]
struct ParsedTimings {
    report_set: String,
    revision: String,
    weights: HashMap<String, u32>,
}

pub(super) fn app_ignored_test_names() -> Result<HashSet<String>, Box<dyn Error>> {
    let mut args = super::APP_TEST_ARGS.to_vec();
    args.extend(["--", "--list", "--ignored"]);
    let output = super::miri_command(&args)?.output()?;
    if !output.status.success() {
        return Err(format!(
            "Miri 忽略测试列表读取失败：{}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .map(str::to_owned)
        .collect())
}

pub(super) fn update_weights(report_directory: &str) -> Result<(), Box<dyn Error>> {
    let root = repository_root()?;
    let listing = app_test_listing()?;
    let expected: HashSet<String> = listing
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .map(str::to_owned)
        .collect();
    if expected.is_empty() {
        return Err("Miri 测试列表为空，拒绝更新权重".into());
    }
    let expected_ignored = app_ignored_test_names()?;

    let directory = std::path::Path::new(report_directory);
    let mut report_contents = Vec::with_capacity(12);
    for index in 1..=12 {
        let filename = format!("shard-{index}.tsv");
        let flat_path = directory.join(&filename);
        let path = if flat_path.is_file() {
            flat_path
        } else {
            let mut matches = fs::read_dir(directory)?
                .filter_map(Result::ok)
                .map(|entry| entry.path().join(&filename))
                .filter(|candidate| candidate.is_file());
            let candidate = matches.next().ok_or_else(|| {
                format!("Miri shard {index}/12 报告缺失：{}", flat_path.display())
            })?;
            if matches.next().is_some() {
                return Err(format!("Miri shard {index}/12 报告存在多个候选文件").into());
            }
            candidate
        };
        report_contents.push(
            fs::read_to_string(&path)
                .map_err(|error| format!("读取 Miri shard {index}/12 报告失败：{error}"))?,
        );
    }
    let timings = parse_shard_reports(&report_contents, &expected, &expected_ignored)?;
    let current_revision = revision()?;
    if timings.revision != current_revision {
        return Err(format!(
            "Miri shard reports were produced at revision {}, current revision is {current_revision}",
            timings.revision
        )
        .into());
    }

    let mut rows: Vec<_> = timings.weights.into_iter().collect();
    rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let mut output = format!(
        "# 测试实测秒数和 libtest 名称，12 个成功 Miri 分片；report-set={} revision={}。新测试缺少权重时回退到 {DEFAULT_MIRI_SECONDS} 秒。\n",
        timings.report_set, timings.revision
    );
    for (test, seconds) in rows {
        output.push_str(&format!("{seconds}\t{test}\n"));
    }
    let destination = root.join("crates/caret-xtask/src/miri_test_weights.tsv");
    write_atomically(&destination, output.as_bytes())
}

fn parse_shard_reports(
    reports: &[String],
    expected: &HashSet<String>,
    expected_ignored: &HashSet<String>,
) -> Result<ParsedTimings, Box<dyn Error>> {
    if reports.len() != 12 {
        return Err(format!(
            "需要 12 个成功的 Miri shard 报告，实际为 {} 个",
            reports.len()
        )
        .into());
    }
    let mut report_set: Option<String> = None;
    let mut report_revision: Option<String> = None;
    let mut seen = HashSet::new();
    let mut weights = HashMap::new();
    for (offset, content) in reports.iter().enumerate() {
        let index = offset + 1;
        let mut lines = content.lines();
        let header = lines.next().ok_or("Miri shard 报告为空")?;
        let fields: Vec<_> = header.split('\t').collect();
        if fields.len() != 5 || fields[0] != "# caret-miri-shard-v1" {
            return Err(format!("Miri shard {index}/12 报告头格式无效").into());
        }
        if fields[3].parse::<usize>()? != index || fields[4].parse::<usize>()? != 12 {
            return Err(format!("Miri shard {index}/12 报告的分片身份不匹配").into());
        }
        if fields[1].is_empty() || fields[2].is_empty() {
            return Err(format!("Miri shard {index}/12 缺少 run ID 或 revision").into());
        }
        let run_id = fields[1].to_owned();
        let revision = fields[2].to_owned();
        if report_set.get_or_insert(run_id.clone()) != &run_id
            || report_revision.get_or_insert(revision.clone()) != &revision
        {
            return Err("Miri shard 报告必须来自同一 report-set 和 revision".into());
        }
        let mut report_count = 0usize;
        for line in lines {
            let fields: Vec<_> = line.split('\t').collect();
            if fields.len() != 3 {
                return Err(format!("Miri shard {index}/12 报告行格式无效").into());
            }
            let seconds = fields[0].parse::<u32>()?;
            let status = fields[1];
            let test = fields[2];
            let expected_status = if expected_ignored.contains(test) {
                ("ignored", 0)
            } else {
                ("ok", 1)
            };
            if test.is_empty()
                || !expected.contains(test)
                || status != expected_status.0
                || (expected_status.1 == 0 && seconds != 0)
                || (expected_status.1 == 1 && seconds == 0)
            {
                return Err(format!("Miri shard {index}/12 包含无效测试状态或耗时：{test}").into());
            }
            if !seen.insert(test.to_owned()) {
                return Err(format!("Miri 测试重复出现在多个报告中：{test}").into());
            }
            weights.insert(test.to_owned(), seconds);
            report_count += 1;
        }
        if report_count == 0 {
            return Err(format!("Miri shard {index}/12 报告没有测试记录").into());
        }
    }
    if &seen != expected {
        let missing = expected
            .difference(&seen)
            .next()
            .map(String::as_str)
            .unwrap_or("<未知>");
        return Err(format!("Miri shard 报告未覆盖全部测试；缺少：{missing}").into());
    }
    Ok(ParsedTimings {
        report_set: report_set.ok_or("Miri 报告缺少 report-set")?,
        revision: report_revision.ok_or("Miri 报告缺少 revision")?,
        weights,
    })
}

pub(super) fn run_shard_with_report(
    mut command: Command,
    report: &ShardReport,
    index: usize,
    count: usize,
    expected_names: &[&str],
    expected_ignored: &HashSet<String>,
) -> Result<String, Box<dyn Error>> {
    // 串行接收 libtest 事件，及时显示未结束用例，并按逐例执行秒数生成权重。
    command
        .args([
            "--test-threads=1",
            "--format=json",
            "-Z",
            "unstable-options",
        ])
        .stdout(Stdio::piped());
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().ok_or("Miri stdout 未能捕获")?;
    let mut starts = HashMap::new();
    let mut results = HashMap::new();
    for line in BufReader::new(stdout).lines() {
        let line = line?;
        if let Ok(event) = serde_json::from_str::<serde_json::Value>(&line)
            && event["type"] == "test"
        {
            let name = event["name"].as_str().unwrap_or_default();
            match event["event"].as_str() {
                Some("started") => {
                    eprintln!("Miri test started: {name}");
                    starts.insert(name.to_owned(), Instant::now());
                }
                Some("ok") => {
                    let started = starts.remove(name);
                    let seconds = event["exec_time"]
                        .as_f64()
                        .map(|time| time.ceil() as u32)
                        .or_else(|| started.map(|start| duration_seconds(start.elapsed())));
                    if let Some(seconds) = seconds {
                        results.insert(name.to_owned(), (seconds.max(1), "ok"));
                    }
                }
                Some("ignored") => {
                    starts.remove(name);
                    results.insert(name.to_owned(), (0, "ignored"));
                }
                Some("failed") => {
                    starts.remove(name);
                    eprintln!("Miri test did not pass: {name}");
                }
                _ => {}
            }
        }
        println!("{line}");
        let _ = std::io::stdout().flush();
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(format!(
            "Miri caret-app shard {index}/{count} 失败（退出码 {:?}）",
            status.code()
        )
        .into());
    }

    let expected: HashSet<_> = expected_names.iter().copied().collect();
    let actual: HashSet<_> = results.keys().map(String::as_str).collect();
    if results.len() != expected_names.len() || actual != expected {
        return Err(format!(
            "Miri shard {index}/{count} 未获得完整测试计时：期望 {} 项，记录 {} 项",
            expected_names.len(),
            results.len()
        )
        .into());
    }
    for name in expected_names {
        let is_ignored = expected_ignored.contains(*name);
        if results.get(*name).map(|result| result.1)
            != Some(if is_ignored { "ignored" } else { "ok" })
        {
            return Err(
                format!("Miri shard {index}/{count} 测试状态与忽略清单不符：{name}").into(),
            );
        }
    }
    let mut rows: Vec<_> = results.into_iter().collect();
    rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(serialize_shard_report(
        report,
        index,
        count,
        &revision()?,
        rows,
    ))
}

fn serialize_shard_report(
    report: &ShardReport,
    index: usize,
    count: usize,
    revision: &str,
    rows: Vec<(String, (u32, &'static str))>,
) -> String {
    let mut contents = format!(
        "# caret-miri-shard-v1\t{}\t{revision}\t{index}\t{count}\n",
        report.run_id
    );
    for (test, (seconds, status)) in rows {
        contents.push_str(&format!("{seconds}\t{status}\t{test}\n"));
    }
    contents
}

pub(super) fn publish_shard_report(path: &str, contents: &str) -> Result<(), Box<dyn Error>> {
    write_atomically(std::path::Path::new(path), contents.as_bytes())
}

fn write_atomically(path: &std::path::Path, contents: &[u8]) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let temporary = path.with_extension(format!("tmp-{}-{nonce}", std::process::id()));
    let mut created = false;
    let result = (|| -> Result<(), Box<dyn Error>> {
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        created = true;
        output.write_all(contents)?;
        output.sync_all()?;
        drop(output);
        fs::rename(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() && created {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn duration_seconds(duration: Duration) -> u32 {
    duration.as_secs_f64().ceil().max(1.0).min(u32::MAX as f64) as u32
}

fn revision() -> Result<String, Box<dyn Error>> {
    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repository_root()?)
        .output()?;
    if !output.status.success() {
        return Err("读取 Miri report revision 失败".into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

pub(super) fn remove_stale_report(selection: &AppSelection) -> Result<(), Box<dyn Error>> {
    let AppSelection::Shard {
        report: Some(report),
        ..
    } = selection
    else {
        return Ok(());
    };
    let path = std::path::Path::new(&report.path);
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_reports() -> (Vec<String>, HashSet<String>, HashSet<String>) {
        let mut reports = Vec::new();
        let mut expected = HashSet::new();
        let mut ignored = HashSet::new();
        for index in 1..=12 {
            let test = format!("test_{index}");
            expected.insert(test.clone());
            let (seconds, status) = if index == 1 {
                ignored.insert(test.clone());
                (0, "ignored")
            } else {
                (index, "ok")
            };
            reports.push(format!(
                "# caret-miri-shard-v1\trun-1\trevision-1\t{index}\t12\n{seconds}\t{status}\t{test}\n"
            ));
        }
        (reports, expected, ignored)
    }

    #[test]
    fn shard_reports_require_complete_unique_passing_inputs() -> Result<(), Box<dyn Error>> {
        let (reports, expected, ignored) = synthetic_reports();
        let parsed = parse_shard_reports(&reports, &expected, &ignored)?;
        assert_eq!(parsed.weights.len(), 12);
        assert_eq!(parsed.weights["test_1"], 0);

        let mut partial = reports.clone();
        partial.pop();
        assert!(parse_shard_reports(&partial, &expected, &ignored).is_err());

        let mut duplicate = reports.clone();
        duplicate[1] = duplicate[1].replace("test_2", "test_1");
        assert!(parse_shard_reports(&duplicate, &expected, &ignored).is_err());

        let mut mixed = reports.clone();
        mixed[1] = mixed[1].replace("run-1", "run-2");
        assert!(parse_shard_reports(&mixed, &expected, &ignored).is_err());

        let mut failed = reports.clone();
        failed[4] = failed[4].replace("ok", "failed");
        assert!(parse_shard_reports(&failed, &expected, &ignored).is_err());

        let mut wrong_ignore_status = reports;
        wrong_ignore_status[0] = wrong_ignore_status[0].replace("0\tignored", "1\tok");
        assert!(parse_shard_reports(&wrong_ignore_status, &expected, &ignored).is_err());
        Ok(())
    }

    #[test]
    fn shard_report_is_written_as_one_complete_file() -> Result<(), Box<dyn Error>> {
        let path = std::env::temp_dir().join(format!(
            "caret-miri-report-{}-{}.tsv",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let report = ShardReport {
            path: path.to_string_lossy().into_owned(),
            run_id: "run-1".to_owned(),
        };
        let contents = serialize_shard_report(
            &report,
            1,
            12,
            "revision-1",
            vec![
                ("ignored_test".to_owned(), (0, "ignored")),
                ("passed_test".to_owned(), (4, "ok")),
            ],
        );
        write_atomically(&path, contents.as_bytes())?;
        let content = fs::read_to_string(&path)?;
        assert!(content.starts_with("# caret-miri-shard-v1\trun-1\trevision-1\t1\t12\n"));
        assert!(content.contains("0\tignored\tignored_test\n"));
        assert!(content.contains("4\tok\tpassed_test\n"));
        fs::remove_file(path)?;
        Ok(())
    }

    #[test]
    fn stale_report_is_removed_before_a_shard_without_later_removing_new_output()
    -> Result<(), Box<dyn Error>> {
        let path = std::env::temp_dir().join(format!(
            "caret-miri-stale-report-{}-{}.tsv",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::write(&path, "stale")?;
        let selection = AppSelection::Shard {
            index: 1,
            count: 12,
            report: Some(ShardReport {
                path: path.to_string_lossy().into_owned(),
                run_id: "run-1".to_owned(),
            }),
        };
        remove_stale_report(&selection)?;
        assert!(!path.exists());
        fs::write(&path, "a concurrent successful report")?;
        assert_eq!(fs::read_to_string(&path)?, "a concurrent successful report");
        fs::remove_file(path)?;
        Ok(())
    }

    #[test]
    fn failed_atomic_replace_keeps_the_existing_destination() -> Result<(), Box<dyn Error>> {
        let parent = std::env::temp_dir().join(format!(
            "caret-miri-atomic-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir_all(&parent)?;
        let destination = parent.join("existing.tsv");
        fs::create_dir(&destination)?;
        assert!(write_atomically(&destination, b"replacement").is_err());
        assert!(destination.is_dir());
        assert_eq!(fs::read_dir(&parent)?.count(), 1);
        fs::remove_dir_all(parent)?;
        Ok(())
    }

    #[test]
    fn report_fallback_rounds_elapsed_time_up() {
        assert_eq!(duration_seconds(Duration::ZERO), 1);
        assert_eq!(duration_seconds(Duration::from_millis(1)), 1);
        assert_eq!(duration_seconds(Duration::from_millis(1_001)), 2);
    }
}
