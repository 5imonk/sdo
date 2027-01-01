#!/usr/bin/env python3
# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

"""Download a Pareo study state into out/pareo/<run-id>/ for the dashboard report."""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
STATE_RE = re.compile(r"^pareo-state-round-(\d+)$")
TITLE_RE = re.compile(r"^pareo\s+(\S+)\s+r(\d+)$")
DEFAULT_REPO = "5imonk/pareo"


def repo_name() -> str:
    return os.environ.get("PAREO_REPO") or DEFAULT_REPO


def run_gh(args: list[str]) -> str:
    proc = subprocess.run(
        ["gh", *args],
        check=False,
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout or "gh failed").strip()
        raise SystemExit(detail)
    return proc.stdout


def artifact_rounds(names: list[str]) -> list[int]:
    found = []
    for name in names:
        match = STATE_RE.fullmatch(name)
        if match:
            found.append(int(match.group(1)))
    return sorted(set(found))


def parse_title(title: str) -> tuple[str, int] | None:
    match = TITLE_RE.fullmatch((title or "").strip())
    if not match:
        return None
    return match.group(1), int(match.group(2))


def detect_round(names: list[str], requested: int | None) -> int:
    rounds = artifact_rounds(names)
    if requested is not None:
        if requested not in rounds:
            have = ", ".join(str(item) for item in rounds) or "none"
            raise SystemExit(f"pareo-state-round-{requested} is missing; artifacts: {have}")
        return requested
    if len(rounds) == 1:
        return rounds[0]
    if not rounds:
        raise SystemExit("run has no pareo-state-round-* artifact")
    raise SystemExit(
        "run has several state artifacts; pass the round index: "
        + ", ".join(str(item) for item in rounds)
    )


def prior_runs(
    runs: list[dict],
    *,
    scenario: str,
    last_round: int,
    target_id: int,
    target_created: str,
) -> list[tuple[int, int]]:
    chosen: dict[int, tuple[str, int]] = {}
    for item in runs:
        if str(item.get("conclusion") or "") != "success":
            continue
        parsed = parse_title(str(item.get("displayTitle") or ""))
        if parsed is None:
            continue
        name, round_index = parsed
        if name != scenario or round_index > last_round:
            continue
        created = str(item.get("createdAt") or "")
        run_id = int(item["databaseId"])
        if created > target_created or (created == target_created and run_id > target_id):
            continue
        prev = chosen.get(round_index)
        if prev is None or created > prev[0] or (created == prev[0] and run_id > prev[1]):
            chosen[round_index] = (created, run_id)
    chosen[last_round] = (target_created, target_id)
    missing = [index for index in range(last_round + 1) if index not in chosen]
    if missing:
        print(
            "warning: missing successful prior rounds "
            + ", ".join(str(item) for item in missing),
            file=sys.stderr,
        )
    return [(chosen[index][1], index) for index in sorted(chosen)]


def flatten_state(dest: Path) -> None:
    nested = [path for path in dest.iterdir() if path.is_dir() and STATE_RE.fullmatch(path.name)]
    for folder in nested:
        for child in list(folder.iterdir()):
            target = dest / child.name
            if child.is_dir():
                if target.exists():
                    for nested_child in child.iterdir():
                        nested_target = target / nested_child.name
                        if nested_target.exists():
                            if nested_target.is_dir():
                                shutil.rmtree(nested_target)
                            else:
                                nested_target.unlink()
                        shutil.move(str(nested_child), str(nested_target))
                    shutil.rmtree(child)
                else:
                    shutil.move(str(child), str(target))
            else:
                if target.exists():
                    target.unlink()
                shutil.move(str(child), str(target))
        folder.rmdir()


def merge_state(src: Path, dest: Path) -> None:
    dest.mkdir(parents=True, exist_ok=True)
    for child in src.iterdir():
        target = dest / child.name
        if child.is_dir():
            shutil.copytree(child, target, dirs_exist_ok=True)
        else:
            shutil.copy2(child, target)


def download_state(run_id: int, round_index: int, dest: Path, repo: str) -> None:
    dest.mkdir(parents=True, exist_ok=True)
    # gh run download refuses to overwrite existing files, and later rounds
    # rewrite global/archive.csv. Extract into an empty staging dir first.
    with tempfile.TemporaryDirectory() as tmp:
        staging = Path(tmp)
        run_gh(
            [
                "run",
                "download",
                str(run_id),
                "--repo",
                repo,
                "--name",
                f"pareo-state-round-{round_index}",
                "--dir",
                str(staging),
            ]
        )
        flatten_state(staging)
        merge_state(staging, dest)


def write_pull_meta(dest: Path, payload: dict) -> None:
    (dest / "pull_meta.json").write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")


def pull(run_id: int, round_index: int | None, dest_root: Path, repo: str) -> Path:
    view = json.loads(
        run_gh(
            [
                "run",
                "view",
                str(run_id),
                "--repo",
                repo,
                "--json",
                "databaseId,displayTitle,workflowName,conclusion,createdAt,status",
            ]
        )
    )
    artifacts = json.loads(
        run_gh(["api", f"repos/{repo}/actions/runs/{run_id}/artifacts?per_page=100"])
    )
    names = [str(item.get("name") or "") for item in artifacts.get("artifacts") or []]
    parsed = parse_title(str(view.get("displayTitle") or ""))
    detected = detect_round(names, round_index)
    if parsed and parsed[1] != detected and round_index is None:
        detected = parsed[1] if parsed[1] in artifact_rounds(names) else detected
    last_round = detected
    dest = dest_root / str(run_id)
    if dest.exists():
        shutil.rmtree(dest)
    dest.mkdir(parents=True)
    pulls = [(run_id, last_round)]
    scenario = parsed[0] if parsed else ""
    if parsed:
        listed = json.loads(
            run_gh(
                [
                    "run",
                    "list",
                    "--repo",
                    repo,
                    "--workflow",
                    "pareo-round.yml",
                    "--limit",
                    "100",
                    "--json",
                    "databaseId,displayTitle,conclusion,createdAt",
                ]
            )
        )
        pulls = prior_runs(
            listed,
            scenario=scenario,
            last_round=last_round,
            target_id=run_id,
            target_created=str(view.get("createdAt") or ""),
        )
    for prior_id, prior_round in pulls:
        try:
            download_state(prior_id, prior_round, dest, repo)
        except SystemExit as exc:
            if prior_id == run_id:
                raise
            print(f"warning: could not pull round {prior_round} from {prior_id}: {exc}", file=sys.stderr)
    meta_path = dest / f"round-{last_round}" / "merge_meta.json"
    front = dest / "global" / "pareto_front_latest.csv"
    archive = dest / "global" / "archive.csv"
    if not meta_path.is_file() or not front.is_file() or not archive.is_file():
        raise SystemExit(f"pulled state is incomplete under {dest}")
    meta = json.loads(meta_path.read_text(encoding="utf-8"))
    write_pull_meta(
        dest,
        {
            "run_id": str(run_id),
            "repo": repo,
            "scenario": scenario,
            "round_index": last_round,
            "rounds": [{"run_id": str(item_id), "round_index": item_round} for item_id, item_round in pulls],
        },
    )
    print(f"merged state: {dest}")
    print(f"front: {front}")
    print(f"archive: {archive}")
    print(
        "n_ok={n_ok} hv={hv} stop_recommended={stop} reasons={reasons}".format(
            n_ok=meta.get("n_ok"),
            hv=meta.get("hv"),
            stop=meta.get("stop_recommended"),
            reasons=meta.get("stop_reasons"),
        )
    )
    return dest


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run_id", type=int, help="GitHub Actions run id of a pareo-round merge")
    parser.add_argument("round_index", nargs="?", type=int, help="Round index; default is the state artifact on that run")
    parser.add_argument("--repo", default=repo_name())
    parser.add_argument("--dest-root", type=Path, default=ROOT / "out" / "pareo")
    args = parser.parse_args(argv)
    pull(args.run_id, args.round_index, args.dest_root, args.repo)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
