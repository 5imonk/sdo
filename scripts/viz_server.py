#!/usr/bin/env python3
"""Local dashboard for sdostream-clust-eval.

Serves this repo (viz/ and out/) and starts one ``cargo run --release`` at a time.
Bind address is loopback only. Arguments are built here; nothing is passed through a shell.
"""

from __future__ import annotations

import json
import math
import os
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
    "k": (1, 100_000),
    "x": (1, 100_000),
    "e": (1, 10_000),
    "seed": (0, 2**63 - 1),
    "window": (0, 10_000_000),
    "chunk_size": (1, 1_000_000),
}
FLOAT_FIELDS = ("t", "chi", "zeta", "rho", "target_sampling_rate", "neutral_ratio", "max_weight")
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


def list_reports() -> list[dict]:
    if not OUT_DIR.is_dir():
        return []
    reports = []
    for summary in sorted(OUT_DIR.rglob("summary.csv")):
        index = summary.parent / "index.html"
        reports.append(
            {
                "id": summary.parent.relative_to(OUT_DIR).as_posix(),
                "summary": summary.relative_to(ROOT).as_posix(),
                "index": index.relative_to(ROOT).as_posix() if index.is_file() else None,
            }
        )
    return reports


def parse_number(raw: object, name: str) -> str:
    if not isinstance(raw, str) or not raw.strip():
        raise ValueError(f"{name} fehlt")
    text = raw.strip()
    try:
        value = float(text)
    except ValueError as exc:
        raise ValueError(f"{name} ist keine Zahl") from exc
    if not math.isfinite(value):
        raise ValueError(f"{name} ist nicht endlich")
    if name in INT_FIELDS:
        lo, hi = INT_FIELDS[name]
        if abs(value - round(value)) > 1e-9 or not lo <= int(round(value)) <= hi:
            raise ValueError(f"{name} außerhalb {lo}…{hi}")
        return str(int(round(value)))
    return format(value, ".12g")


def validate_params(body: dict) -> dict:
    params: dict = {}
    for name in INT_FIELDS:
        params[name] = parse_number(body.get(name), name)
    for name in FLOAT_FIELDS:
        params[name] = parse_number(body.get(name), name)
    zeta = float(params["zeta"])
    rho = float(params["rho"])
    rate = float(params["target_sampling_rate"])
    neutral = float(params["neutral_ratio"])
    max_weight = float(params["max_weight"])
    chi = float(params["chi"])
    t = float(params["t"])
    if t <= 0:
        raise ValueError("t muss > 0 sein")
    if chi <= 0:
        raise ValueError("chi muss > 0 sein")
    if not 0.0 <= zeta <= 1.0:
        raise ValueError("zeta muss in [0, 1] liegen")
    if not 0.0 <= rho < 1.0:
        raise ValueError("rho muss in [0, 1) liegen")
    if rate <= 0:
        raise ValueError("target-sampling-rate muss > 0 sein")
    if neutral <= 0:
        raise ValueError("neutral-ratio muss > 0 sein")
    if max_weight <= 0:
        raise ValueError("max-weight muss > 0 sein")
    batch = body.get("batch_mode")
    if batch not in ("parallel", "incremental"):
        raise ValueError("batch-mode muss parallel oder incremental sein")
    params["batch_mode"] = batch
    for name in BOOL_FIELDS:
        value = body.get(name, False)
        if not isinstance(value, bool):
            raise ValueError(f"{name} muss true oder false sein")
        params[name] = value
    return params


def flag_args(params: dict) -> list[str]:
    args = [
        "--k",
        params["k"],
        "--x",
        params["x"],
        "--t",
        params["t"],
        "--chi",
        params["chi"],
        "--zeta",
        params["zeta"],
        "--rho",
        params["rho"],
        "--target-sampling-rate",
        params["target_sampling_rate"],
        "--neutral-ratio",
        params["neutral_ratio"],
        "--max-weight",
        params["max_weight"],
        "--e",
        params["e"],
        "--seed",
        params["seed"],
        "--window",
        params["window"],
        "--batch-mode",
        params["batch_mode"],
        "--chunk-size",
        params["chunk_size"],
    ]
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
        "out",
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
