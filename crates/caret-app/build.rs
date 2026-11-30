//! 编译期预求值内置主题 .pa 资源，供 Miri 替身与一致性测试消费。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use caret_dsl_core::{EvaluatedValue, evaluate_theme, evaluate_variables};

fn write_value(out: &mut String, value: &EvaluatedValue) -> Result<(), Box<dyn Error>> {
    match value {
        EvaluatedValue::Bool(flag) => write!(out, "EvaluatedValue::Bool({flag})")?,
        EvaluatedValue::Int(number) => write!(out, "EvaluatedValue::Int({number}_i64)")?,
        EvaluatedValue::Real(number) => {
            if !number.is_finite() {
                return Err("内置主题包含非有限浮点数".into());
            }
            write!(out, "EvaluatedValue::Real({number:?}_f64)")?;
        }
        EvaluatedValue::String(text) => write!(out, "EvaluatedValue::String({text:?}.to_owned())")?,
        EvaluatedValue::Resource(text) => {
            write!(out, "EvaluatedValue::Resource({text:?}.to_owned())")?;
        }
    }
    Ok(())
}

fn write_entries<'a>(
    out: &mut String,
    entries: impl Iterator<Item = (&'a str, &'a EvaluatedValue)>,
) -> Result<(), Box<dyn Error>> {
    for (key, value) in entries {
        write!(out, "        ({key:?}, ")?;
        write_value(out, value)?;
        writeln!(out, "),")?;
    }
    Ok(())
}

fn read_theme(themes_dir: &Path, filename: &str) -> Result<String, Box<dyn Error>> {
    let path = themes_dir.join(filename);
    println!("cargo:rerun-if-changed={}", path.display());
    Ok(fs::read_to_string(&path)?)
}

fn main() -> Result<(), Box<dyn Error>> {
    let manifest_dir = PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").ok_or("Cargo 未设置 CARGO_MANIFEST_DIR")?,
    );
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").ok_or("Cargo 未设置 OUT_DIR")?);
    let themes_dir = manifest_dir
        .parent()
        .and_then(Path::parent)
        .ok_or("caret-app 必须位于工作区 crates/ 目录")?
        .join("qml")
        .join("Themes");

    let gui_source = read_theme(&themes_dir, "gui-default.pa")?;
    let light_source = read_theme(&themes_dir, "light.pa")?;
    let dark_source = read_theme(&themes_dir, "dark.pa")?;

    let gui = evaluate_variables(&gui_source).map_err(|diag| diag.to_string())?;
    let light = evaluate_theme(&light_source).map_err(|diag| diag.to_string())?;
    let dark = evaluate_theme(&dark_source).map_err(|diag| diag.to_string())?;

    let mut generated = String::from(
        "pub(super) fn prebuilt_baseline_entries() -> Vec<(&'static str, EvaluatedValue)> {\n    vec![\n",
    );
    write_entries(&mut generated, gui.iter())?;
    generated.push_str(
        "    ]\n}\n\npub(super) fn prebuilt_theme_entries() -> Vec<(&'static str, Vec<(&'static str, EvaluatedValue)>)> {\n    vec![\n        (\"light\", vec![\n",
    );
    write_entries(&mut generated, light.iter())?;
    generated.push_str("        ]),\n        (\"dark\", vec![\n");
    write_entries(&mut generated, dark.iter())?;
    generated.push_str("        ]),\n    ]\n}\n");

    fs::write(out_dir.join("miri_builtin_themes.rs"), generated)?;
    Ok(())
}
