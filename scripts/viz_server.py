#!/usr/bin/env python3
# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

"""Local dashboard for sdostream-clust-eval.

Serves this repo (viz/, out/, docs/, LICENSE, COPYING, NOTICE) and starts one ``cargo run --release`` at a time.
Bind address is loopback only. Arguments are built here; nothing is passed through a shell.
"""

from __future__ import annotations

import csv
import json
import math
import os
import re
import secrets
import shutil
import signal
import subprocess
import threading
import time
from http.server import ThreadingHTTPServer, SimpleHTTPRequestHandler
from pathlib import Path
from urllib.parse import parse_qs, urlparse

from recover_ci_scenario import ensure_scenario, remote_folder
from catalog import kpi_folder, list_catalog, list_experiment_catalog, trial_folders

ROOT = Path(__file__).resolve().parents[1]
_DATA = (ROOT / ".." / "data").resolve()
_OUT = ROOT / "out"
SETTINGS_PATH = ROOT / ".dashboard.json"
VIZ_DIR = ROOT / "viz"
HOST = "127.0.0.1"
PORT = 8766
LOG_MAX = 64_000
FORM_STATE_MAX = 512_000


def split_csv_line(line: str) -> list[str]:
    return next(csv.reader([line]), [])


def read_content_length(handler: SimpleHTTPRequestHandler, limit: int) -> int:
    raw = handler.headers.get("Content-Length", "0") or "0"
    try:
        length = int(raw)
    except ValueError as exc:
        raise ValueError("Content-Length is invalid") from exc
    if length < 0 or length > limit:
        raise ValueError("request is too large" if length > limit else "Content-Length is invalid")
    return length


def data_dir() -> Path:
    return _DATA


def out_dir() -> Path:
    return _OUT


def form_state_path() -> Path:
    return out_dir() / ".form-state.json"


PRESET_PAGES = ("trial", "random", "optimizer", "experiment", "pareo")
PRESET_KINDS = ("run", "algo")
PRESET_ALGORITHMS = ("sdostream-c", "sdostream", "dbstream", "denstream", "clustream")
PRESET_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}")
PRESET_MAX = 512_000
SDO_VALUE_KEYS = (
    "k",
    "x",
    "rho",
    "t",
    "target_sampling_rate",
    "neutral_ratio",
    "max_weight",
    "observe_neutral_ratio",
    "observe_max_weight",
    "outlier_ref_ratio",
)
SDO_CLUSTER_VALUE_KEYS = ("chi", "zeta", "e", "chi_buffer")
SDO_SWITCH_KEYS = (
    "weighted_sampling",
    "weighted_observe",
    "sample_repair",
    "ratio_agg",
    "observe_ratio_agg",
    "outlier_score",
    "outlier_ref_prob",
    "absolute_outlier_agg",
    "relative_outlier_agg",
    "label_outliers",
    "weight_labels_by_fit",
)
BASELINE_VALUE_KEYS = {
    "dbstream": (
        "clustering_threshold",
        "fading_factor",
        "intersection_factor",
        "minimum_weight",
        "cleanup_interval",
    ),
    "denstream": (
        "decaying_factor",
        "beta",
        "epsilon",
        "mu",
        "stream_speed",
        "n_samples_init",
    ),
    "clustream": (
        "micro_cluster_r_factor",
        "halflife",
        "sigma",
        "clu_mu",
        "time_gap",
        "time_window",
        "max_micro_clusters",
        "n_macro_clusters",
    ),
}
ALL_ALGORITHM_VALUE_KEYS = (
    set(SDO_VALUE_KEYS)
    | set(SDO_CLUSTER_VALUE_KEYS)
    | {key for keys in BASELINE_VALUE_KEYS.values() for key in keys}
)
ALL_ALGORITHM_SWITCH_KEYS = set(SDO_SWITCH_KEYS)
SPEC_RUN_KEYS = ("include", "mode", "lo", "hi", "list", "log")


_FAVORITES = {
    "sdostream-c": ["ari", "nmi", "purity", "v_measure", "ts"],
    "sdostream": ["outlier_roc_auc", "outlier_ap", "outlier_p_at_k"],
}
_CLUSTER_KPI_CAP = 5
_OUTLIER_KPI_CAP = 3


def load_settings() -> None:
    global _DATA, _OUT, _FAVORITES, _TOKEN, _DISPATCH, _CATALOG
    global _CHART_DEFAULT, _LOG_DOCK, _ARCHIVE_DEFAULT, _SEED, _N_REPEATS, _PLACE
    if not SETTINGS_PATH.is_file():
        return
    try:
        raw = json.loads(SETTINGS_PATH.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return
    if not isinstance(raw, dict):
        return
    data = raw.get("data_dir")
    out = raw.get("out_dir")
    if isinstance(data, str) and data.strip():
        _DATA = Path(data).expanduser().resolve()
    if isinstance(out, str) and out.strip():
        _OUT = Path(out).expanduser().resolve()
    favorites = raw.get("kpi_favorites")
    if isinstance(favorites, dict):
        _FAVORITES = normalize_favorites(favorites)
    token = raw.get("github_token")
    if isinstance(token, str):
        _TOKEN = token
    if "dispatch" in raw:
        _DISPATCH = bool(raw.get("dispatch"))
    catalog = raw.get("param_catalog")
    if isinstance(catalog, dict):
        _CATALOG = catalog
    global _PAREO, _EVAL_BINARY, _DEFAULT_METRIC_CLUSTER, _DEFAULT_METRIC_OUTLIER, _REMOTE_REPOS, _DEFAULT_BRANCH
    pareo = raw.get("pareo_root")
    if isinstance(pareo, str) and pareo.strip():
        _PAREO = Path(pareo).expanduser()
    if isinstance(raw.get("eval_binary"), str):
        _EVAL_BINARY = raw["eval_binary"]
    if isinstance(raw.get("default_metric_cluster"), str) and raw["default_metric_cluster"].strip():
        _DEFAULT_METRIC_CLUSTER = raw["default_metric_cluster"].strip()
    if isinstance(raw.get("default_metric_outlier"), str) and raw["default_metric_outlier"].strip():
        _DEFAULT_METRIC_OUTLIER = raw["default_metric_outlier"].strip()
    if isinstance(raw.get("remote_repos"), list):
        _REMOTE_REPOS = [str(item) for item in raw["remote_repos"] if str(item).strip()]
    if isinstance(raw.get("default_branch"), str) and raw["default_branch"].strip():
        _DEFAULT_BRANCH = raw["default_branch"].strip()
    if isinstance(raw.get("chart_default"), str) and raw["chart_default"].strip():
        _CHART_DEFAULT = raw["chart_default"].strip()
    if "log_dock" in raw:
        _LOG_DOCK = bool(raw.get("log_dock"))
    if "archive_default" in raw:
        _ARCHIVE_DEFAULT = bool(raw.get("archive_default"))
    if raw.get("seed") not in (None, ""):
        _SEED = str(raw.get("seed"))
    if raw.get("n_repeats") not in (None, ""):
        _N_REPEATS = str(raw.get("n_repeats"))
    if isinstance(raw.get("place"), str) and raw["place"].strip():
        _PLACE = raw["place"].strip()


def normalize_favorites(raw: dict) -> dict:
    cluster = _cap(raw.get("sdostream-c") or raw.get("cluster"), _CLUSTER_KPI_CAP, _FAVORITES["sdostream-c"])
    outlier = _cap(raw.get("sdostream") or raw.get("outlier"), _OUTLIER_KPI_CAP, _FAVORITES["sdostream"])
    return {"sdostream-c": cluster, "sdostream": outlier}


def _cap(value, limit: int, fallback: list) -> list:
    if not isinstance(value, list):
        return list(fallback)
    chosen = []
    for item in value:
        if isinstance(item, str) and item not in chosen:
            chosen.append(item)
        if len(chosen) >= limit:
            break
    return chosen or list(fallback)


def check_optional_settings_paths(pareo_raw, binary_raw) -> None:
    if isinstance(pareo_raw, str) and pareo_raw.strip():
        pareo = Path(pareo_raw).expanduser().resolve()
        if not pareo.is_dir():
            raise ValueError("Pareo checkout is not a directory")
    if isinstance(binary_raw, str) and binary_raw.strip():
        binary = Path(binary_raw).expanduser()
        if not binary.is_file():
            raise ValueError("eval binary is not a file")


def save_settings(
    data: Path,
    out: Path,
    favorites: dict | None = None,
    extra: dict | None = None,
) -> None:
    global _DATA, _OUT, _FAVORITES, _TOKEN, _DISPATCH, _CATALOG
    _DATA = data
    _OUT = out
    if favorites is not None:
        _FAVORITES = normalize_favorites(favorites)
    extra = extra or {}
    if "github_token" in extra:
        token = extra.get("github_token")
        if token is None or token == "":
            _TOKEN = ""
        elif isinstance(token, str) and token.strip() and token.strip() != "********":
            _TOKEN = token.strip()
    if "dispatch" in extra:
        _DISPATCH = bool(extra.get("dispatch"))
    if isinstance(extra.get("param_catalog"), dict):
        _CATALOG = extra["param_catalog"]
    if isinstance(extra.get("pareo_root"), str) and extra["pareo_root"].strip():
        global _PAREO
        _PAREO = Path(extra["pareo_root"]).expanduser()
    global _EVAL_BINARY, _DEFAULT_METRIC_CLUSTER, _DEFAULT_METRIC_OUTLIER, _REMOTE_REPOS, _DEFAULT_BRANCH
    global _CHART_DEFAULT, _LOG_DOCK, _ARCHIVE_DEFAULT, _SEED, _N_REPEATS, _PLACE
    if isinstance(extra.get("eval_binary"), str):
        _EVAL_BINARY = extra["eval_binary"].strip()
    if isinstance(extra.get("default_metric_cluster"), str) and extra["default_metric_cluster"].strip():
        _DEFAULT_METRIC_CLUSTER = extra["default_metric_cluster"].strip()
    if isinstance(extra.get("default_metric_outlier"), str) and extra["default_metric_outlier"].strip():
        _DEFAULT_METRIC_OUTLIER = extra["default_metric_outlier"].strip()
    if isinstance(extra.get("remote_repos"), list):
        _REMOTE_REPOS = [str(item) for item in extra["remote_repos"] if str(item).strip()]
    if isinstance(extra.get("default_branch"), str) and extra["default_branch"].strip():
        _DEFAULT_BRANCH = extra["default_branch"].strip()
    if isinstance(extra.get("chart_default"), str) and extra["chart_default"].strip():
        _CHART_DEFAULT = extra["chart_default"].strip()
    if "log_dock" in extra:
        _LOG_DOCK = bool(extra.get("log_dock"))
    if "archive_default" in extra:
        _ARCHIVE_DEFAULT = bool(extra.get("archive_default"))
    if extra.get("seed") not in (None, ""):
        _SEED = str(extra.get("seed"))
    if extra.get("n_repeats") not in (None, ""):
        _N_REPEATS = str(extra.get("n_repeats"))
    if isinstance(extra.get("place"), str) and extra["place"].strip():
        _PLACE = extra["place"].strip()
    payload = {
        "data_dir": str(data),
        "out_dir": str(out),
        "kpi_favorites": _FAVORITES,
        "dispatch": _DISPATCH,
        "param_catalog": _CATALOG,
        "eval_binary": _EVAL_BINARY,
        "default_metric_cluster": _DEFAULT_METRIC_CLUSTER,
        "default_metric_outlier": _DEFAULT_METRIC_OUTLIER,
        "remote_repos": _REMOTE_REPOS,
        "default_branch": _DEFAULT_BRANCH,
        "pareo_root": str(_PAREO) if _PAREO else "",
        "chart_default": _CHART_DEFAULT,
        "log_dock": _LOG_DOCK,
        "archive_default": _ARCHIVE_DEFAULT,
        "seed": _SEED,
        "n_repeats": _N_REPEATS,
        "place": _PLACE,
    }
    if _TOKEN:
        payload["github_token"] = _TOKEN
    SETTINGS_PATH.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    try:
        SETTINGS_PATH.chmod(0o600)
    except OSError:
        pass


def settings_payload() -> dict:
    payload = {
        "data_dir": str(data_dir()),
        "out_dir": str(out_dir()),
        "kpi_favorites": _FAVORITES,
        "token_set": bool(_TOKEN),
        "dispatch": _DISPATCH,
        "catalog": _CATALOG,
        "pareo_root": str(_PAREO) if _PAREO else "",
        "eval_binary": _EVAL_BINARY,
        "default_metric_cluster": _DEFAULT_METRIC_CLUSTER,
        "default_metric_outlier": _DEFAULT_METRIC_OUTLIER,
        "chart_default": _CHART_DEFAULT,
        "log_dock": _LOG_DOCK,
        "archive_default": _ARCHIVE_DEFAULT,
        "seed": _SEED,
        "n_repeats": _N_REPEATS,
        "place": _PLACE,
        "remote_repos": _REMOTE_REPOS,
        "default_branch": _DEFAULT_BRANCH,
    }
    return payload


_SCHEMA: dict | None = None
_TOKEN = ""
_DISPATCH = False
_DISPATCH_GUARD = threading.Lock()
_DISPATCH_ACTIVE: set[str] = set()
_CATALOG: dict = {}
_PAREO: Path | None = None
_EVAL_BINARY = ""
_DEFAULT_METRIC_CLUSTER = "ari"
_DEFAULT_METRIC_OUTLIER = "outlier-roc-auc"
_CHART_DEFAULT = "horizon"
_LOG_DOCK = True
_ARCHIVE_DEFAULT = False
_SEED = "0"
_N_REPEATS = "1"
_PLACE = "local"
_REMOTE_REPOS = ["5imonk/sdo"]
_DEFAULT_BRANCH = "eval/standalone"


def schema_payload() -> dict:
    global _SCHEMA
    if _SCHEMA is not None:
        return _SCHEMA
    cached = ROOT / "viz" / "schema.json"
    binary = None
    newest = -1.0
    for rel in ("target/release/sdostream-clust-eval", "target/debug/sdostream-clust-eval"):
        path = ROOT / rel
        if path.is_file() and path.stat().st_mtime >= newest:
            binary = path
            newest = path.stat().st_mtime
    cmd = [str(binary), "--print-schema"] if binary else ["cargo", "run", "--quiet", "--", "--print-schema"]
    proc = subprocess.run(cmd, cwd=ROOT, check=False, capture_output=True, text=True)
    if proc.returncode != 0:
        raise RuntimeError(proc.stderr.strip() or "schema export failed")
    _SCHEMA = json.loads(proc.stdout)
    try:
        cached.write_text(json.dumps(_SCHEMA, indent=2) + "\n", encoding="utf-8")
    except OSError:
        pass
    return _SCHEMA


def browse_dirs(raw: str) -> dict:
    target = Path(raw).expanduser() if raw else Path.home()
    resolved = target.resolve()
    if not resolved.is_dir():
        raise ValueError("Not a directory")
    parent = None if resolved.parent == resolved else resolved.parent
    dirs = []
    try:
        children = sorted(resolved.iterdir(), key=lambda item: item.name.lower())
    except OSError as exc:
        raise ValueError(f"Cannot list directory: {exc}") from exc
    for child in children:
        if child.name.startswith("."):
            continue
        try:
            if child.is_dir() and not child.is_symlink():
                dirs.append({"name": child.name, "path": str(child.resolve())})
        except OSError:
            continue
    return {
        "path": str(resolved),
        "parent": str(parent) if parent else None,
        "dirs": dirs,
    }

INT_FIELDS = {
    "seed": (0, 2**63 - 1),
    "window": (0, 10_000_000),
    "horizon": (0, 10_000_000),
    "cmm_horizon": (0, 10_000_000),
    "score_offset": (0, 10_000_000),
    "chunk_size": (1, 1_000_000),
    "n_trials": (1, 10_000),
    "n_repeats": (1, 1_000),
    "n_experiments": (1, 100),
    "search_seed": (0, 2**63 - 1),
    "tpe_startup": (0, 10_000),
    "de_population": (1, 10_000),
    "ts_window": (1, 10_000_000),
    "ts_neighbors": (1, 10_000_000),
}
SPEC_FIELDS = (
    ("k", "k", True, True),
    ("x", "x", True, True),
    ("rho", "rho", False, True),
    ("neutral_ratio", "neutral-ratio", False, False),
    ("max_weight", "max-weight", False, False),
    ("observe_neutral_ratio", "observe-neutral-ratio", False, False),
    ("observe_max_weight", "observe-max-weight", False, False),
    ("t", "t", False, True),
    ("target_sampling_rate", "target-sampling-rate", False, True),
    ("outlier_ref_ratio", "outlier-ref-ratio", False, False),
    ("chi", "chi", False, True),
    ("zeta", "zeta", False, True),
    ("e", "e", True, False),
    ("chi_buffer", "chi-buffer", False, False),
)
BOOL_FIELDS = (
    "weighted_sampling",
    "weighted_observe",
    "reverse_warmup",
    "label_outliers",
    "weight_labels_by_fit",
    "compute_ts",
    "no_viz",
    "viz",
    "overwrite",
    "archive",
    "activate",
    "viz_only",
)


class RunState:
    def __init__(self) -> None:
        self.lock = threading.RLock()
        self.running = False
        self.commands: list[list[str]] = []
        self.command_lines: list[str] = []
        self.log = ""
        self.exit_code: int | None = None
        self.stopped = False
        self.target_index = 0
        self.proc: subprocess.Popen[bytes] | None = None
        self.stop_requested = False
        self.run_seq = 0

    def snapshot(self) -> dict:
        with self.lock:
            return {
                "running": self.running,
                "commands": list(self.command_lines),
                "log": self.log,
                "exit_code": self.exit_code,
                "stopped": self.stopped,
                "target_index": self.target_index,
                "n_targets": len(self.commands),
                "run_seq": self.run_seq,
            }

    def append_log(self, text: str) -> None:
        with self.lock:
            self.log = (self.log + text)[-LOG_MAX:]


STATE = RunState()


def scan_targets() -> list[dict]:
    targets: list[dict] = []
    synthetic = data_dir() / "synthetic"
    if synthetic.is_dir():
        for folder in sorted(p for p in synthetic.iterdir() if p.is_dir()):
            files = sorted(folder.glob("*.arff"))
            if not files:
                continue
            rel = f"synthetic/{folder.name}"
            targets.append(
                {
                    "id": rel,
                    "kind": "glob",
                    "label": rel,
                    "glob": f"{rel}/*.arff",
                    "n_files": len(files),
                }
            )
    for top in ("example", "real", "external"):
        base = data_dir() / top
        if not base.is_dir():
            continue
        for folder in sorted(p for p in base.iterdir() if p.is_dir()):
            files = sorted(folder.glob("*.arff"))
            if not files:
                continue
            rel = f"{top}/{folder.name}"
            targets.append(
                {
                    "id": rel,
                    "kind": "glob",
                    "label": rel,
                    "glob": f"{rel}/*.arff",
                    "n_files": len(files),
                }
            )
        for path in sorted(base.glob("*.arff")):
            rel = f"{top}/{path.name}"
            targets.append(
                {
                    "id": rel,
                    "kind": "file",
                    "label": rel,
                    "file": rel,
                    "n_files": 1,
                }
            )
    return targets


def _backtick(text: str, name: str) -> str | None:
    # Do not match a suffix of a longer key (e.g. `seed` inside `search-seed`).
    match = re.search(rf"(?<![\w-]){re.escape(name)}: `([^`]*)`", text)
    return match.group(1) if match else None


SPEC_VALUE_KEYS = (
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
    "e",
    "outlier_ref_ratio",
    "chi_buffer",
)


def report_path(report_id: str) -> Path:
    text = report_id.strip().replace("\\", "/")
    if not text or text.startswith("/") or ".." in text.split("/"):
        raise ValueError("report_id is invalid")
    folder = (out_dir() / text).resolve()
    try:
        folder.relative_to(out_dir().resolve())
    except ValueError as exc:
        raise ValueError("report_id is invalid") from exc
    return folder


def report_folder(report_id: str) -> Path:
    folder = report_path(report_id)
    if not folder.is_dir():
        raise ValueError("Report not found")
    return folder


def parse_trial_id(raw: object) -> str:
    if not isinstance(raw, (str, int)) or str(raw).strip() == "":
        raise ValueError("trial_id is missing")
    text = str(raw).strip()
    if text.startswith("e"):
        rest = text[1:]
        if not rest.isdigit() or int(rest) < 1:
            raise ValueError(f"invalid trial id `{text}`")
        return f"e{int(rest)}"
    if text.isdigit() and int(text) >= 1:
        return str(int(text))
    raise ValueError(f"invalid trial id `{text}`")


def trial_dir(report_id: str, trial: str) -> Path:
    folder = report_path(report_id)
    if trial in {"1", "e1"} and (folder / "run.json").is_file() and not (folder / "trials").is_dir():
        return folder
    tid = parse_trial_id(trial)
    run_id = f"{folder.name}-{tid}"
    folders = trial_folders(out_dir(), folder, run_id, tid)
    materialized = folder / "trials" / f"trial-{tid}"
    if materialized.is_dir():
        return materialized
    kpi = kpi_folder(folders)
    if kpi.is_dir():
        return kpi
    return materialized


def next_einzel_id_at(folder: Path) -> str:
    max_n = 0
    trials = folder / "trials"
    if trials.is_dir():
        for entry in trials.iterdir():
            name = entry.name
            if not name.startswith("trial-e"):
                continue
            rest = name[len("trial-e") :]
            if rest.isdigit():
                max_n = max(max_n, int(rest))
    return f"e{max_n + 1}"


def mean_summary_metrics(summary: Path) -> dict:
    if not summary.is_file():
        return {}
    with summary.open(encoding="utf-8", newline="") as handle:
        rows = list(csv.DictReader(handle))
    if not rows:
        return {}
    out: dict = {"n_files": len(rows)}
    for src, mean_key, median_key in (
        ("ari", "mean_ari", "median_ari"),
        ("nmi", "mean_nmi", "median_nmi"),
        ("purity", "mean_purity", "median_purity"),
        ("ts", "mean_ts", "median_ts"),
        ("outlier_roc_auc", "mean_outlier_roc_auc", "median_outlier_roc_auc"),
        ("outlier_ap", "mean_outlier_ap", "median_outlier_ap"),
        ("v_measure", "mean_v_measure", "median_v_measure"),
        ("macro_f1", "mean_macro_f1", "median_macro_f1"),
        ("ami", "mean_ami", "median_ami"),
        ("cmm", "mean_cmm", "median_cmm"),
        ("homogeneity", "mean_homogeneity", "median_homogeneity"),
        ("completeness", "mean_completeness", "median_completeness"),
        ("outlier_p_at_k", "mean_outlier_p_at_k", "median_outlier_p_at_k"),
        ("outlier_tpr_at_fpr", "mean_outlier_tpr_at_fpr", "median_outlier_tpr_at_fpr"),
        ("h_ari", "mean_h_ari", "median_h_ari"),
        ("h_nmi", "mean_h_nmi", "median_h_nmi"),
        ("h_purity", "mean_h_purity", "median_h_purity"),
        ("h_homogeneity", "mean_h_homogeneity", "median_h_homogeneity"),
        ("h_completeness", "mean_h_completeness", "median_h_completeness"),
        ("h_v_measure", "mean_h_v_measure", "median_h_v_measure"),
        ("h_macro_f1", "mean_h_macro_f1", "median_h_macro_f1"),
        ("h_ami", "mean_h_ami", "median_h_ami"),
        ("h_cmm", "mean_h_cmm", "median_h_cmm"),
        ("h_outlier_roc_auc", "mean_h_outlier_roc_auc", "median_h_outlier_roc_auc"),
        ("h_outlier_ap", "mean_h_outlier_ap", "median_h_outlier_ap"),
        ("h_outlier_p_at_k", "mean_h_outlier_p_at_k", "median_h_outlier_p_at_k"),
        ("h_outlier_tpr_at_fpr", "mean_h_outlier_tpr_at_fpr", "median_h_outlier_tpr_at_fpr"),
    ):
        vals = []
        for row in rows:
            raw = row.get(src)
            if raw in (None, ""):
                continue
            try:
                vals.append(float(raw))
            except ValueError:
                continue
        if not vals:
            continue
        out[mean_key] = sum(vals) / len(vals)
        ordered = sorted(vals)
        mid = len(ordered) // 2
        out[median_key] = (
            ordered[mid] if len(ordered) % 2 else (ordered[mid - 1] + ordered[mid]) / 2
        )
    elapsed_vals = []
    for row in rows:
        raw = row.get("elapsed_s")
        if raw in (None, ""):
            continue
        try:
            elapsed_vals.append(float(raw))
        except ValueError:
            continue
    if elapsed_vals:
        out["elapsed_s"] = sum(elapsed_vals) / len(elapsed_vals)
    first = rows[0]
    for key in SPEC_VALUE_KEYS:
        if key in first and first[key] != "":
            out[key] = first[key]
    for key in (
        "batch_mode",
        "chunk_size",
        "weighted_sampling",
        "weighted_observe",
        "ratio_agg",
        "observe_ratio_agg",
        "outlier_score",
        "absolute_outlier_agg",
        "relative_outlier_agg",
        "label_outliers",
        "weight_labels_by_fit",
        "outlier_ref_prob",
        "reverse_warmup",
        "task",
        "algorithm",
    ):
        if key in first:
            out[key] = first[key]
    return out


def read_trial_kpi(folder: Path) -> dict:
    path = folder / "kpi.csv"
    if not path.is_file():
        return {}
    with path.open(encoding="utf-8", newline="") as handle:
        rows = list(csv.DictReader(handle))
    if not rows:
        return {}
    row = rows[0]
    viz_only = str(row.get("n_repeats", "")).strip() == "0"
    out: dict = {}
    for key in (
        "n_repeats",
        "viz_seed",
        "median_ari",
        "min_ari",
        "max_ari",
        "median_nmi",
        "min_nmi",
        "max_nmi",
        "median_purity",
        "min_purity",
        "max_purity",
        "median_ts",
        "min_ts",
        "max_ts",
        "elapsed_s",
        "elapsed_min",
        "elapsed_max",
    ):
        if viz_only and key != "viz_seed":
            continue
        value = row.get(key)
        if value not in (None, ""):
            out[key] = value
    return out


def build_trial_entry(folder: Path, trial_no: str) -> dict:
    summary = folder / "summary.csv"
    index = folder / "index.html"
    metrics = mean_summary_metrics(summary)
    kind = "einzel" if trial_no.startswith("e") else "search"
    entry = {
        "trial": trial_no,
        "kind": kind,
        "summary": summary.relative_to(ROOT).as_posix() if summary.is_file() else None,
        "index": index.relative_to(ROOT).as_posix() if index.is_file() else None,
        "scatters": [
            path.relative_to(ROOT).as_posix() for path in sorted(folder.glob("*_scatter.html"))
        ],
    }
    entry.update(metrics)
    entry.update(read_trial_kpi(folder))
    return entry


def _ensure_idle() -> None:
    with STATE.lock:
        proc = STATE.proc
        busy = proc is not None and proc.poll() is None
    if busy:
        raise ValueError("A run is active")


def _under_out(path: Path) -> Path:
    resolved = path.resolve()
    resolved.relative_to(out_dir().resolve())
    return resolved


SEARCH_NAMES = (
    "search.csv",
    "search_detail.csv",
    "search.md",
    "search.html",
    "search_run.log",
    "winners.csv",
)


def _search_pieces(folder: Path) -> list[Path]:
    pieces = [folder / name for name in SEARCH_NAMES if (folder / name).is_file()]
    trials = folder / "trials"
    if trials.is_dir():
        pieces.extend(
            child
            for child in trials.iterdir()
            if child.is_dir() and child.name.startswith("trial-") and not child.name.startswith("trial-e")
        )
    return pieces


def delete_trial(report_id: str, trial: str) -> None:
    tid = parse_trial_id(trial)
    folder = report_folder(report_id)
    path = folder / "trials" / f"trial-{tid}"
    if not path.is_dir():
        raise ValueError("Trial folder not found")
    shutil.rmtree(path)
    drop_search_trial(folder, tid)
    active = read_active_trial(folder)
    if active == tid:
        marker = folder / ".active-trial"
        if marker.is_file():
            marker.unlink()


def archive_report(report_id: str) -> str:
    _ensure_idle()
    folder = _under_out(report_folder(report_id))
    rel = folder.relative_to(out_dir().resolve())
    if "archive" in rel.parts:
        raise ValueError("The archive is read-only")
    if _search_pieces(folder):
        return archive_search(report_id)
    if not (folder / "run.json").is_file():
        raise ValueError("No report to archive")
    dest = out_dir() / "archive" / rel
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.exists():
        dest = dest.parent / f"{dest.name}-{int(time.time())}"
    shutil.move(str(folder), dest)
    return dest.relative_to(out_dir()).as_posix()


def restore_report(report_id: str, displaced: str | None) -> str:
    folder = _under_out(report_folder(report_id))
    rel = folder.relative_to(out_dir().resolve())
    if "search" in rel.parts:
        return restore_search(report_id, displaced)
    _ensure_idle()
    parts = list(rel.parts)
    if "archive" not in parts:
        raise ValueError("No archive")
    parts.remove("archive")
    if not parts:
        raise ValueError("Unknown target")
    target = out_dir().joinpath(*parts)
    if target.exists():
        live_id = target.relative_to(out_dir()).as_posix()
        if displaced == "archive":
            archive_report(live_id)
        elif displaced == "delete":
            delete_report(live_id)
        else:
            raise ValueError("The target already has a report")
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.move(str(folder), target)
    return target.relative_to(out_dir()).as_posix()


def delete_report(report_id: str) -> None:
    folder = _under_out(report_folder(report_id))
    rel = folder.relative_to(out_dir().resolve())
    if _search_pieces(folder) or ("archive" in rel.parts and "search" in rel.parts):
        delete_search(report_id)
        return
    _ensure_idle()
    if not (folder / "run.json").is_file() and "archive" not in rel.parts:
        raise ValueError("No report to delete")
    shutil.rmtree(folder)


def archive_search(report_id: str) -> str:
    _ensure_idle()
    folder = _under_out(report_folder(report_id))
    rel = folder.relative_to(out_dir().resolve())
    if "archive" in rel.parts:
        raise ValueError("The archive is read-only")
    pieces = _search_pieces(folder)
    if not pieces:
        raise ValueError("No search in this report")
    dest = out_dir() / "archive" / rel / "search" / str(int(time.time()))
    dest.mkdir(parents=True, exist_ok=True)
    for path in pieces:
        shutil.move(str(path), dest / path.name)
    marker = folder / ".active-trial"
    if marker.is_file():
        text = marker.read_text(encoding="utf-8").strip()
        if text and not text.startswith("e"):
            marker.unlink()
    return dest.relative_to(out_dir()).as_posix()


def delete_search(report_id: str) -> None:
    _ensure_idle()
    folder = _under_out(report_folder(report_id))
    rel = folder.relative_to(out_dir().resolve())
    if "archive" in rel.parts:
        if len(rel.parts) < 2 or rel.parts[-2] != "search":
            raise ValueError("No search archive")
        shutil.rmtree(folder)
        return
    pieces = _search_pieces(folder)
    if not pieces:
        raise ValueError("No search in this report")
    for path in pieces:
        if path.is_dir():
            shutil.rmtree(path)
        else:
            path.unlink()
    marker = folder / ".active-trial"
    if marker.is_file():
        text = marker.read_text(encoding="utf-8").strip()
        if text and not text.startswith("e"):
            marker.unlink()


def restore_search(report_id: str, displaced: str | None) -> str:
    _ensure_idle()
    folder = _under_out(report_folder(report_id))
    rel = folder.relative_to(out_dir().resolve())
    if "archive" not in rel.parts or "search" not in rel.parts:
        raise ValueError("No search archive")
    live_parts = [part for part in rel.parts[: rel.parts.index("search")] if part != "archive"]
    if not live_parts:
        raise ValueError("Unknown target")
    live = out_dir().joinpath(*live_parts)
    live.mkdir(parents=True, exist_ok=True)
    if _search_pieces(live):
        live_id = live.relative_to(out_dir()).as_posix()
        if displaced == "archive":
            archive_search(live_id)
        elif displaced == "delete":
            delete_search(live_id)
        else:
            raise ValueError("The target already has a search")
    for path in list(folder.iterdir()):
        shutil.move(str(path), live / path.name)
    folder.rmdir()
    return live.relative_to(out_dir()).as_posix()


def _experiment_folder(exp_id: str) -> Path:
    if not isinstance(exp_id, str) or not exp_id.strip() or ".." in exp_id.split("/"):
        raise ValueError("Unknown experiment")
    folder = _under_out(out_dir() / exp_id.strip())
    if not folder.is_dir():
        raise ValueError("Experiment folder not found")
    return folder


def archive_experiment(exp_id: str) -> str:
    _ensure_idle()
    folder = _experiment_folder(exp_id)
    rel = folder.relative_to(out_dir().resolve())
    if "archive" in rel.parts:
        raise ValueError("The archive is read-only")
    dest = out_dir() / "archive" / rel
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.exists():
        dest = dest.parent / f"{dest.name}-{int(time.time())}"
    shutil.move(str(folder), dest)
    return dest.relative_to(out_dir()).as_posix()


def delete_experiment(exp_id: str) -> None:
    _ensure_idle()
    folder = _experiment_folder(exp_id)
    shutil.rmtree(folder)


def restore_experiment(exp_id: str, displaced: str | None) -> str:
    _ensure_idle()
    folder = _experiment_folder(exp_id)
    rel = folder.relative_to(out_dir().resolve())
    parts = list(rel.parts)
    if "archive" not in parts:
        raise ValueError("No archive")
    parts.remove("archive")
    if not parts:
        raise ValueError("Unknown target")
    target = out_dir().joinpath(*parts)
    if target.exists():
        live_id = target.relative_to(out_dir()).as_posix()
        if displaced == "archive":
            archive_experiment(live_id)
        elif displaced == "delete":
            delete_experiment(live_id)
        else:
            raise ValueError("The target already has an experiment")
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.move(str(folder), target)
    return target.relative_to(out_dir()).as_posix()


def next_experiment_root() -> str:
    parent = out_dir() / "experiments"
    parent.mkdir(parents=True, exist_ok=True)
    n = 1
    for entry in parent.iterdir():
        if not entry.name.startswith("exp-"):
            continue
        rest = entry.name[4:]
        if rest.isdigit():
            n = max(n, int(rest) + 1)
    return f"experiments/exp-{n}"


def drop_search_trial(folder: Path, trial: str) -> None:
    """Remove one trial id from the search tables. Einzel ids look like e3."""
    want = str(trial).strip()
    for name in ("search.csv", "search_detail.csv"):
        path = folder / name
        if not path.is_file():
            continue
        lines = path.read_text(encoding="utf-8").splitlines(keepends=True)
        if not lines:
            continue
        header = next(csv.reader([lines[0].rstrip("\r\n")]), [])
        try:
            trial_at = header.index("trial")
        except ValueError:
            trial_at = 0
        kept = [lines[0]]
        for line in lines[1:]:
            cells = next(csv.reader([line.rstrip("\r\n")]), [])
            got = cells[trial_at].strip() if trial_at < len(cells) else ""
            if got != want:
                kept.append(line)
        path.write_text("".join(kept), encoding="utf-8")


def read_search_trial(report_id: str, trial: str | int) -> dict[str, str]:
    folder = report_folder(report_id)
    path = folder / "search.csv"
    if not path.is_file():
        raise ValueError("search.csv is missing")
    want = str(trial).strip()
    with path.open(encoding="utf-8", newline="") as handle:
        reader = csv.DictReader(handle)
        for row in reader:
            if str(row.get("trial", "")).strip() == want:
                legacy = {
                    "outlier_ref_ratio": "5",
                    "chi_buffer": "1",
                }
                copied = {
                    "observe_neutral_ratio": "neutral_ratio",
                    "observe_max_weight": "max_weight",
                }

                def present(key: str) -> bool:
                    if str(row.get(key, "")).strip():
                        return True
                    source = copied.get(key)
                    return bool(source and str(row.get(source, "")).strip())

                missing = [
                    key
                    for key in SPEC_VALUE_KEYS
                    if key != "e" and key not in legacy and not present(key)
                ]
                if missing:
                    raise ValueError(f"Trial {want}: Spalten fehlen ({', '.join(missing)})")
                out = {}
                for key in SPEC_VALUE_KEYS:
                    text = str(row.get(key, "")).strip()
                    if not text and key in copied:
                        text = str(row.get(copied[key], "")).strip()
                    out[key] = text or legacy.get(key, "")
                if not out["e"]:
                    out["e"] = "3"
                return out
    raise ValueError(f"Trial {want} nicht in search.csv")


def _out_dir_folder(raw: object) -> Path | None:
    if not isinstance(raw, str) or not raw.strip():
        return None
    text = raw.strip().replace("\\", "/")
    if text.startswith("out/"):
        text = text[4:]
    try:
        folder = report_path(text)
    except ValueError:
        return None
    return folder if folder.is_dir() else None


def _stored_hps(folder: Path) -> dict[str, str]:
    found: dict[str, str] = {}
    try:
        doc = json.loads((folder / "run.json").read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        doc = None
    params = doc.get("parameters") if isinstance(doc, dict) and isinstance(doc.get("parameters"), dict) else {}
    for key in SPEC_VALUE_KEYS:
        text = str(params.get(key, "")).strip()
        if text:
            found[key] = text
    for name in ("scores.csv", "summary.csv"):
        path = folder / name
        if not path.is_file():
            continue
        with path.open(encoding="utf-8", newline="") as handle:
            rows = list(csv.DictReader(handle))
        if rows:
            for key in SPEC_VALUE_KEYS:
                text = str(rows[0].get(key, "")).strip()
                if text:
                    found[key] = text
        break
    return found


def apply_replay_run(body: dict) -> dict:
    """Fill empty visualization specs from the designated run's stored HPs."""
    if body.get("replay_trial") is not None:
        return body
    if body.get("viz_only") is not True:
        return body
    folder = _out_dir_folder(body.get("out_dir"))
    if folder is None:
        return body
    stored = _stored_hps(folder)
    if not stored:
        return body
    specs = dict(body.get("specs") if isinstance(body.get("specs"), dict) else {})
    for key in SPEC_VALUE_KEYS:
        raw = specs.get(key) if isinstance(specs.get(key), dict) else None
        value = str((raw or {}).get("value") or "").strip()
        if value or key not in stored:
            continue
        filled = dict(raw or {})
        filled["include"] = True
        filled["mode"] = "fixed"
        filled["value"] = stored[key]
        filled.setdefault("lo", "")
        filled.setdefault("hi", "")
        filled.setdefault("log", False)
        specs[key] = filled
    out = dict(body)
    out["specs"] = specs
    return out


def apply_replay_trial(body: dict) -> dict:
    """Override specs/meta from search.csv so promote cannot send the wrong HPs."""
    raw = body.get("replay_trial")
    if raw is None:
        return body
    if not isinstance(raw, dict):
        raise ValueError("replay_trial must be an object")
    report_id = raw.get("report_id")
    trial = raw.get("trial")
    if not isinstance(report_id, str) or not report_id.strip():
        raise ValueError("replay_trial.report_id is missing")
    if trial is None or str(trial).strip() == "":
        raise ValueError("replay_trial.trial is missing")
    hp = read_search_trial(report_id.strip(), trial)
    folder = report_folder(report_id.strip())
    meta = search_replay(folder) or {}
    algorithm = meta.get("algorithm") or ""
    if not algorithm:
        parts = report_id.strip().replace("\\", "/").split("/")
        for part in reversed(parts):
            if part in ALGORITHMS or part == "sdo":
                algorithm = "sdostream-c" if part == "sdo" else part
                break
    sampling = meta.get("weighted_sampling", True) is not False
    observe = meta.get("weighted_observe") is True
    out = dict(body)
    out["search"] = "off"
    if algorithm:
        out["algorithm"] = algorithm
        out["task"] = "outlier" if algorithm == "sdostream" else "cluster"
    out["seed"] = str(meta.get("seed", out.get("seed", "0")))
    # Scatter from the report view is one visualization run, not the KPI repeats.
    # A fresh seed is drawn here so the logged command can reproduce that scatter.
    out["n_repeats"] = "1"
    out["viz_only"] = True
    out["viz"] = True
    out["no_viz"] = False
    out["viz_seed"] = str(secrets.randbits(63))
    out["window"] = str(meta.get("window", out.get("window", "1000")))
    out["horizon"] = str(meta.get("horizon", out.get("horizon", "1000")))
    out["cmm_horizon"] = str(meta.get("cmm_horizon", out.get("cmm_horizon", "1000")))
    out["outlier_fpr"] = str(meta.get("outlier_fpr", out.get("outlier_fpr", "0.01")))
    out["score_offset"] = str(meta.get("score_offset", out.get("score_offset", "0")))
    out["chunk_size"] = str(meta.get("chunk_size", out.get("chunk_size", "16")))
    out["batch_mode"] = meta.get("batch_mode") or out.get("batch_mode") or "parallel"
    out["ratio_agg"] = meta.get("ratio_agg") or out.get("ratio_agg") or "geometric-mean"
    out["observe_ratio_agg"] = (
        meta.get("observe_ratio_agg") or meta.get("ratio_agg") or out.get("observe_ratio_agg") or "geometric-mean"
    )
    out["reverse_warmup"] = meta.get("reverse_warmup") is True
    out["weighted_sampling"] = sampling
    out["weighted_observe"] = observe
    out["sample_repair"] = meta.get("sample_repair") or "full"
    out["outlier_score"] = meta.get("outlier_score") or "both"
    out["absolute_outlier_agg"] = meta.get("absolute_outlier_agg") or "median"
    out["relative_outlier_agg"] = meta.get("relative_outlier_agg") or "geometric-mean"
    out["label_outliers"] = meta.get("label_outliers", True) is not False
    out["weight_labels_by_fit"] = meta.get("weight_labels_by_fit", True) is not False
    out["outlier_ref_prob"] = meta.get("outlier_ref_prob") or "0.5"
    out["specs"] = {
        key: {
            "include": True,
            "mode": "fixed",
            "value": hp[key],
            "lo": "",
            "hi": "",
            "log": False,
        }
        for key in SPEC_VALUE_KEYS
    }
    # Materialize under trials/trial-<n>/ (never report-root eval slot).
    out["trial_out"] = parse_trial_id(trial)
    return out


def _argv_flags(folder: Path) -> dict[str, str]:
    path = folder / "search_argv.txt"
    if not path.is_file():
        return {}
    lines = [line.strip() for line in path.read_text(encoding="utf-8", errors="replace").splitlines() if line.strip()]
    flags: dict[str, str] = {}
    index = 0
    while index < len(lines):
        token = lines[index]
        if token.startswith("--") and index + 1 < len(lines) and not lines[index + 1].startswith("--"):
            flags[token[2:]] = lines[index + 1]
            index += 2
        else:
            index += 1
    return flags


def search_replay(folder: Path) -> dict | None:
    page = folder / "search.md"
    if not page.is_file():
        return None
    text = page.read_text(encoding="utf-8", errors="replace")[:4000]
    head = text.lstrip().splitlines()[0].lower() if text.strip() else ""
    algorithm = "sdostream-c"
    if "dbstream" in head:
        algorithm = "dbstream"
    elif "denstream" in head:
        algorithm = "denstream"
    elif "clustream" in head:
        algorithm = "clustream"
    elif "sdostream-c" in head or "sdostream-clust" in head:
        algorithm = "sdostream-c"
    elif "sdostream evaluation" in head:
        algorithm = "sdostream"
    sdo = algorithm == "sdostream-c"
    argv = _argv_flags(folder)

    def num(name: str, default: str | None) -> str | None:
        raw = _backtick(text, name)
        if raw is not None and raw.isdigit():
            return raw
        return default

    def flag(name: str, default: bool | None) -> bool | None:
        raw = _backtick(text, name)
        if raw == "true":
            return True
        if raw == "false":
            return False
        return default

    def text_or(name: str, argv_name: str, default: str | None) -> str | None:
        raw = _backtick(text, name)
        if raw is not None:
            return raw
        if argv_name in argv:
            return argv[argv_name]
        return default

    ratio = text_or("ratio_agg", "ratio-agg", "geometric-mean" if sdo else None)
    observe_ratio = text_or("observe_ratio_agg", "observe-ratio-agg", ratio if sdo else None)
    batch = text_or("batch-mode", "batch-mode", "parallel" if sdo else None)
    if batch not in ("parallel", "incremental"):
        batch = "parallel" if sdo else None
    return {
        "algorithm": algorithm,
        "seed": num("seed", argv.get("seed") or ("0" if sdo else None)),
        "n_repeats": num("n-repeats", argv.get("n-repeats") or ("1" if sdo else None)),
        "repeat_agg": text_or("repeat_agg", "repeat-agg", "penalized-median" if sdo else None),
        "repeat_agg_param": _backtick(text, "repeat_agg_param") or "",
        "window": num("window", argv.get("window") or ("1000" if sdo else None)),
        "horizon": num("horizon", argv.get("horizon") or ("1000" if sdo else None)),
        "cmm_horizon": num("cmm-horizon", argv.get("cmm-horizon") or ("1000" if sdo else None)),
        "outlier_fpr": text_or("outlier_fpr", "outlier-fpr", "0.01" if sdo else None),
        "score_offset": num("score-offset", argv.get("score-offset") or ("0" if sdo else None)),
        "chunk_size": num("chunk-size", "16" if sdo else None),
        "batch_mode": batch,
        "weighted_sampling": flag("weighted_sampling", True if sdo else None),
        "weighted_observe": flag("weighted_observe", False if sdo else None),
        "sample_repair": text_or("sample_repair", "sample-repair", "full" if sdo else None),
        "ratio_agg": ratio,
        "observe_ratio_agg": observe_ratio,
        "outlier_score": text_or("outlier_score", "outlier-score", "both" if sdo else None),
        "absolute_outlier_agg": text_or("absolute_outlier_agg", "absolute-outlier-agg", "median" if sdo else None),
        "relative_outlier_agg": text_or(
            "relative_outlier_agg", "relative-outlier-agg", "geometric-mean" if sdo else None
        ),
        "label_outliers": flag("label_outliers", True if sdo else None),
        "weight_labels_by_fit": flag("weight_labels_by_fit", True if sdo else None),
        "outlier_ref_prob": text_or("outlier_ref_prob", "outlier-ref-prob", "0.5" if sdo else None),
        "reverse_warmup": flag("reverse_warmup", False if sdo else None),
        "mode": _backtick(text, "Mode"),
        "metric": _backtick(text, "metric"),
        "n_trials": _backtick(text, "trials"),
        "search_seed": _backtick(text, "search-seed"),
        "log_scale": _backtick(text, "log-scale"),
        "sample": _backtick(text, "sample"),
        "tpe_startup": _backtick(text, "tpe-startup"),
        "tpe_gamma": _backtick(text, "tpe-gamma"),
        "tpe_init": _backtick(text, "tpe-init"),
        "tpe_random": _backtick(text, "tpe-random"),
        "de_population": _backtick(text, "de-population"),
    }


def empty_form_state() -> dict:
    return {"form": None, "selected": [], "datasets": {}, "ui": {}, "pages": {}}


def normalize_ui_state(raw: object) -> dict:
    if not isinstance(raw, dict):
        return {}
    out: dict = {}
    report = raw.get("results_report")
    if isinstance(report, str) and report.strip() and ".." not in report.split("/"):
        out["results_report"] = report.strip().replace("\\", "/")
    return out


def load_form_state() -> dict:
    if not form_state_path().is_file():
        return empty_form_state()
    try:
        raw = json.loads(form_state_path().read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError):
        return empty_form_state()
    return normalize_form_state(raw)


def normalize_form_state(raw: object) -> dict:
    if not isinstance(raw, dict):
        return empty_form_state()
    selected = raw.get("selected")
    datasets = raw.get("datasets")
    form = raw.get("form")
    pages = raw.get("pages")
    return {
        "form": form if isinstance(form, dict) else None,
        "selected": [item for item in selected if isinstance(item, str)] if isinstance(selected, list) else [],
        "datasets": datasets if isinstance(datasets, dict) else {},
        "ui": normalize_ui_state(raw.get("ui")),
        "pages": pages if isinstance(pages, dict) else {},
    }


def save_form_state(payload: dict) -> None:
    out_dir().mkdir(parents=True, exist_ok=True)
    tmp = form_state_path().with_suffix(".tmp")
    text = json.dumps(payload, ensure_ascii=False, indent=2) + "\n"
    tmp.write_text(text, encoding="utf-8")
    tmp.replace(form_state_path())


def presets_dir() -> Path:
    return out_dir() / ".presets"


def preset_page(raw: object) -> str:
    page = str(raw or "").strip()
    if page not in PRESET_PAGES:
        raise ValueError("preset page is invalid")
    return page


def preset_name(raw: object) -> str:
    name = str(raw or "").strip()
    if not PRESET_NAME.fullmatch(name):
        raise ValueError("preset name: letters, digits, dot, underscore, hyphen")
    return name


def preset_kind(raw: object) -> str:
    kind = str(raw or "").strip()
    if kind not in PRESET_KINDS:
        raise ValueError("preset kind is invalid")
    return kind


def preset_algorithm(raw: object) -> str:
    algorithm = str(raw or "").strip()
    if algorithm not in PRESET_ALGORITHMS:
        raise ValueError("preset algorithm is invalid")
    return algorithm


def preset_path(page: str, name: str) -> Path:
    return presets_dir() / preset_page(page) / f"{preset_name(name)}.json"


def run_preset_path(page: str, name: str) -> Path:
    return presets_dir() / "run" / preset_page(page) / f"{preset_name(name)}.json"


def algo_preset_path(algorithm: str, name: str) -> Path:
    return presets_dir() / "algo" / preset_algorithm(algorithm) / f"{preset_name(name)}.json"


def _list_json_stems(folder: Path) -> list[str]:
    if not folder.is_dir():
        return []
    names = []
    for path in sorted(folder.glob("*.json")):
        if PRESET_NAME.fullmatch(path.stem):
            names.append(path.stem)
    return names


def list_preset_names(page: str) -> list[str]:
    return _list_json_stems(presets_dir() / preset_page(page))


def list_run_preset_names(page: str) -> list[str]:
    names = set(_list_json_stems(presets_dir() / "run" / preset_page(page)))
    names.update(list_preset_names(page))
    return sorted(names)


def list_algo_preset_names(algorithm: str) -> list[str]:
    return _list_json_stems(presets_dir() / "algo" / preset_algorithm(algorithm))


def algorithm_value_keys(algorithm: str) -> tuple[str, ...]:
    token = preset_algorithm(algorithm)
    if token in BASELINE_VALUE_KEYS:
        return BASELINE_VALUE_KEYS[token]
    if token == "sdostream":
        return SDO_VALUE_KEYS
    return SDO_VALUE_KEYS + SDO_CLUSTER_VALUE_KEYS


def algorithm_switch_keys(algorithm: str) -> tuple[str, ...]:
    token = preset_algorithm(algorithm)
    if token in BASELINE_VALUE_KEYS:
        return ()
    return SDO_SWITCH_KEYS


def strip_spec_values(specs: object) -> dict:
    if not isinstance(specs, dict):
        return {}
    out: dict = {}
    for key, spec in specs.items():
        if not isinstance(spec, dict):
            continue
        cleaned = {field: spec[field] for field in SPEC_RUN_KEYS if field in spec}
        if cleaned:
            out[str(key)] = cleaned
    return out


def strip_eval_run_params(params: dict) -> dict:
    out = {key: value for key, value in params.items() if key not in ALL_ALGORITHM_VALUE_KEYS and key not in ALL_ALGORITHM_SWITCH_KEYS}
    if "specs" in params:
        out["specs"] = strip_spec_values(params.get("specs"))
    return out


def strip_pareo_run_params(params: dict) -> dict:
    out = dict(params)
    form = params.get("form")
    if isinstance(form, dict):
        out["form"] = strip_eval_run_params(form)
    if "specs" in params:
        out["specs"] = strip_spec_values(params.get("specs"))
    return out


def normalize_legacy_preset(raw: object) -> dict:
    if not isinstance(raw, dict):
        raise ValueError("JSON object expected")
    page = preset_page(raw.get("page"))
    name = preset_name(raw.get("name"))
    place = raw.get("place")
    if place not in ("local", "github"):
        raise ValueError("preset place is invalid")
    params = raw.get("params")
    if not isinstance(params, dict):
        raise ValueError("preset params are missing")
    selected = raw.get("selected")
    if selected is None:
        selected = []
    if not isinstance(selected, list) or not all(isinstance(item, str) for item in selected):
        raise ValueError("preset selected must be a list of ids")
    tasks_raw = raw.get("tasks")
    tasks = {"cluster": None, "outlier": None}
    if isinstance(tasks_raw, dict):
        for key in ("cluster", "outlier"):
            item = tasks_raw.get(key)
            if item is None:
                continue
            if not isinstance(item, dict):
                raise ValueError("preset tasks are invalid")
            tasks[key] = item
    scenario = raw.get("scenario")
    if scenario is None:
        scenario = ""
    if not isinstance(scenario, str):
        raise ValueError("preset scenario is invalid")
    shards_raw = raw.get("shards")
    shards: dict[str, str] = {}
    if isinstance(shards_raw, dict):
        for key in ("file", "trial", "repeat", "arm", "experiment"):
            if shards_raw.get(key) is None:
                continue
            shards[key] = str(shards_raw[key])
    elif shards_raw is not None:
        raise ValueError("preset shards are invalid")
    return {
        "kind": "legacy",
        "name": name,
        "page": page,
        "place": place,
        "params": params,
        "selected": selected,
        "tasks": tasks,
        "scenario": scenario.strip(),
        "shards": shards,
    }


def normalize_run_preset(raw: object) -> dict:
    doc = normalize_legacy_preset(raw)
    page = doc["page"]
    params = doc["params"]
    tasks = {"cluster": None, "outlier": None}
    for key in ("cluster", "outlier"):
        item = doc["tasks"].get(key)
        if isinstance(item, dict):
            tasks[key] = strip_eval_run_params(item)
    return {
        "kind": "run",
        "name": doc["name"],
        "page": page,
        "place": doc["place"],
        "params": strip_pareo_run_params(params) if page == "pareo" else strip_eval_run_params(params),
        "selected": doc["selected"],
        "tasks": tasks,
        "scenario": doc["scenario"],
        "shards": doc["shards"],
    }


def normalize_algo_preset(raw: object) -> dict:
    if not isinstance(raw, dict):
        raise ValueError("JSON object expected")
    for forbidden in ("place", "selected", "scenario", "shards"):
        if forbidden in raw and raw.get(forbidden) not in (None, "", [], {}):
            raise ValueError(f"algorithm preset must not carry {forbidden}")
    name = preset_name(raw.get("name"))
    algorithm = preset_algorithm(raw.get("algorithm"))
    values_raw = raw.get("values")
    switches_raw = raw.get("switches")
    if values_raw is None:
        values_raw = {}
    if switches_raw is None:
        switches_raw = {}
    if not isinstance(values_raw, dict) or not isinstance(switches_raw, dict):
        raise ValueError("algorithm preset values are invalid")
    allowed_values = set(algorithm_value_keys(algorithm))
    allowed_switches = set(algorithm_switch_keys(algorithm))
    values = {}
    for key, value in values_raw.items():
        if key not in allowed_values or value is None:
            continue
        values[key] = str(value)
    switches = {}
    for key, value in switches_raw.items():
        if key not in allowed_switches:
            continue
        switches[key] = value
    return {
        "kind": "algo",
        "name": name,
        "algorithm": algorithm,
        "values": values,
        "switches": switches,
    }


def _read_json(path: Path) -> dict:
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise ValueError("preset JSON is invalid") from exc
    if not isinstance(raw, dict):
        raise ValueError("JSON object expected")
    return raw


def _write_json(path: Path, doc: dict) -> dict:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    tmp.replace(path)
    return doc


def read_preset(page: str, name: str) -> dict:
    run_path = run_preset_path(page, name)
    if run_path.is_file():
        doc = normalize_run_preset(_read_json(run_path))
        if doc["page"] != preset_page(page) or doc["name"] != preset_name(name):
            raise ValueError("preset JSON is invalid")
        return doc
    path = preset_path(page, name)
    if not path.is_file():
        raise ValueError("preset is missing")
    doc = normalize_legacy_preset(_read_json(path))
    if doc["page"] != preset_page(page) or doc["name"] != preset_name(name):
        raise ValueError("preset JSON is invalid")
    return doc


def read_algo_preset(algorithm: str, name: str) -> dict:
    path = algo_preset_path(algorithm, name)
    if not path.is_file():
        raise ValueError("preset is missing")
    doc = normalize_algo_preset(_read_json(path))
    if doc["algorithm"] != preset_algorithm(algorithm) or doc["name"] != preset_name(name):
        raise ValueError("preset JSON is invalid")
    return doc


def write_preset(body: dict) -> dict:
    kind = preset_kind(body.get("kind"))
    if kind == "algo":
        doc = normalize_algo_preset(body)
        return _write_json(algo_preset_path(doc["algorithm"], doc["name"]), doc)
    doc = normalize_run_preset(body)
    return _write_json(run_preset_path(doc["page"], doc["name"]), doc)


def delete_preset(page: str, name: str) -> None:
    run_path = run_preset_path(page, name)
    legacy_path = preset_path(page, name)
    removed = False
    if run_path.is_file():
        run_path.unlink()
        removed = True
    if legacy_path.is_file():
        legacy_path.unlink()
        removed = True
    if not removed:
        raise ValueError("preset is missing")


def delete_algo_preset(algorithm: str, name: str) -> None:
    path = algo_preset_path(algorithm, name)
    if not path.is_file():
        raise ValueError("preset is missing")
    path.unlink()


def delete_named_preset(body: dict) -> dict:
    kind = str(body.get("kind") or "").strip()
    name = preset_name(body.get("name"))
    if kind == "algo":
        algorithm = preset_algorithm(body.get("algorithm"))
        delete_algo_preset(algorithm, name)
        return {"kind": "algo", "algorithm": algorithm, "name": name}
    page = preset_page(body.get("page"))
    delete_preset(page, name)
    return {"kind": "run", "page": page, "name": name}


def eval_slot_occupied(folder: Path) -> bool:
    """Match Rust slots::eval_paths: summary/index or plot/scatter leftovers."""
    if not folder.is_dir():
        return False
    for name in ("summary.csv", "summary.md", "index.html", "kpi.csv"):
        if (folder / name).is_file():
            return True
    for path in folder.iterdir():
        if not path.is_file():
            continue
        name = path.name
        if name.endswith(
            ("_hist.svg", "_clusters.svg", "_scores.svg", "_scatter.html", "_predictions.csv")
        ):
            return True
    return False


def read_active_trial(folder: Path) -> str | None:
    path = folder / ".active-trial"
    if not path.is_file():
        return None
    text = path.read_text(encoding="utf-8", errors="replace").strip()
    return text or None


def search_has_trial(report_id: str, trial: str) -> bool:
    path = report_folder(report_id) / "search.csv"
    if not path.is_file():
        return False
    want = str(trial).strip()
    with path.open(encoding="utf-8", newline="") as handle:
        for row in csv.DictReader(handle):
            if str(row.get("trial", "")).strip() == want:
                return True
    return False


def write_active_trial(report_id: str, trial: str) -> None:
    tid = parse_trial_id(trial)
    folder = report_folder(report_id)
    trial_folder = folder / "trials" / f"trial-{tid}"
    if not (trial_folder / "summary.csv").is_file() and not search_has_trial(report_id, tid):
        raise ValueError(f"Trial `{tid}` hat weder summary.csv noch eine Zeile in search.csv")
    (folder / ".active-trial").write_text(f"{tid}\n", encoding="utf-8")


UI_LOG_MAX = 200_000


def ui_log_path(report_id: str) -> Path:
    return report_folder(report_id) / ".ui-log"


def read_ui_log(report_id: str) -> str:
    path = ui_log_path(report_id)
    if not path.is_file():
        return ""
    return path.read_text(encoding="utf-8", errors="replace")[-UI_LOG_MAX:]


def append_ui_log(report_id: str, text: str) -> str:
    if not isinstance(text, str) or not text:
        raise ValueError("text is missing")
    chunk = text[-64_000:]
    path = ui_log_path(report_id)
    prev = path.read_text(encoding="utf-8", errors="replace") if path.is_file() else ""
    merged = (prev + chunk)[-UI_LOG_MAX:]
    path.write_text(merged, encoding="utf-8")
    return merged


def _under_experiments(folder: Path) -> bool:
    try:
        rel = folder.relative_to(out_dir())
    except ValueError:
        return False
    return "experiments" in rel.parts


def _origin(rel: str) -> dict:
    parts = rel.split("/")
    if parts and parts[0] == "remote" and len(parts) > 1:
        return {"source": "remote", "run_id": parts[1]}
    return {"source": "local", "run_id": None}


def _is_experiment_budget(budget: Path) -> bool:
    try:
        parts = budget.parent.relative_to(out_dir()).parts
    except ValueError:
        return False
    if not parts:
        return False
    if parts[0] == "remote":
        return True
    if "experiments" not in parts:
        return False
    index = parts.index("experiments")
    return index + 1 < len(parts) and (
        parts[index + 1].startswith("exp-") or parts[index + 1].startswith("experiment-")
    )


_RUN_DIR = re.compile(r"^run-\d+$")


def _search_trials(arm_dir: Path) -> list[dict]:
    path = arm_dir / "search.csv"
    if not path.is_file():
        return []
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    if len(lines) < 2:
        return []
    header = split_csv_line(lines[0])
    try:
        file_at = header.index("file")
        trial_at = header.index("trial")
    except ValueError:
        return []
    seen: dict[str, set[str]] = {}
    for line in lines[1:]:
        if not line:
            continue
        cells = split_csv_line(line)
        if file_at >= len(cells) or trial_at >= len(cells):
            continue
        seen.setdefault(cells[file_at], set()).add(cells[trial_at])
    return [{"file": name, "n": len(trials)} for name, trials in sorted(seen.items())]


def list_experiments() -> list[dict]:
    if not out_dir().is_dir():
        return []
    catalog_items = list_experiment_catalog(out_dir(), ROOT)
    groups: dict[str, dict] = {}
    for budget in out_dir().rglob("budget.csv"):
        if not _is_experiment_budget(budget):
            continue
        folder = budget.parent
        rel_parts = list(folder.relative_to(out_dir()).parts)
        key = folder.relative_to(out_dir()).as_posix()
        dataset = folder.name
        for index, part in enumerate(rel_parts):
            if part.startswith("exp-"):
                key = "/".join(rel_parts[: index + 1])
                dataset = "/".join(rel_parts[index + 1 :]) or part
                break
        run_id = ""
        if _RUN_DIR.match(folder.name):
            run_id = folder.name
            parent_parts = dataset.split("/")
            dataset = "/".join(parent_parts[:-1]) if len(parent_parts) > 1 else parent_parts[0]
            if dataset == run_id:
                dataset = folder.parent.name
        arms = []
        for child in sorted(path for path in folder.iterdir() if path.is_dir()):
            if _RUN_DIR.match(child.name):
                continue
            arm = {"name": child.name, "trials": _search_trials(child)}
            test = child / "test.csv"
            validation = child / "validation.csv"
            argv = child / "search_argv.txt"
            if test.is_file():
                arm["test"] = test.relative_to(ROOT).as_posix()
            if validation.is_file():
                arm["validation"] = validation.relative_to(ROOT).as_posix()
            if argv.is_file():
                arm["argv"] = argv.relative_to(ROOT).as_posix()
            if "test" in arm or "validation" in arm:
                arms.append(arm)
        group = groups.get(key)
        if group is None:
            group = {
                "id": key,
                "datasets": [],
                "archived": key.startswith("archive/") or "/archive/" in key,
                **_origin(key),
            }
            groups[key] = group
        budget_row = {}
        budget_lines = budget.read_text(encoding="utf-8", errors="replace").splitlines()
        if len(budget_lines) >= 2:
            budget_row = dict(zip(split_csv_line(budget_lines[0]), split_csv_line(budget_lines[1])))
        run = {
            "id": run_id,
            "budget": budget.relative_to(ROOT).as_posix(),
            "arms": arms,
            "n_trials": budget_row.get("n_trials", ""),
            "trials_done": budget_row.get("trials_done", ""),
        }
        existing = next((row for row in group["datasets"] if row["id"] == dataset), None)
        if existing is None:
            group["datasets"].append(
                {
                    "id": dataset,
                    "budget": run["budget"],
                    "arms": arms,
                    "runs": [run],
                }
            )
        else:
            existing["runs"].append(run)
    found = list(groups.values())
    for item in found:
        item["datasets"].sort(key=lambda row: row["id"])
        for row in item["datasets"]:
            row["runs"].sort(key=lambda run: run["id"])
            first_run = row["runs"][0]
            row["budget"] = first_run["budget"]
            row["arms"] = first_run["arms"]
        first = item["datasets"][0]
        item["budget"] = first["budget"]
        item["arms"] = first["arms"]
        item["scenario"] = ""
        remote = remote_folder(out_dir(), item["id"])
        if remote is not None:
            folder, run_id = remote
            item["scenario"] = ensure_scenario(
                folder,
                run_id,
                [row["id"] for row in item["datasets"]],
            )
    found.sort(key=lambda item: item["id"])
    catalog_by_id = {item["id"]: item for item in catalog_items}
    for item in found:
        item["task"] = (catalog_by_id.get(item["id"]) or {}).get("task") or "cluster"
    known = {item["id"] for item in found}
    for item in catalog_items:
        if item["id"] in known:
            continue
        folder = out_dir() / item["id"]
        budget = folder / "budget.csv"
        arms = []
        if folder.is_dir():
            for child in sorted(path for path in folder.iterdir() if path.is_dir()):
                arm = {"name": child.name, "trials": _search_trials(child)}
                test = child / "test.csv"
                validation = child / "validation.csv"
                if test.is_file():
                    arm["test"] = test.relative_to(ROOT).as_posix()
                if validation.is_file():
                    arm["validation"] = validation.relative_to(ROOT).as_posix()
                if "test" in arm or "validation" in arm:
                    arms.append(arm)
        found.append(
            {
                "id": item["id"],
                "datasets": [
                    {
                        "id": item.get("dataset") or item["id"],
                        "budget": budget.relative_to(ROOT).as_posix() if budget.is_file() else "",
                        "arms": arms,
                        "runs": [],
                    }
                ],
                "archived": item.get("archived", False),
                "budget": budget.relative_to(ROOT).as_posix() if budget.is_file() else "",
                "arms": arms,
                "scenario": "",
                "source": item.get("place") or "local",
                "run_id": None,
                "task": item.get("task") or "cluster",
            }
        )
    found.sort(key=lambda item: item["id"])
    return found


_PAREO_META_COLUMNS = {
    "run_id",
    "round_index",
    "region_id",
    "lineage_id",
    "shard_index",
    "param_hash",
    "status",
    "elapsed_s",
    "pareo_elapsed_s",
    "scenario_name",
    "space_version",
    "dataset_fingerprint",
    "pareo_version",
    "scenario_seed",
    "eval_seeds",
    "shard_seed",
    "error_reason",
    "params_json",
    "continuous_json",
    "trial",
}


def _repo_rel(path: Path) -> str | None:
    if not path.is_file():
        return None
    try:
        return path.relative_to(ROOT).as_posix()
    except ValueError:
        return None


def _csv_headers(path: Path) -> list[str]:
    if not path.is_file():
        return []
    try:
        line = path.read_text(encoding="utf-8").splitlines()[0]
    except (OSError, IndexError):
        return []
    return split_csv_line(line)


def _pareo_front_objectives(front: Path, archive: Path) -> list[str]:
    headers = _csv_headers(front) or _csv_headers(archive)
    if "status" in headers:
        start = headers.index("status") + 1
        return headers[start : start + 2]
    names = [name for name in headers if name not in _PAREO_META_COLUMNS]
    return names[:2]


_PAREO_MIN_OBJECTIVES = {"elapsed_s", "k", "target_sampling_rate"}


def _pareo_objective_senses(
    objectives: list[str],
    bounds_min: object,
    bounds_max: object,
) -> list[str]:
    senses = []
    mins = bounds_min if isinstance(bounds_min, list) else []
    maxs = bounds_max if isinstance(bounds_max, list) else []
    for index, name in enumerate(objectives):
        sense = "min" if name in _PAREO_MIN_OBJECTIVES else "max"
        if index < len(mins) and index < len(maxs):
            lo, hi = mins[index], maxs[index]
            if isinstance(lo, (int, float)) and isinstance(hi, (int, float)):
                # HV bounds are sense-flipped: a min objective lands below zero.
                if hi < 0 or (lo < 0 and hi <= 0):
                    sense = "min"
                elif lo >= 0 and hi >= 0:
                    sense = "max"
        senses.append(sense)
    return senses


def _csv_dict_rows(path: Path) -> list[dict]:
    if not path.is_file():
        return []
    try:
        with path.open(encoding="utf-8", newline="") as handle:
            return list(csv.DictReader(handle))
    except OSError:
        return []


def _parse_params_json(raw: object) -> dict:
    if isinstance(raw, dict):
        return raw
    if not isinstance(raw, str) or not raw.strip():
        return {}
    try:
        loaded = json.loads(raw)
    except json.JSONDecodeError:
        return {}
    return loaded if isinstance(loaded, dict) else {}


def _values_equal(left: object, right: object) -> bool:
    if str(left).strip() == str(right).strip():
        return True
    try:
        return float(left) == float(right)
    except (TypeError, ValueError):
        return False


def _params_cover(wanted: dict, got: dict) -> bool:
    if not wanted:
        return False
    for key, value in wanted.items():
        if key not in got or not _values_equal(value, got[key]):
            return False
    return True


def _seed_sort_key(path: Path) -> tuple[int, int | str]:
    suffix = path.name.removeprefix("seed-")
    if suffix.isdigit():
        return (0, int(suffix))
    return (1, path.name)


def _seed_run_manifest(seed_dir: Path) -> Path | None:
    direct = seed_dir / "run.json"
    if direct.is_file():
        return direct
    runs = seed_dir / "runs"
    if not runs.is_dir():
        return None
    manifests = sorted(path for path in runs.glob("*/run.json") if path.is_file())
    return manifests[0] if manifests else None


def _catalog_id_for_run(manifest: Path) -> str | None:
    folder = manifest.parent
    if not ((folder / "scores.csv").is_file() or (folder / "summary.csv").is_file()):
        return None
    try:
        return folder.relative_to(out_dir()).as_posix()
    except ValueError:
        return None


def _find_pareo_trial_run(study: Path, row: dict) -> str | None:
    wanted = _parse_params_json(row.get("params_json"))
    if not wanted:
        return None
    round_index = str(row.get("round_index") or "").strip()
    shard_index = str(row.get("shard_index") or "").strip()
    if round_index.isdigit() and shard_index.isdigit():
        roots = [study / f"round-{round_index}" / f"shard-{shard_index}"]
    else:
        roots = [study]
    for root in roots:
        if not root.is_dir():
            continue
        trials = sorted(path for path in root.glob("trial-*") if path.is_dir())
        if root == study:
            trials = sorted(path for path in study.rglob("trial-*") if path.is_dir())
        for trial in trials:
            seeds = sorted((path for path in trial.glob("seed-*") if path.is_dir()), key=_seed_sort_key)
            for seed in seeds:
                manifest = _seed_run_manifest(seed)
                if manifest is None:
                    continue
                try:
                    doc = json.loads(manifest.read_text(encoding="utf-8"))
                except (OSError, json.JSONDecodeError):
                    continue
                params = doc.get("parameters") if isinstance(doc, dict) else None
                if not isinstance(params, dict) or not _params_cover(wanted, params):
                    continue
                catalog_id = _catalog_id_for_run(manifest)
                if catalog_id:
                    return catalog_id
    return None


def _pareo_open_runs(study: Path, archive: Path) -> dict[str, str]:
    found: dict[str, str] = {}
    for row in _csv_dict_rows(archive):
        key = str(row.get("param_hash") or "").strip()
        if not key or key in found:
            continue
        catalog_id = _find_pareo_trial_run(study, row)
        if catalog_id:
            found[key] = catalog_id
    return found


def _round_dirs(study: Path) -> list[tuple[int, Path]]:
    found = []
    for folder in study.glob("round-*"):
        if not folder.is_dir():
            continue
        suffix = folder.name.removeprefix("round-")
        if suffix.isdigit() and (folder / "merge_meta.json").is_file():
            found.append((int(suffix), folder))
    found.sort()
    return found


def describe_pareo_study(study: Path) -> dict | None:
    rounds = _round_dirs(study)
    if not rounds:
        return None
    last_index, last_dir = rounds[-1]
    front = study / "global" / "pareto_front_latest.csv"
    archive = study / "global" / "archive.csv"
    regions = last_dir / "regions.csv"
    trials = last_dir / "trials.csv"
    hv_history = []
    stop = ""
    n_ok = None
    last_meta: dict = {}
    for index, folder in rounds:
        try:
            meta = json.loads((folder / "merge_meta.json").read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        if not isinstance(meta, dict):
            continue
        hv_history.append({"round": index, "hv": meta.get("hv")})
        if index == last_index:
            last_meta = meta
            reasons = meta.get("stop_reasons") or []
            if isinstance(reasons, list):
                reason_text = ", ".join(str(item) for item in reasons if item)
            else:
                reason_text = str(reasons)
            flag = "recommended" if meta.get("stop_recommended") else "continue"
            stop = flag if not reason_text else f"{flag}: {reason_text}"
            n_ok = meta.get("n_ok")
    pull_meta = {}
    pull_path = study / "pull_meta.json"
    if pull_path.is_file():
        try:
            loaded = json.loads(pull_path.read_text(encoding="utf-8"))
            if isinstance(loaded, dict):
                pull_meta = loaded
        except (OSError, json.JSONDecodeError):
            pull_meta = {}
    archive_meta = {}
    archive_meta_path = study / "global" / "archive_meta.json"
    if archive_meta_path.is_file():
        try:
            loaded = json.loads(archive_meta_path.read_text(encoding="utf-8"))
            if isinstance(loaded, dict):
                archive_meta = loaded
        except (OSError, json.JSONDecodeError):
            archive_meta = {}
    scenario = str(pull_meta.get("scenario") or archive_meta.get("scenario_slug") or study.name)
    label = f"{scenario} · {study.name}"
    try:
        study_id = study.relative_to(ROOT).as_posix()
    except ValueError:
        return None
    objectives = _pareo_front_objectives(front, archive)
    bounds_min = archive_meta.get("hv_bounds_min")
    bounds_max = archive_meta.get("hv_bounds_max")
    bounds_path = study / "global" / "hv_scale_bounds.json"
    if (not isinstance(bounds_min, list) or not isinstance(bounds_max, list)) and bounds_path.is_file():
        try:
            bounds = json.loads(bounds_path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            bounds = {}
        if isinstance(bounds, dict):
            bounds_min = bounds.get("min")
            bounds_max = bounds.get("max")
    epsilon = last_meta.get("pareto_epsilon")
    if not (isinstance(epsilon, list) and len(epsilon) >= 2):
        epsilon = [0.0, 0.0]
    return {
        "id": study_id,
        "label": label,
        "scenario": scenario,
        "round_index": last_index,
        "objectives": objectives,
        "objective_senses": _pareo_objective_senses(objectives, bounds_min, bounds_max),
        "pareto_epsilon": [epsilon[0], epsilon[1]],
        "epsilon_auto_active": bool(last_meta.get("epsilon_auto_active")),
        "hv_history": hv_history,
        "front": _repo_rel(front),
        "archive": _repo_rel(archive),
        "regions": _repo_rel(regions),
        "trials": _repo_rel(trials),
        "stop": stop,
        "n_ok": n_ok,
        "has_runs": any(study.rglob("run.json")),
        "open_runs": _pareo_open_runs(study, archive),
    }


def list_pareo_studies() -> list[dict]:
    found = []
    root = out_dir() / "pareo"
    if not root.is_dir():
        return found
    for folder in sorted(path for path in root.iterdir() if path.is_dir()):
        study = describe_pareo_study(folder)
        if study:
            found.append(study)
    return found


def list_reports() -> list[dict]:
    return list_catalog(out_dir(), ROOT)


def list_reports_legacy() -> list[dict]:
    if not out_dir().is_dir():
        return []
    found: dict[str, dict] = {}

    def slot(key: str) -> dict:
        if key not in found:
            found[key] = {
                "id": key,
                "summary": None,
                "index": None,
                "search": None,
                "search_html": None,
                "scatters": [],
                "trials": [],
                "replay": None,
                "archived": key.startswith("archive/") or "/archive/" in key,
                **_origin(key),
            }
        return found[key]

    def trial_parent(folder: Path) -> tuple[str, str] | None:
        parts = folder.relative_to(out_dir()).parts
        if len(parts) >= 2 and parts[-2] == "trials" and parts[-1].startswith("trial-"):
            parent = "/".join(parts[:-2])
            if not parent:
                return None
            return parent, parts[-1].removeprefix("trial-")
        return None

    for summary in out_dir().rglob("summary.csv"):
        folder = summary.parent
        if _under_experiments(folder):
            continue
        trial = trial_parent(folder)
        if trial is None:
            # Legacy root-level eval artifacts: ignore for listing.
            continue
        parent_key, trial_no = trial
        item = slot(parent_key)
        item["trials"].append(build_trial_entry(folder, trial_no))
    for search in out_dir().rglob("search.csv"):
        folder = search.parent
        if _under_experiments(folder):
            continue
        rel = folder.relative_to(out_dir()).as_posix()
        if trial_parent(folder) is not None:
            continue
        item = slot(rel)
        item["search"] = search.relative_to(ROOT).as_posix()
        page = folder / "search.html"
        if page.is_file():
            item["search_html"] = page.relative_to(ROOT).as_posix()
    for key, item in found.items():
        folder = out_dir() / key
        if folder.is_dir():
            item["replay"] = search_replay(folder)
            active = read_active_trial(folder)
            if active is not None:
                try:
                    active = parse_trial_id(active)
                except ValueError:
                    active = None
            item["active_trial"] = active
            if active is not None and (folder / "trials" / f"trial-{active}" / "summary.csv").is_file():
                active_dir = folder / "trials" / f"trial-{active}"
                item["summary"] = (active_dir / "summary.csv").relative_to(ROOT).as_posix()
                index = active_dir / "index.html"
                item["index"] = index.relative_to(ROOT).as_posix() if index.is_file() else None
                item["scatters"] = [
                    path.relative_to(ROOT).as_posix()
                    for path in sorted(active_dir.glob("*_scatter.html"))
                ]
            else:
                item["summary"] = None
                item["index"] = None
                item["scatters"] = []
            item["next_einzel"] = next_einzel_id_at(folder)
            item["eval_occupied"] = False
        else:
            item["active_trial"] = None
            item["eval_occupied"] = False
            item["next_einzel"] = "e1"
        def trial_sort_key(row: dict) -> tuple:
            tid = str(row["trial"])
            if tid.startswith("e"):
                return (0, int(tid[1:] or 0))
            if tid.isdigit():
                return (1, int(tid))
            return (2, 0)

        item["trials"].sort(key=trial_sort_key)
        item["search_occupied"] = bool(item["search"])
    return [found[key] for key in sorted(found)]


def parse_number(raw: object, name: str, *, integer: bool = False, bounds: tuple[int, int] | None = None) -> str:
    if not isinstance(raw, str) or not raw.strip():
        raise ValueError(f"{name} is missing")
    text = raw.strip()
    if "," in text:
        raise ValueError(f"{name}: nur ein Punkt als Dezimaltrennzeichen")
    try:
        value = float(text)
    except ValueError as exc:
        raise ValueError(f"{name} ist keine Zahl") from exc
    if not math.isfinite(value):
        raise ValueError(f"{name} ist nicht endlich")
    if integer or bounds is not None:
        lo, hi = bounds or (0, 2**63 - 1)
        if abs(value - round(value)) > 1e-9 or not lo <= int(round(value)) <= hi:
            raise ValueError(f"{name} is outside {lo}..{hi}")
        return str(int(round(value)))
    # Keep the caller's decimal text (search.csv / UI). Re-formatting with
    # `.12g` used to change random-search floats and break activate replay.
    return text


def check_float(name: str, text: str) -> None:
    value = float(text)
    if name in (
        "t",
        "target_sampling_rate",
        "neutral_ratio",
        "observe_neutral_ratio",
        "outlier_ref_ratio",
    ) and value <= 0:
        raise ValueError(f"{name} must be > 0")
    if name in ("max_weight", "observe_max_weight") and value <= 1:
        raise ValueError(f"{name} must be > 1")
    if name == "chi" and value <= 0:
        raise ValueError("chi must be > 0")
    if name == "zeta" and not 0.0 <= value <= 1.0:
        raise ValueError("zeta must lie in [0, 1]")
    if name == "rho" and not 0.0 <= value < 1.0:
        raise ValueError("rho must lie in [0, 1)")
    if name == "chi_buffer" and not _chi_buffer_fixed_ok(value):
        raise ValueError("chi_buffer must lie in (0, 1) or be a non-negative integer")


def _chi_buffer_fixed_ok(value: float) -> bool:
    if not math.isfinite(value) or value < 0:
        return False
    fraction = 0.0 < value < 1.0
    count = abs(value - round(value)) <= 1e-9
    return fraction or count


def spec_searchable(body: dict, key: str) -> bool:
    sampling = body.get("weighted_sampling", True) is not False
    observe = body.get("weighted_observe") is True
    score = body.get("outlier_score") or "both"
    labels = body.get("label_outliers", True) is not False
    if key in ("neutral_ratio", "max_weight"):
        return sampling
    if key in ("observe_neutral_ratio", "observe_max_weight"):
        return observe
    if key == "outlier_ref_ratio":
        return score in ("both", "relative") or labels
    return True


def parse_spec(key: str, flag: str, raw: object, *, integer: bool, core: bool, search_on: bool) -> dict:
    if not isinstance(raw, dict):
        raise ValueError(f"{key} is missing")
    include = raw.get("include", True if core else False)
    if not isinstance(include, bool):
        raise ValueError(f"{key}: include must be true or false")
    ranged = search_on and include
    wide = {
        "time_window",
        "max_micro_clusters",
        "n_macro_clusters",
        "cleanup_interval",
        "stream_speed",
        "n_samples_init",
        "time_gap",
    }
    int_bounds = (1, 10_000) if key == "e" else (1, 10**9) if key in wide else (1, 100_000)
    if ranged and raw.get("mode") == "list":
        parts = [part.strip() for part in str(raw.get("list") or "").split(",")]
        parts = [part for part in parts if part]
        if len(parts) < 2:
            raise ValueError(f"{key}: list needs at least two values")
        values = []
        for part in parts:
            value = parse_number(part, key, integer=integer, bounds=int_bounds if integer else None)
            check_float(key, value)
            values.append(value)
        return {"flag": flag, "arg": ",".join(values), "log": False, "range": True}
    if ranged:
        lo = parse_number(raw.get("lo"), f"{key} from", integer=integer, bounds=int_bounds if integer else None)
        hi = parse_number(raw.get("hi"), f"{key} to", integer=integer, bounds=int_bounds if integer else None)
        if not (float(lo) < float(hi)):
            raise ValueError(f"{key}: lo must be < hi")
        log = raw.get("log", False)
        if not isinstance(log, bool):
            raise ValueError(f"{key}: log must be true or false")
        if log and integer and (float(lo) < 1 or float(hi) < 1):
            raise ValueError(f"{key}: log needs bounds >= 1")
        if log and not integer and (float(lo) <= 0 or float(hi) <= 0):
            raise ValueError(f"{key}: log needs bounds > 0")
        check_float(key, lo)
        check_float(key, hi)
        if key == "chi_buffer" and not (0.0 < float(lo) < 1.0 and 0.0 < float(hi) < 1.0):
            raise ValueError("chi_buffer search must lie in (0, 1)")
        return {"flag": flag, "arg": f"{lo}:{hi}", "log": log, "range": True}
    value = parse_number(
        raw.get("value"),
        key,
        integer=integer,
        bounds=int_bounds if integer else None,
    )
    check_float(key, value)
    return {"flag": flag, "arg": value, "log": False, "range": False}


def parse_stop(body: dict, search: str) -> dict:
    empty = {
        "stop_patience": "",
        "stop_min_delta": "0",
        "stop_plateau_window": "",
        "stop_plateau_rel": "",
        "repeat_prune": True,
        "repeat_prune_after": "2",
    }
    if search not in ("tpe", "de"):
        return empty
    patience = body.get("stop_patience")
    if patience not in (None, ""):
        empty["stop_patience"] = parse_number(
            patience, "stop-patience", integer=True, bounds=(1, 10_000)
        )
    delta = body.get("stop_min_delta")
    if delta not in (None, ""):
        text = parse_number(delta, "stop-min-delta")
        if float(text) < 0.0:
            raise ValueError("stop-min-delta must be >= 0")
        empty["stop_min_delta"] = text
    if empty["stop_min_delta"] not in ("", "0") and not empty["stop_patience"]:
        raise ValueError("stop-min-delta needs stop-patience")
    window = body.get("stop_plateau_window")
    rel = body.get("stop_plateau_rel")
    has_window = window not in (None, "")
    has_rel = rel not in (None, "")
    if has_window != has_rel:
        raise ValueError("stop-plateau-window and stop-plateau-rel are only valid together")
    if has_window:
        empty["stop_plateau_window"] = parse_number(
            window, "stop-plateau-window", integer=True, bounds=(1, 10_000)
        )
        text = parse_number(rel, "stop-plateau-rel")
        if not float(text) > 0.0:
            raise ValueError("stop-plateau-rel must be > 0")
        empty["stop_plateau_rel"] = text
    prune = body.get("repeat_prune", True)
    if prune in (False, "false", "off", "0", 0):
        empty["repeat_prune"] = False
    else:
        empty["repeat_prune"] = True
    after = body.get("repeat_prune_after", "2")
    if after in (None, ""):
        after = "2"
    empty["repeat_prune_after"] = parse_number(
        after, "repeat-prune-after", integer=True, bounds=(1, 1_000)
    )
    return empty


def validate_params(body: dict) -> dict:
    search = body.get("search", "off")
    if search not in ("off", "random", "tpe", "de", "grid"):
        raise ValueError("search must be off, random, grid, tpe, or de")
    experiment = body.get("experiment") is True
    sample = body.get("sample", "uniform")
    if sample not in ("uniform", "sobol"):
        raise ValueError("sample must be uniform or sobol")
    tpe_init = body.get("tpe_init", "random")
    if tpe_init not in ("random", "sobol"):
        raise ValueError("tpe-init must be random or sobol")
    tpe_gamma = parse_number(body.get("tpe_gamma", "0.4"), "tpe-gamma")
    if not 0.0 < float(tpe_gamma) < 1.0:
        raise ValueError("tpe-gamma must lie in (0, 1)")
    tpe_random = parse_number(body.get("tpe_random", "0.25"), "tpe-random")
    if not 0.0 <= float(tpe_random) <= 1.0:
        raise ValueError("tpe-random must lie in [0, 1]")
    params: dict = {
        "search": search,
        "log_scale": [],
        "sample": sample,
        "tpe_init": tpe_init,
        "tpe_gamma": tpe_gamma,
        "tpe_random": tpe_random,
        "tpe_startup": parse_number(
            body.get("tpe_startup", "10"), "tpe-startup", integer=True, bounds=INT_FIELDS["tpe_startup"]
        ),
    }
    raw_pop = body.get("de_population", "20")
    if raw_pop in (None, ""):
        raw_pop = "20"
    params["de_population"] = parse_number(
        raw_pop, "de-population", integer=True, bounds=INT_FIELDS["de_population"]
    )
    params.update(parse_stop(body, search))
    if search != "off":
        if search != "grid":
            params["n_trials"] = parse_number(body.get("n_trials"), "n-trials", integer=True, bounds=INT_FIELDS["n_trials"])
        params["search_seed"] = parse_number(
            body.get("search_seed"), "search-seed", integer=True, bounds=INT_FIELDS["search_seed"]
        )
        metric = body.get("metric", "ari")
        if metric not in RANK_METRICS:
            raise ValueError("metric is not a ranking KPI")
        params["metric"] = metric
    if experiment and search == "off":
        raise ValueError("an experiment needs a search")
    algorithms = active_algorithms(body, experiment)
    params["task"] = "outlier" if algorithms == ["sdostream"] else "cluster"
    params["algorithm"] = algorithms[0]
    params["algorithms"] = algorithms
    if search != "off":
        metric = params.get("metric", "ari")
        outlier_metric = metric.startswith("outlier-") or metric.startswith("h-outlier-")
        if params["task"] == "outlier" and not outlier_metric:
            raise ValueError("sdostream ranks an outlier metric")
        if params["task"] != "outlier" and outlier_metric and body.get("label_outliers") is False:
            raise ValueError("outlier metrics need label-outliers")
        if "clustream" in algorithms:
            macro = body.get("n_macro_clusters")
            specs = body.get("specs") if isinstance(body.get("specs"), dict) else {}
            spec = specs.get("n_macro_clusters") if isinstance(specs.get("n_macro_clusters"), dict) else {}
            value = spec.get("value") or spec.get("list") or spec.get("lo") or macro
            if value in (None, ""):
                raise ValueError("CluStream search requires n-macro-clusters")
    params["experiment"] = experiment
    fraction = parse_number(body.get("val_fraction", "0.5"), "val-fraction")
    if experiment and not 0.0 < float(fraction) < 1.0:
        raise ValueError("val-fraction must lie in (0, 1)")
    params["val_fraction"] = fraction
    params["test_continue"] = body.get("test_continue") is True
    raw_test_offset = body.get("test_score_offset")
    if raw_test_offset not in (None, ""):
        params["test_score_offset"] = parse_number(
            raw_test_offset, "test-score-offset", integer=True, bounds=(0, 10**9)
        )
    else:
        params["test_score_offset"] = None
    if experiment:
        params["arms"] = parse_arms(expand_arms(body.get("arm_flags"), algorithms))
    else:
        params["arms"] = []
    specs = body.get("specs")
    if not isinstance(specs, dict):
        raise ValueError("specs is missing")
    parsed = []
    if "sdostream-c" in algorithms or "sdostream" in algorithms:
        for key, flag, integer, core in SPEC_FIELDS:
            if key in CLUSTER_SPEC_KEYS and "sdostream-c" not in algorithms:
                continue
            parsed.append(
                parse_spec(
                    key,
                    flag,
                    specs.get(key),
                    integer=integer,
                    core=core,
                    search_on=search != "off" and spec_searchable(body, key),
                )
            )
    for algo, key, flag, integer, core, omit in BASELINE_SPEC_FIELDS:
        if algo not in algorithms:
            continue
        raw = specs.get(key)
        if not isinstance(raw, dict):
            raw = {}
        search_on = search != "off" and spec_searchable(body, key)
        include = raw.get("include", True if core else False)
        ranged = search_on and include is True
        if omit and not ranged and not str(raw.get("value") or "").strip():
            continue
        parsed.append(
            parse_spec(
                key,
                flag,
                raw,
                integer=integer,
                core=core,
                search_on=search_on,
            )
        )
    if search != "off" and not any(item["range"] for item in parsed):
        raise ValueError("at least one parameter needs a range")
    params["specs"] = parsed
    params["log_scale"] = [item["flag"] for item in parsed if item["log"]]
    for name, bounds in INT_FIELDS.items():
        if name in ("n_trials", "search_seed", "n_repeats", "n_experiments", "tpe_startup", "de_population"):
            continue
        default = {
            "ts_window": "100",
            "ts_neighbors": "1000",
            "horizon": "1000",
            "cmm_horizon": "1000",
        }.get(name)
        raw = body.get(name, default) if default is not None else body.get(name)
        params[name] = parse_number(raw, name, integer=True, bounds=bounds)
    batch = body.get("batch_mode")
    if batch not in ("parallel", "incremental"):
        raise ValueError("batch-mode must be parallel or incremental")
    params["batch_mode"] = batch
    ratio = body.get("ratio_agg", "geometric-mean")
    if ratio not in ("geometric-mean", "max", "min", "mean", "median"):
        raise ValueError("ratio-agg is invalid")
    params["ratio_agg"] = ratio
    observe_ratio = body.get("observe_ratio_agg", "geometric-mean")
    if observe_ratio not in ("geometric-mean", "max", "min", "mean", "median"):
        raise ValueError("observe-ratio-agg is invalid")
    params["observe_ratio_agg"] = observe_ratio
    repeat = body.get("repeat_agg", "penalized-median")
    if repeat not in REPEAT_AGG_DEFAULTS:
        raise ValueError("repeat-agg is invalid")
    params["repeat_agg"] = repeat
    params["repeat_agg_param"] = _repeat_param(body.get("repeat_agg_param"), repeat, "repeat-agg-param")
    if params.get("arms"):
        _stamp_repeat(params)
    for name, default in (
        ("outlier_score", "both"),
        ("absolute_outlier_agg", "median"),
        ("relative_outlier_agg", "geometric-mean"),
    ):
        value = body.get(name, default)
        allowed = ("both", "absolute", "relative") if name == "outlier_score" else (
            "geometric-mean", "max", "min", "mean", "median"
        )
        if value not in allowed:
            raise ValueError(f"{name} is invalid")
        params[name] = value
    prob = parse_number(str(body.get("outlier_ref_prob", "0.5")), "outlier-ref-prob")
    if not 0.0 < float(prob) < 1.0:
        raise ValueError("outlier-ref-prob must lie in (0, 1)")
    params["outlier_ref_prob"] = prob
    fpr = parse_number(str(body.get("outlier_fpr", "0.01")), "outlier-fpr")
    if not 0.0 <= float(fpr) <= 1.0:
        raise ValueError("outlier-fpr must lie in [0, 1]")
    params["outlier_fpr"] = fpr
    params["n_repeats"] = parse_number(
        body.get("n_repeats", "1"), "n-repeats", integer=True, bounds=INT_FIELDS["n_repeats"]
    )
    params["n_experiments"] = parse_number(
        body.get("n_experiments", "1"),
        "n-experiments",
        integer=True,
        bounds=INT_FIELDS["n_experiments"],
    )
    raw_viz_seed = body.get("viz_seed")
    if raw_viz_seed not in (None, ""):
        params["viz_seed"] = parse_number(
            raw_viz_seed, "viz-seed", integer=True, bounds=INT_FIELDS["seed"]
        )
    else:
        params["viz_seed"] = None
    params["out_dir"] = clean_out_dir(body.get("out_dir"))
    for name in BOOL_FIELDS:
        default = name in (
            "label_outliers",
            "weight_labels_by_fit",
            "compute_ts",
        )
        value = body.get(name, default)
        if not isinstance(value, bool):
            raise ValueError(f"{name} must be true or false")
        params[name] = value
    ts_sigma = parse_number(str(body.get("ts_sigma", "1")), "ts-sigma")
    if float(ts_sigma) < 0.0:
        raise ValueError("ts-sigma must be >= 0")
    params["ts_sigma"] = ts_sigma
    if not experiment and params.get("metric") == "ts" and not params["compute_ts"]:
        raise ValueError("metric ts needs compute-ts")
    if params["overwrite"] and params["archive"]:
        raise ValueError("overwrite and archive cannot be combined")
    if params["viz"] and params["no_viz"]:
        raise ValueError("viz and no_viz cannot be combined")
    repair = body.get("sample_repair", "full")
    if repair not in ("full", "candidate", "frozen"):
        raise ValueError("sample-repair must be full, candidate, or frozen")
    params["sample_repair"] = repair
    params["initial_points"] = clean_initial_points(body.get("initial_points"))
    trial_out = body.get("trial_out")
    if trial_out is None or trial_out == "":
        params["trial_out"] = None
    else:
        params["trial_out"] = parse_trial_id(trial_out)
    return params


ALGORITHMS = ("sdostream-c", "sdostream", "dbstream", "denstream", "clustream")
RANK_METRICS = (
    "ari", "nmi", "purity", "v-measure", "macro-f1", "ami", "cmm", "ts",
    "h-ari", "h-nmi", "h-purity", "h-v-measure", "h-macro-f1", "h-ami", "h-cmm",
    "outlier-roc-auc", "outlier-ap", "outlier-p-at-k", "outlier-tpr-at-fpr",
    "h-outlier-roc-auc", "h-outlier-ap", "h-outlier-p-at-k", "h-outlier-tpr-at-fpr",
)


def canonical_algorithm(token: str) -> str:
    if token == "sdo":
        return "sdostream-c"
    return token
CLUSTER_SPEC_KEYS = {"chi", "zeta", "e", "chi_buffer"}

BASELINE_SPEC_FIELDS = (
    ("dbstream", "clustering_threshold", "clustering-threshold", False, True, False),
    ("dbstream", "fading_factor", "fading-factor", False, True, False),
    ("dbstream", "intersection_factor", "intersection-factor", False, True, False),
    ("dbstream", "minimum_weight", "minimum-weight", False, True, False),
    ("dbstream", "cleanup_interval", "cleanup-interval", True, False, False),
    ("denstream", "decaying_factor", "decaying-factor", False, True, False),
    ("denstream", "beta", "beta", False, True, False),
    ("denstream", "epsilon", "epsilon", False, True, False),
    ("denstream", "mu", "mu", False, False, False),
    ("denstream", "stream_speed", "stream-speed", True, False, False),
    ("denstream", "n_samples_init", "n-samples-init", True, False, False),
    ("clustream", "micro_cluster_r_factor", "micro-cluster-r-factor", False, True, False),
    ("clustream", "halflife", "halflife", False, True, False),
    ("clustream", "sigma", "sigma", False, True, False),
    ("clustream", "clu_mu", "clu-mu", False, True, False),
    ("clustream", "time_gap", "time-gap", True, False, False),
    ("clustream", "time_window", "time-window", True, False, True),
    ("clustream", "max_micro_clusters", "max-micro-clusters", True, False, True),
    ("clustream", "n_macro_clusters", "n-macro-clusters", True, False, True),
)

ARM_FIELDS = [
    ("weighted_sampling", "sampling", [("true", "an"), ("false", "aus")], True),
    ("weighted_observe", "observe", [("true", "an"), ("false", "aus")], True),
    ("sample_repair", "repair", [("full", "full"), ("candidate", "candidate"), ("frozen", "frozen")], False),
    ("ratio_agg", "ratio", [("geometric-mean", "geometric-mean"), ("mean", "mean"), ("median", "median"), ("min", "min"), ("max", "max")], False),
    ("observe_ratio_agg", "ratio_o", [("geometric-mean", "geometric-mean"), ("mean", "mean"), ("median", "median"), ("min", "min"), ("max", "max")], False),
    ("absolute_outlier_agg", "abs", [("geometric-mean", "geometric-mean"), ("mean", "mean"), ("median", "median"), ("min", "min"), ("max", "max")], False),
    ("relative_outlier_agg", "rel", [("geometric-mean", "geometric-mean"), ("mean", "mean"), ("median", "median"), ("min", "min"), ("max", "max")], False),
    ("label_outliers", "labels", [("true", "an"), ("false", "aus")], True),
    ("weight_labels_by_fit", "fit", [("true", "an"), ("false", "aus")], True),
]

REPEAT_AGG_DEFAULTS = {
    "penalized-median": 0.0,
    "mean-std": 0.5,
    "cvar": 0.25,
    "lower-bound": 1.0,
}


def active_algorithms(body: dict, experiment: bool) -> list[str]:
    if body.get("task") == "outlier":
        return ["sdostream"]
    if experiment:
        raw = body.get("algorithms")
        if not isinstance(raw, list):
            return ["sdostream-c"]
        picked = [canonical_algorithm(token) for token in raw if canonical_algorithm(token) in ALGORITHMS]
        return picked or ["sdostream-c"]
    token = canonical_algorithm(body.get("algorithm") or "sdostream-c")
    if token not in ALGORITHMS:
        raise ValueError("algorithm must be sdostream-c, sdostream, dbstream, denstream, or clustream")
    return [token]


def _sdo_arms(flags) -> list[dict]:
    if not isinstance(flags, dict):
        flags = {}
    factors = []
    fixed = {}
    for key, short, levels, is_bool in ARM_FIELDS:
        flag = flags.get(key) or {}
        if not isinstance(flag, dict) or flag.get("on") is not True:
            continue
        allowed = [token for token, _label in levels]
        picked = flag.get("values") if isinstance(flag.get("values"), list) else []
        tokens = [token for token in allowed if token in picked]
        if len(tokens) >= 2:
            factors.append((key, short, dict(levels), is_bool, tokens))
        elif len(tokens) == 1:
            fixed[key] = (tokens[0] == "true" if is_bool else tokens[0])
    if not factors:
        arm = {"name": "sdostream-c", "algorithm": "sdostream-c"}
        arm.update(fixed)
        return [arm]
    combos: list[dict] = [{}]
    for key, short, labels, is_bool, tokens in factors:
        nxt = []
        for combo in combos:
            for token in tokens:
                arm = dict(combo)
                arm[key] = token == "true" if is_bool else token
                piece = f"{short}-{labels[token]}"
                arm["name"] = f"{arm['name']}_{piece}" if arm.get("name") else piece
                nxt.append(arm)
        combos = nxt
    for arm in combos:
        arm["algorithm"] = "sdostream-c"
        for key, value in fixed.items():
            arm.setdefault(key, value)
    return combos


def expand_arms(flags, algorithms: list[str] | None = None) -> list[dict]:
    chosen = [token for token in (algorithms or ["sdostream-c"]) if token in ALGORITHMS] or ["sdostream-c"]
    baselines = [token for token in chosen if token != "sdostream-c"]
    arms = _sdo_arms(flags) if "sdostream-c" in chosen else []
    if baselines:
        for arm in arms:
            if arm.get("name") != "sdostream-c":
                arm["name"] = f"sdostream-c_{arm['name']}"
        for token in baselines:
            arms.append({"name": token, "algorithm": token})
    if not arms:
        arms = [{"name": "sdostream-c", "algorithm": "sdostream-c"}]
    return arms


def _repeat_param(raw, agg, name):
    if raw in (None, ""):
        return None
    value = float(parse_number(str(raw), name))
    if agg == "cvar":
        if not 0.0 < value <= 1.0:
            raise ValueError(f"{name} for cvar must lie in (0, 1]")
    elif value < 0.0:
        raise ValueError(f"{name} must be >= 0")
    return value


def _stamp_repeat(params):
    for arm in params["arms"]:
        if params.get("repeat_agg_param") is not None:
            arm["repeat_agg_param"] = params["repeat_agg_param"]


def parse_arms(raw) -> list[dict]:
    if raw in (None, ""):
        return []
    if not isinstance(raw, list):
        raise ValueError("arms must be a list")
    allowed = {key: (levels, is_bool) for key, _short, levels, is_bool in ARM_FIELDS}
    arms = []
    for item in raw:
        if not isinstance(item, dict):
            raise ValueError("an arm must be an object")
        name = str(item.get("name") or "").strip()
        if not name:
            raise ValueError("an arm needs a name")
        algorithm = canonical_algorithm(item.get("algorithm") or "sdostream-c")
        if algorithm not in ALGORITHMS:
            raise ValueError("algorithm must be sdostream-c, sdostream, dbstream, denstream, or clustream")
        arm = {"name": name, "algorithm": algorithm}
        for key, (levels, is_bool) in allowed.items():
            if key not in item or item[key] is None:
                continue
            tokens = {token for token, _label in levels}
            if is_bool:
                if not isinstance(item[key], bool):
                    raise ValueError(f"{key} must be true or false")
                arm[key] = item[key]
            else:
                if item[key] not in tokens:
                    raise ValueError(f"{key} is invalid")
                arm[key] = item[key]
        arms.append(arm)
    return arms


def flag_args(params: dict) -> list[str]:
    args: list[str] = []
    if params.get("task") == "outlier":
        args.extend(["--task", "outlier"])
    if params.get("experiment"):
        args.extend(["--experiment", "--val-fraction", str(params.get("val_fraction", "0.5"))])
        args.extend(["--n-experiments", str(params.get("n_experiments", "1"))])
        if params.get("test_continue"):
            args.append("--test-continue")
        if params.get("test_score_offset") not in (None, ""):
            args.extend(["--test-score-offset", str(params["test_score_offset"])])
        arms = params.get("arms") or []
        custom = len(arms) > 1 or any(
            arm.get("algorithm", "sdostream-c") != "sdostream-c" or len(arm) > 2 for arm in arms
        )
        if custom:
            args.extend(["--experiment-spec", "out/.experiment-spec.json"])
    elif params.get("algorithm") not in (None, "sdo", "sdostream-c", "sdostream"):
        args.extend(["--baseline", params["algorithm"]])
    if params["search"] != "off":
        args.extend(["--search", params["search"]])
        if params["search"] != "grid":
            args.extend(["--n-trials", params["n_trials"]])
        args.extend(
            [
                "--search-seed",
                params["search_seed"],
                "--metric",
                params["metric"],
            ]
        )
        if params["search"] == "random" and params.get("sample") == "sobol":
            args.extend(["--sample", "sobol"])
        if params["search"] == "tpe":
            args.extend(
                [
                    "--tpe-startup",
                    params.get("tpe_startup", "10"),
                    "--tpe-gamma",
                    params.get("tpe_gamma", "0.4"),
                    "--tpe-init",
                    params.get("tpe_init", "random"),
                    "--tpe-random",
                    params.get("tpe_random", "0.25"),
                ]
            )
        if params["search"] == "de":
            args.extend(["--de-population", params.get("de_population", "20")])
        if params["search"] in ("tpe", "de"):
            if params.get("stop_patience"):
                args.extend(["--stop-patience", params["stop_patience"]])
                if params.get("stop_min_delta") not in (None, "", "0"):
                    args.extend(["--stop-min-delta", params["stop_min_delta"]])
            if params.get("stop_plateau_window") and params.get("stop_plateau_rel"):
                args.extend(
                    [
                        "--stop-plateau-window",
                        params["stop_plateau_window"],
                        "--stop-plateau-rel",
                        params["stop_plateau_rel"],
                    ]
                )
            args.extend(
                [
                    "--repeat-prune",
                    "false" if params.get("repeat_prune") is False else "true",
                    "--repeat-prune-after",
                    str(params.get("repeat_prune_after") or "2"),
                ]
            )
    for spec in params["specs"]:
        args.extend([f"--{spec['flag']}", spec["arg"]])
    if params["log_scale"]:
        args.extend(["--log-scale", ",".join(params["log_scale"])])
    args.extend(
        [
            "--seed",
            params["seed"],
            "--n-repeats",
            params["n_repeats"],
            "--repeat-agg",
            params.get("repeat_agg", "penalized-median"),
            "--window",
            params["window"],
            "--horizon",
            params.get("horizon", "1000"),
            "--cmm-horizon",
            params.get("cmm_horizon", "1000"),
            "--outlier-fpr",
            params.get("outlier_fpr", "0.01"),
            "--score-offset",
            params["score_offset"],
            "--batch-mode",
            params["batch_mode"],
            "--chunk-size",
            params["chunk_size"],
        ]
    )
    if params.get("repeat_agg_param") is not None:
        args.extend(["--repeat-agg-param", str(params["repeat_agg_param"])])
    compute_ts = params.get("compute_ts", True)
    args.extend(["--compute-ts", "true" if compute_ts else "false"])
    if compute_ts or (params.get("experiment") and params.get("metric") == "ts"):
        args.extend(["--ts-window", str(params.get("ts_window", "100"))])
        args.extend(["--ts-neighbors", str(params.get("ts_neighbors", "1000"))])
        args.extend(["--ts-sigma", str(params.get("ts_sigma", "1"))])
    if params.get("ratio_agg", "geometric-mean") != "geometric-mean":
        args.extend(["--ratio-agg", params["ratio_agg"]])
    if params.get("observe_ratio_agg", "geometric-mean") != "geometric-mean":
        args.extend(["--observe-ratio-agg", params["observe_ratio_agg"]])
    args.extend(["--outlier-score", params.get("outlier_score", "both")])
    args.extend(["--outlier-ref-prob", params.get("outlier_ref_prob", "0.5")])
    args.extend(["--absolute-outlier-agg", params.get("absolute_outlier_agg", "median")])
    args.extend(["--relative-outlier-agg", params.get("relative_outlier_agg", "geometric-mean")])
    args.extend(["--label-outliers", "true" if params.get("label_outliers", True) else "false"])
    fit_weights = params.get("weight_labels_by_fit", True) and params.get("outlier_score", "both") != "absolute"
    args.extend(["--weight-labels-by-fit", "true" if fit_weights else "false"])
    args.extend(["--weighted-sampling", "true" if params.get("weighted_sampling", True) else "false"])
    args.extend(["--weighted-observe", "true" if params.get("weighted_observe") else "false"])
    repair = params.get("sample_repair") or "full"
    if params.get("weighted_sampling", True) and repair != "full":
        args.extend(["--sample-repair", repair])
    initial = (params.get("initial_points") or "").strip()
    if initial:
        args.extend(["--initial-points", initial])
    if params["reverse_warmup"]:
        args.append("--reverse-warmup")
    if params["viz"]:
        args.append("--viz")
    elif params["no_viz"]:
        args.append("--no-viz")
    if params["overwrite"]:
        args.append("--overwrite")
    if params["archive"]:
        args.append("--archive")
    if params.get("activate"):
        args.append("--activate")
    if params.get("viz_only"):
        args.append("--viz-only")
    if params.get("viz_seed") not in (None, ""):
        args.extend(["--viz-seed", str(params["viz_seed"])])
    if params.get("trial_out") is not None:
        args.extend(["--trial-out", params["trial_out"]])
    return args


def quote_arg(arg: str) -> str:
    if arg and all(ch.isalnum() or ch in "._/:=@+-" for ch in arg):
        return arg
    return "'" + arg.replace("'", "'\\''") + "'"


def format_command(argv: list[str]) -> str:
    return " ".join(quote_arg(part) for part in argv)


def clean_initial_points(raw: object) -> str:
    if raw is None:
        return ""
    if not isinstance(raw, str):
        raise ValueError("initial-points must be a path")
    text = raw.strip().replace("\\", "/")
    if not text:
        return ""
    if text.startswith("/") or text.startswith("~"):
        raise ValueError("initial-points must be relative to the data directory")
    parts = [part for part in text.split("/") if part]
    if any(part == ".." for part in parts):
        raise ValueError("initial-points must stay under the data directory")
    return "/".join(parts)


def clean_out_dir(raw: object) -> str:
    if raw is None:
        return "out"
    if not isinstance(raw, str) or not raw.strip():
        raise ValueError("out-dir is missing")
    text = raw.strip().replace("\\", "/")
    if text != "out" and not text.startswith("out/"):
        if text.split("/")[0] in {"runs", "searches", "experiments", "remote", "archive"}:
            text = f"out/{text}"
        else:
            raise ValueError("out-dir must be under out/")
    parts = [part for part in text.split("/") if part]
    if any(part == ".." for part in parts):
        raise ValueError("out-dir must be under out/")
    return "/".join(parts)


def report_id_for_target(target: dict) -> str:
    if target["kind"] == "glob":
        return target["id"]
    return str(target.get("file") or target["id"]).replace(".arff", "")


def glob_member_target(target_id: str) -> dict | None:
    """A single ARFF inside a glob folder, e.g. external/skab/valve1_10.arff."""
    rel = str(target_id or "").strip().replace("\\", "/")
    if not rel or rel.startswith("/") or ".." in rel.split("/"):
        return None
    if not rel.endswith(".arff"):
        rel = f"{rel}.arff"
    path = (data_dir() / rel).resolve()
    try:
        path.relative_to(data_dir().resolve())
    except ValueError:
        return None
    if not path.is_file():
        return None
    parent = path.parent.relative_to(data_dir().resolve()).as_posix()
    catalog = {item["id"]: item for item in scan_targets()}
    folder = catalog.get(parent)
    if not folder or folder.get("kind") != "glob":
        return None
    return {
        "id": rel,
        "kind": "file",
        "label": rel,
        "file": rel,
        "n_files": 1,
    }


def resolve_target(target_id: str) -> dict:
    catalog = {item["id"]: item for item in scan_targets()}
    if target_id in catalog:
        return catalog[target_id]
    member = glob_member_target(target_id)
    if member:
        return member
    raise ValueError("unbekannter Datensatz: " + target_id)


def build_commands(target_ids: list[str], params: dict) -> list[list[str]]:
    if not target_ids:
        raise ValueError("at least one dataset")
    catalog = {item: resolve_target(item) for item in target_ids}
    if params.get("experiment"):
        arms = params.get("arms") or []
        custom = len(arms) > 1 or any(len(arm) > 2 for arm in arms)
        if custom:
            out_dir().mkdir(parents=True, exist_ok=True)
            (out_dir() / ".experiment-spec.json").write_text(
                json.dumps({"arms": arms}),
                encoding="utf-8",
            )
    head = [
        "cargo",
        "run",
        "--release",
        "--",
        "--data-dir",
        str(data_dir()),
        "--out-dir",
        params.get("out_dir", "out"),
    ]
    base_flags = [arg for arg in flag_args(params) if True]
    # Strip trial-out from shared flags; attach per target below.
    stripped: list[str] = []
    skip_next = False
    for arg in base_flags:
        if skip_next:
            skip_next = False
            continue
        if arg == "--trial-out":
            skip_next = True
            continue
        stripped.append(arg)
    commands = []
    experiment_root = next_experiment_root() if params.get("experiment") else None
    for target_id in target_ids:
        target = catalog[target_id]
        cmd = head + list(stripped)
        if params["search"] == "off":
            trial = params.get("trial_out")
            if trial is not None:
                cmd.extend(["--trial-out", trial])
        elif params.get("trial_out") is not None:
            raise ValueError("trial_out cannot be combined with search")
        if experiment_root:
            cmd.extend(["--experiment-dir", experiment_root])
        if target["kind"] == "glob":
            cmd.extend(["--glob", target["glob"]])
        else:
            cmd.extend(["--file", target["file"]])
        commands.append(cmd)
    return commands


def _strip_run_flags(argv: list[str]) -> list[str]:
    """Drop the cargo prefix and the paths the workflow sets itself."""
    if argv[:4] == ["cargo", "run", "--release", "--"]:
        argv = argv[4:]
    drop = {"--data-dir", "--out-dir", "--experiment-spec"}
    kept: list[str] = []
    skip = False
    for arg in argv:
        if skip:
            skip = False
            continue
        if arg in drop:
            skip = True
            continue
        kept.append(arg)
    return kept


def _shard_count(raw: object, name: str) -> int:
    try:
        count = int(raw)
    except (TypeError, ValueError) as exc:
        raise ValueError(f"{name} must be an integer") from exc
    if count < 1 or count > 64:
        raise ValueError(f"{name} must lie in 1..64")
    return count


def _git_status(paths: list[str]) -> str:
    try:
        out = subprocess.run(
            ["git", "status", "--porcelain", "--", *paths],
            cwd=ROOT,
            check=False,
            capture_output=True,
            text=True,
        )
    except OSError:
        return ""
    return out.stdout.strip()


def git_branch() -> str:
    out = subprocess.run(
        ["git", "rev-parse", "--abbrev-ref", "HEAD"],
        cwd=ROOT,
        check=False,
        capture_output=True,
        text=True,
    ).stdout.strip()
    return out or "HEAD"


def _repo_from_git_url(url: str) -> str | None:
    for prefix in ("git@github.com:", "https://github.com/", "ssh://git@github.com/"):
        if url.startswith(prefix):
            repo = url[len(prefix) :]
            if repo.endswith(".git"):
                repo = repo[:-4]
            return repo or None
    return None


def github_repo() -> str:
    if _REMOTE_REPOS:
        return _REMOTE_REPOS[0]
    proc = subprocess.run(
        ["git", "remote", "get-url", "origin"],
        cwd=ROOT,
        check=False,
        capture_output=True,
        text=True,
    )
    repo = _repo_from_git_url((proc.stdout or "").strip())
    if repo:
        return repo
    raise ValueError("cannot resolve the GitHub repository for the scenario check")


def pareo_github_repo() -> str:
    proc = subprocess.run(
        ["git", "remote", "get-url", "origin"],
        cwd=pareo_root(),
        check=False,
        capture_output=True,
        text=True,
    )
    repo = _repo_from_git_url((proc.stdout or "").strip())
    return repo or "5imonk/pareo"


def _gh_env() -> dict[str, str]:
    env = os.environ.copy()
    if _TOKEN:
        env["GH_TOKEN"] = _TOKEN
    return env


def _redact_secret(text: str) -> str:
    if _TOKEN and _TOKEN in text:
        return text.replace(_TOKEN, "***")
    return text


def _gh_detail(proc: subprocess.CompletedProcess[str], fallback: str) -> str:
    return _redact_secret((proc.stderr or proc.stdout or fallback).strip() or fallback)


def local_blob_sha(rel: str) -> str:
    proc = subprocess.run(
        ["git", "hash-object", rel],
        cwd=ROOT,
        check=False,
        capture_output=True,
        text=True,
    )
    sha = (proc.stdout or "").strip()
    if proc.returncode != 0 or not sha:
        raise ValueError(f"cannot hash local scenario {rel}")
    return sha


def remote_scenario_sha(rel: str, branch: str) -> str | None:
    proc = subprocess.run(
        [
            "gh",
            "api",
            f"repos/{github_repo()}/contents/{rel}?ref={branch}",
            "--jq",
            ".sha",
        ],
        cwd=ROOT,
        check=False,
        capture_output=True,
        text=True,
        env=_gh_env(),
    )
    if proc.returncode != 0:
        detail = _gh_detail(proc, "")
        if "404" in detail or "Not Found" in detail:
            return None
        raise ValueError(detail or f"cannot read {rel} on {branch}")
    sha = (proc.stdout or "").strip()
    return sha or None


def require_scenario_pushed(rel: str, branch: str) -> None:
    remote = remote_scenario_sha(rel, branch)
    if remote is None:
        raise ValueError(
            f"scenario is missing on {branch}: {rel}. "
            "Commit and push it to that branch before dispatch."
        )
    local = local_blob_sha(rel)
    if remote != local:
        raise ValueError(
            f"scenario on {branch} differs from the local file: {rel}. "
            "Push the commit before dispatch."
        )


def local_blob_sha_at(cwd: Path, rel: str) -> str:
    proc = subprocess.run(
        ["git", "hash-object", rel],
        cwd=cwd,
        check=False,
        capture_output=True,
        text=True,
    )
    sha = (proc.stdout or "").strip()
    if proc.returncode != 0 or not sha:
        raise ValueError(f"cannot hash local scenario {rel}")
    return sha


def remote_pareo_scenario_sha(rel: str, branch: str) -> str | None:
    proc = subprocess.run(
        [
            "gh",
            "api",
            f"repos/{pareo_github_repo()}/contents/{rel}?ref={branch}",
            "--jq",
            ".sha",
        ],
        cwd=pareo_root(),
        check=False,
        capture_output=True,
        text=True,
        env=_gh_env(),
    )
    if proc.returncode != 0:
        detail = _gh_detail(proc, "")
        if "404" in detail or "Not Found" in detail:
            return None
        raise ValueError(detail or f"cannot read {rel} on {branch}")
    sha = (proc.stdout or "").strip()
    return sha or None


def require_pareo_scenario_pushed(rel: str, branch: str) -> None:
    remote = remote_pareo_scenario_sha(rel, branch)
    if remote is None:
        raise ValueError(
            f"scenario is missing on {branch}: {rel}. "
            "Commit and push it to that branch before dispatch."
        )
    local = local_blob_sha_at(pareo_root(), rel)
    if remote != local:
        raise ValueError(
            f"scenario on {branch} differs from the local file: {rel}. "
            "Push the commit before dispatch."
        )


PAREO_TITLE_RE = re.compile(r"^pareo\s+(\S+)\s+r(\d+)$")


def require_pareo_chain_idle(name: str) -> None:
    wanted = f"{name}.json"
    for status in ("queued", "in_progress", "waiting", "pending", "requested"):
        proc = subprocess.run(
            [
                "gh",
                "run",
                "list",
                "--repo",
                pareo_github_repo(),
                "--workflow",
                "pareo-round.yml",
                "--status",
                status,
                "--limit",
                "100",
                "--json",
                "displayTitle,status,databaseId",
            ],
            cwd=pareo_root(),
            check=False,
            capture_output=True,
            text=True,
            env=_gh_env(),
        )
        if proc.returncode != 0:
            raise ValueError(_gh_detail(proc, "cannot list Pareo workflow runs"))
        try:
            listed = json.loads(proc.stdout or "[]")
        except json.JSONDecodeError as exc:
            raise ValueError("cannot list Pareo workflow runs") from exc
        if not isinstance(listed, list):
            raise ValueError("cannot list Pareo workflow runs")
        for item in listed:
            if not isinstance(item, dict):
                continue
            match = PAREO_TITLE_RE.fullmatch(str(item.get("displayTitle") or "").strip())
            if match is not None and match.group(1) == wanted:
                raise ValueError(f"a chain for {wanted} is already running")


PAREO_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}")
PAREO_INTEGER = {"k", "x", "e"}
PAREO_SEARCH_KEYS = (
    "k",
    "x",
    "rho",
    "neutral_ratio",
    "max_weight",
    "observe_neutral_ratio",
    "observe_max_weight",
    "t",
    "target_sampling_rate",
    "outlier_ref_ratio",
    "chi",
    "zeta",
    "e",
    "chi_buffer",
)
PAREO_OBJECTIVES = {
    "h_ami",
    "h_ari",
    "h_nmi",
    "h_purity",
    "h_v_measure",
    "h_macro_f1",
    "h_cmm",
    "ami",
    "ari",
    "nmi",
    "purity",
    "v_measure",
    "macro_f1",
    "cmm",
    "elapsed_s",
    "ts",
    "k",
    "target_sampling_rate",
}


def pareo_root() -> Path:
    if _PAREO is not None:
        return _PAREO
    return (ROOT / ".." / "pareo").resolve()


def require_pareo_root() -> Path:
    root = pareo_root()
    if not root.is_dir():
        raise ValueError("Pareo checkout is missing at ../pareo")
    return root


def git_branch_at(cwd: Path) -> str:
    out = subprocess.run(
        ["git", "rev-parse", "--abbrev-ref", "HEAD"],
        cwd=cwd,
        check=False,
        capture_output=True,
        text=True,
    ).stdout.strip()
    return out or "HEAD"


def git_status_at(cwd: Path, paths: list[str]) -> str:
    try:
        out = subprocess.run(
            ["git", "status", "--porcelain", "--", *paths],
            cwd=cwd,
            check=False,
            capture_output=True,
            text=True,
        )
    except OSError:
        return ""
    return out.stdout.strip()


def scan_pareo_files() -> list[dict]:
    files: list[dict] = []
    root = data_dir()
    for top in ("synthetic", "example", "real", "external"):
        base = root / top
        if not base.is_dir():
            continue
        for path in sorted(base.rglob("*.arff")):
            rel = path.relative_to(root).as_posix()
            files.append({"id": rel, "kind": "file", "label": rel, "file": rel, "n_files": 1})
    return files


def list_pareo_scenario_names() -> list[str]:
    folder = require_pareo_root() / "ci" / "scenarios"
    if not folder.is_dir():
        return []
    names = []
    for path in sorted(folder.glob("*.json")):
        if PAREO_NAME.fullmatch(path.stem):
            names.append(path.stem)
    return names


def pareo_binary() -> Path | None:
    root = pareo_root()
    for rel in ("target/release/pareo", "target/debug/pareo"):
        path = root / rel
        if path.is_file():
            return path
    found = shutil.which("pareo")
    return Path(found) if found else None


def _pareo_number(raw: object, label: str) -> float:
    try:
        value = float(str(raw).strip())
    except (TypeError, ValueError) as exc:
        raise ValueError(f"{label} is not a number") from exc
    if not math.isfinite(value):
        raise ValueError(f"{label} is not finite")
    return value


def _pareo_int(raw: object, label: str, minimum: int | None = None) -> int:
    value = _pareo_number(raw, label)
    if value != int(value):
        raise ValueError(f"{label} must be an integer")
    number = int(value)
    if minimum is not None and number < minimum:
        raise ValueError(f"{label} must be at least {minimum}")
    return number


def _pareo_optional_number(raw: object, label: str) -> float | None:
    text = "" if raw is None else str(raw).strip()
    if not text:
        return None
    return _pareo_number(text, label)


def _json_number(value: float, integer: bool) -> int | float:
    if integer and value == int(value):
        return int(value)
    return value


def _pareo_file(raw: object) -> str:
    rel = str(raw or "").strip().replace("\\", "/")
    if not rel or "*" in rel or rel.endswith("/") or ".." in rel.split("/"):
        raise ValueError("Pareo needs one ARFF file; a folder or glob is rejected")
    path = (data_dir() / rel).resolve()
    try:
        path.relative_to(data_dir().resolve())
    except ValueError as exc:
        raise ValueError("dataset path is outside the data directory") from exc
    if path.is_dir() or not path.is_file() or path.suffix.lower() != ".arff":
        raise ValueError("Pareo needs one ARFF file; a folder or glob is rejected")
    return rel


def _pareo_objectives(raw: object, compute_ts: bool) -> list[dict]:
    if not isinstance(raw, list) or len(raw) != 2:
        raise ValueError("exactly two objectives are required")
    allowed = set(PAREO_OBJECTIVES)
    if not compute_ts:
        allowed -= {"ts"}
    out = []
    names = []
    for index, item in enumerate(raw):
        if not isinstance(item, dict):
            raise ValueError("objective is invalid")
        name = str(item.get("name") or "").strip()
        sense = str(item.get("sense") or "").strip()
        if name not in allowed:
            raise ValueError(f"objective {index + 1} is not a finite one-shot column")
        if sense not in ("max", "min"):
            raise ValueError(f"objective {name} needs sense max or min")
        names.append(name)
        out.append({"name": name, "sense": sense})
    if names[0] == names[1]:
        raise ValueError("objectives must have different names")
    return out


def _pareo_spec(key: str, raw: object) -> dict:
    if not isinstance(raw, dict):
        raise ValueError(f"{key}: spec is missing")
    integer = key in PAREO_INTEGER
    include = bool(raw.get("include"))
    mode = str(raw.get("mode") or ("range" if include else "fixed"))
    logged = bool(raw.get("log"))
    if not include:
        value = _pareo_number(raw.get("value"), f"{key} value")
        return {
            "name": key,
            "role": "fixed",
            "mode": "fixed",
            "value": _json_number(value, integer),
        }
    if mode == "list":
        parts = [part.strip() for part in str(raw.get("list") or "").split(",") if part.strip()]
        if not parts:
            raise ValueError(f"{key}: list needs values")
        values = [_json_number(_pareo_number(part, f"{key} list"), integer) for part in parts]
        return {"name": key, "role": "search", "mode": "list", "values": values}
    lo = _pareo_number(raw.get("lo"), f"{key} lo")
    hi = _pareo_number(raw.get("hi"), f"{key} hi")
    if not (lo < hi):
        raise ValueError(f"{key}: lo must be < hi")
    spec: dict = {"name": key, "role": "search", "lo": lo, "hi": hi}
    if logged:
        if lo <= 0:
            raise ValueError(f"{key}: log mode needs lo > 0")
        spec["mode"] = "log_int" if integer else "log_range"
        spec["log_base"] = 2
        if integer:
            spec["lo"] = _json_number(lo, True)
            spec["hi"] = _json_number(hi, True)
    else:
        spec["mode"] = "range"
        if integer:
            spec["lo"] = _json_number(lo, True)
            spec["hi"] = _json_number(hi, True)
            spec["step"] = 1
    return spec


def pareo_commands(name: str, branch: str) -> dict:
    rel = f"ci/scenarios/{name}.json"
    start = f"gh workflow run pareo-round.yml --ref {branch} -f scenario={name}.json"
    round0 = "\n".join(
        [
            f"git add {rel}",
            f'git commit -m "Add scenario {name}"',
            "git push",
            f"{start} -f round_index=0",
        ]
    )
    follow = (
        f"{start} -f round_index=<k+1> -f prior_workflow_run_id=<run-id>"
    )
    resume = "\n".join(
        [
            follow,
            f"{follow} -f auto_chain=false",
        ]
    )
    pull = "\n".join(
        [
            "# from the sdo-eval checkout",
            "scripts/pull_pareo.sh <run-id>",
            "# from the pareo checkout",
            "../sdo-eval/scripts/pull_pareo.sh <run-id>",
        ]
    )
    notes = [
        "A start of round 0 runs in GitHub Actions until stop_recommended is true.",
        "Each round remains its own workflow run; the shard matrix stays parallel.",
        "prior_workflow_run_id is the last green merge run. It is only needed for a manual resume.",
        "round_index is last_round_index + 1.",
        "After an abort, first check the waiting follow-up run. Stop a chain by cancelling the running run and the pending run.",
        "A single round: add -f auto_chain=false.",
        "Results: scripts/pull_pareo.sh <run-id> in sdo-eval writes out/pareo/<run-id>/ for Reports, Pareo. The pull is the lean study state (CSV/JSON), without seed reports.",
        "A wrong round_index aborts the plan job.",
        "Play writes a v2 scenario: Pareo owns the seed subprocesses and aggregates per objective.",
        "Switching from a legacy source=eval archive needs a new scenario_slug or a new out/.",
    ]
    blocks = [
        {"title": "Round 0", "text": round0},
        {"title": "Manual resume or single round", "text": resume},
        {"title": "Pull", "text": pull},
    ]
    commands = "\n\n".join(block["text"] for block in blocks)
    return {
        "branch": branch,
        "command": follow,
        "commands": commands,
        "blocks": blocks,
        "notes": notes,
    }


def require_dispatch_confirm(body: dict) -> None:
    if body.get("confirm_dispatch") is not True:
        raise ValueError("dispatch needs an explicit confirmation")


def claim_dispatch(key: str) -> None:
    with _DISPATCH_GUARD:
        if key in _DISPATCH_ACTIVE:
            raise ValueError("a dispatch for this scenario is already running")
        _DISPATCH_ACTIVE.add(key)


def release_dispatch(key: str) -> None:
    with _DISPATCH_GUARD:
        _DISPATCH_ACTIVE.discard(key)


def write_pareo_scenario(body: dict) -> dict:
    root = require_pareo_root()
    name = str(body.get("scenario") or "").strip()
    if not PAREO_NAME.fullmatch(name):
        raise ValueError("scenario name: letters, digits, dot, underscore, hyphen")
    study = body.get("study")
    if not isinstance(study, dict):
        raise ValueError("study is missing")
    compute_ts = bool(study.get("compute_ts"))
    form = body.get("form") if isinstance(body.get("form"), dict) else {}
    file_rel = _pareo_file(body.get("file"))
    objectives = _pareo_objectives(body.get("objectives"), compute_ts)
    specs_raw = body.get("specs")
    if not isinstance(specs_raw, dict):
        raise ValueError("specs are missing")
    specs = []
    n_search = 0
    for key in PAREO_SEARCH_KEYS:
        spec = _pareo_spec(key, specs_raw.get(key) or {"include": False, "value": ""})
        if spec["role"] == "search":
            n_search += 1
        specs.append(spec)
    if n_search < 1:
        raise ValueError("at least one search parameter is required")
    search_names = {spec["name"] for spec in specs if spec["role"] == "search"}
    for objective in objectives:
        obj_name = objective["name"]
        if obj_name in PAREO_SEARCH_KEYS and obj_name not in search_names:
            raise ValueError(
                f"objective {obj_name} is a hyperparameter and must be a search parameter; "
                "otherwise it stays constant and the front collapses"
            )
    seed_base = _pareo_int(study.get("seed", "0"), "seed-base", 0)
    n_repeats = _pareo_int(study.get("n_repeats", "5"), "n-repeats", 1)
    slug = str(study.get("scenario_slug") or "").strip() or name
    scenario_seed = _pareo_int(study.get("scenario_seed", "11"), "scenario-seed", 0)
    max_regions = _pareo_int(study.get("max_regions", "4"), "max-regions", 1)
    trials_per_shard = _pareo_int(study.get("trials_per_shard", "8"), "trials-per-shard", 1)
    profile = str(study.get("profile") or "fast").strip()
    if profile not in ("fast", "slow", "custom"):
        raise ValueError("profile must be fast, slow, or custom")
    runner = str(study.get("runner_class") or "hosted").strip()
    if runner not in ("hosted", "self_hosted"):
        raise ValueError("runner-class must be hosted or self_hosted")
    expected = _pareo_number(study.get("expected_trial_elapsed_s", "2"), "expected-trial-elapsed-s")
    timeout = _pareo_number(study.get("trial_timeout_s", "60"), "trial-timeout-s")
    shard_budget = _pareo_number(study.get("shard_wall_budget_s", "1800"), "shard-wall-budget-s")
    if timeout > shard_budget:
        raise ValueError("trial-timeout-s must not exceed shard-wall-budget-s")
    epsilon = [
        _pareo_number(study.get("epsilon0", "0"), "epsilon 1"),
        _pareo_number(study.get("epsilon1", "0"), "epsilon 2"),
    ]
    if epsilon[0] < 0 or epsilon[1] < 0:
        raise ValueError("pareto.epsilon must be ≥ 0")
    sampler = str(study.get("sampler") or "lhs").strip()
    if sampler not in ("lhs", "sobol", "nsga2", "auto"):
        raise ValueError("sampler must be lhs, sobol, nsga2, or auto")
    raw_threshold = study.get("sampler_threshold")
    if raw_threshold is None or not str(raw_threshold).strip():
        raw_threshold = "32"
    sampler_threshold = _pareo_int(raw_threshold, "sampler-threshold", 0)
    hv_scale = str(study.get("hv_scale") or "fixed_after_round").strip()
    if hv_scale not in ("running", "fixed_after_round"):
        raise ValueError("hv-scale must be running or fixed_after_round")
    pareto: dict = {"epsilon": epsilon, "hv_scale": hv_scale}
    auto_raw = study.get("epsilon_auto")
    auto_config = auto_raw if isinstance(auto_raw, dict) else {}
    auto_enabled = isinstance(auto_raw, dict) or auto_raw is True or str(auto_raw).strip().lower() in (
        "1",
        "true",
        "on",
    )
    if auto_enabled:
        raw_factor = auto_config.get("factor", study.get("epsilon_auto_factor"))
        factor_raw = ("" if raw_factor is None else str(raw_factor).strip()) or "0.25"
        factor = _pareo_number(factor_raw, "auto-epsilon factor")
        if factor <= 0:
            raise ValueError("auto-epsilon factor must be > 0")
        raw_min_trials = auto_config.get("min_trials", study.get("epsilon_auto_min_trials"))
        min_raw = ("" if raw_min_trials is None else str(raw_min_trials).strip()) or "5"
        min_trials = _pareo_int(min_raw, "auto-epsilon min-trials", 2)
        explicit_max = auto_config.get("max")
        if explicit_max is not None:
            if not isinstance(explicit_max, list) or len(explicit_max) != 2:
                raise ValueError("auto-epsilon max needs both objective values or neither")
            max0_raw, max1_raw = str(explicit_max[0]).strip(), str(explicit_max[1]).strip()
        else:
            raw_max0 = study.get("epsilon_auto_max0")
            raw_max1 = study.get("epsilon_auto_max1")
            max0_raw = "" if raw_max0 is None else str(raw_max0).strip()
            max1_raw = "" if raw_max1 is None else str(raw_max1).strip()
        if bool(max0_raw) != bool(max1_raw):
            raise ValueError("auto-epsilon max needs both objective values or neither")
        epsilon_auto: dict = {"factor": factor, "min_trials": min_trials}
        if max0_raw:
            max_values = [
                _pareo_number(max0_raw, "auto-epsilon max 1"),
                _pareo_number(max1_raw, "auto-epsilon max 2"),
            ]
            if any(value < 0 for value in max_values):
                raise ValueError("auto-epsilon max must be ≥ 0")
            epsilon_auto["max"] = max_values
        pareto["epsilon_auto"] = epsilon_auto
    if hv_scale == "fixed_after_round":
        pareto["hv_scale_fixed_after_round"] = _pareo_int(
            study.get("hv_scale_fixed_after_round", "0"),
            "hv-scale-fixed-after-round",
            0,
        )
    stop: dict = {}
    max_rounds = _pareo_optional_number(study.get("max_rounds"), "max-rounds")
    max_evals = _pareo_optional_number(study.get("max_evals"), "max-evals")
    hv_eps = _pareo_optional_number(study.get("hv_eps"), "hv-eps")
    hv_patience = _pareo_optional_number(study.get("hv_patience"), "hv-patience")
    compute_budget = _pareo_optional_number(study.get("compute_budget_s"), "compute-budget-s")
    if max_rounds is not None:
        stop["max_rounds"] = _pareo_int(max_rounds, "max-rounds", 1)
    if max_evals is not None:
        stop["max_evals"] = _pareo_int(max_evals, "max-evals", 1)
    if hv_eps is not None:
        stop["hv_eps"] = hv_eps
    if hv_patience is not None:
        stop["hv_patience"] = _pareo_int(hv_patience, "hv-patience", 1)
    if compute_budget is not None:
        stop["compute_budget_s"] = compute_budget
    args = [
        "--data-dir",
        "__DATA_DIR__",
        "--file",
        file_rel,
        "--out-dir",
        "{out_dir}",
        "--flat-summary",
        "--no-viz",
        "--compute-ts",
        "true" if compute_ts else "false",
        "--seed",
        "{seed}",
        "--n-repeats",
        "1",
        "--weighted-sampling",
        "true" if form.get("weighted_sampling", True) else "false",
        "--weighted-observe",
        "true" if form.get("weighted_observe") else "false",
        "--label-outliers",
        "true" if form.get("label_outliers", True) else "false",
        "--batch-mode",
        str(form.get("batch_mode") or "parallel"),
        "--chunk-size",
        str(form.get("chunk_size") or "16"),
        "--sample-repair",
        str(form.get("sample_repair") or "full"),
        "--ratio-agg",
        str(form.get("ratio_agg") or "geometric-mean"),
        "--observe-ratio-agg",
        str(form.get("observe_ratio_agg") or "geometric-mean"),
        "--window",
        str(form.get("window") or "1000"),
        "--horizon",
        str(form.get("horizon") or "1000"),
        "--score-offset",
        str(form.get("score_offset") or "0"),
        "--repeat-agg",
        str(form.get("repeat_agg") or "penalized-median"),
        "--cmm-horizon",
        str(form.get("cmm_horizon") or "1000"),
        "--outlier-score",
        str(form.get("outlier_score") or "both"),
        "--absolute-outlier-agg",
        str(form.get("absolute_outlier_agg") or "median"),
        "--relative-outlier-agg",
        str(form.get("relative_outlier_agg") or "geometric-mean"),
        "--weight-labels-by-fit",
        "true" if form.get("weight_labels_by_fit", True) else "false",
        "--outlier-ref-prob",
        str(form.get("outlier_ref_prob") or "0.5"),
        "--outlier-fpr",
        str(form.get("outlier_fpr") or "0.01"),
        "--ts-window",
        str(form.get("ts_window") or "100"),
        "--ts-neighbors",
        str(form.get("ts_neighbors") or "500"),
        "--ts-sigma",
        str(form.get("ts_sigma") or "1"),
    ]
    per_objective = {}
    for objective in objectives:
        objective_name = objective["name"]
        if objective_name == "elapsed_s":
            per_objective[objective_name] = {"repeat_agg": "mean", "repeat_agg_param": 0.0}
        else:
            per_objective[objective_name] = {
                "repeat_agg": "penalized-median",
                "repeat_agg_param": 0.0,
            }
    doc = {
        "scenario_slug": slug,
        "space_version": "1",
        "scenario_seed": scenario_seed,
        "objectives": objectives,
        "pareto": pareto,
        "space": {"specs": specs},
        "eval": {
            "binary": "__EVAL_BINARY__",
            "csv": "summary.csv",
            "csv_columns": [objectives[0]["name"], objectives[1]["name"]],
            "repeat_rows": "per_seed",
            "n_repeats": n_repeats,
            "seed_base": seed_base,
            "identity": {"file": file_rel},
            "args": args,
        },
        "repeat_aggregation": {
            "source": "pareo",
            "repeat_agg": "median",
            "repeat_agg_param": 0.5,
            "per_objective": per_objective,
        },
        "dataset": {"rel_path": file_rel},
        "eval_timing": {
            "profile": profile,
            "runner_class": runner,
            "expected_trial_elapsed_s": expected,
            "trial_elapsed_upper_s": max(expected * 6, timeout / 5),
            "trial_timeout_s": timeout,
            "shard_wall_budget_s": int(shard_budget) if shard_budget == int(shard_budget) else shard_budget,
            "job_overhead_s": 180,
            "trials_per_shard": trials_per_shard,
            "trials_per_shard_mode": "fixed",
        },
        "max_regions": max_regions,
        "trials_per_shard": trials_per_shard,
        "explore_fraction": 0.5,
        "refine_fraction": 0.65,
        "wide_fraction": 0.35,
        "region": {"tau_fail": 1, "l_init": 0.8},
        "stop": stop,
        "max_proposal_resamples": 32,
        "sampler": sampler,
        "sampler_threshold": sampler_threshold,
    }
    folder = root / "ci" / "scenarios"
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / f"{name}.json"
    path.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
    binary = pareo_binary()
    validation = ""
    if binary is not None:
        proc = subprocess.run(
            [str(binary), "validate-space", "--scenario", str(path)],
            cwd=root,
            check=False,
            capture_output=True,
            text=True,
        )
        if proc.returncode != 0:
            detail = (proc.stderr or proc.stdout or "validate-space failed").strip()
            raise ValueError(detail)
        validation = (proc.stdout or "").strip()
    rel = path.relative_to(root).as_posix()
    branch = git_branch_at(root)
    cli = pareo_commands(name, branch)
    warning = ""
    dirty = git_status_at(root, [rel])
    if dirty:
        warning = "The scenario is not committed and pushed in the Pareo checkout yet. The remote run sees it only after that."
    dispatched = False
    if str(body.get("mode") or "") == "dispatch":
        require_dispatch_confirm(body)
        if dirty:
            raise ValueError(warning)
        if not _DISPATCH or not _TOKEN:
            raise ValueError("dispatch needs a stored token and the dispatch switch")
        require_pareo_scenario_pushed(rel, branch)
        require_pareo_chain_idle(name)
        claim_dispatch(f"pareo-round.yml:{name}")
        try:
            proc = subprocess.run(
                [
                    "gh",
                    "workflow",
                    "run",
                    "pareo-round.yml",
                    "--ref",
                    branch,
                    "-f",
                    f"scenario={name}.json",
                    "-f",
                    "round_index=0",
                ],
                cwd=root,
                check=False,
                capture_output=True,
                text=True,
                env=_gh_env(),
            )
            if proc.returncode != 0:
                raise ValueError(_gh_detail(proc, "gh workflow run failed"))
            dispatched = True
        finally:
            release_dispatch(f"pareo-round.yml:{name}")
    return {
        "path": rel,
        "scenario": doc,
        "scenario_name": name,
        "command": cli["command"],
        "commands": cli["commands"],
        "blocks": cli["blocks"],
        "notes": cli["notes"],
        "branch": branch,
        "warning": warning,
        "validation": validation,
        "repo": "5imonk/pareo",
        "dispatched": dispatched,
    }


def scenario_cli(name: str, branch: str) -> dict[str, str]:
    rel = f"ci/scenarios/{name}.json"
    run = f"gh workflow run eval.yml --ref {branch} -f scenario={name}.json"
    push = (
        f"git add {rel}\n"
        f'git commit -m "Add scenario {name}"\n'
        "git push\n"
        f"{run}"
    )
    return {"branch": branch, "command": run, "commands": push}


def list_scenario_names() -> list[str]:
    folder = ROOT / "ci" / "scenarios"
    if not folder.is_dir():
        return []
    names = []
    for path in sorted(folder.glob("*.json")):
        if re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}", path.stem):
            names.append(path.stem)
    return names


def read_scenario(name: str) -> dict:
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}", name):
        raise ValueError("scenario name is invalid")
    path = ROOT / "ci" / "scenarios" / f"{name}.json"
    if not path.is_file():
        raise ValueError("scenario is missing")
    try:
        doc = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise ValueError("scenario JSON is invalid") from exc
    if not isinstance(doc, dict):
        raise ValueError("scenario JSON is invalid")
    return doc


def write_scenario(body: dict, params: dict) -> dict:
    name = str(body.get("scenario") or "").strip()
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}", name):
        raise ValueError("scenario name: letters, digits, dot, underscore, hyphen")
    mode = body.get("mode")
    if mode not in ("draft", "dispatch"):
        raise ValueError("mode must be draft or dispatch")
    targets = body.get("targets")
    if not isinstance(targets, list) or not targets:
        raise ValueError("at least one dataset")
    search = params.get("search", "off")
    sequential = search in ("tpe", "de")
    experiment = bool(params.get("experiment"))
    shards = {
        "trials": 1 if sequential or search == "off" else _shard_count(body.get("trial_shards", 1), "trial-shards"),
        "files": _shard_count(body.get("file_shards", 1), "file-shards"),
        "repeats": 1 if sequential else _shard_count(body.get("repeat_shards", 1), "repeat-shards"),
        "arms": _shard_count(body.get("arm_shards", 1), "arm-shards") if experiment else 1,
        "experiments": _shard_count(body.get("experiment_shards", 1), "experiment-shards") if experiment else 1,
    }
    if experiment:
        n_experiments = max(1, int(params.get("n_experiments") or 1))
        shards["experiments"] = min(shards["experiments"], n_experiments, 60)
    commands = [_strip_run_flags(cmd) for cmd in build_commands(targets, params)]
    shards["file_counts"] = [int(resolve_target(item).get("n_files") or 1) for item in targets]
    jobs = (
        shards["trials"]
        * shards["files"]
        * shards["repeats"]
        * shards["arms"]
        * shards["experiments"]
        * max(1, len(commands))
    )
    if jobs > 256:
        raise ValueError(f"shard product is {jobs}; GitHub allows at most 256 jobs")
    kind = "experiment" if params.get("experiment") else ("search" if search != "off" else "run")
    spec = None
    if params.get("experiment"):
        arms = params.get("arms") or []
        custom = len(arms) > 1 or any(len(arm) > 2 for arm in arms)
        if custom:
            spec = {"arms": arms}
            commands = [cmd + ["--experiment-spec", "ci-spec.json"] for cmd in commands]
    form = body.get("form")
    if not isinstance(form, dict):
        raise ValueError("form is missing")
    page = form.get("page")
    if page not in ("trial", "random", "optimizer", "experiment"):
        raise ValueError("form.page is invalid")
    form_targets = form.get("targets")
    if not isinstance(form_targets, list) or not all(isinstance(item, str) for item in form_targets):
        raise ValueError("form.targets must be a list of ids")
    form_params = form.get("params")
    if not isinstance(form_params, dict):
        raise ValueError("form.params is missing")
    doc = {
        "name": name,
        "kind": kind,
        "args": commands[0],
        "commands": commands,
        "spec": spec,
        "shards": shards,
        "form": {"params": form_params, "targets": form_targets, "page": page},
    }
    folder = ROOT / "ci" / "scenarios"
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / f"{name}.json"
    path.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
    rel = path.relative_to(ROOT).as_posix()
    cli = scenario_cli(name, git_branch())
    command = cli["command"]
    branch = cli["branch"]
    warning = ""
    dirty = _git_status([rel])
    if dirty:
        warning = "Das Szenario ist lokal noch nicht committet und gepusht. Der Remote-Lauf sieht es erst danach."
    dispatched = False
    dispatch_error = ""
    if mode == "dispatch":
        require_dispatch_confirm(body)
        if dirty:
            raise ValueError(warning)
        if not _DISPATCH or not _TOKEN:
            raise ValueError("dispatch needs a stored token and the dispatch switch")
        require_scenario_pushed(rel, branch)
        claim_dispatch(f"eval.yml:{name}")
        try:
            proc = subprocess.run(
                ["gh", "workflow", "run", "eval.yml", "--ref", branch, "-f", f"scenario={name}.json"],
                cwd=ROOT,
                check=False,
                capture_output=True,
                text=True,
                env=_gh_env(),
            )
            if proc.returncode != 0:
                dispatch_error = _gh_detail(proc, "gh workflow run fehlgeschlagen")
                raise ValueError(dispatch_error)
            dispatched = True
        finally:
            release_dispatch(f"eval.yml:{name}")
    return {
        "path": rel,
        "scenario": doc,
        "command": command,
        "commands": cli["commands"],
        "branch": branch,
        "warning": warning,
        "dispatched": dispatched,
        "mode": mode,
    }


def build_append_command(report_id: str, extra: int) -> list[str]:
    if extra < 1 or extra > 10_000:
        raise ValueError("n_trials is outside 1..10000")
    if report_id.startswith("archive/"):
        raise ValueError("an archived search cannot be extended")
    folder = report_folder(report_id)
    argv_path = folder / "search_argv.txt"
    if not argv_path.is_file():
        raise ValueError("search_argv.txt is missing; this search cannot be extended")
    args = [line.strip() for line in argv_path.read_text(encoding="utf-8").splitlines() if line.strip()]
    try:
        mode = args[args.index("--search") + 1]
    except (ValueError, IndexError) as exc:
        raise ValueError("the stored search has no --search") from exc
    if mode != "random":
        raise ValueError("only random searches can be extended")
    cleaned: list[str] = []
    skip_value = False
    for arg in args:
        if skip_value:
            skip_value = False
            continue
        if arg in ("--overwrite", "--archive"):
            continue
        if arg in ("--search-seed", "--n-trials", "--append-trials"):
            skip_value = True
            continue
        cleaned.append(arg)
    cleaned.extend(["--search-seed", str(secrets.randbits(63)), "--append-trials", str(extra)])
    if "--out-dir" in cleaned:
        cleaned[cleaned.index("--out-dir") + 1] = str(folder)
    else:
        cleaned.extend(["--out-dir", str(folder)])
    return ["cargo", "run", "--release", "--", *cleaned]


def start_commands(commands: list[list[str]]) -> dict:
    with STATE.lock:
        if STATE.running:
            raise RuntimeError("an evaluation is already running")
        STATE.running = True
        STATE.run_seq += 1
        STATE.commands = commands
        STATE.command_lines = [format_command(cmd) for cmd in commands]
        STATE.log = ""
        STATE.exit_code = None
        STATE.stopped = False
        STATE.target_index = 0
        STATE.proc = None
        STATE.stop_requested = False
        snap = STATE.snapshot()
    threading.Thread(target=run_worker, daemon=True).start()
    return snap


def run_worker() -> None:
    with STATE.lock:
        commands = list(STATE.commands)
    for index, cmd in enumerate(commands):
        with STATE.lock:
            if STATE.stop_requested:
                STATE.running = False
                STATE.stopped = True
                STATE.exit_code = None
                return
            STATE.target_index = index
        STATE.append_log(f"\n=== {format_command(cmd)} ===\n")
        proc = subprocess.Popen(
            cmd,
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
        with STATE.lock:
            STATE.proc = proc
            aborted = STATE.stop_requested
        if aborted:
            _terminate(proc)
        assert proc.stdout is not None
        while True:
            chunk = proc.stdout.read(4096)
            if not chunk:
                break
            STATE.append_log(chunk.decode("utf-8", "replace"))
        code = proc.wait()
        with STATE.lock:
            STATE.proc = None
            stopped = STATE.stop_requested
        if stopped:
            STATE.append_log("\n[stopped]\n")
            with STATE.lock:
                STATE.running = False
                STATE.stopped = True
                STATE.exit_code = None
            return
        if code != 0:
            STATE.append_log(f"\n[exit {code}]\n")
            with STATE.lock:
                STATE.running = False
                STATE.exit_code = code
            return
    STATE.append_log("\n[done]\n")
    with STATE.lock:
        STATE.running = False
        STATE.exit_code = 0


def _terminate(proc: subprocess.Popen[bytes]) -> None:
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    try:
        proc.wait(timeout=3)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass


class Handler(SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=str(ROOT), **kwargs)

    def log_message(self, fmt: str, *args) -> None:
        if args and (
            str(args[0]).startswith("GET /api/run ")
            or str(args[0]).startswith("GET /api/form ")
            or str(args[0]).startswith("POST /api/form ")
            or str(args[0]).startswith("GET /api/presets")
        ):
            return
        super().log_message(fmt, *args)

    def end_json(self, status: int, payload: dict) -> None:
        body = json.dumps(payload).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self) -> None:
        path = urlparse(self.path).path
        if path == "/api/scenarios":
            self.end_json(200, {"scenarios": list_scenario_names(), "branch": git_branch()})
            return
        if path == "/api/pareo-files":
            self.end_json(200, {"data_dir": str(data_dir()), "files": scan_pareo_files()})
            return
        if path == "/api/pareo-scenarios":
            try:
                root = require_pareo_root()
                self.end_json(
                    200,
                    {
                        "scenarios": list_pareo_scenario_names(),
                        "branch": git_branch_at(root),
                        "root": str(root),
                    },
                )
            except ValueError as exc:
                self.end_json(200, {"scenarios": [], "branch": "HEAD", "missing": str(exc)})
            return
        if path.startswith("/api/scenarios/"):
            name = path.removeprefix("/api/scenarios/")
            if "/" in name:
                self.end_json(404, {"error": "unknown"})
                return
            try:
                self.end_json(200, read_scenario(name))
            except ValueError as exc:
                self.end_json(404, {"error": str(exc)})
            return
        if path == "/api/datasets":
            self.end_json(
                200,
                {"data_dir": str(data_dir()), "targets": scan_targets()},
            )
            return
        if path == "/api/settings":
            self.end_json(200, settings_payload())
            return
        if path == "/api/pareo-studies":
            self.end_json(200, {"studies": list_pareo_studies()})
            return
        if path == "/api/schema":
            try:
                self.end_json(200, schema_payload())
            except (RuntimeError, json.JSONDecodeError, OSError) as exc:
                self.end_json(500, {"error": str(exc)})
            return
        if path == "/api/browse":
            query = parse_qs(urlparse(self.path).query)
            raw = (query.get("path") or [""])[0].strip()
            try:
                self.end_json(200, browse_dirs(raw))
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
            return
        if path == "/api/reports":
            self.end_json(200, {"reports": list_reports()})
            return
        if path == "/api/experiments":
            self.end_json(200, {"experiments": list_experiments()})
            return
        if path == "/api/run":
            self.end_json(200, STATE.snapshot())
            return
        if path == "/api/form":
            self.end_json(200, load_form_state())
            return
        if path == "/api/presets":
            query = parse_qs(urlparse(self.path).query)
            try:
                kind = str((query.get("kind") or ["run"])[0] or "run").strip()
                if kind == "algo":
                    algorithm = preset_algorithm((query.get("algorithm") or [""])[0])
                    self.end_json(200, {"kind": "algo", "algorithm": algorithm, "presets": list_algo_preset_names(algorithm)})
                else:
                    page = preset_page((query.get("page") or [""])[0])
                    names = list_run_preset_names(page) if kind == "run" else list_preset_names(page)
                    self.end_json(200, {"kind": "run", "page": page, "presets": names})
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
            return
        if path.startswith("/api/presets/"):
            rest = path.removeprefix("/api/presets/")
            parts = rest.split("/")
            try:
                if len(parts) == 3 and parts[0] == "algo":
                    self.end_json(200, read_algo_preset(parts[1], parts[2]))
                    return
                if len(parts) == 3 and parts[0] == "run":
                    self.end_json(200, read_preset(parts[1], parts[2]))
                    return
                if len(parts) == 2:
                    self.end_json(200, read_preset(parts[0], parts[1]))
                    return
                self.end_json(404, {"error": "unknown"})
            except ValueError as exc:
                status = 404 if "missing" in str(exc) else 400
                self.end_json(status, {"error": str(exc)})
            return
        if path == "/api/ui-log":
            query = parse_qs(urlparse(self.path).query)
            report_id = (query.get("report_id") or [""])[0]
            if not report_id.strip():
                self.end_json(400, {"error": "report_id is missing"})
                return
            try:
                text = read_ui_log(report_id)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            self.end_json(200, {"report_id": report_id.strip(), "log": text})
            return
        if path in ("/", "/viz"):
            self.send_response(302)
            self.send_header("Location", "/viz/")
            self.end_headers()
            return
        if path.startswith("/viz/"):
            self._serve_viz_static(path)
            return
        if path in ("/LICENSE", "/COPYING", "/NOTICE"):
            self._serve_repo_file(path[1:], no_store=True)
            return
        if path.startswith("/docs/"):
            self._serve_repo_file(path[1:], no_store=True)
            return
        if path.startswith("/out/"):
            self._serve_repo_file(path[1:], no_store=True)
            return
        super().do_GET()

    def _serve_repo_file(self, rel: str, *, no_store: bool) -> None:
        if ".." in rel.split("/"):
            self.send_error(404)
            return
        file_path = (ROOT / rel).resolve()
        try:
            file_path.relative_to(ROOT.resolve())
        except ValueError:
            self.send_error(404)
            return
        if not file_path.is_file():
            self.send_error(404)
            return
        self._send_file(file_path, no_store=no_store)

    def _serve_viz_static(self, path: str) -> None:
        rel = path[len("/viz/") :] if path.startswith("/viz/") else ""
        if rel in ("", "/"):
            rel = "index.html"
        if ".." in rel.split("/"):
            self.send_error(404)
            return
        file_path = (VIZ_DIR / rel).resolve()
        try:
            file_path.relative_to(VIZ_DIR.resolve())
        except ValueError:
            self.send_error(404)
            return
        if file_path.is_dir():
            file_path = file_path / "index.html"
        if not file_path.is_file():
            self.send_error(404)
            return
        self._send_file(file_path, no_store=True)

    def _send_file(self, file_path: Path, *, no_store: bool) -> None:
        size = file_path.stat().st_size
        ctype = self.guess_type(str(file_path))
        if file_path.suffix == "" and file_path.name in {"LICENSE", "COPYING", "NOTICE"}:
            ctype = "text/plain; charset=utf-8"
        self.send_response(200)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(size))
        if no_store:
            self.send_header("Cache-Control", "no-store")
        self.end_headers()
        try:
            with file_path.open("rb") as fh:
                shutil.copyfileobj(fh, self.wfile)
        except (ConnectionResetError, BrokenPipeError):
            self.log_message("client closed while sending %s", file_path.name)

    def do_POST(self) -> None:
        path = urlparse(self.path).path
        if path == "/api/run/stop":
            stop_run()
            self.end_json(200, STATE.snapshot())
            return
        if path == "/api/form":
            try:
                length = read_content_length(self, FORM_STATE_MAX)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            try:
                body = json.loads(self.rfile.read(length).decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError):
                self.end_json(400, {"error": "invalid JSON"})
                return
            state = normalize_form_state(body)
            try:
                save_form_state(state)
            except OSError as exc:
                self.end_json(500, {"error": f"Speichern fehlgeschlagen: {exc}"})
                return
            self.end_json(200, state)
            return
        if path == "/api/presets":
            try:
                length = read_content_length(self, PRESET_MAX)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            try:
                body = json.loads(self.rfile.read(length).decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError):
                self.end_json(400, {"error": "invalid JSON"})
                return
            if not isinstance(body, dict):
                self.end_json(400, {"error": "JSON object expected"})
                return
            try:
                self.end_json(200, write_preset(body))
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
            except OSError as exc:
                self.end_json(500, {"error": f"Speichern fehlgeschlagen: {exc}"})
            return
        if path == "/api/presets/delete":
            try:
                length = read_content_length(self, 8192)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            try:
                body = json.loads(self.rfile.read(length).decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError):
                self.end_json(400, {"error": "invalid JSON"})
                return
            if not isinstance(body, dict):
                self.end_json(400, {"error": "JSON object expected"})
                return
            try:
                deleted = delete_named_preset(body)
            except ValueError as exc:
                status = 404 if "missing" in str(exc) else 400
                self.end_json(status, {"error": str(exc)})
                return
            except OSError as exc:
                self.end_json(500, {"error": f"delete failed: {exc}"})
                return
            self.end_json(200, deleted)
            return
        if path == "/api/ui-log":
            try:
                length = read_content_length(self, 80_000)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            try:
                body = json.loads(self.rfile.read(length).decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError):
                self.end_json(400, {"error": "invalid JSON"})
                return
            if not isinstance(body, dict):
                self.end_json(400, {"error": "JSON object expected"})
                return
            report_id = body.get("report_id")
            text = body.get("text")
            if not isinstance(report_id, str) or not report_id.strip():
                self.end_json(400, {"error": "report_id is missing"})
                return
            try:
                merged = append_ui_log(report_id.strip(), text)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            except OSError as exc:
                self.end_json(500, {"error": f"Speichern fehlgeschlagen: {exc}"})
                return
            self.end_json(200, {"report_id": report_id.strip(), "log": merged})
            return
        if path == "/api/active-trial":
            try:
                length = read_content_length(self, 4096)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            try:
                body = json.loads(self.rfile.read(length).decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError):
                self.end_json(400, {"error": "invalid JSON"})
                return
            if not isinstance(body, dict):
                self.end_json(400, {"error": "JSON object expected"})
                return
            report_id = body.get("report_id")
            trial = body.get("trial")
            if not isinstance(report_id, str) or not report_id.strip():
                self.end_json(400, {"error": "report_id is missing"})
                return
            try:
                tid = parse_trial_id(trial)
                write_active_trial(report_id.strip(), tid)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            except OSError as exc:
                self.end_json(500, {"error": f"Speichern fehlgeschlagen: {exc}"})
                return
            self.end_json(200, {"report_id": report_id.strip(), "trial": tid})
            return
        if path == "/api/trial/delete":
            try:
                length = read_content_length(self, 4096)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            try:
                body = json.loads(self.rfile.read(length).decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError):
                self.end_json(400, {"error": "invalid JSON"})
                return
            if not isinstance(body, dict):
                self.end_json(400, {"error": "JSON object expected"})
                return
            report_id = body.get("report_id")
            trial = body.get("trial")
            if not isinstance(report_id, str) or not report_id.strip():
                self.end_json(400, {"error": "report_id is missing"})
                return
            try:
                tid = parse_trial_id(trial)
                delete_trial(report_id.strip(), tid)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            except OSError as exc:
                self.end_json(500, {"error": f"delete failed: {exc}"})
                return
            self.end_json(200, {"report_id": report_id.strip(), "trial": tid})
            return
        if path in ("/api/report/archive", "/api/report/restore", "/api/report/delete-search", "/api/experiment/archive", "/api/experiment/restore", "/api/experiment/delete", "/api/settings"):
            try:
                length = read_content_length(self, 8192)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            try:
                body = json.loads(self.rfile.read(length).decode("utf-8")) if length else {}
            except (UnicodeDecodeError, json.JSONDecodeError):
                self.end_json(400, {"error": "invalid JSON"})
                return
            if not isinstance(body, dict):
                self.end_json(400, {"error": "JSON object expected"})
                return
            try:
                if path == "/api/settings":
                    data_raw = body.get("data_dir")
                    out_raw = body.get("out_dir")
                    if not isinstance(data_raw, str) or not data_raw.strip():
                        raise ValueError("data path is missing")
                    if not isinstance(out_raw, str) or not out_raw.strip():
                        raise ValueError("report path is missing")
                    data = Path(data_raw).expanduser().resolve()
                    out = Path(out_raw).expanduser().resolve()
                    if not data.is_dir():
                        raise ValueError("data path is not a directory")
                    out.mkdir(parents=True, exist_ok=True)
                    check_optional_settings_paths(body.get("pareo_root"), body.get("eval_binary"))
                    favorites = body.get("kpi_favorites")
                    extra = {
                        "dispatch": body.get("dispatch"),
                        "param_catalog": body.get("param_catalog"),
                        "pareo_root": body.get("pareo_root"),
                        "eval_binary": body.get("eval_binary"),
                        "default_metric_cluster": body.get("default_metric_cluster"),
                        "default_metric_outlier": body.get("default_metric_outlier"),
                        "remote_repos": body.get("remote_repos"),
                        "default_branch": body.get("default_branch"),
                        "chart_default": body.get("chart_default"),
                        "log_dock": body.get("log_dock"),
                        "archive_default": body.get("archive_default"),
                        "seed": body.get("seed"),
                        "n_repeats": body.get("n_repeats"),
                        "place": body.get("place"),
                    }
                    if "github_token" in body:
                        extra["github_token"] = body.get("github_token")
                    save_settings(
                        data,
                        out,
                        favorites if isinstance(favorites, dict) else None,
                        extra,
                    )
                    self.end_json(200, settings_payload())
                    return
                if path == "/api/report/archive":
                    report_id = body.get("report_id")
                    if not isinstance(report_id, str) or not report_id.strip():
                        raise ValueError("report_id is missing")
                    dest = archive_report(report_id.strip())
                    self.end_json(200, {"archived": dest})
                    return
                if path == "/api/report/restore":
                    report_id = body.get("report_id")
                    if not isinstance(report_id, str) or not report_id.strip():
                        raise ValueError("report_id is missing")
                    displaced = body.get("displaced")
                    if displaced is not None and displaced not in ("archive", "delete"):
                        raise ValueError("displaced is unknown")
                    dest = restore_report(report_id.strip(), displaced)
                    self.end_json(200, {"restored": dest})
                    return
                if path == "/api/report/delete-search":
                    report_id = body.get("report_id")
                    if not isinstance(report_id, str) or not report_id.strip():
                        raise ValueError("report_id is missing")
                    delete_report(report_id.strip())
                    self.end_json(200, {"deleted": report_id.strip()})
                    return
                exp_id = body.get("id")
                if not isinstance(exp_id, str) or not exp_id.strip():
                    raise ValueError("id is missing")
                if path == "/api/experiment/archive":
                    dest = archive_experiment(exp_id.strip())
                    self.end_json(200, {"archived": dest})
                    return
                if path == "/api/experiment/restore":
                    displaced = body.get("displaced")
                    if displaced is not None and displaced not in ("archive", "delete"):
                        raise ValueError("displaced is unknown")
                    dest = restore_experiment(exp_id.strip(), displaced)
                    self.end_json(200, {"restored": dest})
                    return
                delete_experiment(exp_id.strip())
                self.end_json(200, {"deleted": exp_id.strip()})
                return
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            except OSError as exc:
                self.end_json(500, {"error": str(exc)})
                return
        if path == "/api/search/append":
            try:
                length = read_content_length(self, 4096)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            try:
                body = json.loads(self.rfile.read(length).decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError):
                self.end_json(400, {"error": "invalid JSON"})
                return
            if not isinstance(body, dict):
                self.end_json(400, {"error": "JSON object expected"})
                return
            report_id = body.get("report_id")
            extra = body.get("n_trials")
            if not isinstance(report_id, str) or not report_id.strip():
                self.end_json(400, {"error": "report_id is missing"})
                return
            if isinstance(extra, bool) or not isinstance(extra, int):
                self.end_json(400, {"error": "n_trials must be an integer"})
                return
            try:
                command = build_append_command(report_id.strip(), extra)
                snap = start_commands([command])
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            except RuntimeError as exc:
                self.end_json(409, {"error": str(exc)})
                return
            self.end_json(202, snap)
            return
        if path == "/api/scenario":
            try:
                length = read_content_length(self, 1_000_000)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            try:
                body = json.loads(self.rfile.read(length).decode("utf-8"))
            except json.JSONDecodeError:
                self.end_json(400, {"error": "invalid JSON"})
                return
            if not isinstance(body, dict):
                self.end_json(400, {"error": "JSON object expected"})
                return
            try:
                body = apply_replay_run(apply_replay_trial(body))
                params = validate_params(body)
                result = write_scenario(body, params)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            self.end_json(200, result)
            return
        if path == "/api/pareo-scenario":
            try:
                length = read_content_length(self, 1_000_000)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            try:
                body = json.loads(self.rfile.read(length).decode("utf-8"))
            except json.JSONDecodeError:
                self.end_json(400, {"error": "invalid JSON"})
                return
            if not isinstance(body, dict):
                self.end_json(400, {"error": "JSON object expected"})
                return
            try:
                result = write_pareo_scenario(body)
            except ValueError as exc:
                self.end_json(400, {"error": str(exc)})
                return
            except OSError as exc:
                self.end_json(500, {"error": f"Pareo scenario write failed: {exc}"})
                return
            self.end_json(200, result)
            return
        if path != "/api/run":
            self.end_json(404, {"error": "unknown"})
            return
        try:
            length = read_content_length(self, 65_536)
        except ValueError as exc:
            self.end_json(400, {"error": str(exc)})
            return
        try:
            body = json.loads(self.rfile.read(length).decode("utf-8"))
        except json.JSONDecodeError:
            self.end_json(400, {"error": "invalid JSON"})
            return
        if not isinstance(body, dict):
            self.end_json(400, {"error": "JSON object expected"})
            return
        try:
            body = apply_replay_run(apply_replay_trial(body))
            params = validate_params(body)
            targets = body.get("targets")
            if not isinstance(targets, list) or not all(isinstance(item, str) for item in targets):
                raise ValueError("targets must be a list of ids")
            commands = build_commands(targets, params)
        except ValueError as exc:
            self.end_json(400, {"error": str(exc)})
            return
        try:
            snap = start_commands(commands)
        except RuntimeError as exc:
            self.end_json(409, {"error": str(exc)})
            return
        self.end_json(202, snap)


def stop_run() -> None:
    with STATE.lock:
        STATE.stop_requested = True
        proc = STATE.proc
    if proc is None or proc.poll() is not None:
        return
    _terminate(proc)


def main() -> None:
    load_settings()
    if not data_dir().is_dir():
        raise SystemExit(f"data directory is missing: {data_dir()}")
    server = ThreadingHTTPServer((HOST, PORT), Handler)
    print(f"sdo-eval dashboard: http://{HOST}:{PORT}/viz/")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print()
    finally:
        stop_run()
        server.server_close()


if __name__ == "__main__":
    main()
