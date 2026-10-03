#!/usr/bin/env python3
"""Random-search sweep over SDO and ring/spiral geometry parameters."""

from __future__ import annotations

import argparse
from pathlib import Path

import numpy as np
import pandas as pd

from run_experiment import RESULTS, run_one
from sdo_batch import ClustConfig

ROOT = Path(__file__).resolve().parent

# Core morphologies evaluated every trial; ring/spiral use sampled geometry.
CORE_DATASETS = [
    "disk",
    "ellipse",
    "ring",
    "spiral",
    "line",
    "uniform_square",
]

PROXIMITY_CHOICES = (0.25, 0.5)


def sample_trial(rng: np.random.Generator, x: int = 5) -> dict:
    """Draw one random parameterization."""
    n = int(rng.integers(400, 2501))
    k_hi = min(200, max(30, n // 2))
    k = int(rng.integers(30, k_hi + 1))
    # Log-uniform-ish for chi_prop and linear for rho.
    chi_prop = float(10 ** rng.uniform(np.log10(0.03), np.log10(0.30)))
    rho = float(rng.uniform(0.0, 0.40))
    ring_inner_ratio = float(rng.uniform(0.20, 0.90))
    spiral_thickness = float(rng.uniform(0.02, 0.10))
    spiral_turns = float(rng.uniform(1.0, 4.0))
    proximity = float(rng.choice(PROXIMITY_CHOICES))
    return {
        "n": n,
        "k": k,
        "x": x,
        "rho": rho,
        "chi_prop": chi_prop,
        "ring_inner_ratio": ring_inner_ratio,
        "spiral_thickness": spiral_thickness,
        "spiral_turns": spiral_turns,
        "proximity": proximity,
    }


def run_sweep(
    trials: int = 100,
    n_seeds: int = 3,
    seed: int = 0,
    x: int = 5,
    datasets: list[str] | None = None,
    observe_decay: float | None = None,
) -> pd.DataFrame:
    datasets = datasets or list(CORE_DATASETS)
    rng = np.random.default_rng(seed)
    rows: list[dict] = []
    use_cleanup = observe_decay is None

    for trial_id in range(trials):
        params = sample_trial(rng, x=x)
        print(
            f"[trial {trial_id + 1}/{trials}] "
            f"n={params['n']} k={params['k']} rho={params['rho']:.3f} "
            f"chi_prop={params['chi_prop']:.3f} ring_r={params['ring_inner_ratio']:.3f} "
            f"spiral_t={params['spiral_thickness']:.3f} spiral_turns={params['spiral_turns']:.2f} "
            f"proximity={params['proximity']}"
            + (f" observe_decay={observe_decay}" if observe_decay is not None else "")
        )
        for s in range(n_seeds):
            data_seed = int(seed * 10_000 + trial_id * 100 + s)
            clust_seed = data_seed + 17
            cfg = ClustConfig(
                k=params["k"],
                x=params["x"],
                rho=params["rho"],
                chi_prop=params["chi_prop"],
                seed=clust_seed,
                cleanup=use_cleanup,
                proximity=params["proximity"],
                observe_decay=observe_decay,
            )
            extra = {
                "trial_id": trial_id,
                "ring_inner_ratio": params["ring_inner_ratio"],
                "spiral_thickness": params["spiral_thickness"],
                "spiral_turns": params["spiral_turns"],
            }
            for name in datasets:
                ds_kwargs = {}
                if name == "ring":
                    ds_kwargs = {"inner_ratio": params["ring_inner_ratio"]}
                elif name == "spiral":
                    ds_kwargs = {
                        "thickness": params["spiral_thickness"],
                        "turns": params["spiral_turns"],
                    }
                rows.extend(
                    run_one(
                        name,
                        params["n"],
                        data_seed=data_seed,
                        cfg=cfg,
                        dataset_kwargs=ds_kwargs,
                        extra=extra,
                    )
                )

    return pd.DataFrame(rows)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trials", type=int, default=100)
    parser.add_argument("--n-seeds", type=int, default=3)
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("--x", type=int, default=5)
    parser.add_argument("--datasets", nargs="+", default=None)
    parser.add_argument(
        "--observe-decay",
        type=float,
        default=None,
        help="Rank-decay p for observe (cleanup off); default keeps cleanup sweep",
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=RESULTS / "sweep_metrics.csv",
    )
    args = parser.parse_args()

    RESULTS.mkdir(parents=True, exist_ok=True)
    df = run_sweep(
        trials=args.trials,
        n_seeds=args.n_seeds,
        seed=args.seed,
        x=args.x,
        datasets=args.datasets,
        observe_decay=args.observe_decay,
    )
    df.to_csv(args.out, index=False)
    print(f"Wrote {args.out} ({len(df)} rows)")


if __name__ == "__main__":
    main()
