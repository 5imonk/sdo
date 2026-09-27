"""Synthetic 2D point clouds for cluster-shape experiments."""

from __future__ import annotations

from functools import partial
from typing import Any, Callable, Dict, Optional

import numpy as np


DatasetFn = Callable[..., np.ndarray]

# Archimedean spiral path length for turns=2.5, r in [0,1] ≈ 7.98
SPIRAL_PATH_LENGTH = 8.0

RING_PRESETS = {
    "ring_thick": 0.25,
    "ring_mid": 0.55,
    "ring_thin": 0.85,
}

# Arm width (Gaussian σ) for thickness-series presets; turns fixed at 2.5.
SPIRAL_THICKNESS_PRESETS = {
    "spiral_thick": 0.08,
    "spiral_mid": 0.04,
    "spiral_thin": 0.02,
}

# Windings to outer radius 1 for turns-series presets; thickness = thin (0.02).
SPIRAL_TURNS_PRESETS = {
    "spiral_tight": 4.0,
    "spiral_loose": 1.2,
}

SPIRAL_DEFAULT_TURNS = 2.5
SPIRAL_DEFAULT_THICKNESS = 0.04
SPIRAL_TURNS_SERIES_THICKNESS = SPIRAL_THICKNESS_PRESETS["spiral_thin"]


def _add_noise(xy: np.ndarray, rng: np.random.Generator, frac: float = 0.02, scale: float = 0.15) -> np.ndarray:
    n = xy.shape[0]
    n_noise = max(0, int(round(frac * n)))
    if n_noise == 0:
        return xy
    lo = xy.min(axis=0) - scale
    hi = xy.max(axis=0) + scale
    noise = rng.uniform(lo, hi, size=(n_noise, 2))
    return np.vstack([xy, noise])


def make_disk(n: int = 1000, rng: np.random.Generator | None = None, radius: float = 1.0) -> np.ndarray:
    rng = rng or np.random.default_rng(0)
    return _add_noise(_uniform_disk(n, rng, radius), rng)


def _uniform_disk(n: int, rng: np.random.Generator, radius: float) -> np.ndarray:
    pts = []
    while len(pts) < n:
        cand = rng.uniform(-radius, radius, size=(n, 2))
        mask = np.sum(cand * cand, axis=1) <= radius * radius
        pts.append(cand[mask])
    return np.vstack(pts)[:n]


def make_ellipse(
    n: int = 1000,
    rng: np.random.Generator | None = None,
    a: float = 2.0,
    b: float = 0.5,
) -> np.ndarray:
    rng = rng or np.random.default_rng(0)
    pts = []
    while len(pts) < n:
        cand = rng.uniform(-a, a, size=(n, 2))
        mask = (cand[:, 0] / a) ** 2 + (cand[:, 1] / b) ** 2 <= 1.0
        pts.append(cand[mask])
    return _add_noise(np.vstack(pts)[:n], rng)


def make_ring(
    n: int = 1000,
    rng: np.random.Generator | None = None,
    r_inner: float = 0.55,
    r_outer: float = 1.0,
    inner_ratio: Optional[float] = None,
) -> np.ndarray:
    """Annulus. If inner_ratio is set, r_inner = inner_ratio * r_outer."""
    rng = rng or np.random.default_rng(0)
    if inner_ratio is not None:
        r_inner = float(inner_ratio) * r_outer
    r_inner = max(0.0, min(r_inner, r_outer * 0.999))
    pts = []
    while len(pts) < n:
        cand = rng.uniform(-r_outer, r_outer, size=(n, 2))
        r2 = np.sum(cand * cand, axis=1)
        mask = (r2 >= r_inner * r_inner) & (r2 <= r_outer * r_outer)
        pts.append(cand[mask])
    xy = np.vstack(pts)[:n]
    return _add_noise(xy, rng)


def make_spiral(
    n: int = 1000,
    rng: np.random.Generator | None = None,
    turns: float = SPIRAL_DEFAULT_TURNS,
    thickness: float = SPIRAL_DEFAULT_THICKNESS,
    noise: Optional[float] = None,
) -> np.ndarray:
    """Archimedean spiral to outer radius 1.

    ``turns``: windings before r=1 (fewer → spirals away faster).
    ``thickness``: Gaussian arm width (σ). ``noise`` is an alias for thickness.
    """
    rng = rng or np.random.default_rng(0)
    if noise is not None:
        thickness = float(noise)
    turns = max(float(turns), 1e-6)
    thickness = max(float(thickness), 0.0)
    t = rng.uniform(0.0, turns * 2 * np.pi, size=n)
    r = t / (turns * 2 * np.pi)
    xy = np.column_stack([r * np.cos(t), r * np.sin(t)])
    xy += rng.normal(0.0, thickness, size=xy.shape)
    return _add_noise(xy, rng, frac=0.01)


def make_line(
    n: int = 1000,
    rng: np.random.Generator | None = None,
    length: float = SPIRAL_PATH_LENGTH,
    width: float = 0.05,
) -> np.ndarray:
    """Thin line with path length matched to the default spiral (~8)."""
    rng = rng or np.random.default_rng(0)
    x = rng.uniform(-length / 2, length / 2, size=n)
    y = rng.normal(0.0, width, size=n)
    xy = np.column_stack([x, y])
    return _add_noise(xy, rng, frac=0.01, scale=0.1)


def make_two_blobs(
    n: int = 1000,
    rng: np.random.Generator | None = None,
    separation: float = 3.0,
    radius: float = 0.7,
) -> np.ndarray:
    rng = rng or np.random.default_rng(0)
    n1 = n // 2
    n2 = n - n1
    a = _uniform_disk(n1, rng, radius) + np.array([-separation / 2, 0.0])
    b = _uniform_disk(n2, rng, radius) + np.array([separation / 2, 0.0])
    return _add_noise(np.vstack([a, b]), rng)


def make_clustered(
    n: int = 1000,
    rng: np.random.Generator | None = None,
    n_modes: int = 5,
) -> np.ndarray:
    """Several tight Gaussians inside a shared region (uneven density)."""
    rng = rng or np.random.default_rng(0)
    centers = rng.uniform(-0.8, 0.8, size=(n_modes, 2))
    weights = rng.dirichlet(np.ones(n_modes))
    counts = rng.multinomial(n, weights)
    parts = []
    for c, m in zip(centers, counts):
        if m == 0:
            continue
        parts.append(rng.normal(c, 0.12, size=(m, 2)))
    xy = np.vstack(parts)
    return _add_noise(xy, rng)


def make_uniform_square(
    n: int = 1000,
    rng: np.random.Generator | None = None,
    side: float = 2.0,
) -> np.ndarray:
    rng = rng or np.random.default_rng(0)
    xy = rng.uniform(-side / 2, side / 2, size=(n, 2))
    return _add_noise(xy, rng, frac=0.01)


DATASETS: Dict[str, DatasetFn] = {
    "disk": make_disk,
    "ellipse": make_ellipse,
    "ring": make_ring,
    "ring_thick": partial(make_ring, inner_ratio=RING_PRESETS["ring_thick"]),
    "ring_mid": partial(make_ring, inner_ratio=RING_PRESETS["ring_mid"]),
    "ring_thin": partial(make_ring, inner_ratio=RING_PRESETS["ring_thin"]),
    "spiral": make_spiral,
    "spiral_thick": partial(
        make_spiral,
        turns=SPIRAL_DEFAULT_TURNS,
        thickness=SPIRAL_THICKNESS_PRESETS["spiral_thick"],
    ),
    "spiral_mid": partial(
        make_spiral,
        turns=SPIRAL_DEFAULT_TURNS,
        thickness=SPIRAL_THICKNESS_PRESETS["spiral_mid"],
    ),
    "spiral_thin": partial(
        make_spiral,
        turns=SPIRAL_DEFAULT_TURNS,
        thickness=SPIRAL_THICKNESS_PRESETS["spiral_thin"],
    ),
    "spiral_tight": partial(
        make_spiral,
        turns=SPIRAL_TURNS_PRESETS["spiral_tight"],
        thickness=SPIRAL_TURNS_SERIES_THICKNESS,
    ),
    "spiral_loose": partial(
        make_spiral,
        turns=SPIRAL_TURNS_PRESETS["spiral_loose"],
        thickness=SPIRAL_TURNS_SERIES_THICKNESS,
    ),
    "line": make_line,
    # "two_blobs": make_two_blobs,
    # "clustered": make_clustered,
    "uniform_square": make_uniform_square,
}


def get_dataset(
    name: str,
    n: int = 1000,
    seed: int = 0,
    **kwargs: Any,
) -> np.ndarray:
    if name not in DATASETS:
        raise KeyError(f"unknown dataset {name!r}; choose from {sorted(DATASETS)}")
    rng = np.random.default_rng(seed)
    return DATASETS[name](n, rng, **kwargs)
