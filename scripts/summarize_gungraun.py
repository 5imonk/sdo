#!/usr/bin/env python3
"""Write out/callgrind_summary.{md,csv} from target/gungraun/**/summary.json."""
from __future__ import annotations

import json
import os
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CANDIDATES = [
    ROOT / "target" / "gungraun",
    Path(os.environ.get("CARGO_TARGET_DIR", "")) / "gungraun",
    Path(os.environ.get("GUNGRAUN_HOME", "")),
]

METRICS = ("Ir", "EstimatedCycles", "L1hits", "LLhits", "RamHits")


def metric_value(metrics: dict, name: str) -> float | None:
    entry = metrics.get(name)
    if not isinstance(entry, dict):
        return None
    values = entry.get("values") or {}
    new = values.get("new")
    if new is None:
        return None
    return float(new)


def callgrind_totals(summary: dict) -> dict[str, float | None]:
    for profile in summary.get("profiles") or []:
        if profile.get("tool") != "Callgrind":
            continue
        metrics = ((profile.get("data") or {}).get("total") or {}).get("metrics") or {}
        return {name: metric_value(metrics, name) for name in METRICS}
    return {name: None for name in METRICS}


def case_id(summary: dict, path: Path) -> str:
    bench_id = summary.get("id")
    if bench_id:
        return str(bench_id)
    function = summary.get("function_name") or path.parent.name
    return str(function)


def load_rows(home: Path) -> list[tuple[str, str, str, dict[str, float | None]]]:
    rows: list[tuple[str, str, str, dict[str, float | None]]] = []
    for summary_path in sorted(home.rglob("summary.json")):
        summary = json.loads(summary_path.read_text())
        bench_file = Path(str(summary.get("benchmark_file") or summary_path)).stem
        group = str(summary.get("group") or "")
        rows.append((bench_file, group, case_id(summary, summary_path), callgrind_totals(summary)))
    rows.sort(key=lambda row: (row[0], row[1], row[2]))
    return rows


def fmt_int(value: float | None) -> str:
    if value is None:
        return "—"
    return f"{int(round(value)):,}"


def main() -> None:
    home = next((p for p in CANDIDATES if p and p.is_dir()), None)
    if home is None:
        raise SystemExit("no gungraun dir found under target/, $CARGO_TARGET_DIR, or $GUNGRAUN_HOME")

    rows = load_rows(home)
    if not rows:
        raise SystemExit(f"no summary.json under {home} (run with --save-summary=json)")

    out_dir = ROOT / "out"
    out_dir.mkdir(exist_ok=True)
    out = out_dir / "callgrind_summary.md"

    lines = [
        "# Callgrind summary",
        "",
        f"Source: `{home}` (Gungraun totals, `RAYON_NUM_THREADS=1`).",
        "",
        "Instruction counts are deterministic work, not wall-clock. Criterion remains the runtime source.",
        "",
    ]
    current_group = None
    for bench_file, group, case, metrics in rows:
        heading = f"{bench_file} / {group}"
        if heading != current_group:
            if current_group is not None:
                lines.append("")
            lines.append(f"## `{heading}`")
            lines.append("")
            lines.append("| case | Ir | est. cycles | L1 hits | LL hits | RAM hits |")
            lines.append("|---|---:|---:|---:|---:|---:|")
            current_group = heading
        lines.append(
            "| `{case}` | {ir} | {cyc} | {l1} | {ll} | {ram} |".format(
                case=case,
                ir=fmt_int(metrics["Ir"]),
                cyc=fmt_int(metrics["EstimatedCycles"]),
                l1=fmt_int(metrics["L1hits"]),
                ll=fmt_int(metrics["LLhits"]),
                ram=fmt_int(metrics["RamHits"]),
            )
        )
    lines.append("")
    out.write_text("\n".join(lines))
    print(f"wrote {out} ({len(rows)} cases)")

    csv_path = out_dir / "callgrind_summary.csv"
    csv_lines = ["bench,group,case,ir,estimated_cycles,l1_hits,ll_hits,ram_hits"]
    for bench_file, group, case, metrics in rows:
        csv_lines.append(
            ",".join(
                [
                    bench_file,
                    group,
                    case,
                    "" if metrics["Ir"] is None else f"{metrics['Ir']:.0f}",
                    "" if metrics["EstimatedCycles"] is None else f"{metrics['EstimatedCycles']:.0f}",
                    "" if metrics["L1hits"] is None else f"{metrics['L1hits']:.0f}",
                    "" if metrics["LLhits"] is None else f"{metrics['LLhits']:.0f}",
                    "" if metrics["RamHits"] is None else f"{metrics['RamHits']:.0f}",
                ]
            )
        )
    csv_path.write_text("\n".join(csv_lines) + "\n")
    print(f"wrote {csv_path} ({len(rows)} cases)")


if __name__ == "__main__":
    main()
