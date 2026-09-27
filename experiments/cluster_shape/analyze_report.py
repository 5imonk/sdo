#!/usr/bin/env python3
"""Illustrate morphologies, analyze sweep discrimination, write REPORT.md."""

from __future__ import annotations

import argparse
from pathlib import Path

import matplotlib.pyplot as plt
import numpy as np
import pandas as pd
from matplotlib.patches import Polygon as MplPolygon
from shapely.geometry import MultiPolygon, Polygon

from datasets import RING_PRESETS, get_dataset
from metrics import reconstruct_shape
from run_experiment import RESULTS, plot_cluster
from sdo_batch import ClustConfig, fit_clust

REPORT_DIR = RESULTS / "report"

# Metrics to rank (higher = better for well-formed, except hole_ratio / empty_skew / n_components).
METRIC_COLS = [
    "solidity",
    "circularity",
    "perimeter_convexity",
    "pca_iso",
    "thickness",
    "hole_ratio",
    "c_local",
    "c_coverage",
    "empty_skew",
    "c_mst",
    "c_data_cov",
    "c_degree",
    "c_tort",
    "lcc_ratio",
    "n_components",
    "h_shape",
    "h_distribution",
    "h_graph",
    "h",
]

# For these, lower is better for "well-formed" → flip gap sign.
LOWER_IS_BETTER = {"hole_ratio", "empty_skew", "n_components", "voronoi_cv"}

POS = "disk"
NEG_POOL = ["ring", "line", "spiral", "ellipse"]
NEG_SINGLE = ["ring", "line", "spiral", "ellipse"]


def ensure_dirs() -> None:
    RESULTS.mkdir(parents=True, exist_ok=True)
    REPORT_DIR.mkdir(parents=True, exist_ok=True)


def default_cfg() -> ClustConfig:
    return ClustConfig(
        k=80, x=5, rho=0.1, chi_prop=0.1, seed=0, cleanup=True, proximity=0.25
    )


def illustrate_gallery(n: int = 1000, seed: int = 0) -> Path:
    """Scatter gallery: disk, rings, spiral presets, line, ellipse."""
    cfg = default_cfg()
    panels = [
        ("disk", {}, "disk"),
        ("ring", {"inner_ratio": RING_PRESETS["ring_thick"]}, "ring_thick (r=0.25)"),
        ("ring", {"inner_ratio": RING_PRESETS["ring_mid"]}, "ring_mid (r=0.55)"),
        ("ring", {"inner_ratio": RING_PRESETS["ring_thin"]}, "ring_thin (r=0.85)"),
        ("line", {}, "line (L≈8)"),
        ("spiral_thin", {}, "spiral_thin"),
        ("spiral_mid", {}, "spiral_mid"),
        ("spiral_thick", {}, "spiral_thick"),
        ("spiral_tight", {}, "spiral_tight"),
        ("spiral_loose", {}, "spiral_loose"),
        ("ellipse", {}, "ellipse"),
        ("uniform_square", {}, "uniform_square"),
    ]
    fig, axes = plt.subplots(3, 4, figsize=(14, 10.5))
    cmap = plt.get_cmap("tab10")
    for ax, (name, kwargs, title) in zip(axes.ravel(), panels):
        X = get_dataset(name, n=n, seed=seed, **kwargs)
        result = fit_clust(X, cfg)
        ax.scatter(X[:, 0], X[:, 1], s=3, c="#c8c8c8", alpha=0.45)
        for i, comp in enumerate(result.clusters):
            xy = result.obs_xy[comp]
            ax.scatter(
                xy[:, 0],
                xy[:, 1],
                s=22,
                c=[cmap(i % 10)],
                edgecolors="k",
                linewidths=0.3,
            )
        ax.set_title(f"{title}\n#CC={result.n_components}", fontsize=9)
        ax.set_aspect("equal")
        ax.set_xticks([])
        ax.set_yticks([])
    fig.suptitle("Morphologie-Galerie (Default-SDO, cleanup on)", fontsize=12)
    fig.tight_layout()
    out = REPORT_DIR / "gallery.png"
    fig.savefig(out, dpi=150)
    plt.close(fig)
    return out


def _plot_shape(ax, shape, color: str = "#1f77b4", alpha: float = 0.35) -> None:
    if shape is None or shape.is_empty:
        return
    geoms = []
    if isinstance(shape, Polygon):
        geoms = [shape]
    elif isinstance(shape, MultiPolygon):
        geoms = list(shape.geoms)
    else:
        return
    for g in geoms:
        xs, ys = g.exterior.xy
        ax.add_patch(
            MplPolygon(
                np.column_stack([xs, ys]),
                closed=True,
                facecolor=color,
                edgecolor="k",
                alpha=alpha,
                linewidth=0.8,
            )
        )
        for ring in g.interiors:
            rxs, rys = ring.xy
            ax.add_patch(
                MplPolygon(
                    np.column_stack([rxs, rys]),
                    closed=True,
                    facecolor="white",
                    edgecolor="k",
                    alpha=0.9,
                    linewidth=0.6,
                )
            )


def illustrate_alpha_shapes(n: int = 1000, seed: int = 0) -> Path:
    """Alpha-shape overlays for disk / rings / line / spiral presets."""
    cfg = default_cfg()
    panels = [
        ("disk", {}, "disk"),
        ("ring", {"inner_ratio": 0.55}, "ring mid"),
        ("ring", {"inner_ratio": 0.85}, "ring thin"),
        ("line", {}, "line"),
        ("spiral_mid", {}, "spiral mid"),
        ("spiral_tight", {}, "spiral tight"),
        ("spiral_loose", {}, "spiral loose"),
        ("ellipse", {}, "ellipse"),
    ]
    fig, axes = plt.subplots(2, 4, figsize=(14, 7))
    for ax, (name, kwargs, title) in zip(axes.ravel(), panels):
        X = get_dataset(name, n=n, seed=seed, **kwargs)
        result = fit_clust(X, cfg)
        ax.scatter(X[:, 0], X[:, 1], s=3, c="#bbbbbb", alpha=0.4)
        active_idx = np.flatnonzero(result.active)
        if len(active_idx):
            xy = result.obs_xy[active_idx]
            shape = reconstruct_shape(xy, chi=result.chi, alpha_scale=0.75)
            _plot_shape(ax, shape)
            ax.scatter(xy[:, 0], xy[:, 1], s=18, c="#d62728", edgecolors="k", linewidths=0.3)
        ax.set_title(title, fontsize=10)
        ax.set_aspect("equal")
        ax.set_xticks([])
        ax.set_yticks([])
    fig.suptitle("Alpha-Shape aller aktiven Observer", fontsize=12)
    fig.tight_layout()
    out = REPORT_DIR / "alpha_shapes.png"
    fig.savefig(out, dpi=150)
    plt.close(fig)
    return out


def _trial_means(df: pd.DataFrame) -> pd.DataFrame:
    """Mean metrics per (trial_id, dataset) over seeds (all active observers)."""
    sub = df[df["component_rank"] == 0].copy()
    metrics = [c for c in METRIC_COLS if c in sub.columns]
    group_cols = ["trial_id", "dataset"]
    keep = group_cols + [
        "n",
        "k",
        "rho",
        "chi_prop",
        "ring_inner_ratio",
        "spiral_thickness",
        "spiral_turns",
        "proximity",
        "cleanup",
    ]
    keep = [c for c in keep if c in sub.columns]
    agg = sub.groupby(group_cols, as_index=False)[metrics].mean()
    meta = sub.groupby(group_cols, as_index=False)[
        [c for c in keep if c not in group_cols]
    ].first()
    return agg.merge(meta, on=group_cols)


def _signed_gap(pos: float, neg: float, metric: str) -> float:
    raw = pos - neg
    if metric in LOWER_IS_BETTER:
        return -raw
    return raw


def discrimination_table(trial_df: pd.DataFrame) -> pd.DataFrame:
    """Per-metric gaps, Cohen's d, win-rate vs each neg class and pooled."""
    metrics = [c for c in METRIC_COLS if c in trial_df.columns]
    rows = []
    trials = sorted(trial_df["trial_id"].unique())

    for metric in metrics:
        for neg_name in NEG_SINGLE + ["pooled"]:
            gaps = []
            wins = 0
            n_ok = 0
            for tid in trials:
                t = trial_df[trial_df["trial_id"] == tid]
                pos_rows = t[t["dataset"] == POS]
                if pos_rows.empty:
                    continue
                pos_val = float(pos_rows[metric].iloc[0])
                if neg_name == "pooled":
                    neg_rows = t[t["dataset"].isin(NEG_POOL)]
                    if neg_rows.empty:
                        continue
                    neg_val = float(neg_rows[metric].mean())
                else:
                    neg_rows = t[t["dataset"] == neg_name]
                    if neg_rows.empty:
                        continue
                    neg_val = float(neg_rows[metric].iloc[0])
                if not (np.isfinite(pos_val) and np.isfinite(neg_val)):
                    continue
                g = _signed_gap(pos_val, neg_val, metric)
                gaps.append(g)
                n_ok += 1
                # Win: disk scores "better"
                if metric in LOWER_IS_BETTER:
                    if pos_val < neg_val:
                        wins += 1
                else:
                    if pos_val > neg_val:
                        wins += 1

            if not gaps:
                continue
            gaps_arr = np.asarray(gaps, dtype=float)
            mean_g = float(np.mean(gaps_arr))
            std_g = float(np.std(gaps_arr, ddof=1)) if len(gaps_arr) > 1 else 0.0
            # Cohen's d relative to gap distribution (effect size of mean gap)
            d = mean_g / std_g if std_g > 1e-12 else (np.inf if abs(mean_g) > 0 else 0.0)
            rows.append(
                {
                    "metric": metric,
                    "versus": neg_name,
                    "mean_gap": mean_g,
                    "std_gap": std_g,
                    "cohens_d": float(d) if np.isfinite(d) else np.nan,
                    "win_rate": wins / n_ok if n_ok else np.nan,
                    "n_trials": n_ok,
                }
            )
    return pd.DataFrame(rows)


def plot_ranking(disc: pd.DataFrame, versus: str, out_path: Path) -> None:
    sub = disc[disc["versus"] == versus].copy()
    if sub.empty:
        return
    sub = sub.sort_values("mean_gap", ascending=True)
    fig, ax = plt.subplots(figsize=(8, 6))
    colors = ["#2ca02c" if g > 0 else "#d62728" for g in sub["mean_gap"]]
    ax.barh(sub["metric"], sub["mean_gap"], color=colors, alpha=0.85)
    ax.axvline(0, color="k", linewidth=0.8)
    ax.set_xlabel("mittlere Gap (Disk besser wenn > 0)")
    ax.set_title(f"Trennkraft Disk vs. {versus}")
    fig.tight_layout()
    fig.savefig(out_path, dpi=140)
    plt.close(fig)


def plot_winrates(disc: pd.DataFrame, out_path: Path) -> None:
    sub = disc[disc["versus"].isin(NEG_SINGLE + ["pooled"])].copy()
    if sub.empty:
        return
    pivot = sub.pivot(index="metric", columns="versus", values="win_rate")
    order = [m for m in METRIC_COLS if m in pivot.index]
    cols = [c for c in NEG_SINGLE + ["pooled"] if c in pivot.columns]
    pivot = pivot.loc[order, cols]
    fig, ax = plt.subplots(figsize=(9, 7))
    im = ax.imshow(pivot.values, aspect="auto", vmin=0, vmax=1, cmap="RdYlGn")
    ax.set_xticks(range(len(cols)))
    ax.set_xticklabels(cols, rotation=30, ha="right")
    ax.set_yticks(range(len(order)))
    ax.set_yticklabels(order)
    for i in range(pivot.shape[0]):
        for j in range(pivot.shape[1]):
            v = pivot.values[i, j]
            if np.isfinite(v):
                ax.text(
                    j,
                    i,
                    f"{v:.2f}",
                    ha="center",
                    va="center",
                    fontsize=7,
                    color="k" if 0.35 < v < 0.75 else "w",
                )
    fig.colorbar(im, ax=ax, fraction=0.03, pad=0.02, label="Win-Rate")
    ax.set_title("Anteil Trials mit korrekter Rangordnung (Disk besser)")
    fig.tight_layout()
    fig.savefig(out_path, dpi=140)
    plt.close(fig)


def plot_gap_boxplots(trial_df: pd.DataFrame, metrics: list[str], out_path: Path) -> None:
    """Boxplots of Disk−pooled-neg gaps across trials for key metrics."""
    trials = sorted(trial_df["trial_id"].unique())
    data = {m: [] for m in metrics if m in trial_df.columns}
    for tid in trials:
        t = trial_df[trial_df["trial_id"] == tid]
        pos = t[t["dataset"] == POS]
        neg = t[t["dataset"].isin(NEG_POOL)]
        if pos.empty or neg.empty:
            continue
        for m in data:
            pv = float(pos[m].iloc[0])
            nv = float(neg[m].mean())
            if np.isfinite(pv) and np.isfinite(nv):
                data[m].append(_signed_gap(pv, nv, m))
    labels = [m for m, vals in data.items() if vals]
    values = [data[m] for m in labels]
    if not labels:
        return
    fig, ax = plt.subplots(figsize=(10, 5))
    ax.boxplot(values, tick_labels=labels, orientation="vertical", showfliers=False)
    ax.axhline(0, color="k", linewidth=0.8, linestyle="--")
    ax.set_ylabel("Gap Disk vs. pooled Negativ")
    ax.set_title("Robustheit der Gaps über Random-Search-Trials")
    plt.setp(ax.get_xticklabels(), rotation=40, ha="right")
    fig.tight_layout()
    fig.savefig(out_path, dpi=140)
    plt.close(fig)


def plot_sensitivity(
    trial_df: pd.DataFrame,
    metric: str,
    param: str,
    out_path: Path,
    neg_dataset: str = "ring",
) -> None:
    """Scatter of Disk−neg gap vs one parameter."""
    trials = sorted(trial_df["trial_id"].unique())
    xs, ys = [], []
    for tid in trials:
        t = trial_df[trial_df["trial_id"] == tid]
        pos = t[t["dataset"] == POS]
        neg = t[t["dataset"] == neg_dataset]
        if pos.empty or neg.empty or param not in pos.columns:
            continue
        pv = float(pos[metric].iloc[0])
        nv = float(neg[metric].iloc[0])
        if not (np.isfinite(pv) and np.isfinite(nv)):
            continue
        xs.append(float(pos[param].iloc[0]))
        ys.append(_signed_gap(pv, nv, metric))
    if len(xs) < 5:
        return
    fig, ax = plt.subplots(figsize=(6, 4))
    ax.scatter(xs, ys, s=18, alpha=0.65)
    ax.axhline(0, color="k", linewidth=0.8, linestyle="--")
    ax.set_xlabel(param)
    ax.set_ylabel(f"Gap ({metric}: Disk − {neg_dataset})")
    ax.set_title(f"Sensitivität: {metric} vs. {param}")
    fig.tight_layout()
    fig.savefig(out_path, dpi=140)
    plt.close(fig)


def mean_by_dataset(trial_df: pd.DataFrame) -> pd.DataFrame:
    metrics = [c for c in METRIC_COLS if c in trial_df.columns]
    return trial_df.groupby("dataset")[metrics].mean()


def write_report(
    disc: pd.DataFrame,
    means: pd.DataFrame,
    trial_df: pd.DataFrame,
    n_trials: int,
    n_seeds: int,
) -> Path:
    pooled = disc[disc["versus"] == "pooled"].copy()
    # Prefer reliable separators: high win-rate, then large positive gap.
    pooled["_rank"] = pooled["win_rate"].fillna(0) * 100 + pooled["mean_gap"].fillna(0)
    pooled = pooled.sort_values("_rank", ascending=False)
    top = pooled.head(8)
    fragile = pooled.sort_values("win_rate").head(5)

    # Parameter ranges from data
    ranges = {
        "n": (trial_df["n"].min(), trial_df["n"].max()),
        "k": (trial_df["k"].min(), trial_df["k"].max()),
        "rho": (trial_df["rho"].min(), trial_df["rho"].max()),
        "chi_prop": (trial_df["chi_prop"].min(), trial_df["chi_prop"].max()),
        "ring_inner_ratio": (
            trial_df["ring_inner_ratio"].min(),
            trial_df["ring_inner_ratio"].max(),
        ),
    }
    if "spiral_thickness" in trial_df.columns:
        ranges["spiral_thickness"] = (
            trial_df["spiral_thickness"].min(),
            trial_df["spiral_thickness"].max(),
        )
    if "spiral_turns" in trial_df.columns:
        ranges["spiral_turns"] = (
            trial_df["spiral_turns"].min(),
            trial_df["spiral_turns"].max(),
        )
    prox_vals = (
        sorted(trial_df["proximity"].dropna().unique())
        if "proximity" in trial_df.columns
        else []
    )
    cleanup_on = (
        bool(trial_df["cleanup"].all())
        if "cleanup" in trial_df.columns
        else False
    )

    def fmt_row(r: pd.Series) -> str:
        return (
            f"| `{r['metric']}` | {r['mean_gap']:.3f} | {r['win_rate']:.2f} | "
            f"{r['cohens_d']:.2f} |"
        )

    lines = [
        "# Cluster-Form-Metriken: Random-Search-Report",
        "",
        "## Ziel",
        "",
        "Metriken finden, die ein **flächig wohlgeformtes** Cluster (`disk`) robust von",
        "**Ringen/Löchern**, **Linien**, **Spiralen** und **Ellipsen** unterscheiden —",
        "über viele zufällige SDO-, Ring- und Spiral-Parametrisierungen hinweg.",
        "",
        "## Setup",
        "",
        f"- Random Search: **{n_trials}** Trials × **{n_seeds}** Seeds",
        f"- Cleanup: **{'an' if cleanup_on else 'aus'}**"
        + (
            f"; `proximity` ∈ {{{', '.join(f'{p:g}' for p in prox_vals)}}}"
            if prox_vals
            else ""
        ),
        f"- `n` ∈ [{ranges['n'][0]}, {ranges['n'][1]}], "
        f"`k` ∈ [{ranges['k'][0]}, {ranges['k'][1]}]",
        f"- `rho` ∈ [{ranges['rho'][0]:.3f}, {ranges['rho'][1]:.3f}], "
        f"`chi_prop` ∈ [{ranges['chi_prop'][0]:.3f}, {ranges['chi_prop'][1]:.3f}]",
        f"- Ring `inner_ratio` ∈ [{ranges['ring_inner_ratio'][0]:.3f}, "
        f"{ranges['ring_inner_ratio'][1]:.3f}] (`r_outer=1`)",
    ]
    if "spiral_thickness" in ranges and "spiral_turns" in ranges:
        lines += [
            f"- Spirale `thickness` ∈ [{ranges['spiral_thickness'][0]:.3f}, "
            f"{ranges['spiral_thickness'][1]:.3f}], "
            f"`turns` ∈ [{ranges['spiral_turns'][0]:.2f}, "
            f"{ranges['spiral_turns'][1]:.2f}] (Außenradius 1)",
        ]
    lines += [
        "- Linie: Länge **L≈8** (Pfadlänge der Default-Spirale), Breite 0.05",
        "- `x=5` fest",
        "- Positivklasse: `disk`; Negativ: `ring`, `line`, `spiral`, `ellipse`",
        "",
    ]
    # Continue building the rest of the report after the setup block we closed.
    lines += [
        "## Illustrationen",
        "",
        "![Morphologie-Galerie](report/gallery.png)",
        "",
        "![Alpha-Shapes](report/alpha_shapes.png)",
        "",
        "## Mittlere Scores (über alle Trials, alle aktiven Observer)",
        "",
        "```",
        means[[c for c in ["h", "h_shape", "h_distribution", "solidity", "circularity",
                           "pca_iso", "hole_ratio", "c_coverage", "c_tort", "thickness"]
               if c in means.columns]].round(3).to_string(),
        "```",
        "",
        "## Ranking: Trennkraft Disk vs. pooled Negativ",
        "",
        "Gap > 0 bedeutet: Disk schneidet im gewünschten Sinne besser ab",
        "(bei `hole_ratio` / `empty_skew` / `n_components` ist niedriger besser → Gap geflippt).",
        "",
        "![Ranking pooled](report/ranking_pooled.png)",
        "",
        "![Win-Rates](report/winrates.png)",
        "",
        "### Top-Metriken",
        "",
        "| Metrik | mean_gap | win_rate | Cohen's d |",
        "|--------|----------|----------|-----------|",
    ]
    for _, r in top.iterrows():
        lines.append(fmt_row(r))

    lines += [
        "",
        "### Schwächste / fragile Metriken",
        "",
        "| Metrik | mean_gap | win_rate | Cohen's d |",
        "|--------|----------|----------|-----------|",
    ]
    for _, r in fragile.iterrows():
        lines.append(fmt_row(r))

    # Per-class win rates for h and key metrics
    key = ["h", "h_shape", "h_distribution", "pca_iso", "circularity", "c_tort", "hole_ratio", "c_coverage"]
    lines += [
        "",
        "## Trennung nach Negativklasse",
        "",
        "| Metrik | vs ring | vs line | vs spiral | vs ellipse | vs pooled |",
        "|--------|---------|---------|-----------|------------|-----------|",
    ]
    for m in key:
        cells = [f"`{m}`"]
        for vs in NEG_SINGLE + ["pooled"]:
            row = disc[(disc["metric"] == m) & (disc["versus"] == vs)]
            if row.empty:
                cells.append("—")
            else:
                cells.append(f"{float(row['win_rate'].iloc[0]):.2f}")
        lines.append("| " + " | ".join(cells) + " |")

    lines += [
        "",
        "## Robustheit",
        "",
        "![Gap-Boxplots](report/gap_boxplots.png)",
        "",
        "![Sensitivität h vs rho](report/sens_h_rho.png)",
        "",
        "![Sensitivität h vs ring](report/sens_h_ring.png)",
        "",
    ]
    if "spiral_turns" in trial_df.columns:
        lines += [
            "![Sensitivität h vs spiral turns](report/sens_h_spiral_turns.png)",
            "",
        ]
    if "spiral_thickness" in trial_df.columns:
        lines += [
            "![Sensitivität h vs spiral thickness](report/sens_h_spiral_thickness.png)",
            "",
        ]
    lines += [
        "![Sensitivität pca_iso vs k](report/sens_pca_k.png)",
        "",
        "## Empfohlung",
        "",
    ]

    # Auto recommendation from top metrics
    top_names = list(top["metric"].head(5))
    shape_hits = [m for m in top_names if m in ("solidity", "circularity", "pca_iso", "perimeter_convexity", "thickness", "h_shape")]
    dist_hits = [m for m in top_names if m in ("c_coverage", "c_local", "c_mst", "h_distribution")]
    graph_hits = [m for m in top_names if m in ("c_tort", "c_degree", "lcc_ratio", "h_graph")]

    lines.append(
        f"- Stärkste Einzel-/Aggregatsignale im Sweep: {', '.join(f'`{m}`' for m in top_names)}."
    )
    if shape_hits:
        lines.append(f"- Shape-Seite trägt vor allem über: {', '.join(f'`{m}`' for m in shape_hits)}.")
    if dist_hits:
        lines.append(f"- Verteilungsseite: {', '.join(f'`{m}`' for m in dist_hits)}.")
    if graph_hits:
        lines.append(f"- Graphseite: {', '.join(f'`{m}`' for m in graph_hits)}.")

    h_row = pooled[pooled["metric"] == "h"]
    if not h_row.empty:
        wr = float(h_row["win_rate"].iloc[0])
        lines.append(
            f"- Aggregat `h`: Win-Rate {wr:.2f} gegen pooled Negativ — "
            + ("brauchbar als Gesamtscore." if wr >= 0.7 else "allein oft nicht ausreichend; mit Shape/Tortuosität kombinieren.")
        )

    lines += [
        "- Für **Löcher/Ringe**: `hole_ratio`, `c_coverage` / `empty_skew` und niedrige Solidity beachten.",
        "- Für **Linie vs. Ellipse**: `pca_iso` und `circularity` (Linie L≈8 ist klar elongierter).",
        "- Für **Spirale**: `c_tort` und niedrige Coverage.",
        "",
        "## Reproduktion",
        "",
        "```bash",
        "python run_sweep.py --trials 100 --n-seeds 3 --seed 0",
        "python analyze_report.py --sweep results/sweep_metrics.csv",
        "```",
        "",
    ]

    out = RESULTS / "REPORT.md"
    out.write_text("\n".join(lines), encoding="utf-8")
    return out


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--sweep",
        type=Path,
        default=RESULTS / "sweep_metrics.csv",
    )
    parser.add_argument("--skip-illustrations", action="store_true")
    parser.add_argument("--n-gallery", type=int, default=1000)
    args = parser.parse_args()

    ensure_dirs()

    if not args.skip_illustrations:
        print("Illustrating gallery…")
        illustrate_gallery(n=args.n_gallery)
        print("Illustrating alpha shapes…")
        illustrate_alpha_shapes(n=args.n_gallery)
        # Also write a few standalone cluster plots for named rings / long line
        cfg = default_cfg()
        for name, fname in [
            ("line", "cluster_line.png"),
            ("ring_thin", "cluster_ring_thin.png"),
            ("ring_thick", "cluster_ring_thick.png"),
            ("spiral_thin", "cluster_spiral_thin.png"),
            ("spiral_tight", "cluster_spiral_tight.png"),
            ("spiral_loose", "cluster_spiral_loose.png"),
        ]:
            plot_cluster(name, args.n_gallery, 0, cfg, REPORT_DIR / fname)

    if not args.sweep.exists():
        raise SystemExit(f"sweep CSV not found: {args.sweep} — run run_sweep.py first")

    print(f"Loading {args.sweep}…")
    df = pd.read_csv(args.sweep)
    trial_df = _trial_means(df)
    n_trials = int(trial_df["trial_id"].nunique())
    n_seeds = int(df.groupby(["trial_id", "dataset", "component_rank"]).size().median())

    print("Computing discrimination…")
    disc = discrimination_table(trial_df)
    disc.to_csv(RESULTS / "discrimination.csv", index=False)
    means = mean_by_dataset(trial_df)
    means.to_csv(RESULTS / "sweep_summary.csv")

    plot_ranking(disc, "pooled", REPORT_DIR / "ranking_pooled.png")
    for vs in NEG_SINGLE:
        plot_ranking(disc, vs, REPORT_DIR / f"ranking_{vs}.png")
    plot_winrates(disc, REPORT_DIR / "winrates.png")

    key_metrics = [
        m
        for m in [
            "h",
            "h_shape",
            "h_distribution",
            "pca_iso",
            "circularity",
            "solidity",
            "c_tort",
            "hole_ratio",
            "c_coverage",
            "thickness",
        ]
        if m in trial_df.columns
    ]
    plot_gap_boxplots(trial_df, key_metrics, REPORT_DIR / "gap_boxplots.png")
    plot_sensitivity(trial_df, "h", "rho", REPORT_DIR / "sens_h_rho.png")
    plot_sensitivity(trial_df, "h", "ring_inner_ratio", REPORT_DIR / "sens_h_ring.png")
    if "spiral_turns" in trial_df.columns:
        plot_sensitivity(
            trial_df,
            "h",
            "spiral_turns",
            REPORT_DIR / "sens_h_spiral_turns.png",
            neg_dataset="spiral",
        )
    if "spiral_thickness" in trial_df.columns:
        plot_sensitivity(
            trial_df,
            "h",
            "spiral_thickness",
            REPORT_DIR / "sens_h_spiral_thickness.png",
            neg_dataset="spiral",
        )
    plot_sensitivity(trial_df, "pca_iso", "k", REPORT_DIR / "sens_pca_k.png")

    report_path = write_report(disc, means, trial_df, n_trials, n_seeds)
    print(f"Wrote {report_path}")
    print(f"Figures under {REPORT_DIR}")


if __name__ == "__main__":
    main()
