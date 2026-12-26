#!/usr/bin/env python3
"""Merge shard outputs into one report tree.

Each shard directory is a `--out-dir` tree. Detail rows are concatenated and
`search.csv` aggregates are recomputed from `search_detail.csv`, because a
file or repeat shard only saw part of a trial.
"""

from __future__ import annotations

import csv
import json
import math
import os
import sys
from collections import defaultdict
from pathlib import Path


def _repeat_reduce(values: list[float], agg: str, param: float) -> float:
    finite = [v for v in values if math.isfinite(v)]
    if not finite:
        return math.nan
    finite.sort()
    if agg == "mean-std":
        mean, std = _mean_std(finite)
        return mean - param * std
    if agg == "cvar":
        take = max(1, math.ceil(param * len(finite)))
        worst = finite[:take]
        return sum(worst) / len(worst)
    if agg == "lower-bound":
        mean, std = _mean_std(finite)
        return mean - param * std / math.sqrt(len(finite))
    median = _median(finite)
    worst = finite[0]
    return median - param * (median - worst)


def _repeat_agg(dest_dir: Path, template_paths: list[Path]) -> tuple[str, float]:
    for folder in [dest_dir, *[path.parent for path in template_paths]]:
        md = folder / "search.md"
        if not md.is_file():
            continue
        text = md.read_text(encoding="utf-8")
        agg = "penalized-median"
        param = 0.0
        for line in text.splitlines():
            if "repeat-agg:" in line or "repeat_agg:" in line:
                for part in line.split("·"):
                    part = part.strip()
                    if part.startswith("repeat-agg:") or part.startswith("repeat_agg:"):
                        agg = part.split(":", 1)[1].strip().strip("`")
                    if part.startswith("repeat-agg-param:") or part.startswith("repeat_agg_param:"):
                        raw = part.split(":", 1)[1].strip().strip("`")
                        try:
                            param = float(raw)
                        except ValueError:
                            param = 0.0
        return agg, param
    return "penalized-median", 0.0


def _median(values: list[float]) -> float:
    finite = sorted(v for v in values if math.isfinite(v))
    if not finite:
        return math.nan
    mid = len(finite) // 2
    if len(finite) % 2:
        return finite[mid]
    return 0.5 * (finite[mid - 1] + finite[mid])


def _mean_std(values: list[float]) -> tuple[float, float]:
    finite = [v for v in values if math.isfinite(v)]
    if not finite:
        return math.nan, math.nan
    mean = sum(finite) / len(finite)
    if len(finite) == 1:
        return mean, 0.0
    var = sum((v - mean) ** 2 for v in finite) / (len(finite) - 1)
    return mean, math.sqrt(var)


def _num(text: str) -> float:
    try:
        return float(text)
    except (TypeError, ValueError):
        return math.nan


def _read_rows(path: Path) -> tuple[list[str], list[dict[str, str]]]:
    with path.open(newline="", encoding="utf-8") as handle:
        reader = csv.DictReader(handle)
        return list(reader.fieldnames or []), list(reader)


def _write_rows(path: Path, header: list[str], rows: list[dict[str, str]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", newline="", encoding="utf-8") as handle:
        writer = csv.DictWriter(handle, fieldnames=header, extrasaction="ignore")
        writer.writeheader()
        writer.writerows(rows)


def _concat(paths: list[Path], dest: Path) -> None:
    header: list[str] = []
    seen: set[tuple[str, ...]] = set()
    rows: list[dict[str, str]] = []
    for path in paths:
        if not path.is_file():
            continue
        fields, got = _read_rows(path)
        if not header:
            header = fields
        for row in got:
            key = tuple(row.get(name, "") for name in header)
            if key in seen:
                continue
            seen.add(key)
            rows.append(row)
    if header:
        _write_rows(dest, header, rows)


def _rank_metric(dest_dir: Path, template_paths: list[Path]) -> str:
    for folder in [dest_dir, *[path.parent for path in template_paths]]:
        md = folder / "search.md"
        if not md.is_file():
            continue
        for line in md.read_text(encoding="utf-8").splitlines():
            if "metric:" in line:
                for part in line.split("·"):
                    part = part.strip()
                    if part.startswith("metric:"):
                        return part.split(":", 1)[1].strip().strip("`")
    return "ari"


def _rescore(detail_paths: list[Path], template_paths: list[Path], dest_dir: Path) -> None:
    header: list[str] = []
    details: list[dict[str, str]] = []
    seen: set[tuple[str, str, str]] = set()
    for path in detail_paths:
        fields, rows = _read_rows(path)
        if not header:
            header = fields
        for row in rows:
            key = (row.get("trial", ""), row.get("seed", ""), row.get("file", ""))
            if key in seen:
                continue
            seen.add(key)
            details.append(row)
    if not details or not header:
        return
    _write_rows(dest_dir / "search_detail.csv", header, details)

    template: dict[tuple[str, str], dict[str, str]] = {}
    search_header: list[str] = []
    keyed_by_file = False
    for path in template_paths:
        if not path.is_file():
            continue
        fields, rows = _read_rows(path)
        if not search_header:
            search_header = fields
            keyed_by_file = "file" in fields
        for row in rows:
            key = (row.get("file", "") if keyed_by_file else "", row.get("trial", ""))
            template.setdefault(key, row)
    if not search_header:
        return

    by_trial: dict[tuple[str, str], list[dict[str, str]]] = defaultdict(list)
    for row in details:
        key = (row.get("file", "") if keyed_by_file else "", row.get("trial", ""))
        by_trial[key].append(row)

    scored: list[dict[str, str]] = []
    repeat_agg, repeat_param = _repeat_agg(dest_dir, template_paths)
    for (file, trial), rows in by_trial.items():
        base = dict(template.get((file, trial)) or {})
        base.setdefault("trial", trial)
        if keyed_by_file:
            base.setdefault("file", file)
        seeds = sorted({row.get("seed", "") for row in rows})
        files = []
        for row in rows:
            if row.get("file", "") not in files:
                files.append(row.get("file", ""))
        per_seed: dict[str, list[float]] = {name: [] for name in ("ari", "nmi", "purity", "ts", "outlier_roc_auc", "outlier_ap", "elapsed_s")}
        for seed in seeds:
            seed_rows = [row for row in rows if row.get("seed") == seed]
            for name in per_seed:
                per_seed[name].append(_mean_std([_num(row.get(name, "")) for row in seed_rows])[0])
        per_file: dict[str, list[float]] = {name: [] for name in ("ari", "nmi", "purity", "ts")}
        for file in files:
            file_rows = [row for row in rows if row.get("file") == file]
            for name in per_file:
                per_file[name].append(_median([_num(row.get(name, "")) for row in file_rows]))
        elapsed = per_seed["elapsed_s"]
        base["n_files"] = str(len(files))
        for name in ("ari", "nmi", "purity", "ts"):
            mean, std = _mean_std(per_file[name])
            base[f"mean_{name}"] = f"{mean:.6g}"
            base[f"std_{name}"] = f"{std:.6g}"
            base[f"median_{name}"] = f"{_median(per_seed[name]):.6g}"
            finite = [v for v in per_seed[name] if math.isfinite(v)]
            base[f"min_{name}"] = f"{(min(finite) if finite else math.nan):.6g}"
            base[f"max_{name}"] = f"{(max(finite) if finite else math.nan):.6g}"
            base[f"kpi_{name}"] = f"{_repeat_reduce(per_seed[name], repeat_agg, repeat_param):.6g}"
        base["median_outlier_roc_auc"] = f"{_median(per_seed['outlier_roc_auc']):.6g}"
        base["median_outlier_ap"] = f"{_median(per_seed['outlier_ap']):.6g}"
        base["kpi_outlier_roc_auc"] = f"{_repeat_reduce(per_seed['outlier_roc_auc'], repeat_agg, repeat_param):.6g}"
        base["kpi_outlier_ap"] = f"{_repeat_reduce(per_seed['outlier_ap'], repeat_agg, repeat_param):.6g}"
        metric_key = _rank_metric(dest_dir, template_paths).replace("-", "_")
        if metric_key not in per_seed and any(metric_key in row for row in rows):
            seed_vals = []
            for seed in seeds:
                seed_rows = [row for row in rows if row.get("seed") == seed]
                seed_vals.append(_mean_std([_num(row.get(metric_key, "")) for row in seed_rows])[0])
            base[f"median_{metric_key}"] = f"{_median(seed_vals):.6g}"
            base[f"kpi_{metric_key}"] = f"{_repeat_reduce(seed_vals, repeat_agg, repeat_param):.6g}"
        mean_elapsed, _ = _mean_std(elapsed)
        finite_elapsed = [v for v in elapsed if math.isfinite(v)]
        base["elapsed_s"] = f"{mean_elapsed:.4f}"
        base["elapsed_min"] = f"{(min(finite_elapsed) if finite_elapsed else math.nan):.4f}"
        base["elapsed_max"] = f"{(max(finite_elapsed) if finite_elapsed else math.nan):.4f}"
        scored.append(base)

    metric_key = _rank_metric(dest_dir, template_paths).replace("-", "_")

    def kpi(row: dict[str, str]) -> float:
        for name in (f"kpi_{metric_key}", f"median_{metric_key}", metric_key, "kpi_ari"):
            value = _num(row.get(name, "nan"))
            if math.isfinite(value):
                return value
        return math.nan

    scored.sort(key=kpi, reverse=True)
    _write_rows(dest_dir / "search.csv", search_header, scored)


def _shard_dirs(root: Path) -> list[Path]:
    if (root / "shard.json").is_file():
        return [root]
    found = []
    for path in root.rglob("shard.json"):
        found.append(path.parent)
    return found or [root]


def scenario_name(raw: str) -> str:
    text = str(raw or "").strip()
    if text.endswith(".json"):
        text = text[: -len(".json")]
    if not text or any(part in text for part in ("/", "\\", "..")):
        return ""
    return text


def _expected_ids(path: Path | None) -> list[str]:
    if path is None:
        return []
    return [line.strip() for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]


def main() -> None:
    if len(sys.argv) not in (3, 4):
        raise SystemExit("usage: merge_ci_shards.py <shards-dir> <out-dir> [shard-ids.txt]")
    src = Path(sys.argv[1])
    dest = Path(sys.argv[2])
    expected = _expected_ids(Path(sys.argv[3]) if len(sys.argv) == 4 else None)
    dest.mkdir(parents=True, exist_ok=True)
    shards = [shard for shard in _shard_dirs(src) if (shard / "shard.json").is_file()]
    groups: dict[Path, list[Path]] = defaultdict(list)
    for shard in shards:
        for detail in shard.rglob("search_detail.csv"):
            groups[detail.parent.relative_to(shard)].append(detail)
    for rel, details in groups.items():
        templates = [path.parent / "search.csv" for path in details]
        _rescore(details, templates, dest / rel)
    for name in (
        "test.csv",
        "validation.csv",
        "summary.csv",
        "scores.csv",
        "repeats.csv",
        "horizon.csv",
        "kpi.csv",
        "trials.csv",
        "budget.csv",
    ):
        buckets: dict[Path, list[Path]] = defaultdict(list)
        for shard in shards:
            for path in shard.rglob(name):
                buckets[path.relative_to(shard)].append(path)
        for rel, paths in buckets.items():
            _concat(paths, dest / rel)
    for name in ("run.json", "search.json", "experiment.json", "search.md", "search.html", "index.html", "summary.md"):
        for shard in shards:
            for path in shard.rglob(name):
                dest_path = dest / path.relative_to(shard)
                if dest_path.is_file():
                    continue
                dest_path.parent.mkdir(parents=True, exist_ok=True)
                dest_path.write_bytes(path.read_bytes())
    meta = {
        "shards": len(shards),
        "search_seed_note": "Trial order follows one --search-seed; shard index selects every k-th draw.",
    }
    present: dict[str, str] = {}
    for shard in shards:
        side = shard / "shard.json"
        cell = json.loads(side.read_text(encoding="utf-8"))
        if "sdo_ref" not in meta and "id" in cell:
            meta = dict(cell)
        shard_id = str(cell.get("id") or shard.name.removeprefix("shard-"))
        present[shard_id] = str(cell.get("status") or "ok")
    meta.pop("status", None)
    meta.pop("exit_code", None)
    missing = [shard_id for shard_id in expected if shard_id not in present]
    incomplete = [
        {"id": shard_id, "status": status}
        for shard_id, status in sorted(present.items())
        if status != "ok"
    ]
    meta["shards_merged"] = len(shards)
    meta["shards_expected"] = len(expected) if expected else len(shards)
    meta["shards_missing"] = missing
    meta["shards_incomplete"] = incomplete
    scenario = scenario_name(os.environ.get("SCENARIO", ""))
    if scenario:
        meta["scenario"] = scenario
        (dest / "scenario.txt").write_text(scenario + "\n", encoding="utf-8")
    (dest / "parallel.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
