#!/usr/bin/env python3
# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

"""Recover the CI scenario name for a pulled remote report tree."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NAME_RE = re.compile(r"^[A-Za-z0-9._-]+$")


def scenario_name(raw: str) -> str:
    text = str(raw or "").strip()
    if text.endswith(".json"):
        text = text[: -len(".json")]
    if not text or not NAME_RE.match(text):
        return ""
    return text


def read_cached(folder: Path) -> str:
    side = folder / "scenario.txt"
    if side.is_file():
        name = scenario_name(side.read_text(encoding="utf-8"))
        if name:
            return name
    parallel = folder / "parallel.json"
    if parallel.is_file():
        try:
            meta = json.loads(parallel.read_text(encoding="utf-8"))
        except json.JSONDecodeError:
            meta = {}
        name = scenario_name(str(meta.get("scenario") or ""))
        if name:
            return name
    return ""


def write_cached(folder: Path, name: str) -> None:
    if not name or not folder.is_dir():
        return
    (folder / "scenario.txt").write_text(name + "\n", encoding="utf-8")
    parallel = folder / "parallel.json"
    if not parallel.is_file():
        return
    try:
        meta = json.loads(parallel.read_text(encoding="utf-8"))
    except json.JSONDecodeError:
        return
    if meta.get("scenario") == name:
        return
    meta["scenario"] = name
    parallel.write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")


def _walk_targets(node: object) -> list[str]:
    found: list[str] = []
    if isinstance(node, dict):
        raw = node.get("targets")
        if isinstance(raw, list):
            found.extend(str(item).strip() for item in raw if str(item).strip())
        for value in node.values():
            found.extend(_walk_targets(value))
    elif isinstance(node, list):
        for value in node:
            found.extend(_walk_targets(value))
    return found


def scenario_targets(doc: dict) -> list[str]:
    targets = [item for item in _walk_targets(doc) if item]
    if targets:
        return sorted(set(targets))
    globs: list[str] = []
    commands = doc.get("commands") or []
    rows = commands if commands and isinstance(commands[0], list) else [doc.get("args") or []]
    for args in rows:
        if not isinstance(args, list):
            continue
        for index, token in enumerate(args):
            if token == "--glob" and index + 1 < len(args):
                path = str(args[index + 1]).replace("\\", "/")
                path = path[: -len("/*.arff")] if path.endswith("/*.arff") else path
                if path:
                    globs.append(path)
    return sorted(set(globs))


def match_local_experiment(datasets: list[str]) -> str:
    wanted = sorted({str(item).strip() for item in datasets if str(item).strip()})
    if not wanted:
        return ""
    hits: list[str] = []
    folder = ROOT / "ci" / "scenarios"
    if not folder.is_dir():
        return ""
    for path in sorted(folder.glob("*.json")):
        try:
            doc = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        if str(doc.get("kind") or "") != "experiment":
            continue
        if scenario_targets(doc) == wanted:
            hits.append(scenario_name(str(doc.get("name") or path.stem)))
    hits = [name for name in hits if name]
    return hits[0] if len(hits) == 1 else ""


def datasets_in(folder: Path) -> list[str]:
    found: list[str] = []
    experiments = folder / "experiments"
    if not experiments.is_dir():
        return found
    for budget in experiments.rglob("budget.csv"):
        rel = budget.parent.relative_to(experiments)
        parts = list(rel.parts)
        if parts and parts[0].startswith("exp-"):
            parts = parts[1:]
        if parts and re.fullmatch(r"run-\d+", parts[-1]):
            parts = parts[:-1]
        dataset = "/".join(parts)
        if dataset and dataset not in found:
            found.append(dataset)
    return found


def ensure_scenario(folder: Path, run_id: str, datasets: list[str] | None = None) -> str:
    cached = read_cached(folder)
    if cached:
        return cached
    name = match_local_experiment(datasets or datasets_in(folder))
    if name:
        write_cached(folder, name)
    return name


def remote_folder(out_dir: Path, report_id: str) -> tuple[Path, str] | None:
    parts = [part for part in str(report_id or "").split("/") if part]
    if parts and parts[0] == "archive":
        parts = parts[1:]
    if len(parts) < 2 or parts[0] != "remote":
        return None
    run_id = parts[1]
    live = out_dir / "remote" / run_id
    archived = out_dir / "archive" / "remote" / run_id
    if live.is_dir():
        return live, run_id
    if archived.is_dir():
        return archived, run_id
    return live, run_id


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit("usage: recover_ci_scenario.py <remote-dir> <run-id>")
    folder = Path(sys.argv[1])
    run_id = sys.argv[2]
    name = ensure_scenario(folder, run_id)
    if name:
        print(name)


if __name__ == "__main__":
    main()
