"""Shape and distribution metrics for observer clusters."""

from __future__ import annotations

from typing import Any, Dict, Optional

import numpy as np
from scipy.spatial import ConvexHull, Voronoi, cKDTree

try:
    import alphashape
    from shapely.geometry import MultiPoint, Point
    from shapely.ops import unary_union

    HAS_ALPHASHAPE = True
except ImportError:  # pragma: no cover
    HAS_ALPHASHAPE = False
    alphashape = None  # type: ignore
    MultiPoint = Point = unary_union = None  # type: ignore


def _geo_mean(values: list[float], weights: Optional[list[float]] = None) -> float:
    vals = np.asarray(values, dtype=np.float64)
    vals = np.clip(vals, 1e-12, None)
    if weights is None:
        return float(np.exp(np.mean(np.log(vals))))
    w = np.asarray(weights, dtype=np.float64)
    w = w / w.sum()
    return float(np.exp(np.sum(w * np.log(vals))))


def pca_aspect_ratio(xy: np.ndarray) -> float:
    if xy.shape[0] < 2:
        return 0.0
    cov = np.cov(xy.T)
    if cov.ndim == 0:
        return 0.0
    eig = np.linalg.eigvalsh(cov)
    eig = np.sort(np.maximum(eig, 0.0))
    if eig[-1] <= 1e-15:
        return 0.0
    return float(np.sqrt(eig[-2] / eig[-1])) if eig.shape[0] >= 2 else 0.0


def knn_local_score(xy: np.ndarray, q: int = 5) -> float:
    n = xy.shape[0]
    if n < 2:
        return 0.0
    q_eff = min(q, n - 1)
    tree = cKDTree(xy)
    dists, _ = tree.query(xy, k=q_eff + 1)
    if q_eff == 1:
        d_i = dists[:, 1]
    else:
        d_i = dists[:, 1:].mean(axis=1)
    mean = float(np.mean(d_i))
    if mean <= 1e-15:
        return 1.0
    cv = float(np.std(d_i) / mean)
    return float(1.0 / (1.0 + cv))


def _alpha_from_points(xy: np.ndarray, chi: int, c: float = 1.5) -> float:
    n = xy.shape[0]
    if n < 3:
        return 0.0
    chi_eff = max(1, min(chi, n - 1))
    tree = cKDTree(xy)
    d, _ = tree.query(xy, k=chi_eff + 1)
    if chi_eff == 1:
        d_chi = d[:, 1]
    else:
        d_chi = d[:, chi_eff]
    med = float(np.median(d_chi))
    return c * med if med > 0 else 0.0


def reconstruct_shape(xy: np.ndarray, chi: int = 5, alpha_scale: float = 0.75):
    """Return a Shapely geometry S (alpha shape or convex hull fallback).

    ``alpha_scale`` controls the circumradius threshold
    ``R = alpha_scale * median(d_chi)``. The ``alphashape`` package takes
    ``alpha = 1/R`` (larger alpha → tighter shape that can keep holes).
    """
    if xy.shape[0] < 3:
        return None
    if not HAS_ALPHASHAPE:
        try:
            hull = ConvexHull(xy)
            return MultiPoint(xy[hull.vertices]).convex_hull
        except Exception:
            return None

    radius = _alpha_from_points(xy, chi, c=alpha_scale)
    try:
        if radius > 1e-12:
            shape = alphashape.alphashape(xy, 1.0 / radius)
        else:
            shape = alphashape.alphashape(xy, 0.0)
    except Exception:
        shape = None

    if shape is None or shape.is_empty:
        try:
            return MultiPoint([tuple(p) for p in xy]).convex_hull
        except Exception:
            return None
    # Prefer largest polygon if MultiPolygon.
    if shape.geom_type == "MultiPolygon":
        shape = max(shape.geoms, key=lambda g: g.area)
    if shape.geom_type == "GeometryCollection":
        polys = [g for g in shape.geoms if g.geom_type in ("Polygon", "MultiPolygon")]
        if not polys:
            return MultiPoint([tuple(p) for p in xy]).convex_hull
        shape = unary_union(polys)
        if shape.geom_type == "MultiPolygon":
            shape = max(shape.geoms, key=lambda g: g.area)
    if shape.area <= 0:
        return MultiPoint([tuple(p) for p in xy]).convex_hull
    return shape


def solidity_and_circularity(shape) -> tuple[float, float]:
    if shape is None or shape.is_empty or shape.area <= 0:
        return 0.0, 0.0
    area = float(shape.area)
    peri = float(shape.length)
    hull = shape.convex_hull
    hull_area = float(hull.area) if hull.area > 0 else area
    solidity = float(np.clip(area / hull_area, 0.0, 1.0))
    if peri <= 1e-15:
        circ = 0.0
    else:
        circ = float(np.clip(4.0 * np.pi * area / (peri * peri), 0.0, 1.0))
    return solidity, circ


def empty_space_coverage(
    xy: np.ndarray,
    shape,
    n_probe: int = 2000,
    rng: Optional[np.random.Generator] = None,
) -> float:
    """C_coverage = exp(-Q95(empty) / median_knn)."""
    if shape is None or shape.is_empty or xy.shape[0] < 2:
        return 0.0
    rng = rng or np.random.default_rng(0)
    minx, miny, maxx, maxy = shape.bounds
    if maxx <= minx or maxy <= miny:
        return 0.0

    probes = []
    # Rejection sample inside S.
    attempts = 0
    target = n_probe
    while len(probes) < target and attempts < target * 50:
        batch = min(target * 4, 5000)
        cand = np.column_stack(
            [
                rng.uniform(minx, maxx, size=batch),
                rng.uniform(miny, maxy, size=batch),
            ]
        )
        for p in cand:
            if shape.contains(Point(float(p[0]), float(p[1]))):
                probes.append(p)
                if len(probes) >= target:
                    break
        attempts += batch
    if len(probes) < 10:
        return 0.0
    probes_arr = np.asarray(probes[:target])
    tree = cKDTree(xy)
    empty, _ = tree.query(probes_arr, k=1)
    q95 = float(np.quantile(empty, 0.95))

    d_nn, _ = tree.query(xy, k=2)
    med_knn = float(np.median(d_nn[:, 1]))
    if med_knn <= 1e-15:
        return 0.0
    return float(np.exp(-q95 / med_knn))


def voronoi_area_cv(xy: np.ndarray, shape) -> float:
    """Coefficient of variation of Voronoi cell areas clipped to S. Lower is better."""
    if shape is None or xy.shape[0] < 4:
        return float("nan")
    try:
        vor = Voronoi(xy)
    except Exception:
        return float("nan")

    areas = []
    from shapely.geometry import Polygon

    for i, region_idx in enumerate(vor.point_region):
        region = vor.regions[region_idx]
        if not region or -1 in region:
            continue
        verts = vor.vertices[region]
        try:
            poly = Polygon(verts)
            if not poly.is_valid:
                poly = poly.buffer(0)
            clipped = poly.intersection(shape)
            a = float(clipped.area)
            if a > 0:
                areas.append(a)
        except Exception:
            continue
    if len(areas) < 2:
        return float("nan")
    mean = float(np.mean(areas))
    if mean <= 1e-15:
        return float("nan")
    return float(np.std(areas) / mean)


def component_metrics(
    xy: np.ndarray,
    *,
    chi: int,
    n_active_total: int,
    n_components: int,
    component_size: int,
    alpha_scale: float = 0.75,
    knn_q: int = 5,
    gamma: float = 1.0,
    seed: int = 0,
) -> Dict[str, Any]:
    """Compute shape/distribution scores for one connected component."""
    out: Dict[str, Any] = {
        "n_observers": int(xy.shape[0]),
        "component_size": int(component_size),
        "n_components": int(n_components),
        "lcc_ratio": float(component_size / n_active_total) if n_active_total else 0.0,
        "solidity": 0.0,
        "circularity": 0.0,
        "pca_iso": 0.0,
        "c_local": 0.0,
        "c_coverage": 0.0,
        "voronoi_cv": float("nan"),
        "h_shape": 0.0,
        "h_distribution": 0.0,
        "h": 0.0,
    }
    if xy.shape[0] < 3:
        return out

    shape = reconstruct_shape(xy, chi=chi, alpha_scale=alpha_scale)
    solidity, circ = solidity_and_circularity(shape)
    pca = pca_aspect_ratio(xy)
    c_local = knn_local_score(xy, q=knn_q)
    rng = np.random.default_rng(seed)
    c_cov = empty_space_coverage(xy, shape, rng=rng)
    v_cv = voronoi_area_cv(xy, shape)

    lcc = out["lcc_ratio"]
    h_shape = _geo_mean([solidity, circ, pca])
    h_dist = _geo_mean([c_local, c_cov])
    # Weighted geo mean of shape+dist, multiplied by LCC^gamma.
    core = _geo_mean(
        [solidity, circ, pca, c_local, c_cov],
        weights=[0.20, 0.20, 0.15, 0.20, 0.25],
    )
    h = (lcc**gamma) * core

    out.update(
        {
            "solidity": solidity,
            "circularity": circ,
            "pca_iso": pca,
            "c_local": c_local,
            "c_coverage": c_cov,
            "voronoi_cv": v_cv,
            "h_shape": h_shape,
            "h_distribution": h_dist,
            "h": h,
        }
    )
    return out
