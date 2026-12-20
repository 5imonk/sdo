#!/usr/bin/env python3
"""Build the GitHub Actions matrix for one scenario file.

Prints a JSON object `{"include":[...]}`. When `GITHUB_OUTPUT` is set, also
appends `matrix<<EOF` for the prepare job.
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path


def _flag(args: list[str], name: str) -> str | None:
    try:
        return args[args.index(name) + 1]
    except (ValueError, IndexError):
        return None


def _arg_needs_external(value: object) -> bool:
    if not isinstance(value, str):
        return False
    path = value.replace("\\", "/")
    return path == "external" or path.startswith("external/")


def scenario_needs_external(doc: dict) -> bool:
    commands = doc.get("commands") or [doc.get("args") or []]
    for args in commands:
        if not isinstance(args, list):
            continue
        for index, arg in enumerate(args):
            if arg in ("--file", "--glob") and index + 1 < len(args) and _arg_needs_external(args[index + 1]):
                return True
            if _arg_needs_external(arg):
                return True
    form = doc.get("form") or {}
    targets = form.get("targets") if isinstance(form, dict) else None
    if isinstance(targets, list) and any(_arg_needs_external(item) for item in targets):
        return True
    return False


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


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit("usage: ci_matrix.py ci/scenarios/<name>.json")
    doc = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    payload = json.dumps(matrix_for(doc), separators=(",", ":"))
    print(payload)
    output = os.environ.get("GITHUB_OUTPUT")
    if output:
        with open(output, "a", encoding="utf-8") as handle:
            handle.write("matrix<<EOF\n")
            handle.write(payload + "\n")
            handle.write("EOF\n")
            handle.write(
                "need_external="
                + ("true" if scenario_needs_external(doc) else "false")
                + "\n"
            )


if __name__ == "__main__":
    main()
