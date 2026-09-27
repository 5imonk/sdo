#!/usr/bin/env python3
"""Random-search sweep: observer NN dist/local_cutoff_x for cleanup calibration.

For each observer i and NN ranks r (default 1, 3, 7), records
``dist_r / local_cutoff_x[j]`` for the r-th observer neighbor j (pre-cleanup).
Also probes random non-observer data points with the hypothetic insert rule
(``_candidate_ok``) and records ``min d / local_cutoff_x`` for diagnostics.
"""

from __future__ import annotations

import argparse
from pathlib import Path
from typing import Any, Sequence

import numpy as np
import pandas as pd
from scipy.spatial import cKDTree

from datasets import DATASETS, get_dataset
from run_experiment import RESULTS
from run_sweep import sample_trial
from sdo_batch import ClustConfig, _candidate_ok, fit_clust

ROOT = Path(__file__).resolve().parent

DEFAULT_NN_RANKS = (1, 3, 7)
PROX_025 = 0.25
PROX_050 = 0.50


def _higher_score(count_i: int, idx_i: int, count_j: int, idx_j: int) -> bool:
    """True if j outranks i under (-count, index) ordering."""
    if count_j != count_i:
        return count_j > count_i
    return idx_j < idx_i


def _rows_for_run(
    *,
    name: str,
    n: int,
    data_seed: int,
    cfg: ClustConfig,
    trial_id: int,
    ring_inner_ratio: float,
    nn_ranks: Sequence[int],
    dataset_kwargs: dict | None = None,
) -> tuple[list[dict[str, Any]], list[dict[str, Any]], list[dict[str, Any]]]:
    """Fit one run; return (observer rows, candidate rows, aggregate rows)."""
    X = get_dataset(name, n=n, seed=data_seed, **(dataset_kwargs or {}))
    result = fit_clust(X, cfg)
    chi = int(result.chi)
    obs_xy = result.obs_xy
    k = obs_xy.shape[0]
    local_x = result.local_cutoff_x
    counts = result.counts
    active = result.active
    ranks = sorted({int(r) for r in nn_ranks if int(r) >= 1})
    max_r = max(ranks) if ranks else 1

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
        "n_active": int(active.sum()),
        "ring_inner_ratio": ring_inner_ratio,
    }

    node_rows: list[dict[str, Any]] = []
    agg_rows: list[dict[str, Any]] = []
    cand_rows: list[dict[str, Any]] = []

    if k < 2 or not ranks:
        for r in ranks or [1]:
            agg_rows.append(
                {
                    **base,
                    "nn_rank": r,
                    "mean_dist_over_local": np.nan,
                    "median_dist_over_local": np.nan,
                    "std_dist_over_local": np.nan,
                    "p10_dist_over_local": np.nan,
                    "p25_dist_over_local": np.nan,
                    "p50_dist_over_local": np.nan,
                    "p75_dist_over_local": np.nan,
                    "p90_dist_over_local": np.nan,
                    "frac_lt_025": 0.0,
                    "frac_lt_050": 0.0,
                    "n_obs_rows": 0,
                }
            )
        return node_rows, cand_rows, agg_rows

    tree = cKDTree(obs_xy)
    kn = min(max_r + 1, k)
    dists, idxs = tree.query(obs_xy, k=kn)
    if kn == 1:
        dists = np.asarray(dists).reshape(-1, 1)
        idxs = np.asarray(idxs).reshape(-1, 1)

    ratios_by_rank: dict[int, list[float]] = {r: [] for r in ranks}

    for i in range(k):
        for r in ranks:
            col = r  # col 0 = self; r-th other neighbor at column r
            if col >= kn:
                continue
            d = float(dists[i, col])
            j = int(idxs[i, col])
            if j == i:
                continue
            lj = float(local_x[j])
            if not np.isfinite(lj) or lj <= 0:
                continue
            ratio = d / lj
            ratios_by_rank[r].append(ratio)
            nn_count = int(counts[j])
            higher = bool(_higher_score(int(counts[i]), i, nn_count, j))
            node_rows.append(
                {
                    **base,
                    "obs_id": i,
                    "nn_rank": r,
                    "nn_id": j,
                    "dist": d,
                    "local_x_j": lj,
                    "local_x_i": float(local_x[i]),
                    "dist_over_local": ratio,
                    "active": bool(active[i]),
                    "count": int(counts[i]),
                    "nn_count": nn_count,
                    "nn_higher_score": higher,
                    # Matches reject: higher-scored NN and d < prox · local_x[j]
                    "would_reject_at_025": bool(higher and ratio < PROX_025),
                    "would_reject_at_050": bool(higher and ratio < PROX_050),
                }
            )

    for r in ranks:
        vals = np.asarray(ratios_by_rank[r], dtype=np.float64)
        if vals.size == 0:
            agg_rows.append(
                {
                    **base,
                    "nn_rank": r,
                    "mean_dist_over_local": np.nan,
                    "median_dist_over_local": np.nan,
                    "std_dist_over_local": np.nan,
                    "p10_dist_over_local": np.nan,
                    "p25_dist_over_local": np.nan,
                    "p50_dist_over_local": np.nan,
                    "p75_dist_over_local": np.nan,
                    "p90_dist_over_local": np.nan,
                    "frac_lt_025": 0.0,
                    "frac_lt_050": 0.0,
                    "n_obs_rows": 0,
                }
            )
            continue
        agg_rows.append(
            {
                **base,
                "nn_rank": r,
                "mean_dist_over_local": float(np.mean(vals)),
                "median_dist_over_local": float(np.median(vals)),
                "std_dist_over_local": float(np.std(vals)),
                "p10_dist_over_local": float(np.percentile(vals, 10)),
                "p25_dist_over_local": float(np.percentile(vals, 25)),
                "p50_dist_over_local": float(np.percentile(vals, 50)),
                "p75_dist_over_local": float(np.percentile(vals, 75)),
                "p90_dist_over_local": float(np.percentile(vals, 90)),
                "frac_lt_025": float(np.mean(vals < PROX_025)),
                "frac_lt_050": float(np.mean(vals < PROX_050)),
                "n_obs_rows": int(vals.size),
            }
        )

    # Candidate probe: ~k random non-observer points via hypothetic insert rule.
    rng = np.random.default_rng(cfg.seed + 911)
    occupied = set(int(i) for i in result.obs_idx)
    free = [i for i in range(X.shape[0]) if i not in occupied]
    n_cand = min(k, len(free))
    x_eff = min(max(int(cfg.x), 1), k)
    if n_cand > 0:
        cand_ids = rng.choice(free, size=n_cand, replace=False)
        finite = np.isfinite(local_x) & (local_x > 0)
        surv_xy = obs_xy[finite]
        surv_local_x = local_x[finite]
        surv_counts = counts[finite]
        if len(surv_xy) > 0:
            surv_tree = cKDTree(surv_xy)
            kn_c = min(x_eff, len(surv_xy))
            for cid in cand_ids:
                cand_xy = X[int(cid)]
                d_nn, idx_nn = surv_tree.query(cand_xy, k=kn_c)
                if kn_c == 1:
                    d_nn = np.asarray([d_nn], dtype=np.float64)
                    idx_nn = np.asarray([idx_nn], dtype=np.int64)
                ratios = d_nn / surv_local_x[idx_nn]
                min_ol = float(np.min(ratios))
                ok_025, _, _, _ = _candidate_ok(
                    cand_xy,
                    surv_tree,
                    surv_xy,
                    surv_local_x,
                    surv_counts,
                    PROX_025,
                    x_eff,
                )
                ok_050, _, _, _ = _candidate_ok(
                    cand_xy,
                    surv_tree,
                    surv_xy,
                    surv_local_x,
                    surv_counts,
                    PROX_050,
                    x_eff,
                )
                cand_rows.append(
                    {
                        **base,
                        "cand_id": int(cid),
                        "min_over_local": min_ol,
                        "candidate_ok_025": bool(ok_025),
                        "candidate_ok_050": bool(ok_050),
                    }
                )

    return node_rows, cand_rows, agg_rows


def run_cleanup_sweep(
    trials: int = 100,
    n_seeds: int = 3,
    seed: int = 0,
    x: int = 5,
    datasets: list[str] | None = None,
    nn_ranks: Sequence[int] = DEFAULT_NN_RANKS,
) -> tuple[pd.DataFrame, pd.DataFrame, pd.DataFrame]:
    datasets = datasets or list(DATASETS.keys())
    rng = np.random.default_rng(seed)
    node_rows: list[dict] = []
    cand_rows: list[dict] = []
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
                cleanup=False,
            )
            for name in datasets:
                ds_kwargs: dict = {}
                if name == "ring":
                    ds_kwargs = {"inner_ratio": params["ring_inner_ratio"]}
                nodes, cands, aggs = _rows_for_run(
                    name=name,
                    n=params["n"],
                    data_seed=data_seed,
                    cfg=cfg,
                    trial_id=trial_id,
                    ring_inner_ratio=params["ring_inner_ratio"],
                    nn_ranks=nn_ranks,
                    dataset_kwargs=ds_kwargs,
                )
                node_rows.extend(nodes)
                cand_rows.extend(cands)
                agg_rows.extend(aggs)

    return pd.DataFrame(node_rows), pd.DataFrame(cand_rows), pd.DataFrame(agg_rows)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trials", type=int, default=100)
    parser.add_argument("--n-seeds", type=int, default=3)
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("--x", type=int, default=5)
    parser.add_argument("--datasets", nargs="+", default=None)
    parser.add_argument(
        "--nn-ranks",
        type=int,
        nargs="+",
        default=list(DEFAULT_NN_RANKS),
        help="Observer-NN ranks for dist/local_cutoff_x[j] (default: 1 3 7)",
    )
    parser.add_argument(
        "--out-nodes",
        type=Path,
        default=RESULTS / "cleanup_sweep_nodes.csv",
    )
    parser.add_argument(
        "--out-candidates",
        type=Path,
        default=RESULTS / "cleanup_sweep_candidates.csv",
    )
    parser.add_argument(
        "--out-summary",
        type=Path,
        default=RESULTS / "cleanup_sweep_summary.csv",
    )
    args = parser.parse_args()

    RESULTS.mkdir(parents=True, exist_ok=True)
    nodes, cands, summary = run_cleanup_sweep(
        trials=args.trials,
        n_seeds=args.n_seeds,
        seed=args.seed,
        x=args.x,
        datasets=args.datasets,
        nn_ranks=args.nn_ranks,
    )
    nodes.to_csv(args.out_nodes, index=False)
    cands.to_csv(args.out_candidates, index=False)
    summary.to_csv(args.out_summary, index=False)
    print(f"Wrote {args.out_nodes} ({len(nodes)} node rows)")
    print(f"Wrote {args.out_candidates} ({len(cands)} candidate rows)")
    print(f"Wrote {args.out_summary} ({len(summary)} run×rank rows)")


if __name__ == "__main__":
    main()
