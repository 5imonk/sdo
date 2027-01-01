#!/usr/bin/env python3
# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

"""Build the GitHub Actions matrix for one scenario file.

Prints a JSON object `{"include":[...]}`. When `GITHUB_OUTPUT` is set, also
appends `matrix<<EOF` for the prepare job.
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path

PROVIDER_ORDER = (
    "sesame",
    "munich",
    "skab",
    "rialto",
    "powersupply",
    "gecco",
    "smd",
)
SESAME_CUTS = {
    "external/covertype.arff",
    "external/insects.arff",
    "external/sensor.arff",
}
FILE_PROVIDERS = {
    "external/munich_mvgrad_2023-06.arff": "munich",
    "external/rialto.arff": "rialto",
    "external/powersupply.arff": "powersupply",
    "external/gecco2018.arff": "gecco",
}


def _flag(args: list[str], name: str) -> str | None:
    try:
        return args[args.index(name) + 1]
    except (ValueError, IndexError):
        return None


def _normalize_path(value: str) -> str:
    return value.replace("\\", "/").rstrip("/")


def _arg_needs_external(value: object) -> bool:
    if not isinstance(value, str):
        return False
    path = _normalize_path(value)
    return path == "external" or path.startswith("external/")


def scenario_external_paths(doc: dict) -> list[str]:
    paths: list[str] = []
    commands = doc.get("commands") or [doc.get("args") or []]
    for args in commands:
        if not isinstance(args, list):
            continue
        for index, arg in enumerate(args):
            if arg in ("--file", "--glob") and index + 1 < len(args) and _arg_needs_external(args[index + 1]):
                paths.append(str(args[index + 1]))
            elif isinstance(arg, str) and arg not in ("--file", "--glob") and _arg_needs_external(arg):
                paths.append(arg)
    form = doc.get("form") or {}
    targets = form.get("targets") if isinstance(form, dict) else None
    if isinstance(targets, list):
        for item in targets:
            if _arg_needs_external(item):
                paths.append(str(item))
    return paths


def provider_for_path(path: str) -> str:
    normalized = _normalize_path(path)
    if normalized in ("external", "external/*") or normalized.startswith("external/*"):
        raise SystemExit(
            f"external path {path!r} is too wide; name a provider folder or a known cut"
        )
    if normalized == "external/skab" or normalized.startswith("external/skab/"):
        return "skab"
    if normalized == "external/smd" or normalized.startswith("external/smd/"):
        return "smd"
    if normalized in SESAME_CUTS:
        return "sesame"
    provider = FILE_PROVIDERS.get(normalized)
    if provider is not None:
        return provider
    raise SystemExit(f"unknown external path {path!r}")


def scenario_fetch_providers(doc: dict) -> list[str]:
    found = {provider_for_path(path) for path in scenario_external_paths(doc)}
    return [provider for provider in PROVIDER_ORDER if provider in found]


def scenario_needs_external(doc: dict) -> bool:
    return bool(scenario_fetch_providers(doc))


def matrix_for(doc: dict) -> dict:
    shards = doc.get("shards") or {}
    commands = doc.get("commands") or [doc.get("args") or []]
    if not commands or not isinstance(commands, list):
        raise SystemExit("scenario has no commands")
    search = None
    for args in commands:
        if isinstance(args, list):
            search = _flag(args, "--search") or search
    sequential = search in ("tpe", "de")
    trials = 1 if sequential else max(1, int(shards.get("trials") or 1))
    files = max(1, int(shards.get("files") or 1))
    raw_counts = shards.get("file_counts") or []
    file_counts = [
        max(1, int(raw_counts[index])) if index < len(raw_counts) else files
        for index in range(len(commands))
    ]
    repeats = 1 if sequential else max(1, int(shards.get("repeats") or 1))
    arms = max(1, int(shards.get("arms") or 1))
    experiments = max(1, int(shards.get("experiments") or 1))
    if doc.get("kind") != "experiment":
        arms = 1
        experiments = 1
    if search in (None, "off") or search is None and doc.get("kind") == "run":
        trials = 1
    include = []
    for command, n_files in enumerate(file_counts):
        file_n = min(files, n_files)
        for trial in range(1, trials + 1):
            for file in range(1, file_n + 1):
                for repeat in range(1, repeats + 1):
                    for arm in range(1, arms + 1):
                        for experiment in range(1, experiments + 1):
                            include.append(
                                {
                                    "id": f"c{command}-t{trial}-f{file}-r{repeat}-a{arm}-e{experiment}",
                                    "command": command,
                                    "trial_shard": trial,
                                    "trial_shards": trials,
                                    "file_shard": file,
                                    "file_shards": file_n,
                                    "repeat_shard": repeat,
                                    "repeat_shards": repeats,
                                    "arm_shard": arm,
                                    "arm_shards": arms,
                                    "experiment_shard": experiment,
                                    "experiment_shards": experiments,
                                }
                            )
    if len(include) > 256:
        raise SystemExit(f"matrix has {len(include)} jobs; GitHub allows 256")
    return {"include": include}


def load_scenario(path: Path) -> dict:
    if not path.is_file():
        raise SystemExit(
            f"scenario is missing on this ref: {path.as_posix()}. "
            "Commit and push it to eval/standalone, then dispatch with --ref eval/standalone."
        )
    try:
        doc = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise SystemExit(f"scenario JSON is invalid: {path.as_posix()}") from exc
    if not isinstance(doc, dict):
        raise SystemExit(f"scenario JSON is invalid: {path.as_posix()}")
    return doc


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit("usage: ci_matrix.py ci/scenarios/<name>.json")
    doc = load_scenario(Path(sys.argv[1]))
    providers = scenario_fetch_providers(doc)
    payload = json.dumps(matrix_for(doc), separators=(",", ":"))
    print(payload)
    output = os.environ.get("GITHUB_OUTPUT")
    if output:
        with open(output, "a", encoding="utf-8") as handle:
            handle.write("matrix<<EOF\n")
            handle.write(payload + "\n")
            handle.write("EOF\n")
            handle.write("need_external=" + ("true" if providers else "false") + "\n")
            handle.write("fetch_providers=" + " ".join(providers) + "\n")


if __name__ == "__main__":
    main()
