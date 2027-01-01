#!/usr/bin/env python3
# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

"""Run River clusterers and write golden JSON for the Rust baselines.

Uses the virtualenv at ``.venv`` in the repository root. River is executed,
not copied. Recreate the environment with::

    python3 -m venv .venv && .venv/bin/pip install 'river==0.27.0'
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "tests" / "fixtures" / "baselines"
VENV_PYTHON = ROOT / ".venv" / "bin" / "python"


def ensure_river() -> None:
    try:
        import river  # noqa: F401
    except ImportError:
        if VENV_PYTHON.exists() and Path(sys.executable) != VENV_PYTHON:
            os.execv(VENV_PYTHON, [str(VENV_PYTHON), *sys.argv])
        raise SystemExit(
            "river is not importable. Create .venv and install river==0.27.0."
        )


def blob(cx: float, cy: float, n: int, scale: float = 0.04) -> list[list[float]]:
    points = []
    for i in range(n):
        points.append(
            [
                cx + scale * ((i % 7) - 3),
                cy + scale * (((i * 3) % 5) - 2),
            ]
        )
    return points


def as_dict(x: list[float]) -> dict[int, float]:
    return {i: value for i, value in enumerate(x)}


def run_dbstream(name: str, params: dict, points: list[list[float]]) -> None:
    from river import cluster

    model = cluster.DBSTREAM(**params)
    labels = []
    for point in points:
        row = as_dict(point)
        labels.append(int(model.predict_one(row)))
        model.learn_one(row)
    micros = []
    for mc_id, mc in model.micro_clusters.items():
        micros.append(
            {
                "id": int(mc_id),
                "weight": mc.weight,
                "center": [mc.center[i] for i in range(len(point_dim(points)))],
            }
        )
    write(
        OUT / "dbstream" / f"{name}.json",
        {"params": params, "points": points, "labels": labels, "microclusters": micros},
    )


def point_dim(points: list[list[float]]) -> range:
    return range(len(points[0]))


def run_denstream(params: dict, points: list[list[float]]) -> None:
    from river import cluster

    model = cluster.DenStream(**params)
    labels = []
    for point in points:
        row = as_dict(point)
        labels.append(int(model.predict_one(row)))
        model.learn_one(row)

    def dump(groups) -> list[dict]:
        rows = []
        for mc in groups.values():
            rows.append(
                {
                    "n": mc.N,
                    "weight": mc.calc_weight(model.timestamp),
                    "center": [mc.center[i] for i in point_dim(points)],
                }
            )
        return rows

    write(
        OUT / "denstream" / "blobs.json",
        {
            "params": params,
            "points": points,
            "labels": labels,
            "potential": dump(model.p_micro_clusters),
            "outlier": dump(model.o_micro_clusters),
        },
    )


def run_clustream(params: dict, points: list[list[float]]) -> None:
    from river import cluster

    model = cluster.CluStream(**params)
    labels = []
    for point in points:
        row = as_dict(point)
        labels.append(int(model.predict_one(row)))
        model.learn_one(row)
    micros = []
    for mc in model.micro_clusters.values():
        micros.append([mc.center[i] for i in point_dim(points)])
    payload = {
        "params": dict(params),
        "points": points,
        "labels": labels,
        "microclusters": micros,
    }
    payload["params"]["halflife"] = 0.5
    write(OUT / "clustream" / "blobs.json", payload)


def write(path: Path, payload: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, indent=2) + "\n")
    print(path.relative_to(ROOT))


def main() -> None:
    ensure_river()
    left = blob(0.0, 0.0, 25)
    right = blob(3.0, 0.2, 25)
    bridge = [[1.5, 0.1], [1.45, 0.05], [1.55, 0.0]]
    run_dbstream(
        "two_blobs",
        {
            "clustering_threshold": 0.8,
            "fading_factor": 0.05,
            "cleanup_interval": 20,
            "intersection_factor": 0.3,
            "minimum_weight": 1.0,
        },
        left + right + bridge + blob(0.05, 0.05, 15),
    )
    fade = blob(0.0, 0.0, 8) + blob(4.0, 4.0, 4) + blob(0.02, 0.0, 40)
    run_dbstream(
        "fade_cleanup",
        {
            "clustering_threshold": 0.5,
            "fading_factor": 0.5,
            "cleanup_interval": 4,
            "intersection_factor": 0.3,
            "minimum_weight": 1.0,
        },
        fade,
    )
    dense = blob(0.0, 0.0, 20, 0.05) + blob(3.0, 0.0, 20, 0.05) + blob(0.1, 0.0, 20, 0.05)
    run_denstream(
        {
            "decaying_factor": 0.05,
            "beta": 0.5,
            "mu": 2.5,
            "epsilon": 0.6,
            "n_samples_init": 30,
            "stream_speed": 10,
        },
        dense,
    )
    clusters = blob(0.0, 0.0, 20, 0.08) + blob(4.0, 0.5, 20, 0.08) + blob(1.5, 4.0, 20, 0.08)
    run_clustream(
        {
            "n_macro_clusters": 3,
            "max_micro_clusters": 6,
            "micro_cluster_r_factor": 2,
            "time_window": 30,
            "time_gap": 10,
            "seed": 1,
        },
        clusters,
    )


if __name__ == "__main__":
    main()
