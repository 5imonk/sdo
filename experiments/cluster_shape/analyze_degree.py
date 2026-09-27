#!/usr/bin/env python3
"""Visualize degree/χ distributions and write DEGREE_REPORT.md."""

from __future__ import annotations

import argparse
from pathlib import Path

import matplotlib.pyplot as plt
import numpy as np
import pandas as pd

from datasets import DATASETS
from run_experiment import RESULTS

DEGREE_DIR = RESULTS / "degree"


def ensure_dirs() -> None:
    RESULTS.mkdir(parents=True, exist_ok=True)
    DEGREE_DIR.mkdir(parents=True, exist_ok=True)


def _dataset_order(names: list[str]) -> list[str]:
    known = [d for d in DATASETS if d in names]
    rest = sorted(n for n in names if n not in known)
    return known + rest


def plot_violin_by_dataset(nodes: pd.DataFrame, out: Path) -> None:
    order = _dataset_order(list(nodes["dataset"].unique()))
    data = [nodes.loc[nodes["dataset"] == d, "deg_over_chi"].values for d in order]
    fig, ax = plt.subplots(figsize=(max(8, 1.1 * len(order)), 5))
    parts = ax.violinplot(data, showmeans=False, showmedians=True, showextrema=True)
    for body in parts["bodies"]:
        body.set_facecolor("#4c78a8")
        body.set_alpha(0.7)
    ax.set_xticks(range(1, len(order) + 1))
    ax.set_xticklabels(order, rotation=30, ha="right")
    ax.set_ylabel("degree / χ")
    ax.set_title("deg_over_chi per active observer, by dataset")
    ax.axhline(1.0, color="#bbbbbb", ls="--", lw=0.8)
    fig.tight_layout()
    fig.savefig(out, dpi=140)
    plt.close(fig)


def plot_ecdf_by_dataset(nodes: pd.DataFrame, out: Path) -> None:
    order = _dataset_order(list(nodes["dataset"].unique()))
    fig, ax = plt.subplots(figsize=(8, 5))
    cmap = plt.get_cmap("tab10")
    for i, d in enumerate(order):
        vals = np.sort(nodes.loc[nodes["dataset"] == d, "deg_over_chi"].values)
        if vals.size == 0:
            continue
        y = np.arange(1, vals.size + 1) / vals.size
        ax.plot(vals, y, label=d, color=cmap(i % 10), lw=1.4)
    ax.set_xlabel("degree / χ")
    ax.set_ylabel("ECDF")
    ax.set_title("ECDF of deg_over_chi by dataset")
    ax.legend(fontsize=8, loc="lower right")
    ax.axvline(1.0, color="#bbbbbb", ls="--", lw=0.8)
    fig.tight_layout()
    fig.savefig(out, dpi=140)
    plt.close(fig)


def plot_mean_vs_chi(summary: pd.DataFrame, out: Path) -> None:
    order = _dataset_order(list(summary["dataset"].unique()))
    fig, ax = plt.subplots(figsize=(8, 5.5))
    cmap = plt.get_cmap("tab10")
    for i, d in enumerate(order):
        sub = summary[summary["dataset"] == d]
        ax.scatter(
            sub["chi"],
            sub["mean_deg_over_chi"],
            s=18,
            alpha=0.55,
            label=d,
            color=cmap(i % 10),
            edgecolors="none",
        )
    ax.set_xlabel("χ")
    ax.set_ylabel("mean(degree / χ)")
    ax.set_title("Mean relative degree vs χ")
    ax.legend(fontsize=8, markerscale=1.4, loc="best", ncol=2)
    ax.axhline(1.0, color="#bbbbbb", ls="--", lw=0.8)
    fig.tight_layout()
    fig.savefig(out, dpi=140)
    plt.close(fig)


def plot_param_facets(summary: pd.DataFrame, out: Path) -> None:
    params = ["chi_prop", "k", "rho", "n"]
    order = _dataset_order(list(summary["dataset"].unique()))
    cmap = plt.get_cmap("tab10")
    fig, axes = plt.subplots(2, 2, figsize=(11, 9))
    for ax, p in zip(axes.ravel(), params):
        for i, d in enumerate(order):
            sub = summary[summary["dataset"] == d]
            ax.scatter(
                sub[p],
                sub["mean_deg_over_chi"],
                s=14,
                alpha=0.45,
                label=d,
                color=cmap(i % 10),
                edgecolors="none",
            )
        ax.set_xlabel(p)
        ax.set_ylabel("mean(degree / χ)")
        ax.set_title(f"vs {p}")
        if p == "chi_prop":
            ax.set_xscale("log")
    handles, labels = axes[0, 0].get_legend_handles_labels()
    fig.legend(
        handles,
        labels,
        loc="upper center",
        ncol=min(5, len(labels)),
        fontsize=8,
        bbox_to_anchor=(0.5, 1.02),
    )
    fig.suptitle("Param sensitivity of mean(deg_over_chi)", y=1.06)
    fig.tight_layout()
    fig.savefig(out, dpi=140, bbox_inches="tight")
    plt.close(fig)


def plot_heatmap_chi_prop(summary: pd.DataFrame, out: Path) -> None:
    order = _dataset_order(list(summary["dataset"].unique()))
    bins = np.array([0.03, 0.05, 0.08, 0.12, 0.18, 0.30])
    labels = [f"[{bins[i]:.2f},{bins[i+1]:.2f})" for i in range(len(bins) - 1)]
    df = summary.copy()
    df["chi_bin"] = pd.cut(
        df["chi_prop"],
        bins=bins,
        labels=labels,
        right=False,
        include_lowest=True,
    )
    pivot = (
        df.groupby(["dataset", "chi_bin"], observed=False)["mean_deg_over_chi"]
        .mean()
        .unstack("chi_bin")
    )
    pivot = pivot.reindex(index=order, columns=labels)

    fig, ax = plt.subplots(figsize=(9, max(3.5, 0.45 * len(order) + 1.5)))
    vals = pivot.values.astype(float)
    im = ax.imshow(vals, aspect="auto", cmap="viridis", vmin=0, vmax=max(0.5, np.nanmax(vals)))
    ax.set_xticks(range(len(labels)))
    ax.set_xticklabels(labels, rotation=30, ha="right")
    ax.set_yticks(range(len(pivot.index)))
    ax.set_yticklabels(list(pivot.index))
    for i in range(vals.shape[0]):
        for j in range(vals.shape[1]):
            v = vals[i, j]
            if np.isfinite(v):
                ax.text(
                    j,
                    i,
                    f"{v:.2f}",
                    ha="center",
                    va="center",
                    color="w" if v < 0.35 else "k",
                    fontsize=7,
                )
    fig.colorbar(im, ax=ax, fraction=0.04, pad=0.02, label="mean(deg_over_chi)")
    ax.set_title("Dataset × chi_prop bins → mean relative degree")
    fig.tight_layout()
    fig.savefig(out, dpi=140)
    plt.close(fig)


def _dataset_stats(nodes: pd.DataFrame, summary: pd.DataFrame) -> pd.DataFrame:
    order = _dataset_order(list(summary["dataset"].unique()))
    rows = []
    for d in order:
        nsub = nodes[nodes["dataset"] == d]
        ssub = summary[summary["dataset"] == d]
        rows.append(
            {
                "dataset": d,
                "mean_deg_over_chi": float(ssub["mean_deg_over_chi"].mean()),
                "median_deg_over_chi_nodes": float(nsub["deg_over_chi"].median())
                if len(nsub)
                else 0.0,
                "frac_isolated": float(ssub["frac_isolated"].mean()),
                "frac_lt_chi": float(ssub["frac_lt_chi"].mean()),
                "mean_chi": float(ssub["chi"].mean()),
                "n_runs": int(len(ssub)),
            }
        )
    return pd.DataFrame(rows)


def write_report(
    nodes: pd.DataFrame,
    summary: pd.DataFrame,
    stats: pd.DataFrame,
    out: Path,
) -> None:
    corr_lines = []
    for p in ["chi_prop", "k", "rho", "n", "chi"]:
        if p in summary.columns:
            r = float(summary[p].corr(summary["mean_deg_over_chi"]))
            corr_lines.append(f"| `{p}` | {r:.3f} |")

    rounded = stats.round(3)
    cols = list(rounded.columns)
    header = "| " + " | ".join(cols) + " |"
    sep = "| " + " | ".join("---" for _ in cols) + " |"
    body = "\n".join(
        "| " + " | ".join(str(row[c]) for c in cols) + " |"
        for _, row in rounded.iterrows()
    )
    table = "\n".join([header, sep, body])

    high = stats.sort_values("mean_deg_over_chi", ascending=False).iloc[0]
    low = stats.sort_values("mean_deg_over_chi", ascending=True).iloc[0]
    iso = stats.sort_values("frac_isolated", ascending=False).iloc[0]

    text = f"""# Degree vs χ — Random-Search Report

Mutual-Cutoff-Graph: `local_i` = Distanz zum χ-ten aktiven Nachbarn; Kante nur bei
`d < local_i` und `d < local_j`. Ohne Mutualität wären höchstens ~χ−1 Nachbarn im
offenen Ball; Mutualität und Morphologie drücken den Degree weiter. Analysiert wird
**degree / χ** über zufällige Parametrisierungen.

## Daten

- Runs (Aggregat): **{len(summary)}**
- Aktive Observer (Long-form): **{len(nodes)}**
- Datasets: {", ".join(stats["dataset"].tolist())}
- Params: `n∈[400,2500]`, `k∈[30,min(200,n/2)]`, `chi_prop∈[0.03,0.30]`, `rho∈[0,0.40]`

## Mittelwerte pro Dataset

{table}

## Beobachtungen

- Höchste mittlere relative Degree: **{high["dataset"]}** (`mean_deg_over_chi` ≈ {high["mean_deg_over_chi"]:.3f}).
- Niedrigste mittlere relative Degree: **{low["dataset"]}** (`mean_deg_over_chi` ≈ {low["mean_deg_over_chi"]:.3f}).
- Meiste Isolate: **{iso["dataset"]}** (`frac_isolated` ≈ {iso["frac_isolated"]:.3f}).
- Erwartung: dicht/rund (disk, uniform_square) → höhere `deg_over_chi`; dünn/elongiert
  (line, spiral, ring_thin) → niedriger, mehr Isolate.

## Korrelation Param ↔ mean(deg_over_chi)

| Param | Pearson r |
|-------|-----------|
{chr(10).join(corr_lines)}

## Plots

| Datei | Inhalt |
|-------|--------|
| `degree/violin_by_dataset.png` | Violin `deg_over_chi` nach Dataset |
| `degree/ecdf_by_dataset.png` | ECDF pro Dataset |
| `degree/mean_vs_chi.png` | Mean relative Degree vs χ |
| `degree/param_facets.png` | vs `chi_prop`, `k`, `rho`, `n` |
| `degree/heatmap_chi_prop.png` | Dataset × `chi_prop`-Bins |
"""
    out.write_text(text, encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--nodes",
        type=Path,
        default=RESULTS / "degree_sweep_nodes.csv",
    )
    parser.add_argument(
        "--summary",
        type=Path,
        default=RESULTS / "degree_sweep_summary.csv",
    )
    args = parser.parse_args()

    ensure_dirs()
    nodes = pd.read_csv(args.nodes)
    summary = pd.read_csv(args.summary)

    plot_violin_by_dataset(nodes, DEGREE_DIR / "violin_by_dataset.png")
    plot_ecdf_by_dataset(nodes, DEGREE_DIR / "ecdf_by_dataset.png")
    plot_mean_vs_chi(summary, DEGREE_DIR / "mean_vs_chi.png")
    plot_param_facets(summary, DEGREE_DIR / "param_facets.png")
    plot_heatmap_chi_prop(summary, DEGREE_DIR / "heatmap_chi_prop.png")

    stats = _dataset_stats(nodes, summary)
    stats.to_csv(RESULTS / "degree_by_dataset.csv", index=False)
    write_report(nodes, summary, stats, RESULTS / "DEGREE_REPORT.md")

    print(f"Plots under {DEGREE_DIR}")
    print(f"Wrote {RESULTS / 'DEGREE_REPORT.md'}")
    print(stats.round(3).to_string(index=False))


if __name__ == "__main__":
    main()
