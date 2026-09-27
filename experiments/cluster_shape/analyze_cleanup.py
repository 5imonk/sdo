#!/usr/bin/env python3
"""Visualize cleanup dist/local distributions and write CLEANUP_REPORT.md."""

from __future__ import annotations

import argparse
from pathlib import Path

import matplotlib.pyplot as plt
import numpy as np
import pandas as pd

from datasets import DATASETS
from run_experiment import RESULTS

CLEANUP_DIR = RESULTS / "cleanup"
PROX_LINES = (0.25, 0.50)


def ensure_dirs() -> None:
    RESULTS.mkdir(parents=True, exist_ok=True)
    CLEANUP_DIR.mkdir(parents=True, exist_ok=True)


def _dataset_order(names: list[str]) -> list[str]:
    known = [d for d in DATASETS if d in names]
    rest = sorted(n for n in names if n not in known)
    return known + rest


def _rank_list(nodes: pd.DataFrame) -> list[int]:
    return sorted(int(r) for r in nodes["nn_rank"].unique())


def _add_prox_lines(ax, *, horizontal: bool = False) -> None:
    for p in PROX_LINES:
        if horizontal:
            ax.axhline(p, color="#bbbbbb", ls="--" if p == 0.25 else ":", lw=0.9)
        else:
            ax.axvline(p, color="#bbbbbb", ls="--" if p == 0.25 else ":", lw=0.9)


def plot_violin_by_rank(nodes: pd.DataFrame, out: Path) -> None:
    ranks = _rank_list(nodes)
    order = _dataset_order(list(nodes["dataset"].unique()))
    n_r = len(ranks)
    fig, axes = plt.subplots(1, n_r, figsize=(max(5, 1.1 * len(order)) * n_r, 5), sharey=True)
    if n_r == 1:
        axes = [axes]
    for ax, r in zip(axes, ranks):
        sub = nodes[nodes["nn_rank"] == r]
        data = [sub.loc[sub["dataset"] == d, "dist_over_local"].values for d in order]
        parts = ax.violinplot(data, showmeans=False, showmedians=True, showextrema=True)
        for body in parts["bodies"]:
            body.set_facecolor("#4c78a8")
            body.set_alpha(0.7)
        ax.set_xticks(range(1, len(order) + 1))
        ax.set_xticklabels(order, rotation=30, ha="right")
        ax.set_title(f"r = {r}")
        ax.set_ylabel("dist / local_cutoff_x[j]" if ax is axes[0] else "")
        _add_prox_lines(ax, horizontal=True)
        ax.set_ylim(bottom=0)
    fig.suptitle("dist/local_cutoff_x[j] to r-th observer NN, by dataset", y=1.02)
    fig.tight_layout()
    fig.savefig(out, dpi=140, bbox_inches="tight")
    plt.close(fig)


def plot_ecdf_by_rank(nodes: pd.DataFrame, out: Path) -> None:
    ranks = _rank_list(nodes)
    order = _dataset_order(list(nodes["dataset"].unique()))
    n_r = len(ranks)
    fig, axes = plt.subplots(1, n_r, figsize=(5.2 * n_r, 5), sharey=True)
    if n_r == 1:
        axes = [axes]
    cmap = plt.get_cmap("tab10")
    for ax, r in zip(axes, ranks):
        sub = nodes[nodes["nn_rank"] == r]
        for i, d in enumerate(order):
            vals = np.sort(sub.loc[sub["dataset"] == d, "dist_over_local"].values)
            if vals.size == 0:
                continue
            y = np.arange(1, vals.size + 1) / vals.size
            ax.plot(vals, y, label=d, color=cmap(i % 10), lw=1.3)
        ax.set_xlabel("dist / local_cutoff_x[j]")
        ax.set_ylabel("ECDF" if ax is axes[0] else "")
        ax.set_title(f"r = {r}")
        _add_prox_lines(ax, horizontal=False)
        ax.set_xlim(left=0)
    handles, labels = axes[0].get_legend_handles_labels()
    fig.legend(
        handles,
        labels,
        loc="upper center",
        ncol=min(5, len(labels)),
        fontsize=8,
        bbox_to_anchor=(0.5, 1.08),
    )
    fig.suptitle("ECDF of dist/local_cutoff_x[j] by dataset × NN-rank", y=1.12)
    fig.tight_layout()
    fig.savefig(out, dpi=140, bbox_inches="tight")
    plt.close(fig)


def plot_param_facets(summary: pd.DataFrame, out: Path) -> None:
    ranks = sorted(int(r) for r in summary["nn_rank"].unique())
    params = ["chi_prop", "k", "rho", "n"]
    order = _dataset_order(list(summary["dataset"].unique()))
    cmap = plt.get_cmap("tab10")
    # One figure per rank to keep readable.
    for r in ranks:
        sub_r = summary[summary["nn_rank"] == r]
        fig, axes = plt.subplots(2, 2, figsize=(11, 9))
        for ax, p in zip(axes.ravel(), params):
            for i, d in enumerate(order):
                sub = sub_r[sub_r["dataset"] == d]
                ax.scatter(
                    sub[p],
                    sub["p50_dist_over_local"],
                    s=14,
                    alpha=0.45,
                    label=d,
                    color=cmap(i % 10),
                    edgecolors="none",
                )
            ax.set_xlabel(p)
            ax.set_ylabel("p50(dist / local_cutoff_x[j])")
            ax.set_title(f"vs {p}")
            _add_prox_lines(ax, horizontal=True)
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
        fig.suptitle(f"Param sensitivity of p50(dist/local_cutoff_x[j]), r={r}", y=1.06)
        fig.tight_layout()
        stem = out.with_name(f"{out.stem}_r{r}{out.suffix}")
        fig.savefig(stem, dpi=140, bbox_inches="tight")
        plt.close(fig)


def plot_reject_frac_bars(summary: pd.DataFrame, out: Path) -> None:
    ranks = sorted(int(r) for r in summary["nn_rank"].unique())
    order = _dataset_order(list(summary["dataset"].unique()))
    n_r = len(ranks)
    fig, axes = plt.subplots(1, n_r, figsize=(max(6, 0.7 * len(order)) * n_r, 4.5), sharey=True)
    if n_r == 1:
        axes = [axes]
    x = np.arange(len(order))
    width = 0.35
    for ax, r in zip(axes, ranks):
        sub = summary[summary["nn_rank"] == r]
        f025 = [float(sub.loc[sub["dataset"] == d, "frac_lt_025"].mean()) for d in order]
        f050 = [float(sub.loc[sub["dataset"] == d, "frac_lt_050"].mean()) for d in order]
        ax.bar(x - width / 2, f025, width, label="frac < 0.25", color="#4c78a8")
        ax.bar(x + width / 2, f050, width, label="frac < 0.50", color="#f58518")
        ax.set_xticks(x)
        ax.set_xticklabels(order, rotation=30, ha="right")
        ax.set_title(f"r = {r}")
        ax.set_ylabel("fraction" if ax is axes[0] else "")
        ax.set_ylim(0, 1)
        ax.legend(fontsize=8)
    fig.suptitle("Share of observer→NN pairs below proximity thresholds", y=1.02)
    fig.tight_layout()
    fig.savefig(out, dpi=140, bbox_inches="tight")
    plt.close(fig)


def plot_candidate_vs_nn1(
    nodes: pd.DataFrame,
    candidates: pd.DataFrame,
    out: Path,
) -> None:
    order = _dataset_order(
        list(set(nodes["dataset"].unique()) | set(candidates["dataset"].unique()))
    )
    nn1 = nodes[nodes["nn_rank"] == 1]
    n = len(order)
    ncols = min(3, max(1, n))
    nrows = int(np.ceil(n / ncols))
    fig, axes = plt.subplots(nrows, ncols, figsize=(4.2 * ncols, 3.6 * nrows), squeeze=False)
    for idx, d in enumerate(order):
        ax = axes[idx // ncols][idx % ncols]
        obs_vals = np.sort(nn1.loc[nn1["dataset"] == d, "dist_over_local"].values)
        cand_vals = np.sort(
            candidates.loc[candidates["dataset"] == d, "min_over_local"].values
        )
        if obs_vals.size:
            y = np.arange(1, obs_vals.size + 1) / obs_vals.size
            ax.plot(obs_vals, y, label="obs r=1 dist/local_x[j]", color="#4c78a8", lw=1.4)
        if cand_vals.size:
            y = np.arange(1, cand_vals.size + 1) / cand_vals.size
            ax.plot(cand_vals, y, label="cand min d/local_x (x-NN)", color="#f58518", lw=1.4)
        _add_prox_lines(ax, horizontal=False)
        ax.set_title(d, fontsize=10)
        ax.set_xlabel("ratio")
        ax.set_ylabel("ECDF")
        ax.set_xlim(left=0)
        ax.legend(fontsize=7, loc="lower right")
    for idx in range(n, nrows * ncols):
        axes[idx // ncols][idx % ncols].axis("off")
    fig.suptitle("Resample candidates vs nearest-observer spacing (ECDF)", y=1.01)
    fig.tight_layout()
    fig.savefig(out, dpi=140, bbox_inches="tight")
    plt.close(fig)


def _dataset_stats(
    nodes: pd.DataFrame,
    summary: pd.DataFrame,
    candidates: pd.DataFrame,
) -> pd.DataFrame:
    order = _dataset_order(list(summary["dataset"].unique()))
    ranks = sorted(int(r) for r in summary["nn_rank"].unique())
    rows = []
    for d in order:
        for r in ranks:
            nsub = nodes[(nodes["dataset"] == d) & (nodes["nn_rank"] == r)]
            ssub = summary[(summary["dataset"] == d) & (summary["nn_rank"] == r)]
            csub = candidates[candidates["dataset"] == d] if r == ranks[0] else None
            row = {
                "dataset": d,
                "nn_rank": r,
                "mean_dist_over_local": float(ssub["mean_dist_over_local"].mean())
                if len(ssub)
                else np.nan,
                "p50_dist_over_local_nodes": float(nsub["dist_over_local"].median())
                if len(nsub)
                else np.nan,
                "p10_dist_over_local": float(ssub["p10_dist_over_local"].mean())
                if len(ssub)
                else np.nan,
                "frac_lt_025": float(ssub["frac_lt_025"].mean()) if len(ssub) else 0.0,
                "frac_lt_050": float(ssub["frac_lt_050"].mean()) if len(ssub) else 0.0,
                "frac_nn_higher_score": float(nsub["nn_higher_score"].mean())
                if len(nsub)
                else 0.0,
                "mean_chi": float(ssub["chi"].mean()) if len(ssub) else np.nan,
                "n_runs": int(len(ssub)),
                "n_node_rows": int(len(nsub)),
            }
            if csub is not None and len(csub):
                row["cand_p50_min_over_local"] = float(csub["min_over_local"].median())
                row["cand_frac_ok_025"] = float(csub["candidate_ok_025"].mean())
                row["cand_frac_ok_050"] = float(csub["candidate_ok_050"].mean())
            else:
                row["cand_p50_min_over_local"] = np.nan
                row["cand_frac_ok_025"] = np.nan
                row["cand_frac_ok_050"] = np.nan
            rows.append(row)
    return pd.DataFrame(rows)


def write_report(
    nodes: pd.DataFrame,
    summary: pd.DataFrame,
    candidates: pd.DataFrame,
    stats: pd.DataFrame,
    out: Path,
) -> None:
    ranks = sorted(int(r) for r in stats["nn_rank"].unique())
    r1 = stats[stats["nn_rank"] == ranks[0]] if ranks else stats

    corr_lines = []
    sub1 = summary[summary["nn_rank"] == ranks[0]] if ranks else summary
    for p in ["chi_prop", "k", "rho", "n", "chi"]:
        if p in sub1.columns and "p50_dist_over_local" in sub1.columns:
            r = float(sub1[p].corr(sub1["p50_dist_over_local"]))
            corr_lines.append(f"| `{p}` | {r:.3f} |")

    # Table focused on r=1 (reject calibration).
    cols = [
        "dataset",
        "nn_rank",
        "mean_dist_over_local",
        "p50_dist_over_local_nodes",
        "p10_dist_over_local",
        "frac_lt_025",
        "frac_lt_050",
        "cand_frac_ok_025",
        "n_runs",
    ]
    rounded = stats[cols].round(3)
    header = "| " + " | ".join(cols) + " |"
    sep = "| " + " | ".join("---" for _ in cols) + " |"
    body = "\n".join(
        "| " + " | ".join(str(row[c]) for c in cols) + " |"
        for _, row in rounded.iterrows()
    )
    table = "\n".join([header, sep, body])

    densest = r1.sort_values("frac_lt_025", ascending=False).iloc[0] if len(r1) else None
    sparsest = r1.sort_values("frac_lt_025", ascending=True).iloc[0] if len(r1) else None
    # Suggest proximity near overall p10 of r=1 (rarely reject nearest if threshold below that).
    overall_p10 = float(nodes.loc[nodes["nn_rank"] == ranks[0], "dist_over_local"].quantile(0.10))
    overall_p25 = float(nodes.loc[nodes["nn_rank"] == ranks[0], "dist_over_local"].quantile(0.25))
    cand_ok = (
        float(candidates["candidate_ok_025"].mean()) if len(candidates) else float("nan")
    )

    densest_line = (
        f"- Höchster Anteil `dist/local < 0.25` (r={ranks[0]}): **{densest['dataset']}** "
        f"(`frac_lt_025` ≈ {densest['frac_lt_025']:.3f})."
        if densest is not None
        else ""
    )
    sparsest_line = (
        f"- Niedrigster Anteil `dist/local < 0.25` (r={ranks[0]}): **{sparsest['dataset']}** "
        f"(`frac_lt_025` ≈ {sparsest['frac_lt_025']:.3f})."
        if sparsest is not None
        else ""
    )

    facet_rows = "\n".join(
        f"| `cleanup/param_facets_r{r}.png` | p50(dist/local_cutoff_x[j]) vs Params, r={r} |"
        for r in ranks
    )

    text = f"""# Cleanup proximity — Random-Search Report

Prä-Cleanup: für jeden Observer `i` die Distanz zum r-ten Observer-Nachbarn `j`
geteilt durch `local_cutoff_x[j]` (`r ∈ {{{", ".join(str(r) for r in ranks)}}}`).
Reject: unter den `ClustConfig.x` NNs ein höher bewerteter `j` mit
`d < proximity · local_cutoff_x[j]`. Kandidaten: hypothetische Insert-Regel
(`_candidate_ok`); diagnostisch `min d / local_cutoff_x`.

## Daten

- Runs × Rank (Aggregat): **{len(summary)}**
- Observer × Rank (Long-form): **{len(nodes)}**
- Kandidaten: **{len(candidates)}**
- Datasets: {", ".join(_dataset_order(list(stats["dataset"].unique())))}
- Params: `n∈[400,2500]`, `k∈[30,min(200,n/2)]`, `chi_prop∈[0.03,0.30]`, `rho∈[0,0.40]`
- NN-ranks: {", ".join(str(r) for r in ranks)}

## Mittelwerte pro Dataset × Rank

{table}

## Beobachtungen

{densest_line}
{sparsest_line}
- Global (r={ranks[0]}): p10(`dist/local`) ≈ **{overall_p10:.3f}**, p25 ≈ **{overall_p25:.3f}**.
- Kandidaten mit `min_over_local ≥ 0.25`: **{cand_ok:.3f}** Anteil.
- Kalibrierhinweis: `proximity` unter dem globalen p10 von r=1 verwirft den nächsten
  höher bewerteten Nachbarn nur selten; Werte um p10–p25 von r=1 sind der natürliche
  Suchbereich (Default 0.25 liegt {"unter" if 0.25 < overall_p10 else "nahe/über"} dem
  empirischen p10). Nenner ist `local_cutoff_x[j]` (Survivor), nicht chi-`local`.

## Korrelation Param ↔ p50(dist/local_cutoff_x[j]) (r={ranks[0]})

| Param | Pearson r |
|-------|-----------|
{chr(10).join(corr_lines)}

## Plots

| Datei | Inhalt |
|-------|--------|
| `cleanup/violin_by_rank.png` | Violin dist/local_cutoff_x[j] nach Dataset × Rank |
| `cleanup/ecdf_by_rank.png` | ECDF pro Dataset × Rank |
| `cleanup/reject_frac_bars.png` | Anteil < 0.25 / < 0.50 |
| `cleanup/candidate_vs_nn1.png` | Kandidaten vs Observer r=1 ECDF |
{facet_rows}
"""
    out.write_text(text, encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--nodes",
        type=Path,
        default=RESULTS / "cleanup_sweep_nodes.csv",
    )
    parser.add_argument(
        "--candidates",
        type=Path,
        default=RESULTS / "cleanup_sweep_candidates.csv",
    )
    parser.add_argument(
        "--summary",
        type=Path,
        default=RESULTS / "cleanup_sweep_summary.csv",
    )
    args = parser.parse_args()

    ensure_dirs()
    nodes = pd.read_csv(args.nodes)
    candidates = pd.read_csv(args.candidates)
    summary = pd.read_csv(args.summary)

    plot_violin_by_rank(nodes, CLEANUP_DIR / "violin_by_rank.png")
    plot_ecdf_by_rank(nodes, CLEANUP_DIR / "ecdf_by_rank.png")
    plot_param_facets(summary, CLEANUP_DIR / "param_facets.png")
    plot_reject_frac_bars(summary, CLEANUP_DIR / "reject_frac_bars.png")
    plot_candidate_vs_nn1(nodes, candidates, CLEANUP_DIR / "candidate_vs_nn1.png")

    stats = _dataset_stats(nodes, summary, candidates)
    stats.to_csv(RESULTS / "cleanup_by_dataset.csv", index=False)
    write_report(nodes, summary, candidates, stats, RESULTS / "CLEANUP_REPORT.md")

    print(f"Plots under {CLEANUP_DIR}")
    print(f"Wrote {RESULTS / 'CLEANUP_REPORT.md'}")
    print(stats.round(3).to_string(index=False))


if __name__ == "__main__":
    main()
