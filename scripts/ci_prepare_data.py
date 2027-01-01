#!/usr/bin/env python3
# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

"""Resolve eval scenario dataset paths against an sdo-data checkout.

Committed streams under synthetic/, real/, and example/ need only the
checkout. Paths under external/ are gitignored cuts: this script maps them
with the same provider table as ci_matrix.py so CI can fetch once.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import sys
from pathlib import Path

_SCRIPTS = Path(__file__).resolve().parent
if str(_SCRIPTS) not in sys.path:
    sys.path.insert(0, str(_SCRIPTS))

from ci_matrix import _normalize_path, scenario_fetch_providers

GLOB_CHARS = set("*?[")


def normalize_path(value: str) -> str:
    path = _normalize_path(value)
    while path.startswith("./"):
        path = path[2:]
    if any(part == ".." for part in path.split("/")):
        raise SystemExit(f"path must not contain '..': {value!r}")
    return path


def is_external(path: str) -> bool:
    normalized = normalize_path(path)
    return normalized == "external" or normalized.startswith("external/")


def is_glob(path: str) -> bool:
    return any(char in path for char in GLOB_CHARS)


def _flag(args: list[object], name: str) -> str | None:
    for index, arg in enumerate(args):
        if arg == name and index + 1 < len(args) and isinstance(args[index + 1], str):
            return args[index + 1]
        prefix = f"{name}="
        if isinstance(arg, str) and arg.startswith(prefix):
            return arg[len(prefix) :]
    return None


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


def scenario_dataset_selectors(doc: dict) -> list[str]:
    paths: list[str] = []
    commands = doc.get("commands") or [doc.get("args") or []]
    for args in commands:
        if not isinstance(args, list):
            continue
        file_arg = _flag(args, "--file")
        glob_arg = _flag(args, "--glob")
        if file_arg:
            paths.append(file_arg)
        if glob_arg:
            paths.append(glob_arg)
    form = doc.get("form") or {}
    targets = form.get("targets") if isinstance(form, dict) else None
    if isinstance(targets, list):
        for item in targets:
            if isinstance(item, str) and item.strip():
                paths.append(item)
    seen: set[str] = set()
    ordered: list[str] = []
    for path in paths:
        key = normalize_path(path)
        if key and key not in seen:
            seen.add(key)
            ordered.append(key)
    if not ordered:
        raise SystemExit("scenario names no --file, --glob, or form.targets")
    return ordered


def _rel_to_data(data_dir: Path, path: Path) -> str:
    return path.resolve().relative_to(data_dir.resolve()).as_posix()


def expand_selector(selector: str, data_dir: Path, *, required: bool) -> list[str]:
    normalized = normalize_path(selector)
    root = data_dir.resolve()
    if is_glob(normalized):
        matches = sorted(
            path
            for path in data_dir.glob(normalized)
            if path.is_file() and path.suffix == ".arff"
        )
        if not matches:
            if required:
                raise SystemExit(f"no files matched {normalized}")
            return []
        return [_rel_to_data(root, path) for path in matches]
    target = (data_dir / normalized).resolve()
    try:
        target.relative_to(root)
    except ValueError as exc:
        raise SystemExit(f"path must stay under the data dir: {selector!r}") from exc
    if target.is_file():
        return [normalized]
    if target.is_dir():
        matches = sorted(path for path in target.glob("*.arff") if path.is_file())
        if not matches:
            if required:
                raise SystemExit(f"no ARFF files in {normalized}")
            return []
        return [_rel_to_data(root, path) for path in matches]
    if required:
        raise SystemExit(f"Dataset file missing: {normalized}")
    return [normalized]


def expand_selectors(selectors: list[str], data_dir: Path, *, required: bool) -> list[str]:
    seen: set[str] = set()
    ordered: list[str] = []
    for selector in selectors:
        for path in expand_selector(selector, data_dir, required=required):
            if path not in seen:
                seen.add(path)
                ordered.append(path)
    return ordered


def resolve_dataset(doc: dict, data_dir: Path | None, *, required: bool = False) -> dict:
    selectors = scenario_dataset_selectors(doc)
    providers = scenario_fetch_providers(doc)
    paths = selectors
    if data_dir is not None:
        expanded = expand_selectors(selectors, data_dir, required=required)
        if expanded:
            paths = expanded
        elif required:
            raise SystemExit("scenario resolved to no dataset files")
    return {
        "selectors": selectors,
        "paths": paths,
        "need_external": bool(providers),
        "providers": providers,
        "providers_key": "-".join(providers) if providers else "none",
    }


def check_files(paths: list[str], data_dir: Path) -> None:
    missing = [path for path in paths if not (data_dir / path).is_file()]
    if missing:
        raise SystemExit("Dataset file missing: " + ", ".join(missing))


def stage_files(paths: list[str], data_dir: Path, out_dir: Path) -> None:
    if out_dir.exists():
        shutil.rmtree(out_dir)
    for path in paths:
        src = data_dir / path
        if not src.is_file():
            raise SystemExit(f"Dataset file missing: {path}")
        dest = out_dir / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dest)


def write_github_output(resolved: dict) -> None:
    output = os.environ.get("GITHUB_OUTPUT")
    if not output:
        return
    providers = " ".join(resolved["providers"])
    with open(output, "a", encoding="utf-8") as handle:
        handle.write(f"need_external={'true' if resolved['need_external'] else 'false'}\n")
        handle.write(f"providers={providers}\n")
        handle.write(f"fetch_providers={providers}\n")
        handle.write(f"providers_key={resolved['providers_key']}\n")
        handle.write(f"paths={' '.join(resolved['paths'])}\n")


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="cmd", required=True)

    describe = sub.add_parser("describe", help="Print paths and providers")
    describe.add_argument("--scenario", required=True)
    describe.add_argument("--data-dir")

    check = sub.add_parser("check", help="Require that the dataset files exist")
    check.add_argument("--scenario", required=True)
    check.add_argument("--data-dir", required=True)

    stage = sub.add_parser("stage", help="Copy required cuts into an artifact directory")
    stage.add_argument("--scenario", required=True)
    stage.add_argument("--data-dir", required=True)
    stage.add_argument("--out", required=True)
    return parser


def main(argv: list[str] | None = None) -> None:
    args = build_parser().parse_args(argv)
    doc = load_scenario(Path(args.scenario))
    data_dir = Path(args.data_dir) if getattr(args, "data_dir", None) else None
    required = args.cmd in ("check", "stage")
    resolved = resolve_dataset(doc, data_dir, required=required)
    if args.cmd == "describe":
        write_github_output(resolved)
        json.dump(resolved, sys.stdout, indent=2)
        sys.stdout.write("\n")
        return
    if data_dir is None:
        raise SystemExit("--data-dir is missing")
    if args.cmd == "check":
        check_files(resolved["paths"], data_dir)
        print("dataset ok: " + ", ".join(resolved["paths"]))
        return
    if args.cmd == "stage":
        external = [path for path in resolved["paths"] if is_external(path)]
        stage_files(external or resolved["paths"], data_dir, Path(args.out))
        print("staged: " + ", ".join(external or resolved["paths"]))
        return
    raise SystemExit(f"unknown command {args.cmd}")


if __name__ == "__main__":
    main()
