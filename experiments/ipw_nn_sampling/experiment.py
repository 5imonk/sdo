#!/usr/bin/env python3
"""NN-IPW observer sampling when group shares p1, p2 are unknown.

t=0 draws k observers uniformly from the population. Local p_hat for a point is
x/k in a cold start, otherwise the mean raw_score/age of scored x-NN observers.
Sampling of replacements is P ∝ 1/p_hat from the remaining population. Hits
add +1 to raw_score and +1/p_hat to ipw_score. The active set uses ipw_score.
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
P_HAT_EPS = 1e-12


def parse_args() -> argparse.Namespace:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--n", type=int, default=5000, help="population size")
    p.add_argument(
        "--p1",
        type=float,
        default=0.8,
        help="true group-1 share (population only; unused for sampling/scoring)",
    )
    p.add_argument(
        "--p2",
        type=float,
        default=0.2,
        help="true group-2 share (population only; unused for sampling/scoring)",
    )
    p.add_argument("--k", type=int, default=50, help="observer model size")
    p.add_argument("--x", type=int, default=3, help="nearest observers per hit / p_hat")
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


def nearest_observers(points: np.ndarray, obs_xy: np.ndarray, x: int) -> np.ndarray:
    """For each point, indices of its x nearest observers (Euclidean)."""
    k = len(obs_xy)
    if x < 1 or x > k:
        raise ValueError(f"x={x} must be in [1, k={k}]")
    diff = points[:, None, :] - obs_xy[None, :, :]
    d2 = np.sum(diff * diff, axis=2)
    return np.argpartition(d2, kth=x - 1, axis=1)[:, :x]


def estimate_p_hat(
    nearest: np.ndarray,
    raw_score: np.ndarray,
    age: np.ndarray,
    query_raw: np.ndarray,
    x: int,
) -> np.ndarray:
    """p_hat per query: x/k if fully cold, else mean raw/age of scored neighbors."""
    k = len(raw_score)
    n_q = len(nearest)
    nn_raw = raw_score[nearest]
    nn_age = age[nearest]
    has_nn_score = nn_raw > 0.0
    quality = np.divide(nn_raw, nn_age, out=np.zeros_like(nn_raw), where=nn_age > 0.0)
    sum_q = np.where(has_nn_score, quality, 0.0).sum(axis=1)
    n_scored_nn = has_nn_score.sum(axis=1)

    all_obs_cold = bool(np.all(raw_score == 0.0))
    cold = all_obs_cold & (query_raw == 0.0)

    p_hat = np.empty(n_q, dtype=float)
    p_hat[cold] = x / k

    not_cold = ~cold
    global_scored = raw_score > 0.0
    if np.any(global_scored):
        global_mean = float((raw_score[global_scored] / age[global_scored]).mean())
    else:
        global_mean = x / k

    use_nn = not_cold & (n_scored_nn > 0)
    use_global = not_cold & (n_scored_nn == 0)
    p_hat[use_nn] = sum_q[use_nn] / n_scored_nn[use_nn]
    p_hat[use_global] = global_mean
    return np.maximum(p_hat, P_HAT_EPS)


def query_raw_for_points(n: int, obs_idx: np.ndarray, raw_score: np.ndarray) -> np.ndarray:
    query_raw = np.zeros(n, dtype=float)
    query_raw[obs_idx] = raw_score
    return query_raw


def accumulate_hits(
    points: np.ndarray,
    obs_xy: np.ndarray,
    obs_idx: np.ndarray,
    raw_score: np.ndarray,
    age: np.ndarray,
    x: int,
) -> tuple[np.ndarray, np.ndarray]:
    """Frozen raw/age → +1 raw hits and +1/p_hat IPW hits on x nearest observers."""
    k = len(obs_xy)
    nearest = nearest_observers(points, obs_xy, x)
    query_raw = query_raw_for_points(len(points), obs_idx, raw_score)
    p_hat = estimate_p_hat(nearest, raw_score, age, query_raw, x)

    raw_delta = np.zeros(k, dtype=float)
    ipw_delta = np.zeros(k, dtype=float)
    np.add.at(raw_delta, nearest.ravel(), 1.0)
    np.add.at(ipw_delta, nearest.ravel(), np.repeat(1.0 / p_hat, x))
    return raw_delta, ipw_delta


def population_p_hat(
    points: np.ndarray,
    obs_xy: np.ndarray,
    obs_idx: np.ndarray,
    raw_score: np.ndarray,
    age: np.ndarray,
    x: int,
) -> np.ndarray:
    nearest = nearest_observers(points, obs_xy, x)
    query_raw = query_raw_for_points(len(points), obs_idx, raw_score)
    return estimate_p_hat(nearest, raw_score, age, query_raw, x)


def sample_replacements(
    n: int,
    points: np.ndarray,
    obs_xy: np.ndarray,
    obs_idx: np.ndarray,
    raw_score: np.ndarray,
    age: np.ndarray,
    x: int,
    n_replace: int,
    rng: np.random.Generator,
) -> np.ndarray:
    """Draw n_replace unused population indices with P ∝ 1/p_hat."""
    n_replace = min(max(n_replace, 0), n - len(obs_idx))
    if n_replace == 0:
        return np.empty(0, dtype=int)
    used = np.zeros(n, dtype=bool)
    used[obs_idx] = True
    candidates = np.flatnonzero(~used)
    cand_xy = points[candidates]
    nearest = nearest_observers(cand_xy, obs_xy, x)
    query_raw = np.zeros(len(candidates), dtype=float)
    p_hat = estimate_p_hat(nearest, raw_score, age, query_raw, x)
    weights = 1.0 / p_hat
    probs = weights / weights.sum()
    pick = rng.choice(len(candidates), size=n_replace, replace=False, p=probs)
    return candidates[pick]


def active_mask(counts: np.ndarray, rho: float) -> np.ndarray:
    """SDO: k_idle = floor(rho * k); highest ipw scores (tie: smaller index) are active."""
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
    """n_replace slots with lowest ipw_score/age (tie: smaller index)."""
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
    if args.k > args.n:
        raise ValueError(f"k={args.k} exceeds population n={args.n}")
    seed = args.seed
    if seed is None:
        seed = int(np.random.SeedSequence().generate_state(1)[0])
    rng = np.random.default_rng(seed)

    points, groups = make_population(args.n, args.p1, args.p2, rng)
    n = len(points)
    n1 = int((groups == 1).sum())
    n2 = int((groups == 2).sum())
    n_replace = n_replace_from_percent(args.p, args.k)

    obs_idx = rng.choice(n, size=args.k, replace=False)
    obs_xy = points[obs_idx].copy()
    obs_g = groups[obs_idx].copy()
    raw_score = np.zeros(args.k, dtype=float)
    ipw_score = np.zeros(args.k, dtype=float)
    age = np.zeros(args.k, dtype=float)

    print(
        f"p1={args.p1} p2={args.p2} n={n} k={args.k} x={args.x} "
        f"rho={args.rho} m={args.m} p={args.p} n_replace={n_replace} seed={seed}"
    )
    print(f"population:  n1={n1} n2={n2}  share1={n1 / n:.3f} share2={n2 / n:.3f}")

    snapshots: list[tuple[np.ndarray, np.ndarray, np.ndarray]] = []

    def record(t: int, n_replaced: int) -> None:
        raw_delta, ipw_delta = accumulate_hits(
            points, obs_xy, obs_idx, raw_score, age, args.x
        )
        raw_score[:] += raw_delta
        ipw_score[:] += ipw_delta
        age[:] += n
        active = active_mask(ipw_score, args.rho)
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
        slots = worst_slots(ipw_score, age, n_replace)
        n_replaced = len(slots)
        if n_replaced:
            ph = population_p_hat(points, obs_xy, obs_idx, raw_score, age, args.x)
            print(
                f"t={t} p_hat: mean={ph.mean():.6g} min={ph.min():.6g} "
                f"max={ph.max():.6g}"
            )
            new_idx = sample_replacements(
                n,
                points,
                obs_xy,
                obs_idx,
                raw_score,
                age,
                args.x,
                n_replaced,
                rng,
            )
            obs_idx[slots] = new_idx
            obs_xy[slots] = points[new_idx]
            obs_g[slots] = groups[new_idx]
            raw_score[slots] = 0.0
            ipw_score[slots] = 0.0
            age[slots] = 0.0
        record(t, n_replaced)

    out = args.out
    if out is None and not args.show:
        out = str(Path(__file__).with_name("nn_active_observers.png"))

    plot_steps(points, groups, snapshots, out, args.show)


if __name__ == "__main__":
    main()
