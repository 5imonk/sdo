#!/usr/bin/env python3
"""Write out/criterion_summary.md from target/criterion estimates.json."""
from __future__ import annotations

import json
import os
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CANDIDATES = [
    ROOT / "target" / "criterion",
    Path(os.environ.get("CARGO_TARGET_DIR", "")) / "criterion",
]


def fmt(ns: float) -> str:
    if ns >= 1e9:
        return f"{ns / 1e9:.3f} s"
    if ns >= 1e6:
        return f"{ns / 1e6:.2f} ms"
    return f"{ns / 1e3:.1f} µs"


def load_rows(criterion: Path) -> list[tuple[str, str, float]]:
    # Prefer Criterion's `new/estimates.json` over `base/`.
    best: dict[tuple[str, str], tuple[int, float]] = {}
    for est in criterion.rglob("estimates.json"):
        if "report" in est.parts:
            continue
        parts = est.relative_to(criterion).parts
        if len(parts) < 2:
            continue
        group, case = parts[0], parts[1]
        key = (group, case)
        prio = 2 if "new" in parts else 1 if "base" in parts else 0
        mean_ns = json.loads(est.read_text())["mean"]["point_estimate"]
        prev = best.get(key)
        if prev is None or prio >= prev[0]:
            best[key] = (prio, mean_ns)
    return [(g, c, mean) for (g, c), (_, mean) in sorted(best.items())]


def main() -> None:
    criterion = next((p for p in CANDIDATES if p.is_dir()), None)
    if criterion is None:
        raise SystemExit("no criterion dir found under target/ or $CARGO_TARGET_DIR")

    rows = load_rows(criterion)
    out_dir = ROOT / "out"
    out_dir.mkdir(exist_ok=True)
    out = out_dir / "criterion_summary.md"

    lines = [
        "# Criterion summary",
        "",
        f"Source: `{criterion}` (mean point estimates).",
        "",
    ]
    groups = sorted({g for g, _, _ in rows})
    for group in groups:
        lines.append(f"## `{group}`")
        lines.append("")
        lines.append("| case | mean |")
        lines.append("|---|---:|")
        for case, mean in sorted(
            ((c, m) for g, c, m in rows if g == group), key=lambda x: x[0]
        ):
            lines.append(f"| `{case}` | {fmt(mean)} |")
        lines.append("")

    out.write_text("\n".join(lines))
    print(f"wrote {out} ({len(rows)} cases)")

    csv_path = out_dir / "criterion_summary.csv"
    csv_lines = ["group,case,mean_ns"]
    for group, case, mean in rows:
        csv_lines.append(f"{group},{case},{mean:.6f}")
    csv_path.write_text("\n".join(csv_lines) + "\n")
    print(f"wrote {csv_path} ({len(rows)} cases)")


if __name__ == "__main__":
    main()
