#!/usr/bin/env python3
"""IPW observer sampling + SDO-style active set on two 2D Gaussians.

Population mix follows p1 : p2. Observers are drawn with likelihood 1/p_g so
both groups appear equally often in expectation. Hits are scored with 1/p_g.
Active observers are the top (k - floor(rho * k)) by that score.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

import matplotlib.pyplot as plt
import numpy as np

GROUP_COLORS = {1: "#1f77b4", 2: "#d62728"}


def parse_args() -> argparse.Namespace:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--n", type=int, default=2000, help="population size")
    p.add_argument("--p1", type=float, default=0.8, help="group-1 share / IPW weight")
    p.add_argument("--p2", type=float, default=0.2, help="group-2 share / IPW weight")
    p.add_argument("--k", type=int, default=40, help="observer model size")
    p.add_argument("--x", type=int, default=5, help="nearest observers per hit")
    p.add_argument("--rho", type=float, default=0.3, help="idle fraction, in [0, 1)")
    p.add_argument("--seed", type=int, default=0)
    p.add_argument("--out", type=str, default=None, help="save figure to this path")
    p.add_argument("--show", action="store_true", help="open an interactive window")
    return p.parse_args()


def make_population(
    n: int, p1: float, p2: float, rng: np.random.Generator
) -> tuple[np.ndarray, np.ndarray]:
    """Two well-separated 2D Gaussians with sizes proportional to p1, p2."""
    if p1 <= 0.0 or p2 <= 0.0:
        raise ValueError("p1 and p2 must be positive")
    n1 = int(round(p1 / (p1 + p2) * n))
    n1 = min(max(n1, 1), n - 1)
    n2 = n - n1

    g1 = rng.normal(loc=(-3.0, 0.0), scale=0.35, size=(n1, 2))
    g2 = rng.normal(loc=(3.0, 0.0), scale=0.35, size=(n2, 2))
    points = np.vstack([g1, g2])
    groups = np.concatenate([np.full(n1, 1, dtype=int), np.full(n2, 2, dtype=int)])
    return points, groups


def sample_observers(
    n: int, groups: np.ndarray, k: int, p1: float, p2: float, rng: np.random.Generator
) -> np.ndarray:
    """Weighted sample of k indices without replacement; P(i) ∝ 1/p_{group(i)}."""
    if k > n:
        raise ValueError(f"k={k} exceeds population n={n}")
    rates = np.where(groups == 1, p1, p2)
    weights = 1.0 / rates
    probs = weights / weights.sum()
    return rng.choice(n, size=k, replace=False, p=probs)


def accumulate_hits(
    points: np.ndarray,
    groups: np.ndarray,
    observer_idx: np.ndarray,
    x: int,
    p1: float,
    p2: float,
) -> np.ndarray:
    """Each point contributes 1/p_g to its x nearest observers (Euclidean)."""
    k = len(observer_idx)
    if x < 1 or x > k:
        raise ValueError(f"x={x} must be in [1, k={k}]")

    obs_pts = points[observer_idx]
    # (n, k) squared distances to every observer
    diff = points[:, None, :] - obs_pts[None, :, :]
    d2 = np.sum(diff * diff, axis=2)
    nearest = np.argpartition(d2, kth=x - 1, axis=1)[:, :x]

    counts = np.zeros(k, dtype=float)
    hit_weight = np.where(groups == 1, 1.0 / p1, 1.0 / p2)
    np.add.at(counts, nearest.ravel(), np.repeat(hit_weight, x))
    return counts


def active_mask(counts: np.ndarray, rho: float) -> np.ndarray:
    """SDO: k_idle = floor(rho * k); highest counts (tie: smaller index) are active."""
    k = len(counts)
    if not (0.0 <= rho < 1.0):
        raise ValueError("rho must be in [0, 1)")
    k_idle = int(np.floor(rho * k))
    n_active = k - k_idle
    order = np.lexsort((np.arange(k), -counts))
    active = np.zeros(k, dtype=bool)
    active[order[:n_active]] = True
    return active


def scatter_by_group(ax, points: np.ndarray, groups: np.ndarray, **kwargs) -> None:
    for g, color in GROUP_COLORS.items():
        mask = groups == g
        ax.scatter(points[mask, 0], points[mask, 1], c=color, label=f"group {g}", **kwargs)


def plot(
    points: np.ndarray,
    groups: np.ndarray,
    observer_idx: np.ndarray,
    counts: np.ndarray,
    active: np.ndarray,
    out: str | None,
    show: bool,
) -> None:
    idle = observer_idx[~active]
    fig, axes = plt.subplots(1, 3, figsize=(12, 4), sharex=True, sharey=True)

    scatter_by_group(axes[0], points, groups, s=8, alpha=0.35, edgecolors="none")
    axes[0].set_title("population")

    scatter_by_group(axes[1], points, groups, s=6, alpha=0.12, edgecolors="none")
    scatter_by_group(
        axes[1],
        points[observer_idx],
        groups[observer_idx],
        s=40,
        alpha=0.95,
        edgecolors="k",
        linewidths=0.4,
    )
    axes[1].set_title("observers (k)")

    scatter_by_group(axes[2], points, groups, s=6, alpha=0.08, edgecolors="none")
    if len(idle):
        axes[2].scatter(
            points[idle, 0],
            points[idle, 1],
            c="0.7",
            s=22,
            alpha=0.8,
            edgecolors="none",
            label="idle",
            zorder=2,
        )
    scatter_by_group(
        axes[2],
        points[observer_idx[active]],
        groups[observer_idx[active]],
        s=50,
        alpha=0.95,
        edgecolors="k",
        linewidths=0.4,
        zorder=3,
    )
    axes[2].set_title("active observers")

    for ax in axes:
        ax.set_aspect("equal")
        # ax.legend(loc="upper right", fontsize=8)

    fig.tight_layout()
    if out:
        fig.savefig(out, dpi=150)
        print(f"wrote {out}", file=sys.stderr)
    if show:
        plt.show()
    else:
        plt.close(fig)


def main() -> None:
    args = parse_args()
    rng = np.random.default_rng(args.seed)

    points, groups = make_population(args.n, args.p1, args.p2, rng)
    n1 = int((groups == 1).sum())
    n2 = int((groups == 2).sum())

    observer_idx = sample_observers(args.n, groups, args.k, args.p1, args.p2, rng)
    obs_g = groups[observer_idx]
    k1 = int((obs_g == 1).sum())
    k2 = int((obs_g == 2).sum())

    counts = accumulate_hits(points, groups, observer_idx, args.x, args.p1, args.p2)
    active = active_mask(counts, args.rho)
    a1 = int((obs_g[active] == 1).sum())
    a2 = int((obs_g[active] == 2).sum())

    n_active = int(active.sum())
    print(
        f"p1={args.p1} p2={args.p2} n={args.n} k={args.k} x={args.x} rho={args.rho}"
    )
    print(f"population:  n1={n1} n2={n2}  share1={n1 / args.n:.3f} share2={n2 / args.n:.3f}")
    print(f"observers:   k1={k1} k2={k2}")
    print(f"active:      a1={a1} a2={a2}  n_active={n_active} k_idle={args.k - n_active}")

    out = args.out
    if out is None and not args.show:
        out = str(Path(__file__).with_name("active_observers.png"))

    plot(points, groups, observer_idx, counts, active, out, args.show)


if __name__ == "__main__":
    main()
