#!/usr/bin/env python3
"""使用固定 LuaLaTeX 与仓库内置 STIX Two Math 字体独立生成数学盒度量基线。"""

import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
FIXTURE_DIR = Path(__file__).resolve().parent
CORPUS_PATH = FIXTURE_DIR / "corpus.json"
OUTPUT_PATH = FIXTURE_DIR / "baseline-lualatex.json"
SP_PER_PT = 65536.0


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def build_tex(font_dir: Path, font_name: str, cases: list[dict]) -> str:
    lines = [
        r"\documentclass[10pt]{article}",
        r"\usepackage{amsmath}",
        r"\usepackage{unicode-math}",
        rf"\setmathfont[Path={font_dir.as_posix()}/]{{{font_name}}}",
        r"\begin{document}",
    ]
    for case in cases:
        cid = case["id"]
        kind = case["kind"]
        body = case["tex"]
        if kind == "inline":
            inner = rf"${body}$"
        else:
            inner = rf"$\displaystyle {body}$"
        lines.append(rf"\setbox0=\hbox{{{inner}}}")
        lines.append(
            rf"\directlua{{texio.write_nl('METRIC:{cid}:' .. tex.box[0].width .. ':' .. tex.box[0].height .. ':' .. tex.box[0].depth)}}"
        )
    lines.append(r"\end{document}")
    return "\n".join(lines) + "\n"


def main() -> int:
    corpus = json.loads(CORPUS_PATH.read_text(encoding="utf-8"))
    font_path = ROOT / corpus["fontRelativePath"]
    actual_sha = sha256_file(font_path)
    expected_sha = corpus["fontSha256"]
    if actual_sha != expected_sha:
        print(
            f"font hash mismatch: expected {expected_sha}, got {actual_sha}",
            file=sys.stderr,
        )
        return 1

    font_size_pt = float(corpus["fontSizePt"])
    version_out = subprocess.run(
        ["lualatex", "--version"], capture_output=True, text=True, check=True
    ).stdout.splitlines()[0]

    tex_source = build_tex(font_path.parent, font_path.name, corpus["cases"])
    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        tex_file = tmp_path / "baseline.tex"
        tex_file.write_text(tex_source, encoding="utf-8")
        env = os.environ.copy()
        env["TEXMFVAR"] = str(tmp_path / "texmfvar")
        env["TEXMFCACHE"] = str(tmp_path / "texmfcache")
        result = subprocess.run(
            [
                "lualatex",
                "-interaction=nonstopmode",
                "-halt-on-error",
                f"-output-directory={tmp_path}",
                str(tex_file),
            ],
            capture_output=True,
            text=True,
            env=env,
        )
        if result.returncode != 0:
            print(result.stdout[-4000:], file=sys.stderr)
            return result.returncode

        metrics: dict[str, dict[str, float]] = {}
        pattern = re.compile(r"^METRIC:([^:]+):(-?\d+):(-?\d+):(-?\d+)$")
        for line in result.stdout.splitlines():
            m = pattern.match(line.strip())
            if not m:
                continue
            cid, wd_sp, ht_sp, dp_sp = m.groups()
            wd_pt = int(wd_sp) / SP_PER_PT
            ht_pt = int(ht_sp) / SP_PER_PT
            dp_pt = int(dp_sp) / SP_PER_PT
            metrics[cid] = {
                "widthEm": round(wd_pt / font_size_pt, 5),
                "heightEm": round(ht_pt / font_size_pt, 5),
                "depthEm": round(dp_pt / font_size_pt, 5),
            }

    missing = [c["id"] for c in corpus["cases"] if c["id"] not in metrics]
    if missing:
        print(f"missing metrics for: {missing}", file=sys.stderr)
        return 1

    baseline = {
        "schemaVersion": 1,
        "engine": version_out,
        "fontRelativePath": corpus["fontRelativePath"],
        "fontSha256": actual_sha,
        "fontSizePt": font_size_pt,
        "metrics": metrics,
    }
    OUTPUT_PATH.write_text(json.dumps(baseline, indent=2) + "\n", encoding="utf-8")
    print(f"Wrote {len(metrics)} metrics to {OUTPUT_PATH}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
