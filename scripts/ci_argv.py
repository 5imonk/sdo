#!/usr/bin/env python3
# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

"""Print the eval argv for one matrix cell as a JSON list on stdout."""

from __future__ import annotations

import json
import sys
from pathlib import Path


def _flag(args: list[str], name: str) -> str | None:
    try:
        at = args.index(name)
    except ValueError:
        return None
    if at + 1 >= len(args):
        return None
    return args[at + 1]


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit("usage: ci_argv.py <scenario.json> <cell.json>")
    doc = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    cell = json.loads(sys.argv[2])
    commands = doc.get("commands") or [doc.get("args") or []]
    args = [arg for arg in commands[int(cell["command"])] if arg not in ("--viz", "--no-viz")]
    if doc.get("spec"):
        Path("ci-spec.json").write_text(json.dumps(doc["spec"], indent=2) + "\n", encoding="utf-8")
    slug = str(doc.get("scenario") or Path(sys.argv[1]).stem)
    dataset = _flag(args, "--glob") or _flag(args, "--file") or "data"
    dataset = "".join(ch if ch.isalnum() else "-" for ch in dataset)
    args.extend(
        [
            "--report-id",
            f"{slug}-{cell['command']}-{dataset}",
            "--trial-shard",
            str(cell["trial_shard"]),
            "--trial-shards",
            str(cell["trial_shards"]),
            "--file-shard",
            str(cell["file_shard"]),
            "--file-shards",
            str(cell["file_shards"]),
            "--repeat-shard",
            str(cell["repeat_shard"]),
            "--repeat-shards",
            str(cell["repeat_shards"]),
            "--arm-shard",
            str(cell["arm_shard"]),
            "--arm-shards",
            str(cell["arm_shards"]),
            "--experiment-shard",
            str(cell.get("experiment_shard", 1)),
            "--experiment-shards",
            str(cell.get("experiment_shards", 1)),
            "--no-viz",
        ]
    )
    json.dump(args, sys.stdout)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
