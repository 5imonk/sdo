#!/usr/bin/env python3
# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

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


_SKIP_DETAIL = {
    "trial",
    "seed",
    "file",
    "k",
    "x",
    "t",
    "chi",
    "zeta",
    "rho",
    "target_sampling_rate",
    "neutral_ratio",
    "max_weight",
    "observe_neutral_ratio",
    "observe_max_weight",
    "outlier_ref_ratio",
    "chi_buffer",
    "e",
    "n_rows",
    "n_features",
    "n_eval",
    "n_noise_true",
    "n_unassigned",
    "n_true_clusters",
    "n_pred_clusters",
}


def _metric_names(detail_header: list[str], search_header: list[str]) -> list[str]:
    names: list[str] = []
    seen: set[str] = set()
    for field in search_header:
        for prefix in ("kpi_", "median_", "mean_", "min_", "max_", "std_"):
            if field.startswith(prefix):
                name = field[len(prefix) :]
                if name and name not in seen and name != "n_unassigned":
                    seen.add(name)
                    names.append(name)
    for field in detail_header:
        if field in _SKIP_DETAIL or field.startswith("window_") or field in seen:
            continue
        seen.add(field)
        names.append(field)
    return names


def _seed_means(rows: list[dict[str, str]], seeds: list[str], name: str) -> list[float]:
    values: list[float] = []
    for seed in seeds:
        seed_rows = [row for row in rows if row.get("seed") == seed]
        values.append(_mean_std([_num(row.get(name, "")) for row in seed_rows])[0])
    return values


def _file_medians(rows: list[dict[str, str]], files: list[str], name: str) -> list[float]:
    values: list[float] = []
    for file in files:
        file_rows = [row for row in rows if row.get("file") == file]
        values.append(_median([_num(row.get(name, "")) for row in file_rows]))
    return values


def _write_span(base: dict[str, str], header: list[str], name: str, seed_vals: list[float], file_vals: list[float], agg: str, param: float) -> None:
    finite = [v for v in seed_vals if math.isfinite(v)]
    if f"mean_{name}" in header or f"std_{name}" in header:
        mean, std = _mean_std(file_vals)
        if f"mean_{name}" in header:
            base[f"mean_{name}"] = f"{mean:.6g}"
        if f"std_{name}" in header:
            base[f"std_{name}"] = f"{std:.6g}"
    if f"median_{name}" in header or name in header:
        base[f"median_{name}"] = f"{_median(seed_vals):.6g}"
    if f"min_{name}" in header:
        base[f"min_{name}"] = f"{(min(finite) if finite else math.nan):.6g}"
    if f"max_{name}" in header:
        base[f"max_{name}"] = f"{(max(finite) if finite else math.nan):.6g}"
    if f"kpi_{name}" in header:
        base[f"kpi_{name}"] = f"{_repeat_reduce(seed_vals, agg, param):.6g}"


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
    metrics = _metric_names(header, search_header)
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
        base["n_files"] = str(len(files))
        for name in metrics:
            if name == "elapsed_s":
                continue
            if not any(name in row and str(row.get(name, "")).strip() for row in rows):
                continue
            seed_vals = _seed_means(rows, seeds, name)
            file_vals = _file_medians(rows, files, name)
            _write_span(base, search_header, name, seed_vals, file_vals, repeat_agg, repeat_param)
        elapsed = _seed_means(rows, seeds, "elapsed_s")
        mean_elapsed, _ = _mean_std(elapsed)
        finite_elapsed = [v for v in elapsed if math.isfinite(v)]
        base["elapsed_s"] = f"{mean_elapsed:.4f}"
        base["elapsed_min"] = f"{(min(finite_elapsed) if finite_elapsed else math.nan):.4f}"
        base["elapsed_max"] = f"{(max(finite_elapsed) if finite_elapsed else math.nan):.4f}"
        if "repeats_done" in search_header:
            base["repeats_done"] = str(len([seed for seed in seeds if seed != ""]))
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
    _write_rows(dest_dir / "trials.csv", search_header, scored)


def _search_dirs(root: Path) -> list[Path]:
    found: list[Path] = []
    seen: set[Path] = set()
    for name in ("search.json", "search.csv", "search_detail.csv"):
        for path in root.rglob(name):
            folder = path.parent
            if folder not in seen:
                seen.add(folder)
                found.append(folder)
    return found


def _table_trials(folder: Path) -> list[dict[str, str]]:
    for name in ("search.csv", "trials.csv"):
        path = folder / name
        if not path.is_file():
            continue
        _header, rows = _read_rows(path)
        return rows
    return []


def _complete_search_json(folder: Path) -> None:
    path = folder / "search.json"
    doc: dict = {}
    if path.is_file():
        try:
            raw = json.loads(path.read_text(encoding="utf-8"))
        except json.JSONDecodeError:
            raw = {}
        if isinstance(raw, dict):
            doc = raw
    trials = [item for item in (doc.get("trials") or []) if isinstance(item, dict)]
    seen = {str(item.get("trial") or "") for item in trials}
    search_id = str(doc.get("id") or folder.name)
    for row in _table_trials(folder):
        trial = str(row.get("trial") or "")
        if not trial or trial in seen:
            continue
        seen.add(trial)
        trials.append({"trial": trial, "run_id": f"{search_id}-{trial}"})
    if not trials:
        return
    doc.setdefault("id", search_id)
    doc.setdefault("kind", "search")
    doc["trials"] = trials
    path.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")


def _run_id_for_trial(folder: Path, trial: str) -> str:
    path = folder / "search.json"
    if path.is_file():
        try:
            doc = json.loads(path.read_text(encoding="utf-8"))
        except json.JSONDecodeError:
            doc = {}
        if isinstance(doc, dict):
            for item in doc.get("trials") or []:
                if isinstance(item, dict) and str(item.get("trial") or "") == trial and item.get("run_id"):
                    return str(item["run_id"])
            search_id = str(doc.get("id") or folder.name)
            return f"{search_id}-{trial}"
    return f"{folder.name}-{trial}"


def _aggregate_run_scores(folder: Path) -> None:
    search_csv = folder / "search.csv"
    if not search_csv.is_file() or folder.parent.name != "searches":
        return
    header, rows = _read_rows(search_csv)
    if not header or "trial" not in header:
        return
    by_trial: dict[str, list[dict[str, str]]] = defaultdict(list)
    for row in rows:
        by_trial[str(row.get("trial") or "")].append(row)
    runs = folder.parent.parent / "runs"
    if not runs.is_dir():
        return
    for trial, trial_rows in by_trial.items():
        if not trial:
            continue
        run_folder = runs / _run_id_for_trial(folder, trial)
        if not run_folder.is_dir():
            continue
        for name in ("scores.csv", "summary.csv"):
            _write_rows(run_folder / name, header, trial_rows)


def normalize_merged(root: Path) -> None:
    if not root.is_dir():
        return
    for folder in _search_dirs(root):
        detail = folder / "search_detail.csv"
        templates = [folder / "search.csv", folder / "trials.csv"]
        if detail.is_file():
            _rescore([detail], templates, folder)
        elif (folder / "search.csv").is_file():
            header, rows = _read_rows(folder / "search.csv")
            unique: list[dict[str, str]] = []
            seen: set[tuple[str, str]] = set()
            keyed_by_file = "file" in header
            for row in rows:
                key = (row.get("file", "") if keyed_by_file else "", row.get("trial", ""))
                if key in seen:
                    continue
                seen.add(key)
                unique.append(row)
            _write_rows(folder / "search.csv", header, unique)
            _write_rows(folder / "trials.csv", header, unique)
        _complete_search_json(folder)
        _aggregate_run_scores(folder)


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


def _merge_search_json(paths: list[Path], dest: Path) -> None:
    docs: list[dict] = []
    for path in paths:
        try:
            raw = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        if isinstance(raw, dict):
            docs.append(raw)
    if not docs:
        return
    base = dict(docs[0])
    trials: list[dict] = []
    seen: set[str] = set()
    for doc in docs:
        for item in doc.get("trials") or []:
            if not isinstance(item, dict):
                continue
            trial = str(item.get("trial") or "")
            if not trial or trial in seen:
                continue
            seen.add(trial)
            trials.append(item)
    if trials:
        base["trials"] = trials
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(json.dumps(base, indent=2) + "\n", encoding="utf-8")


def main() -> None:
    if len(sys.argv) == 3 and sys.argv[1] == "--normalize":
        normalize_merged(Path(sys.argv[2]))
        return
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
        templates.extend(path.parent / "trials.csv" for path in details)
        _rescore(details, templates, dest / rel)
    for name in (
        "test.csv",
        "validation.csv",
        "summary.csv",
        "scores.csv",
        "repeats.csv",
        "horizon.csv",
        "kpi.csv",
        "budget.csv",
    ):
        buckets: dict[Path, list[Path]] = defaultdict(list)
        for shard in shards:
            for path in shard.rglob(name):
                buckets[path.relative_to(shard)].append(path)
        for rel, paths in buckets.items():
            _concat(paths, dest / rel)
    search_jsons: dict[Path, list[Path]] = defaultdict(list)
    for shard in shards:
        for path in shard.rglob("search.json"):
            search_jsons[path.relative_to(shard)].append(path)
    for rel, paths in search_jsons.items():
        _merge_search_json(paths, dest / rel)
    for name in ("run.json", "experiment.json", "search.md", "search.html", "index.html", "summary.md"):
        for shard in shards:
            for path in shard.rglob(name):
                dest_path = dest / path.relative_to(shard)
                if dest_path.is_file():
                    continue
                dest_path.parent.mkdir(parents=True, exist_ok=True)
                dest_path.write_bytes(path.read_bytes())
    normalize_merged(dest)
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
