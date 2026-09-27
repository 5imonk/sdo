#!/usr/bin/env python3
"""Random-search sweep over SDO and ring geometry parameters."""

from __future__ import annotations

import argparse
from pathlib import Path

import numpy as np
import pandas as pd

from run_experiment import RESULTS, run_one
from sdo_batch import ClustConfig

ROOT = Path(__file__).resolve().parent

# Core morphologies evaluated every trial; ring uses sampled inner_ratio.
CORE_DATASETS = [
    "disk",
    "ellipse",
    "ring",
    "spiral",
    "line",
    "two_blobs",
    "uniform_square",
]


def sample_trial(rng: np.random.Generator, x: int = 5) -> dict:
    """Draw one random parameterization."""
    n = int(rng.integers(400, 2501))
    k_hi = min(200, max(30, n // 2))
    k = int(rng.integers(30, k_hi + 1))
    # Log-uniform-ish for chi_prop and linear for rho.
    chi_prop = float(10 ** rng.uniform(np.log10(0.03), np.log10(0.30)))
    rho = float(rng.uniform(0.0, 0.40))
    ring_inner_ratio = float(rng.uniform(0.20, 0.90))
    return {
        "n": n,
        "k": k,
        "x": x,
        "rho": rho,
        "chi_prop": chi_prop,
        "ring_inner_ratio": ring_inner_ratio,
    }


def run_sweep(
    trials: int = 100,
    n_seeds: int = 3,
    seed: int = 0,
    x: int = 5,
    datasets: list[str] | None = None,
) -> pd.DataFrame:
    datasets = datasets or list(CORE_DATASETS)
    rng = np.random.default_rng(seed)
    rows: list[dict] = []

    for trial_id in range(trials):
        params = sample_trial(rng, x=x)
        print(
            f"[trial {trial_id + 1}/{trials}] "
            f"n={params['n']} k={params['k']} rho={params['rho']:.3f} "
            f"chi_prop={params['chi_prop']:.3f} ring_r={params['ring_inner_ratio']:.3f}"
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
            )
            extra = {
                "trial_id": trial_id,
                "ring_inner_ratio": params["ring_inner_ratio"],
            }
            for name in datasets:
                ds_kwargs = {}
                if name == "ring":
                    ds_kwargs = {"inner_ratio": params["ring_inner_ratio"]}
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
    )
    df.to_csv(args.out, index=False)
    print(f"Wrote {args.out} ({len(df)} rows)")


if __name__ == "__main__":
    main()
