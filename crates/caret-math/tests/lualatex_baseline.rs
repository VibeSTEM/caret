//! 使用固定 LuaLaTeX 基线逐项校验数学盒度量（归一化宽高深，单位 em）。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use caret_math::layout::{MathFont, MathStyle, layout_align, layout_math};
use caret_math::{MathFragment, MathInputKind};
use serde_json::Value;
use std::path::Path;

#[test]
fn math_layout_metrics_match_lualatex_baseline() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixture_dir = manifest_dir.join("../../tests/fixtures/math-lualatex");
    let corpus: Value = serde_json::from_str(
        &std::fs::read_to_string(fixture_dir.join("corpus.json"))
            .unwrap_or_else(|error| panic!("failed to read corpus.json: {error}")),
    )
    .unwrap_or_else(|error| panic!("failed to parse corpus.json: {error}"));
    let baseline: Value = serde_json::from_str(
        &std::fs::read_to_string(fixture_dir.join("baseline-lualatex.json"))
            .unwrap_or_else(|error| panic!("failed to read baseline-lualatex.json: {error}")),
    )
    .unwrap_or_else(|error| panic!("failed to parse baseline-lualatex.json: {error}"));

    assert_eq!(
        corpus["fontSha256"], baseline["fontSha256"],
        "baseline and corpus must reference the exact same font hash"
    );
    assert_eq!(
        corpus["fontSizePt"], baseline["fontSizePt"],
        "baseline and corpus must reference the exact same font size"
    );
    let font_size_pt = corpus["fontSizePt"]
        .as_f64()
        .unwrap_or_else(|| panic!("corpus fontSizePt must be a number"));
    let font = MathFont::from_static(include_bytes!(
        "../../../resources/fonts/math/stix-two-math/STIXTwoMath-Regular.otf"
    ))
    .unwrap_or_else(|error| panic!("failed to load MathFont: {error}"));
    let cases = corpus["cases"]
        .as_array()
        .unwrap_or_else(|| panic!("corpus cases must be an array"));
    let metrics = baseline["metrics"]
        .as_object()
        .unwrap_or_else(|| panic!("baseline metrics must be an object"));
    assert_eq!(
        cases.len(),
        metrics.len(),
        "baseline metrics count must match corpus cases count"
    );

    let mut failures = Vec::new();
    for case in cases {
        let id = case["id"].as_str().unwrap_or_default();
        let kind_name = case["kind"].as_str().unwrap_or_default();
        let tex = case["tex"].as_str().unwrap_or_default();
        let w_tol = case["widthTolEm"].as_f64().unwrap_or(0.0);
        let h_tol = case["heightTolEm"].as_f64().unwrap_or(0.0);
        let d_tol = case["depthTolEm"].as_f64().unwrap_or(0.0);
        let expected = metrics
            .get(id)
            .unwrap_or_else(|| panic!("missing baseline metric for `{id}`"));
        let exp_w = expected["widthEm"].as_f64().unwrap_or(0.0);
        let exp_h = expected["heightEm"].as_f64().unwrap_or(0.0);
        let exp_d = expected["depthEm"].as_f64().unwrap_or(0.0);

        let layout = match kind_name {
            "inline" => {
                let fragment = MathFragment::parse(tex, MathInputKind::Inline)
                    .unwrap_or_else(|error| panic!("parse failed for `{id}`: {error}"));
                let caret_math::ParsedMath::Tree(tree) = fragment.into_math() else {
                    panic!("expected MathTree for `{id}`");
                };
                layout_math(&font, &tree.root, font_size_pt, MathStyle::Inline)
                    .unwrap_or_else(|error| panic!("layout failed for `{id}`: {error}"))
            }
            "equation" => {
                let fragment = MathFragment::parse(tex, MathInputKind::Equation)
                    .unwrap_or_else(|error| panic!("parse failed for `{id}`: {error}"));
                let caret_math::ParsedMath::Tree(tree) = fragment.into_math() else {
                    panic!("expected MathTree for `{id}`");
                };
                layout_math(&font, &tree.root, font_size_pt, MathStyle::Display)
                    .unwrap_or_else(|error| panic!("layout failed for `{id}`: {error}"))
            }
            "align" => {
                let fragment = MathFragment::parse(tex, MathInputKind::Align)
                    .unwrap_or_else(|error| panic!("parse failed for `{id}`: {error}"));
                let caret_math::ParsedMath::Align(align) = fragment.into_math() else {
                    panic!("expected Align for `{id}`");
                };
                layout_align(&font, &align, font_size_pt)
                    .unwrap_or_else(|error| panic!("layout failed for `{id}`: {error}"))
            }
            other => panic!("unsupported kind `{other}` for `{id}`"),
        };

        let act_w = layout.width / font_size_pt;
        let act_h = layout.ascent / font_size_pt;
        let act_d = layout.descent / font_size_pt;
        let dw = act_w - exp_w;
        let dh = act_h - exp_h;
        let dd = act_d - exp_d;
        let exceeds_target = dw.abs() > w_tol || dh.abs() > h_tol || dd.abs() > d_tol;
        if let Some(gap) = case.get("knownGap").and_then(Value::as_object) {
            let gw = gap["widthGuardEm"].as_f64().unwrap_or(w_tol);
            let gh = gap["heightGuardEm"].as_f64().unwrap_or(h_tol);
            let gd = gap["depthGuardEm"].as_f64().unwrap_or(d_tol);
            let reason = gap["reason"].as_str().unwrap_or("documented gap");
            eprintln!(
                "{id:24} W={act_w:.3}/{exp_w:.3} (Δ{dw:+.3}, tol {w_tol:.2})  H={act_h:.3}/{exp_h:.3} (Δ{dh:+.3}, tol {h_tol:.2})  D={act_d:.3}/{exp_d:.3} (Δ{dd:+.3}, tol {d_tol:.2})  [KNOWN GAP: {reason}]"
            );
            if dw.abs() > gw || dh.abs() > gh || dd.abs() > gd {
                failures.push(format!(
                    "{id} (knownGap regressed): dw={dw:+.3} (guard {gw:.2}), dh={dh:+.3} (guard {gh:.2}), dd={dd:+.3} (guard {gd:.2})"
                ));
            }
            continue;
        }
        eprintln!(
            "{id:24} W={act_w:.3}/{exp_w:.3} (Δ{dw:+.3}, tol {w_tol:.2})  H={act_h:.3}/{exp_h:.3} (Δ{dh:+.3}, tol {h_tol:.2})  D={act_d:.3}/{exp_d:.3} (Δ{dd:+.3}, tol {d_tol:.2})"
        );
        if exceeds_target {
            failures.push(format!(
                "{id}: dw={dw:+.3} (tol {w_tol:.2}), dh={dh:+.3} (tol {h_tol:.2}), dd={dd:+.3} (tol {d_tol:.2})"
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "LuaLaTeX baseline tolerance exceeded:\n{}",
        failures.join("\n")
    );
}
