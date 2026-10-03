#!/usr/bin/env python3
"""Run cluster-shape metrics across synthetic 2D datasets."""

from __future__ import annotations

import argparse
from pathlib import Path

import matplotlib.pyplot as plt
import numpy as np
import pandas as pd
from matplotlib.patches import Circle

from datasets import DATASETS, get_dataset
from metrics import component_metrics
from sdo_batch import ClustConfig, ClustResult, fit_clust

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
    dataset_kwargs: dict | None = None,
    extra: dict | None = None,
) -> list[dict]:
    """Evaluate metrics once over all active observers (not per CC).

    ``evaluate_all_components`` is kept for CLI compatibility and ignored.
    """
    del evaluate_all_components  # metrics always use the full active set
    X = get_dataset(name, n=n, seed=data_seed, **(dataset_kwargs or {}))
    result = fit_clust(X, cfg)
    n_active = int(result.active.sum())
    meta = {
        "dataset": name,
        "n": n,
        "k": cfg.k,
        "x": cfg.x,
        "rho": cfg.rho,
        "chi_prop": cfg.chi_prop,
        "cleanup": cfg.cleanup,
        "proximity": cfg.proximity,
        "observe_decay": cfg.observe_decay,
        "data_seed": data_seed,
        "clust_seed": cfg.seed,
        **(extra or {}),
    }

    active_idx = np.flatnonzero(result.active).tolist()
    if not active_idx:
        return [
            {
                **meta,
                "component_rank": -1,
                "chi": result.chi,
                "n_active": n_active,
                **EMPTY_ROW_DEFAULTS,
            }
        ]

    xy = result.obs_xy[active_idx]
    adj = result.component_adjacency(active_idx)
    m = component_metrics(
        xy,
        chi=result.chi,
        n_active_total=n_active,
        n_components=result.n_components,
        component_size=n_active,
        adjacency=adj,
        nodes=active_idx,
        X_data=X,
        counts=result.counts[active_idx],
        seed=cfg.seed,
    )
    return [
        {
            **meta,
            "component_rank": 0,
            "chi": result.chi,
            "n_active": n_active,
            **m,
        }
    ]


def _draw_cluster_ax(
    ax,
    X: np.ndarray,
    result: ClustResult,
    *,
    legend: bool = False,
    highlight_mask: np.ndarray | None = None,
    highlight_label: str | None = None,
    highlight_color: str = "red",
) -> None:
    """Scatter data/idle/CCs and draw half local-cutoff (chi) circles on one axes."""
    ax.scatter(X[:, 0], X[:, 1], s=4, c="#c8c8c8", alpha=0.5, label="data")
    idle = result.obs_xy[~result.active]
    if len(idle):
        ax.scatter(idle[:, 0], idle[:, 1], s=28, c="#888888", marker="x", label="idle")
    cmap = plt.get_cmap("tab10")
    for i, comp in enumerate(result.clusters):
        color = cmap(i % 10)
        xy = result.obs_xy[comp]
        for oi in comp:
            r = result.local_cutoff[oi]
            if not np.isfinite(r) or r <= 0:
                continue
            ax.add_patch(
                Circle(
                    result.obs_xy[oi],
                    r,
                    facecolor=color,
                    edgecolor=color,
                    alpha=0.12,
                    linewidth=0.4,
                    zorder=1,
                )
            )
        members = set(comp)
        for oi in comp:
            for oj in result.adjacency.get(oi, []):
                if oj not in members or oj <= oi:
                    continue
                p = result.obs_xy[[oi, oj]]
                ax.plot(
                    p[:, 0],
                    p[:, 1],
                    color=color,
                    alpha=0.35,
                    linewidth=0.8,
                    zorder=1.5,
                    solid_capstyle="round",
                )
        ax.scatter(
            xy[:, 0],
            xy[:, 1],
            s=36,
            c=[color],
            edgecolors="k",
            linewidths=0.4,
            zorder=2,
            label=f"CC{i} (n={len(comp)})",
        )
    if highlight_mask is not None and np.any(highlight_mask):
        hl_xy = result.obs_xy[highlight_mask]
        ax.scatter(
            hl_xy[:, 0],
            hl_xy[:, 1],
            s=90,
            facecolors="none",
            edgecolors=highlight_color,
            linewidths=1.6,
            marker="o",
            zorder=3,
            label=highlight_label or "highlight",
        )
    ax.set_aspect("equal")
    if legend:
        ax.legend(loc="best", fontsize=7, markerscale=1.1)


PLOT_KS = (35, 100, 200)
PLOT_CHI_PROPS = (0.05, 0.15, 0.25)


def _setup_grid() -> list[tuple[int, float]]:
    """(k, chi_prop) for 3×3: rows = k, cols = chi_prop."""
    return [(k, chi_prop) for k in PLOT_KS for chi_prop in PLOT_CHI_PROPS]


def _sync_axes_limits(*axes) -> None:
    """Share xlim/ylim across one or more matplotlib axes."""
    if not axes:
        return
    x0 = min(ax.get_xlim()[0] for ax in axes)
    x1 = max(ax.get_xlim()[1] for ax in axes)
    y0 = min(ax.get_ylim()[0] for ax in axes)
    y1 = max(ax.get_ylim()[1] for ax in axes)
    for ax in axes:
        ax.set_xlim(x0, x1)
        ax.set_ylim(y0, y1)


COMPARE_MODE_SPECS = (
    ("baseline", False, None),
    ("decay", False, "decay"),
    ("cleanup", True, None),
    ("both", True, "decay"),
)


def _mode_configs(
    *,
    k: int,
    chi_prop: float,
    cfg: ClustConfig,
    decay: float,
) -> list[tuple[str, ClustConfig]]:
    """Named configs for baseline / decay / cleanup / both."""
    out: list[tuple[str, ClustConfig]] = []
    for name, cleanup, decay_flag in COMPARE_MODE_SPECS:
        out.append(
            (
                name,
                ClustConfig(
                    k=k,
                    x=cfg.x,
                    rho=cfg.rho,
                    chi_prop=chi_prop,
                    seed=cfg.seed,
                    cleanup=cleanup,
                    proximity=cfg.proximity,
                    cleanup_max_tries=cfg.cleanup_max_tries,
                    weight_at_proximity=cfg.weight_at_proximity,
                    weight_scale=cfg.weight_scale,
                    observe_decay=decay if decay_flag == "decay" else None,
                ),
            )
        )
    return out


def plot_cluster(
    name: str,
    n: int,
    data_seed: int,
    cfg: ClustConfig,
    out_path: Path,
    dataset_kwargs: dict | None = None,
    title: str | None = None,
    compare_modes: bool = False,
) -> None:
    X = get_dataset(name, n=n, seed=data_seed, **(dataset_kwargs or {}))
    setups = _setup_grid()
    nrows = len(PLOT_KS)

    if compare_modes:
        # 3×4: rows = k, cols = baseline | decay | cleanup | both (cfg.chi_prop).
        decay = float(cfg.observe_decay if cfg.observe_decay is not None else 0.5)
        ncols = 4
        fig, axes = plt.subplots(nrows, ncols, figsize=(3.4 * ncols, 4.2 * nrows))
        for row, k in enumerate(PLOT_KS):
            row_axes = []
            for col, (mode_name, panel_cfg) in enumerate(
                _mode_configs(k=k, chi_prop=cfg.chi_prop, cfg=cfg, decay=decay)
            ):
                result = fit_clust(X, panel_cfg)
                ax = axes[row, col]
                legend = row == 0 and col == 0
                highlight = result.resampled_mask if panel_cfg.cleanup else None
                _draw_cluster_ax(
                    ax,
                    X,
                    result,
                    legend=legend,
                    highlight_mask=highlight,
                    highlight_label="new",
                    highlight_color="#ff7f0e",
                )
                ax.set_title(
                    f"{mode_name}  k={k}  χ_prop={cfg.chi_prop:.2f}  "
                    f"χ={result.chi}  (#CC={result.n_components})",
                    fontsize=8,
                )
                row_axes.append(ax)
            _sync_axes_limits(*row_axes)
        fig.suptitle(
            title
            or (
                f"{name} (baseline | decay p={decay:g} | cleanup "
                f"prox={cfg.proximity:g} | both)"
            ),
            fontsize=13,
        )
    elif cfg.cleanup and cfg.observe_decay is None:
        # 3×6: for each chi_prop, columns before|after side by side.
        ncols = len(PLOT_CHI_PROPS) * 2
        fig, axes = plt.subplots(nrows, ncols, figsize=(3.4 * ncols, 4.2 * nrows))
        for row, k in enumerate(PLOT_KS):
            for col_chi, chi_prop in enumerate(PLOT_CHI_PROPS):
                panel_cfg = ClustConfig(
                    k=k,
                    x=cfg.x,
                    rho=cfg.rho,
                    chi_prop=chi_prop,
                    seed=cfg.seed,
                    cleanup=True,
                    proximity=cfg.proximity,
                    cleanup_max_tries=cfg.cleanup_max_tries,
                    weight_at_proximity=cfg.weight_at_proximity,
                    weight_scale=cfg.weight_scale,
                )
                result = fit_clust(X, panel_cfg)
                before = result.before if result.before is not None else result
                ax_before = axes[row, col_chi * 2]
                ax_after = axes[row, col_chi * 2 + 1]
                legend = row == 0 and col_chi == 0
                _draw_cluster_ax(
                    ax_before,
                    X,
                    before,
                    legend=legend,
                    highlight_mask=before.rejected_mask,
                    highlight_label="rejected",
                    highlight_color="red",
                )
                ax_before.set_title(
                    f"before  k={k}  χ_prop={chi_prop:.2f}  "
                    f"χ={before.chi}  (#CC={before.n_components})",
                    fontsize=8,
                )
                _draw_cluster_ax(
                    ax_after,
                    X,
                    result,
                    legend=legend,
                    highlight_mask=result.resampled_mask,
                    highlight_label="new",
                    highlight_color="#ff7f0e",
                )
                ax_after.set_title(
                    f"after  k={k}  χ_prop={chi_prop:.2f}  "
                    f"χ={result.chi}  (#CC={result.n_components})",
                    fontsize=8,
                )
                _sync_axes_limits(ax_before, ax_after)
        fig.suptitle(
            title or f"{name} (cleanup, proximity={cfg.proximity})",
            fontsize=13,
        )
    elif cfg.observe_decay is not None and not cfg.cleanup:
        # 3×6: for each chi_prop, columns uniform (+1) | decay (p^r).
        decay = float(cfg.observe_decay)
        ncols = len(PLOT_CHI_PROPS) * 2
        fig, axes = plt.subplots(nrows, ncols, figsize=(3.4 * ncols, 4.2 * nrows))
        for row, k in enumerate(PLOT_KS):
            for col_chi, chi_prop in enumerate(PLOT_CHI_PROPS):
                base_kw = dict(
                    k=k,
                    x=cfg.x,
                    rho=cfg.rho,
                    chi_prop=chi_prop,
                    seed=cfg.seed,
                    cleanup=False,
                )
                result_uniform = fit_clust(X, ClustConfig(**base_kw, observe_decay=None))
                result_decay = fit_clust(X, ClustConfig(**base_kw, observe_decay=decay))
                ax_u = axes[row, col_chi * 2]
                ax_d = axes[row, col_chi * 2 + 1]
                legend = row == 0 and col_chi == 0
                _draw_cluster_ax(ax_u, X, result_uniform, legend=legend)
                ax_u.set_title(
                    f"uniform  k={k}  χ_prop={chi_prop:.2f}  "
                    f"χ={result_uniform.chi}  (#CC={result_uniform.n_components})",
                    fontsize=8,
                )
                _draw_cluster_ax(ax_d, X, result_decay, legend=legend)
                ax_d.set_title(
                    f"decay p={decay:g}  k={k}  χ_prop={chi_prop:.2f}  "
                    f"χ={result_decay.chi}  (#CC={result_decay.n_components})",
                    fontsize=8,
                )
                _sync_axes_limits(ax_u, ax_d)
        fig.suptitle(
            title or f"{name} (observe: uniform vs decay p={decay:g})",
            fontsize=13,
        )
    else:
        ncols = len(PLOT_CHI_PROPS)
        fig, axes = plt.subplots(nrows, ncols, figsize=(4.2 * ncols, 4.2 * nrows))
        for ax, (k, chi_prop) in zip(axes.ravel(), setups):
            panel_cfg = ClustConfig(
                k=k,
                x=cfg.x,
                rho=cfg.rho,
                chi_prop=chi_prop,
                seed=cfg.seed,
                cleanup=cfg.cleanup,
                proximity=cfg.proximity,
                cleanup_max_tries=cfg.cleanup_max_tries,
                weight_at_proximity=cfg.weight_at_proximity,
                weight_scale=cfg.weight_scale,
                observe_decay=cfg.observe_decay,
            )
            result = fit_clust(X, panel_cfg)
            highlight = result.resampled_mask if cfg.cleanup else None
            _draw_cluster_ax(
                ax,
                X,
                result,
                legend=ax is axes[0, 0],
                highlight_mask=highlight,
                highlight_label="new",
                highlight_color="#ff7f0e",
            )
            ax.set_title(
                f"k={k}  χ_prop={chi_prop:.2f}  χ={result.chi}  "
                f"(#CC={result.n_components})",
                fontsize=9,
            )
        fig.suptitle(title or name, fontsize=13)

    fig.tight_layout()
    fig.savefig(out_path, dpi=140)
    plt.close(fig)


def plot_heatmap(df: pd.DataFrame, out_path: Path) -> None:
    sub = df[df["component_rank"] == 0].copy()
    if "mode" in sub.columns and sub["mode"].notna().any():
        # Prefer combined mode when compare-modes wrote multiple rows.
        both = sub[sub["mode"] == "both"]
        if not both.empty:
            sub = both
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
    ax.set_title("Mean cluster-shape metrics (all active observers)")
    fig.tight_layout()
    fig.savefig(out_path, dpi=140)
    plt.close(fig)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--n", type=int, default=2500)
    parser.add_argument("--k", type=int, default=80)
    parser.add_argument("--x", type=int, default=5)
    parser.add_argument("--rho", type=float, default=0.2)
    parser.add_argument("--chi-prop", type=float, default=0.1)
    parser.add_argument("--seeds", type=int, nargs="+", default=[0, 1, 2])
    parser.add_argument("--datasets", nargs="+", default=list(DATASETS.keys()))
    parser.add_argument(
        "--cleanup",
        action="store_true",
        help="Reject close observers, resample, recompute scores; before|after plots",
    )
    parser.add_argument(
        "--proximity",
        type=float,
        default=0.5,
        help="Reject if within proximity·local_cutoff of a higher-score observer",
    )
    parser.add_argument(
        "--weight-at-proximity",
        type=float,
        default=0.5,
        help="Cleanup resample tanh weight when min(d/local_x)==proximity",
    )
    parser.add_argument(
        "--weight-scale",
        type=float,
        default=None,
        help="tanh scale tau for resample weights (default: proximity)",
    )
    parser.add_argument(
        "--observe-decay",
        type=float,
        default=None,
        help="Rank-r among x-NN gets weight p^r (e.g. 0.5); plots uniform|decay",
    )
    parser.add_argument(
        "--compare-modes",
        action="store_true",
        help="Plot/metric all 4 setups: baseline|decay|cleanup|both (3×4)",
    )
    parser.add_argument("--no-plots", action="store_true")
    args = parser.parse_args()

    observe_decay = args.observe_decay
    if args.compare_modes and observe_decay is None:
        observe_decay = 0.5

    RESULTS.mkdir(parents=True, exist_ok=True)
    rows: list[dict] = []
    for name in args.datasets:
        for seed in args.seeds:
            if args.compare_modes:
                decay = float(observe_decay)
                base_cfg = ClustConfig(
                    k=args.k,
                    x=args.x,
                    rho=args.rho,
                    chi_prop=args.chi_prop,
                    seed=seed,
                    proximity=args.proximity,
                    weight_at_proximity=args.weight_at_proximity,
                    weight_scale=args.weight_scale,
                    observe_decay=decay,
                )
                for mode_name, mode_cfg in _mode_configs(
                    k=args.k,
                    chi_prop=args.chi_prop,
                    cfg=base_cfg,
                    decay=decay,
                ):
                    rows.extend(
                        run_one(
                            name,
                            args.n,
                            data_seed=seed,
                            cfg=mode_cfg,
                            extra={"mode": mode_name},
                        )
                    )
            else:
                cfg = ClustConfig(
                    k=args.k,
                    x=args.x,
                    rho=args.rho,
                    chi_prop=args.chi_prop,
                    seed=seed,
                    cleanup=args.cleanup,
                    proximity=args.proximity,
                    weight_at_proximity=args.weight_at_proximity,
                    weight_scale=args.weight_scale,
                    observe_decay=observe_decay,
                )
                rows.extend(run_one(name, args.n, data_seed=seed, cfg=cfg))

    df = pd.DataFrame(rows)
    csv_path = RESULTS / "metrics.csv"
    df.to_csv(csv_path, index=False)
    print(f"Wrote {csv_path}")

    summary_df = df[df["component_rank"] == 0]
    if args.compare_modes and "mode" in summary_df.columns:
        summary_df = summary_df[summary_df["mode"] == "both"]
    cols = [c for c in SUMMARY_COLS if c in summary_df.columns]
    summary = (
        summary_df.groupby("dataset")[cols]
        .mean()
        .reindex([d for d in args.datasets if d in summary_df["dataset"].unique()])
    )
    print("\nMean scores (all active observers):")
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
                cleanup=args.cleanup if not args.compare_modes else False,
                proximity=args.proximity,
                weight_at_proximity=args.weight_at_proximity,
                weight_scale=args.weight_scale,
                observe_decay=observe_decay,
            )
            plot_cluster(
                name,
                args.n,
                data_seed=args.seeds[0],
                cfg=cfg,
                out_path=RESULTS / f"cluster_{name}.png",
                compare_modes=args.compare_modes,
            )
        plot_heatmap(df, RESULTS / "heatmap.png")
        print(f"Plots written under {RESULTS}")


if __name__ == "__main__":
    main()
