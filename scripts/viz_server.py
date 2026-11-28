#!/usr/bin/env python3
"""Local dashboard for sdostream-clust-eval.

Serves this repo (viz/ and out/) and starts one ``cargo run --release`` at a time.
Bind address is loopback only. Arguments are built here; nothing is passed through a shell.
"""

from __future__ import annotations

import json
import math
import os
import re
import signal
import subprocess
import threading
from http.server import ThreadingHTTPServer, SimpleHTTPRequestHandler
from pathlib import Path
from urllib.parse import urlparse

ROOT = Path(__file__).resolve().parents[1]
DATA_DIR = (ROOT / ".." / "data").resolve()
OUT_DIR = ROOT / "out"
HOST = "127.0.0.1"
PORT = 8766
LOG_MAX = 64_000

INT_FIELDS = {
    "seed": (0, 2**63 - 1),
    "window": (0, 10_000_000),
    "score_offset": (0, 10_000_000),
    "chunk_size": (1, 1_000_000),
    "n_trials": (1, 10_000),
    "search_seed": (0, 2**63 - 1),
}
SPEC_FIELDS = (
    ("k", "k", True, True),
    ("x", "x", True, True),
    ("t", "t", False, True),
    ("chi", "chi", False, True),
    ("zeta", "zeta", False, True),
    ("rho", "rho", False, True),
    ("target_sampling_rate", "target-sampling-rate", False, True),
    ("neutral_ratio", "neutral-ratio", False, False),
    ("max_weight", "max-weight", False, False),
    ("e", "e", True, False),
)
BOOL_FIELDS = (
    "no_weighted_sampling",
    "weighted_observe",
    "no_importance_weighted",
    "reverse_warmup",
    "no_viz",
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
            }

    def append_log(self, text: str) -> None:
        with self.lock:
            self.log = (self.log + text)[-LOG_MAX:]


STATE = RunState()


def scan_targets() -> list[dict]:
    targets: list[dict] = []
    synthetic = DATA_DIR / "synthetic"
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
    for top in ("example", "real"):
        base = DATA_DIR / top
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
    match = re.search(rf"{re.escape(name)}: `([^`]*)`", text)
    return match.group(1) if match else None


def search_replay(folder: Path) -> dict | None:
    page = folder / "search.md"
    if not page.is_file():
        return None
    text = page.read_text(encoding="utf-8", errors="replace")[:4000]

    def num(name: str, default: str) -> str:
        raw = _backtick(text, name)
        return raw if raw is not None and raw.isdigit() else default

    def flag(name: str, default: bool) -> bool:
        raw = _backtick(text, name)
        if raw == "true":
            return True
        if raw == "false":
            return False
        return default

    ratio = _backtick(text, "ratio_agg") or "geometric-mean"
    batch = _backtick(text, "batch-mode") or "parallel"
    return {
        "seed": num("seed", "0"),
        "window": num("window", "1000"),
        "score_offset": num("score-offset", "0"),
        "chunk_size": num("chunk-size", "16"),
        "batch_mode": batch if batch in ("parallel", "incremental") else "parallel",
        "weighted_sampling": flag("weighted_sampling", True),
        "weighted_observe": flag("weighted_observe", False),
        "ratio_agg": ratio,
        "reverse_warmup": flag("reverse_warmup", False),
    }


def list_reports() -> list[dict]:
    if not OUT_DIR.is_dir():
        return []
    found: dict[str, dict] = {}

    def slot(folder: Path) -> dict:
        key = folder.relative_to(OUT_DIR).as_posix()
        if key not in found:
            found[key] = {
                "id": key,
                "summary": None,
                "index": None,
                "search": None,
                "search_html": None,
                "scatters": [],
                "replay": None,
            }
        return found[key]

    for summary in OUT_DIR.rglob("summary.csv"):
        item = slot(summary.parent)
        item["summary"] = summary.relative_to(ROOT).as_posix()
        index = summary.parent / "index.html"
        if index.is_file():
            item["index"] = index.relative_to(ROOT).as_posix()
    for search in OUT_DIR.rglob("search.csv"):
        item = slot(search.parent)
        item["search"] = search.relative_to(ROOT).as_posix()
        page = search.parent / "search.html"
        if page.is_file():
            item["search_html"] = page.relative_to(ROOT).as_posix()
    for key, item in found.items():
        folder = OUT_DIR / key
        item["scatters"] = [
            path.relative_to(ROOT).as_posix() for path in sorted(folder.glob("*_scatter.html"))
        ]
        item["replay"] = search_replay(folder)
    return [found[key] for key in sorted(found)]


def parse_number(raw: object, name: str, *, integer: bool = False, bounds: tuple[int, int] | None = None) -> str:
    if not isinstance(raw, str) or not raw.strip():
        raise ValueError(f"{name} fehlt")
    text = raw.strip()
    try:
        value = float(text)
    except ValueError as exc:
        raise ValueError(f"{name} ist keine Zahl") from exc
    if not math.isfinite(value):
        raise ValueError(f"{name} ist nicht endlich")
    if integer or bounds is not None:
        lo, hi = bounds or (0, 2**63 - 1)
        if abs(value - round(value)) > 1e-9 or not lo <= int(round(value)) <= hi:
            raise ValueError(f"{name} außerhalb {lo}…{hi}")
        return str(int(round(value)))
    return format(value, ".12g")


def check_float(name: str, text: str) -> None:
    value = float(text)
    if name in ("t", "chi", "target_sampling_rate", "neutral_ratio", "max_weight") and value <= 0:
        raise ValueError(f"{name} muss > 0 sein")
    if name == "zeta" and not 0.0 <= value <= 1.0:
        raise ValueError("zeta muss in [0, 1] liegen")
    if name == "rho" and not 0.0 <= value < 1.0:
        raise ValueError("rho muss in [0, 1) liegen")


def parse_spec(key: str, flag: str, raw: object, *, integer: bool, core: bool, search_on: bool) -> dict:
    if not isinstance(raw, dict):
        raise ValueError(f"{key} fehlt")
    include = True if core else raw.get("include", False)
    if not isinstance(include, bool):
        raise ValueError(f"{key}: include muss true oder false sein")
    mode = raw.get("mode", "fixed")
    ranged = search_on and include and mode == "range"
    if ranged:
        int_bounds = (1, 10_000) if key == "e" else (1, 100_000)
        lo = parse_number(raw.get("lo"), f"{key} von", integer=integer, bounds=int_bounds if integer else None)
        hi = parse_number(raw.get("hi"), f"{key} bis", integer=integer, bounds=int_bounds if integer else None)
        if float(lo) > float(hi):
            raise ValueError(f"{key}: von > bis")
        log = raw.get("log", False)
        if not isinstance(log, bool):
            raise ValueError(f"{key}: log muss true oder false sein")
        if log and integer:
            raise ValueError(f"{key} kann nicht log-skaliert werden")
        if log and (float(lo) <= 0 or float(hi) <= 0):
            raise ValueError(f"{key}: log braucht Grenzen > 0")
        check_float(key, lo)
        check_float(key, hi)
        return {"flag": flag, "arg": f"{lo}:{hi}", "log": log, "range": True}
    value = parse_number(
        raw.get("value"),
        key,
        integer=integer,
        bounds=((1, 10_000) if key == "e" else (1, 100_000)) if integer else None,
    )
    check_float(key, value)
    return {"flag": flag, "arg": value, "log": False, "range": False}


def validate_params(body: dict) -> dict:
    search = body.get("search", "off")
    if search not in ("off", "random", "tpe"):
        raise ValueError("Suche muss aus, random oder tpe sein")
    params: dict = {"search": search, "log_scale": []}
    if search != "off":
        params["n_trials"] = parse_number(body.get("n_trials"), "n-trials", integer=True, bounds=INT_FIELDS["n_trials"])
        params["search_seed"] = parse_number(
            body.get("search_seed"), "search-seed", integer=True, bounds=INT_FIELDS["search_seed"]
        )
        metric = body.get("metric", "ari")
        if metric not in ("ari", "nmi", "purity"):
            raise ValueError("metric muss ari, nmi oder purity sein")
        params["metric"] = metric
    specs = body.get("specs")
    if not isinstance(specs, dict):
        raise ValueError("specs fehlt")
    parsed = []
    for key, flag, integer, core in SPEC_FIELDS:
        parsed.append(parse_spec(key, flag, specs.get(key), integer=integer, core=core, search_on=search != "off"))
    if search != "off" and not any(item["range"] for item in parsed):
        raise ValueError("mindestens ein Parameter braucht einen Bereich")
    params["specs"] = parsed
    params["log_scale"] = [item["flag"] for item in parsed if item["log"]]
    for name, bounds in INT_FIELDS.items():
        if name in ("n_trials", "search_seed"):
            continue
        params[name] = parse_number(body.get(name), name, integer=True, bounds=bounds)
    batch = body.get("batch_mode")
    if batch not in ("parallel", "incremental"):
        raise ValueError("batch-mode muss parallel oder incremental sein")
    params["batch_mode"] = batch
    ratio = body.get("ratio_agg", "geometric-mean")
    if ratio not in ("geometric-mean", "max", "min", "mean", "median"):
        raise ValueError("ratio-agg ist ungültig")
    params["ratio_agg"] = ratio
    params["out_dir"] = clean_out_dir(body.get("out_dir"))
    for name in BOOL_FIELDS:
        value = body.get(name, False)
        if not isinstance(value, bool):
            raise ValueError(f"{name} muss true oder false sein")
        params[name] = value
    return params


def flag_args(params: dict) -> list[str]:
    args: list[str] = []
    if params["search"] != "off":
        args.extend(
            [
                "--search",
                params["search"],
                "--n-trials",
                params["n_trials"],
                "--search-seed",
                params["search_seed"],
                "--metric",
                params["metric"],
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
            "--window",
            params["window"],
            "--score-offset",
            params["score_offset"],
            "--batch-mode",
            params["batch_mode"],
            "--chunk-size",
            params["chunk_size"],
        ]
    )
    if params.get("ratio_agg", "geometric-mean") != "geometric-mean":
        args.extend(["--ratio-agg", params["ratio_agg"]])
    if params["no_importance_weighted"]:
        args.append("--no-importance-weighted")
    else:
        if params["no_weighted_sampling"]:
            args.append("--no-weighted-sampling")
        if params["weighted_observe"]:
            args.append("--weighted-observe")
    if params["reverse_warmup"]:
        args.append("--reverse-warmup")
    if params["no_viz"]:
        args.append("--no-viz")
    return args


def quote_arg(arg: str) -> str:
    if arg and all(ch.isalnum() or ch in "._/:=@+-" for ch in arg):
        return arg
    return "'" + arg.replace("'", "'\\''") + "'"


def format_command(argv: list[str]) -> str:
    return " ".join(quote_arg(part) for part in argv)


def clean_out_dir(raw: object) -> str:
    if raw is None:
        return "out"
    if not isinstance(raw, str) or not raw.strip():
        raise ValueError("out-dir fehlt")
    text = raw.strip().replace("\\", "/")
    if text != "out" and not text.startswith("out/"):
        raise ValueError("out-dir muss unter out/ liegen")
    parts = [part for part in text.split("/") if part]
    if any(part == ".." for part in parts):
        raise ValueError("out-dir muss unter out/ liegen")
    return "/".join(parts)


def build_commands(target_ids: list[str], params: dict) -> list[list[str]]:
    catalog = {item["id"]: item for item in scan_targets()}
    if not target_ids:
        raise ValueError("mindestens ein Datensatz")
    unknown = [item for item in target_ids if item not in catalog]
    if unknown:
        raise ValueError("unbekannter Datensatz: " + ", ".join(unknown))
    head = [
        "cargo",
        "run",
        "--release",
        "--",
        "--data-dir",
        str(DATA_DIR),
        "--out-dir",
        params.get("out_dir", "out"),
    ]
    flags = flag_args(params)
    commands = []
    for target_id in target_ids:
        target = catalog[target_id]
        cmd = head + flags
        if target["kind"] == "glob":
            cmd.extend(["--glob", target["glob"]])
        else:
            cmd.extend(["--file", target["file"]])
        commands.append(cmd)
    return commands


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
            STATE.append_log("\n[abgebrochen]\n")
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
    STATE.append_log("\n[fertig]\n")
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
        if args and str(args[0]).startswith("GET /api/run "):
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
        if path == "/api/datasets":
            self.end_json(
                200,
                {"data_dir": str(DATA_DIR), "targets": scan_targets()},
            )
            return
        if path == "/api/reports":
            self.end_json(200, {"reports": list_reports()})
            return
        if path == "/api/run":
            self.end_json(200, STATE.snapshot())
            return
        if path in ("/", "/viz"):
            self.send_response(302)
            self.send_header("Location", "/viz/")
            self.end_headers()
            return
        super().do_GET()

    def do_POST(self) -> None:
        path = urlparse(self.path).path
        if path == "/api/run/stop":
            stop_run()
            self.end_json(200, STATE.snapshot())
            return
        if path != "/api/run":
            self.end_json(404, {"error": "unbekannt"})
            return
        length = int(self.headers.get("Content-Length", "0") or "0")
        if length > 65_536:
            self.end_json(400, {"error": "Anfrage zu groß"})
            return
        try:
            body = json.loads(self.rfile.read(length).decode("utf-8"))
        except json.JSONDecodeError:
            self.end_json(400, {"error": "JSON ungültig"})
            return
        if not isinstance(body, dict):
            self.end_json(400, {"error": "JSON-Objekt erwartet"})
            return
        try:
            params = validate_params(body)
            targets = body.get("targets")
            if not isinstance(targets, list) or not all(isinstance(item, str) for item in targets):
                raise ValueError("targets muss eine Liste von Ids sein")
            commands = build_commands(targets, params)
        except ValueError as exc:
            self.end_json(400, {"error": str(exc)})
            return
        with STATE.lock:
            if STATE.running:
                self.end_json(409, {"error": "es läuft bereits eine Auswertung"})
                return
            STATE.running = True
            STATE.commands = commands
            STATE.command_lines = [format_command(cmd) for cmd in commands]
            STATE.log = ""
            STATE.exit_code = None
            STATE.stopped = False
            STATE.target_index = 0
            STATE.proc = None
            STATE.stop_requested = False
        threading.Thread(target=run_worker, daemon=True).start()
        snap = STATE.snapshot()
        self.end_json(202, snap)


def stop_run() -> None:
    with STATE.lock:
        STATE.stop_requested = True
        proc = STATE.proc
    if proc is None or proc.poll() is not None:
        return
    _terminate(proc)


def main() -> None:
    if not DATA_DIR.is_dir():
        raise SystemExit(f"Datenverzeichnis fehlt: {DATA_DIR}")
    server = ThreadingHTTPServer((HOST, PORT), Handler)
    print(f"sdo-eval Oberfläche: http://{HOST}:{PORT}/viz/")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print()
    finally:
        stop_run()
        server.server_close()


if __name__ == "__main__":
    main()
