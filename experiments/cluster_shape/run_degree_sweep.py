#!/usr/bin/env python3
"""Random-search sweep: active-observer node degree relative to chi."""

from __future__ import annotations

import argparse
from pathlib import Path
from typing import Any

import numpy as np
import pandas as pd

from datasets import DATASETS, get_dataset
from run_experiment import RESULTS
from run_sweep import sample_trial
from sdo_batch import ClustConfig, fit_clust

ROOT = Path(__file__).resolve().parent


def _degree_rows_for_run(
    *,
    name: str,
    n: int,
    data_seed: int,
    cfg: ClustConfig,
    trial_id: int,
    ring_inner_ratio: float,
    dataset_kwargs: dict | None = None,
) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    """Fit one run; return (per-node rows, aggregate row)."""
    X = get_dataset(name, n=n, seed=data_seed, **(dataset_kwargs or {}))
    result = fit_clust(X, cfg)
    chi = int(result.chi)
    active_idx = np.flatnonzero(result.active)
    n_active = int(active_idx.size)

    base = {
        "dataset": name,
        "trial_id": trial_id,
        "data_seed": data_seed,
        "clust_seed": cfg.seed,
        "n": n,
        "k": cfg.k,
        "x": cfg.x,
        "rho": cfg.rho,
        "chi_prop": cfg.chi_prop,
        "chi": chi,
        "n_active": n_active,
        "ring_inner_ratio": ring_inner_ratio,
    }

    if n_active == 0 or chi < 1:
        agg = {
            **base,
            "mean_degree": 0.0,
            "median_degree": 0.0,
            "std_degree": 0.0,
            "p25_degree": 0.0,
            "p75_degree": 0.0,
            "mean_deg_over_chi": 0.0,
            "median_deg_over_chi": 0.0,
            "std_deg_over_chi": 0.0,
            "p25_deg_over_chi": 0.0,
            "p75_deg_over_chi": 0.0,
            "frac_isolated": 0.0,
            "frac_lt_chi": 0.0,
        }
        return [], agg

    degrees = np.array(
        [len(result.adjacency.get(int(i), [])) for i in active_idx],
        dtype=np.float64,
    )
    deg_over_chi = degrees / float(chi)

    node_rows: list[dict[str, Any]] = []
    for oi, deg, doc in zip(active_idx, degrees, deg_over_chi):
        node_rows.append(
            {
                **base,
                "obs_id": int(oi),
                "degree": int(deg),
                "deg_over_chi": float(doc),
            }
        )

    agg = {
        **base,
        "mean_degree": float(np.mean(degrees)),
        "median_degree": float(np.median(degrees)),
        "std_degree": float(np.std(degrees)),
        "p25_degree": float(np.percentile(degrees, 25)),
        "p75_degree": float(np.percentile(degrees, 75)),
        "mean_deg_over_chi": float(np.mean(deg_over_chi)),
        "median_deg_over_chi": float(np.median(deg_over_chi)),
        "std_deg_over_chi": float(np.std(deg_over_chi)),
        "p25_deg_over_chi": float(np.percentile(deg_over_chi, 25)),
        "p75_deg_over_chi": float(np.percentile(deg_over_chi, 75)),
        "frac_isolated": float(np.mean(degrees == 0)),
        "frac_lt_chi": float(np.mean(degrees < chi)),
    }
    return node_rows, agg


def run_degree_sweep(
    trials: int = 100,
    n_seeds: int = 3,
    seed: int = 0,
    x: int = 5,
    datasets: list[str] | None = None,
) -> tuple[pd.DataFrame, pd.DataFrame]:
    datasets = datasets or list(DATASETS.keys())
    rng = np.random.default_rng(seed)
    node_rows: list[dict] = []
    agg_rows: list[dict] = []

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
            for name in datasets:
                ds_kwargs: dict = {}
                if name == "ring":
                    ds_kwargs = {"inner_ratio": params["ring_inner_ratio"]}
                nodes, agg = _degree_rows_for_run(
                    name=name,
                    n=params["n"],
                    data_seed=data_seed,
                    cfg=cfg,
                    trial_id=trial_id,
                    ring_inner_ratio=params["ring_inner_ratio"],
                    dataset_kwargs=ds_kwargs,
                )
                node_rows.extend(nodes)
                agg_rows.append(agg)

    return pd.DataFrame(node_rows), pd.DataFrame(agg_rows)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trials", type=int, default=100)
    parser.add_argument("--n-seeds", type=int, default=3)
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("--x", type=int, default=5)
    parser.add_argument("--datasets", nargs="+", default=None)
    parser.add_argument(
        "--out-nodes",
        type=Path,
        default=RESULTS / "degree_sweep_nodes.csv",
    )
    parser.add_argument(
        "--out-summary",
        type=Path,
        default=RESULTS / "degree_sweep_summary.csv",
    )
    args = parser.parse_args()

    RESULTS.mkdir(parents=True, exist_ok=True)
    nodes, summary = run_degree_sweep(
        trials=args.trials,
        n_seeds=args.n_seeds,
        seed=args.seed,
        x=args.x,
        datasets=args.datasets,
    )
    nodes.to_csv(args.out_nodes, index=False)
    summary.to_csv(args.out_summary, index=False)
    print(f"Wrote {args.out_nodes} ({len(nodes)} node rows)")
    print(f"Wrote {args.out_summary} ({len(summary)} run rows)")


if __name__ == "__main__":
    main()
