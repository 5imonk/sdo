#!/usr/bin/env python3
"""Run cluster-shape metrics across synthetic 2D datasets."""

from __future__ import annotations

import argparse
from pathlib import Path

import matplotlib.pyplot as plt
import numpy as np
import pandas as pd

from datasets import DATASETS, get_dataset
from metrics import component_metrics
from sdo_batch import ClustConfig, fit_clust

ROOT = Path(__file__).resolve().parent
RESULTS = ROOT / "results"

HEATMAP_COLS = [
    "solidity",
    "circularity",
    "perimeter_convexity",
    "pca_iso",
    "thickness",
    "c_local",
    "c_coverage",
    "c_data_cov",
    "c_mst",
    "c_degree",
    "c_tort",
    "h_shape",
    "h_distribution",
    "h_graph",
    "h",
]

SUMMARY_COLS = [
    "h_shape",
    "h_distribution",
    "h_graph",
    "h",
    "solidity",
    "circularity",
    "thickness",
    "hole_ratio",
    "c_coverage",
    "c_data_cov",
    "c_degree",
    "c_tort",
    "n_components",
]

EMPTY_ROW_DEFAULTS = {
    "n_observers": 0,
    "component_size": 0,
    "n_components": 0,
    "lcc_ratio": 0.0,
    "solidity": 0.0,
    "circularity": 0.0,
    "perimeter_convexity": 0.0,
    "pca_iso": 0.0,
    "hole_ratio": 0.0,
    "n_holes": 0,
    "thickness": 0.0,
    "c_local": 0.0,
    "c_coverage": 0.0,
    "empty_skew": 0.0,
    "voronoi_cv": np.nan,
    "c_mst": 0.0,
    "c_data_cov": 0.0,
    "c_hits": 0.0,
    "c_degree": 0.0,
    "c_tort": 0.0,
    "h_shape": 0.0,
    "h_distribution": 0.0,
    "h_graph": 0.0,
    "h": 0.0,
}


def run_one(
    name: str,
    n: int,
    data_seed: int,
    cfg: ClustConfig,
    evaluate_all_components: bool = False,
) -> list[dict]:
    X = get_dataset(name, n=n, seed=data_seed)
    result = fit_clust(X, cfg)
    n_active = int(result.active.sum())
    rows = []

    components = result.clusters
    if not components:
        rows.append(
            {
                "dataset": name,
                "data_seed": data_seed,
                "clust_seed": cfg.seed,
                "component_rank": -1,
                "chi": result.chi,
                "n_active": n_active,
                **EMPTY_ROW_DEFAULTS,
            }
        )
        return rows

    to_eval = components if (evaluate_all_components or name == "two_blobs") else [components[0]]
    for rank, comp in enumerate(to_eval):
        xy = result.obs_xy[comp]
        adj = result.component_adjacency(comp)
        m = component_metrics(
            xy,
            chi=result.chi,
            n_active_total=n_active,
            n_components=result.n_components,
            component_size=len(comp),
            adjacency=adj,
            nodes=comp,
            X_data=X,
            counts=result.counts[comp],
            seed=cfg.seed + rank,
        )
        rows.append(
            {
                "dataset": name,
                "data_seed": data_seed,
                "clust_seed": cfg.seed,
                "component_rank": rank,
                "chi": result.chi,
                "n_active": n_active,
                **m,
            }
        )
    return rows


def plot_cluster(
    name: str,
    n: int,
    data_seed: int,
    cfg: ClustConfig,
    out_path: Path,
) -> None:
    X = get_dataset(name, n=n, seed=data_seed)
    result = fit_clust(X, cfg)
    fig, ax = plt.subplots(figsize=(5.5, 5.5))
    ax.scatter(X[:, 0], X[:, 1], s=4, c="#c8c8c8", alpha=0.5, label="data")
    idle = result.obs_xy[~result.active]
    if len(idle):
        ax.scatter(idle[:, 0], idle[:, 1], s=28, c="#888888", marker="x", label="idle")
    cmap = plt.get_cmap("tab10")
    for i, comp in enumerate(result.clusters):
        xy = result.obs_xy[comp]
        ax.scatter(
            xy[:, 0],
            xy[:, 1],
            s=36,
            c=[cmap(i % 10)],
            edgecolors="k",
            linewidths=0.4,
            label=f"CC{i} (n={len(comp)})",
        )
    ax.set_title(f"{name}  chi={result.chi}  #CC={result.n_components}")
    ax.set_aspect("equal")
    ax.legend(loc="best", fontsize=8, markerscale=1.2)
    fig.tight_layout()
    fig.savefig(out_path, dpi=140)
    plt.close(fig)


def plot_heatmap(df: pd.DataFrame, out_path: Path) -> None:
    sub = df[df["component_rank"] == 0].copy()
    if sub.empty:
        return
    cols = [c for c in HEATMAP_COLS if c in sub.columns]
    pivot = sub.groupby("dataset")[cols].mean()
    order = [d for d in DATASETS if d in pivot.index]
    pivot = pivot.loc[order]

    fig, ax = plt.subplots(figsize=(14, 4.8))
    im = ax.imshow(pivot.values, aspect="auto", vmin=0, vmax=1, cmap="viridis")
    ax.set_xticks(range(len(cols)))
    ax.set_xticklabels(cols, rotation=45, ha="right")
    ax.set_yticks(range(len(pivot.index)))
    ax.set_yticklabels(list(pivot.index))
    for i in range(pivot.shape[0]):
        for j in range(pivot.shape[1]):
            val = pivot.values[i, j]
            ax.text(
                j,
                i,
                f"{val:.2f}",
                ha="center",
                va="center",
                color="w" if val < 0.55 else "k",
                fontsize=7,
            )
    fig.colorbar(im, ax=ax, fraction=0.03, pad=0.02)
    ax.set_title("Mean cluster-shape metrics (largest CC)")
    fig.tight_layout()
    fig.savefig(out_path, dpi=140)
    plt.close(fig)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--n", type=int, default=1000)
    parser.add_argument("--k", type=int, default=80)
    parser.add_argument("--x", type=int, default=5)
    parser.add_argument("--rho", type=float, default=0.1)
    parser.add_argument("--chi-prop", type=float, default=0.1)
    parser.add_argument("--seeds", type=int, nargs="+", default=[0, 1, 2])
    parser.add_argument("--datasets", nargs="+", default=list(DATASETS.keys()))
    parser.add_argument("--no-plots", action="store_true")
    args = parser.parse_args()

    RESULTS.mkdir(parents=True, exist_ok=True)
    rows: list[dict] = []
    for name in args.datasets:
        for seed in args.seeds:
            cfg = ClustConfig(
                k=args.k,
                x=args.x,
                rho=args.rho,
                chi_prop=args.chi_prop,
                seed=seed,
            )
            rows.extend(run_one(name, args.n, data_seed=seed, cfg=cfg))

    df = pd.DataFrame(rows)
    csv_path = RESULTS / "metrics.csv"
    df.to_csv(csv_path, index=False)
    print(f"Wrote {csv_path}")

    cols = [c for c in SUMMARY_COLS if c in df.columns]
    summary = (
        df[df["component_rank"] == 0]
        .groupby("dataset")[cols]
        .mean()
        .reindex([d for d in args.datasets if d in df["dataset"].unique()])
    )
    print("\nMean scores (largest CC):")
    print(summary.round(3).to_string())
    summary.to_csv(RESULTS / "summary.csv")

    if not args.no_plots:
        for name in args.datasets:
            cfg = ClustConfig(
                k=args.k,
                x=args.x,
                rho=args.rho,
                chi_prop=args.chi_prop,
                seed=args.seeds[0],
            )
            plot_cluster(name, args.n, data_seed=args.seeds[0], cfg=cfg, out_path=RESULTS / f"cluster_{name}.png")
        plot_heatmap(df, RESULTS / "heatmap.png")
        print(f"Plots written under {RESULTS}")


if __name__ == "__main__":
    main()
