# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

"""Catalog of run, search, and experiment manifests."""

from __future__ import annotations

import csv
import json
from pathlib import Path

HP_KEYS = (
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
)


def _read(path: Path) -> dict | None:
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None
    return raw if isinstance(raw, dict) else None


def _rel_repo(repo: Path, path: Path) -> str:
    try:
        return path.relative_to(repo).as_posix()
    except ValueError:
        return path.as_posix()


def _rel_out(out: Path, path: Path) -> str:
    try:
        return path.relative_to(out).as_posix()
    except ValueError:
        return path.as_posix()


def _place(folder: Path, doc: dict) -> str:
    if "remote" in folder.parts:
        return "remote"
    place = doc.get("place") or "local"
    return str(place)


def _scores(folder: Path) -> Path | None:
    for name in ("scores.csv", "summary.csv"):
        path = folder / name
        if path.is_file():
            return path
    return None


def _metric(value) -> str:
    text = str(value or "").strip()
    if not text:
        return ""
    if text[:1].isupper() and "-" not in text:
        chars = []
        for index, char in enumerate(text):
            if char.isupper() and index:
                chars.append("-")
            chars.append(char.lower())
        return "".join(chars)
    return text.replace("_", "-")


def _replay(doc: dict | None, extra: dict | None = None) -> dict:
    doc = doc or {}
    params = doc.get("parameters") if isinstance(doc.get("parameters"), dict) else {}
    replay = {
        "algorithm": doc.get("algorithm") or params.get("algorithm") or "",
        "metric": _metric(doc.get("metric")),
        "mode": extra.get("mode") if extra else doc.get("method") or "",
        "label_outliers": params.get("label_outliers", True),
        "outlier_fpr": params.get("outlier_fpr"),
        "window": doc.get("window") if doc.get("window") is not None else params.get("window"),
        "score_offset": doc.get("score_offset")
        if doc.get("score_offset") is not None
        else params.get("score_offset"),
        "repeat_agg": doc.get("repeat_agg") or params.get("repeat_agg"),
        "protocol": doc.get("protocol") or "",
        "task": doc.get("task") or "cluster",
        "n_repeats": doc.get("n_repeats") or params.get("n_repeats"),
        "seed": doc.get("seed") or params.get("seed"),
    }
    for key, value in params.items():
        if key not in replay or replay[key] in (None, ""):
            replay[key] = value
    if extra:
        replay.update({key: value for key, value in extra.items() if value not in (None, "")})
    return replay


def sibling_runs_dir(search_folder: Path) -> Path | None:
    if search_folder.parent.name == "searches":
        return search_folder.parent.parent / "runs"
    return None


def trial_folders(out: Path, search_folder: Path, run_id: str, trial: str) -> list[Path]:
    found: list[Path] = []
    sibling = sibling_runs_dir(search_folder)
    if sibling is not None:
        found.append(sibling / run_id)
    local = out / "runs" / run_id
    if local not in found:
        found.append(local)
    trial_folder = search_folder / "trials" / f"trial-{trial}"
    if trial_folder not in found:
        found.append(trial_folder)
    return found


def kpi_folder(folders: list[Path]) -> Path:
    for folder in folders:
        if folder.is_dir() and _scores(folder) and folder.parent.name == "runs":
            return folder
    for folder in folders:
        if folder.is_dir() and (_scores(folder) or (folder / "run.json").is_file()):
            return folder
    return folders[0] if folders else Path()


def _first_named(folders: list[Path], name: str) -> Path | None:
    for folder in folders:
        path = folder / name
        if path.is_file():
            return path
    return None


def _glob_unique(repo: Path, folders: list[Path], pattern: str) -> list[str]:
    seen: set[str] = set()
    found: list[str] = []
    for folder in folders:
        if not folder.is_dir():
            continue
        for path in sorted(folder.glob(pattern)):
            rel = _rel_repo(repo, path)
            if rel not in seen:
                seen.add(rel)
                found.append(rel)
    return found


def _hp_text(value) -> str:
    if value is None or isinstance(value, bool):
        return ""
    return str(value).strip()


def _hps_from_mapping(row: dict) -> dict:
    found = {}
    for key in HP_KEYS:
        text = _hp_text(row.get(key))
        if text:
            found[key] = text
    return found


def _hps_from_scores(path: Path) -> dict:
    try:
        with path.open(encoding="utf-8", newline="") as handle:
            rows = list(csv.DictReader(handle))
    except OSError:
        return {}
    if not rows:
        return {}
    return _hps_from_mapping(rows[0])


def _hps_from_run(folder: Path) -> dict:
    doc = _read(folder / "run.json")
    if not doc:
        return {}
    params = doc.get("parameters") if isinstance(doc.get("parameters"), dict) else {}
    return _hps_from_mapping(params)


def _trial_hps(folders: list[Path]) -> dict:
    found: dict = {}
    for folder in folders:
        if folder.is_dir():
            for key, value in _hps_from_run(folder).items():
                found.setdefault(key, value)
    kpi = kpi_folder(folders)
    scores = _scores(kpi) if kpi else None
    if scores:
        found.update(_hps_from_scores(scores))
        return found
    for folder in folders:
        path = _scores(folder) if folder.is_dir() else None
        if path:
            found.update(_hps_from_scores(path))
            break
    return found


def _trial_entry(
    folders: list[Path],
    trial: str,
    run_id: str,
    repo: Path,
    kind: str,
) -> dict:
    kpi = kpi_folder(folders)
    scores = _scores(kpi) if kpi else None
    horizon = _first_named(folders, "horizon.csv")
    index = _first_named(folders, "index.html")
    entry = {
        "trial": trial,
        "kind": kind,
        "run_id": run_id,
        "summary": _rel_repo(repo, scores) if scores else None,
        "horizon": _rel_repo(repo, horizon) if horizon else None,
        "index": _rel_repo(repo, index) if index else None,
        "scatters": _glob_unique(repo, folders, "*_scatter.html"),
    }
    entry.update(_trial_hps(folders))
    return entry


def _run_trial_folders(folder: Path, out: Path, run_id: str) -> list[Path]:
    folders = [folder]
    for name in ("trial-1", "trial-e1"):
        trial_folder = folder / "trials" / name
        if trial_folder.is_dir() and trial_folder not in folders:
            folders.append(trial_folder)
    if "-" not in run_id:
        return folders
    search_id, trial = run_id.rsplit("-", 1)
    if not trial.isdigit():
        return folders
    search_folder = out / "searches" / search_id
    if folder.parent.name == "runs":
        sibling_search = folder.parent.parent / "searches" / search_id
        if sibling_search.is_dir():
            search_folder = sibling_search
    trial_folder = search_folder / "trials" / f"trial-{trial}"
    if trial_folder.is_dir() and trial_folder not in folders:
        folders.append(trial_folder)
    return folders


def _active_trial(folder: Path, trials: list[dict]) -> str | None:
    ids = {str(item.get("trial") or "") for item in trials}
    marker = folder / ".active-trial"
    if marker.is_file():
        text = marker.read_text(encoding="utf-8", errors="replace").strip()
        if text in ids:
            return text
    return str(trials[0]["trial"]) if trials else None


def _run_item(manifest: Path, out: Path, repo: Path) -> dict | None:
    doc = _read(manifest)
    if not doc:
        return None
    folder = manifest.parent
    place = _place(folder, doc)
    run_id = str(doc.get("id") or folder.name)
    folders = _run_trial_folders(folder, out, run_id)
    entry = _trial_entry(folders, "1", run_id, repo, "einzel")
    scores = _scores(folder)
    return {
        "id": _rel_out(out, folder),
        "kind": "run",
        "dataset": doc.get("dataset") or "",
        "algorithm": doc.get("algorithm") or "",
        "task": doc.get("task") or "cluster",
        "mode": "",
        "place": place,
        "source": place,
        "run_id": run_id,
        "summary": _rel_repo(repo, scores) if scores else entry["summary"],
        "horizon": entry["horizon"],
        "index": entry["index"],
        "search": None,
        "search_html": None,
        "scatters": entry["scatters"],
        "predictions": _glob_unique(repo, folders, "*_predictions.csv"),
        "trials": [entry],
        "replay": _replay(doc),
        "archived": "archive" in folder.parts,
        "active_trial": "1",
        "search_occupied": False,
        "eval_occupied": True,
        "next_einzel": "e1",
        "run": doc,
    }


def _search_table(folder: Path) -> Path | None:
    search_csv = folder / "search.csv"
    if search_csv.is_file():
        return search_csv
    trials_csv = folder / "trials.csv"
    if trials_csv.is_file():
        return trials_csv
    return None


def _table_trial_items(folder: Path) -> list[dict]:
    table = _search_table(folder)
    if table is None:
        return []
    lines = table.read_text(encoding="utf-8", errors="replace").splitlines()
    if not lines:
        return []
    header = [cell.strip() for cell in lines[0].split(",")]
    if "trial" not in header:
        return []
    at = header.index("trial")
    seen: list[str] = []
    items: list[dict] = []
    search_id = folder.name
    for line in lines[1:]:
        cells = line.split(",")
        if at >= len(cells):
            continue
        trial = cells[at].strip()
        if not trial or trial in seen:
            continue
        seen.append(trial)
        items.append({"trial": trial, "run_id": f"{search_id}-{trial}"})
    return items


def _merge_trial_items(manifest_items: list, table_items: list[dict]) -> list[dict]:
    items: list[dict] = []
    seen: set[str] = set()
    for item in list(manifest_items) + list(table_items):
        if not isinstance(item, dict):
            continue
        trial = str(item.get("trial") or "")
        if not trial or trial in seen:
            continue
        seen.add(trial)
        items.append(item)
    return items


def _search_item(manifest: Path, out: Path, repo: Path) -> dict | None:
    doc = _read(manifest)
    if not doc:
        return None
    folder = manifest.parent
    place = _place(folder, doc)
    trials = []
    items = _merge_trial_items(list(doc.get("trials") or []), _table_trial_items(folder))
    first_run = None
    for item in items:
        trial = str(item.get("trial") or "")
        run_id = str(item.get("run_id") or f"{folder.name}-{trial}")
        folders = trial_folders(out, folder, run_id, trial)
        kpi = kpi_folder(folders)
        if first_run is None and (kpi / "run.json").is_file():
            first_run = _read(kpi / "run.json")
        trials.append(_trial_entry(folders, trial, run_id, repo, "search"))
    search_csv = _search_table(folder) or (folder / "search.csv")
    active = _active_trial(folder, trials)
    active_entry = next((item for item in trials if str(item["trial"]) == str(active)), None)
    replay = _replay(first_run or doc, {"mode": doc.get("method") or "", "metric": _metric(doc.get("metric"))})
    return {
        "id": _rel_out(out, folder),
        "kind": "search",
        "dataset": doc.get("dataset") or "",
        "algorithm": doc.get("algorithm") or "",
        "task": doc.get("task") or "cluster",
        "mode": doc.get("method") or "",
        "place": place,
        "source": place,
        "run_id": str(doc.get("id") or folder.name),
        "summary": active_entry["summary"] if active_entry else None,
        "horizon": active_entry["horizon"] if active_entry else None,
        "index": active_entry["index"] if active_entry else None,
        "search": _rel_repo(repo, search_csv) if search_csv and search_csv.is_file() else None,
        "search_html": _rel_repo(repo, folder / "search.html")
        if (folder / "search.html").is_file()
        else None,
        "scatters": list(active_entry["scatters"]) if active_entry else [],
        "trials": trials,
        "replay": replay,
        "archived": "archive" in folder.parts,
        "active_trial": active,
        "search_occupied": True,
        "eval_occupied": False,
        "next_einzel": "e1",
        "search_doc": doc,
    }


def _owned_run_ids(out: Path) -> set[str]:
    owned: set[str] = set()
    for manifest in _manifests(out, "search.json"):
        doc = _read(manifest) or {}
        folder = manifest.parent
        search_id = str(doc.get("id") or folder.name)
        items = _merge_trial_items(list(doc.get("trials") or []), _table_trial_items(folder))
        for item in items:
            trial = str(item.get("trial") or "")
            run_id = str(item.get("run_id") or "")
            if run_id:
                owned.add(run_id)
            if trial:
                owned.add(f"{search_id}-{trial}")
                owned.add(f"{folder.name}-{trial}")
    return owned


def _keep_run_manifest(path: Path, out: Path, owned: set[str] | None = None) -> bool:
    try:
        rel = path.parent.relative_to(out)
    except ValueError:
        return False
    parts = rel.parts
    if not parts:
        return False
    doc = _read(path) or {}
    run_id = str(doc.get("id") or path.parent.name)
    if owned and (run_id in owned or path.parent.name in owned):
        return False
    if "trials" in parts and path.parent.name.startswith("trial-"):
        return False
    if parts[0] in {"runs", "remote"}:
        return True
    if parts[0] == "archive" and len(parts) > 1 and parts[1] in {"runs", "remote"} and "search" not in parts:
        return True
    if parts[0] in {"searches", "experiments", "archive"}:
        return False
    return (path.parent / "summary.csv").is_file() or (path.parent / "scores.csv").is_file()


def _pull_copy(out: Path, path: Path) -> bool:
    try:
        parts = path.relative_to(out).parts
    except ValueError:
        return False
    if len(parts) < 2 or parts[0] not in {"runs", "searches", "experiments"}:
        return False
    return (out / "remote" / parts[1]).is_dir()


def _manifests(out: Path, name: str) -> list[Path]:
    found: list[Path] = []
    for root_name in ("runs", "searches", "experiments", "remote"):
        root = out / root_name
        if root.is_dir():
            found.extend(sorted(root.rglob(name)))
    for path in sorted(out.rglob(name)):
        if path not in found:
            found.append(path)
    return [path for path in found if not _pull_copy(out, path)]


def list_catalog(out: Path, repo: Path) -> list[dict]:
    found: list[dict] = []
    if not out.is_dir():
        return found
    seen = set()
    owned = _owned_run_ids(out)
    for manifest in _manifests(out, "run.json"):
        if not _keep_run_manifest(manifest, out, owned):
            continue
        item = _run_item(manifest, out, repo)
        if not item or item["id"] in seen:
            continue
        seen.add(item["id"])
        found.append(item)
    for manifest in _manifests(out, "search.json"):
        item = _search_item(manifest, out, repo)
        if not item or item["id"] in seen:
            continue
        seen.add(item["id"])
        found.append(item)
    found.sort(key=lambda row: row["id"])
    return found


def list_experiment_catalog(out: Path, repo: Path) -> list[dict]:
    found = []
    if not out.is_dir():
        return found
    for manifest in _manifests(out, "experiment.json"):
        doc = _read(manifest)
        if not doc:
            continue
        folder = manifest.parent
        found.append(
            {
                "id": _rel_out(out, folder),
                "path": _rel_repo(repo, folder),
                "dataset": doc.get("dataset") or "",
                "task": doc.get("task") or "cluster",
                "place": _place(folder, doc),
                "archived": "archive" in folder.parts,
                "experiment": doc,
            }
        )
    return found
