#!/usr/bin/env python3
"""IPW observer sampling + SDO-style active set on two 2D Gaussians.

Population mix follows p1 : p2. Observers are drawn with likelihood 1/p_g so
both groups appear equally often in expectation. Hits are scored with 1/p_g.
Active observers are the top (k - floor(rho * k)) by that score.

After the initial model, m resampling rounds replace p percent of observers
with the worst obs_score/age (age = n per scoring pass, unweighted).
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

import matplotlib.pyplot as plt
import numpy as np

GROUP_COLORS = {1: "#1f77b4", 2: "#d62728"}
GROUP_LOCS = {1: (-3.0, 0.0), 2: (3.0, 0.0)}
GROUP_SCALE = 0.35


def parse_args() -> argparse.Namespace:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--n", type=int, default=5000, help="population size")
    p.add_argument("--p1", type=float, default=0.8, help="group-1 share / IPW weight")
    p.add_argument("--p2", type=float, default=0.2, help="group-2 share / IPW weight")
    p.add_argument("--k", type=int, default=50, help="observer model size")
    p.add_argument("--x", type=int, default=3, help="nearest observers per hit")
    p.add_argument("--rho", type=float, default=0.2, help="idle fraction, in [0, 1)")
    p.add_argument("--m", type=int, default=10, help="resampling rounds after the initial step")
    p.add_argument(
        "--p",
        type=float,
        default=25.0,
        help="percent of observers replaced each round, in [0, 100]",
    )
    p.add_argument(
        "--seed",
        type=int,
        default=None,
        help="RNG seed (random if omitted)",
    )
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

    g1 = rng.normal(loc=GROUP_LOCS[1], scale=GROUP_SCALE, size=(n1, 2))
    g2 = rng.normal(loc=GROUP_LOCS[2], scale=GROUP_SCALE, size=(n2, 2))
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


def generate_observers(count: int, rng: np.random.Generator) -> tuple[np.ndarray, np.ndarray]:
    """Fresh IPW-equivalent draws: P(g)=1/2, then N(mu_g, scale)."""
    if count < 0:
        raise ValueError("count must be non-negative")
    if count == 0:
        return np.empty((0, 2)), np.empty(0, dtype=int)
    obs_g = rng.integers(1, 3, size=count)
    obs_xy = np.empty((count, 2))
    for g, loc in GROUP_LOCS.items():
        mask = obs_g == g
        n_g = int(mask.sum())
        if n_g:
            obs_xy[mask] = rng.normal(loc=loc, scale=GROUP_SCALE, size=(n_g, 2))
    return obs_xy, obs_g


def accumulate_hits(
    points: np.ndarray,
    groups: np.ndarray,
    obs_xy: np.ndarray,
    x: int,
    p1: float,
    p2: float,
) -> np.ndarray:
    """Each point contributes 1/p_g to its x nearest observers (Euclidean)."""
    k = len(obs_xy)
    if x < 1 or x > k:
        raise ValueError(f"x={x} must be in [1, k={k}]")

    diff = points[:, None, :] - obs_xy[None, :, :]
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


def worst_slots(obs_score: np.ndarray, age: np.ndarray, n_replace: int) -> np.ndarray:
    """n_replace slots with lowest obs_score/age (tie: smaller index)."""
    k = len(obs_score)
    n_replace = min(max(n_replace, 0), k)
    if n_replace == 0:
        return np.empty(0, dtype=int)
    quality = obs_score / age
    order = np.lexsort((np.arange(k), quality))
    return order[:n_replace]


def n_replace_from_percent(p: float, k: int) -> int:
    if not (0.0 <= p <= 100.0):
        raise ValueError("p must be in [0, 100]")
    return int(min(max(round(p / 100.0 * k), 0), k))


def scatter_by_group(ax, points: np.ndarray, groups: np.ndarray, **kwargs) -> None:
    for g, color in GROUP_COLORS.items():
        mask = groups == g
        ax.scatter(points[mask, 0], points[mask, 1], c=color, label=f"group {g}", **kwargs)


def plot_row(
    axes_row,
    points: np.ndarray,
    groups: np.ndarray,
    obs_xy: np.ndarray,
    obs_g: np.ndarray,
    active: np.ndarray,
    row_title: str,
) -> None:
    idle = obs_xy[~active]
    scatter_by_group(axes_row[0], points, groups, s=8, alpha=0.35, edgecolors="none")
    axes_row[0].set_title(f"{row_title}: population")

    scatter_by_group(axes_row[1], points, groups, s=6, alpha=0.12, edgecolors="none")
    scatter_by_group(
        axes_row[1],
        obs_xy,
        obs_g,
        s=40,
        alpha=0.95,
        edgecolors="k",
        linewidths=0.4,
    )
    axes_row[1].set_title(f"{row_title}: observers (k)")

    scatter_by_group(axes_row[2], points, groups, s=6, alpha=0.08, edgecolors="none")
    if len(idle):
        axes_row[2].scatter(
            idle[:, 0],
            idle[:, 1],
            c="0.7",
            s=22,
            alpha=0.8,
            edgecolors="none",
            label="idle",
            zorder=2,
        )
    scatter_by_group(
        axes_row[2],
        obs_xy[active],
        obs_g[active],
        s=50,
        alpha=0.95,
        edgecolors="k",
        linewidths=0.4,
        zorder=3,
    )
    axes_row[2].set_title(f"{row_title}: active observers")

    for ax in axes_row:
        ax.set_aspect("equal")


def plot_steps(
    points: np.ndarray,
    groups: np.ndarray,
    snapshots: list[tuple[np.ndarray, np.ndarray, np.ndarray]],
    out: str | None,
    show: bool,
) -> None:
    n_steps = len(snapshots)
    fig, axes = plt.subplots(n_steps, 3, figsize=(12, 4 * n_steps), sharex=True, sharey=True)
    if n_steps == 1:
        axes = np.expand_dims(axes, axis=0)

    for t, (obs_xy, obs_g, active) in enumerate(snapshots):
        title = "t=0 (initial)" if t == 0 else f"t={t}"
        plot_row(axes[t], points, groups, obs_xy, obs_g, active, title)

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
    if args.m < 0:
        raise ValueError("m must be non-negative")
    seed = args.seed
    if seed is None:
        seed = int(np.random.SeedSequence().generate_state(1)[0])
    rng = np.random.default_rng(seed)

    points, groups = make_population(args.n, args.p1, args.p2, rng)
    n = len(points)
    n1 = int((groups == 1).sum())
    n2 = int((groups == 2).sum())
    n_replace = n_replace_from_percent(args.p, args.k)

    idx = sample_observers(n, groups, args.k, args.p1, args.p2, rng)
    obs_xy = points[idx].copy()
    obs_g = groups[idx].copy()
    obs_score = np.zeros(args.k, dtype=float)
    age = np.zeros(args.k, dtype=float)

    print(
        f"p1={args.p1} p2={args.p2} n={n} k={args.k} x={args.x} "
        f"rho={args.rho} m={args.m} p={args.p} n_replace={n_replace} seed={seed}"
    )
    print(f"population:  n1={n1} n2={n2}  share1={n1 / n:.3f} share2={n2 / n:.3f}")

    snapshots: list[tuple[np.ndarray, np.ndarray, np.ndarray]] = []

    def record(t: int, n_replaced: int) -> None:
        obs_score[:] += accumulate_hits(points, groups, obs_xy, args.x, args.p1, args.p2)
        age[:] += n
        active = active_mask(obs_score, args.rho)
        k1 = int((obs_g == 1).sum())
        k2 = int((obs_g == 2).sum())
        a1 = int((obs_g[active] == 1).sum())
        a2 = int((obs_g[active] == 2).sum())
        n_active = int(active.sum())
        extra = f"  replaced={n_replaced}" if t > 0 else ""
        print(
            f"t={t}: observers k1={k1} k2={k2}  "
            f"active a1={a1} a2={a2}  n_active={n_active} "
            f"k_idle={args.k - n_active}{extra}"
        )
        snapshots.append((obs_xy.copy(), obs_g.copy(), active.copy()))

    record(0, 0)

    for t in range(1, args.m + 1):
        slots = worst_slots(obs_score, age, n_replace)
        n_replaced = len(slots)
        if n_replaced:
            new_xy, new_g = generate_observers(n_replaced, rng)
            obs_xy[slots] = new_xy
            obs_g[slots] = new_g
            obs_score[slots] = 0.0
            age[slots] = 0.0
        record(t, n_replaced)

    out = args.out
    if out is None and not args.show:
        out = str(Path(__file__).with_name("active_observers.png"))

    plot_steps(points, groups, snapshots, out, args.show)


if __name__ == "__main__":
    main()
