"""Shape, distribution, and graph metrics for observer clusters."""

from __future__ import annotations

from typing import Any, Dict, Mapping, Optional, Sequence

import heapq
import numpy as np
from scipy import ndimage, stats
from scipy.sparse.csgraph import minimum_spanning_tree
from scipy.spatial import ConvexHull, Voronoi, cKDTree, distance

try:
    import alphashape
    from shapely.geometry import MultiPoint, Point, Polygon
    from shapely.ops import unary_union

    HAS_ALPHASHAPE = True
except ImportError:  # pragma: no cover
    HAS_ALPHASHAPE = False
    alphashape = None  # type: ignore
    MultiPoint = Point = Polygon = unary_union = None  # type: ignore


def _geo_mean(values: list[float], weights: Optional[list[float]] = None) -> float:
    vals = np.asarray(values, dtype=np.float64)
    vals = np.clip(vals, 1e-12, None)
    if weights is None:
        return float(np.exp(np.mean(np.log(vals))))
    w = np.asarray(weights, dtype=np.float64)
    w = w / w.sum()
    return float(np.exp(np.sum(w * np.log(vals))))


def _cv_score(values: np.ndarray) -> float:
    """Map CV to score in (0,1]: 1/(1+CV)."""
    values = np.asarray(values, dtype=np.float64)
    if values.size < 2:
        return 1.0 if values.size == 1 else 0.0
    mean = float(np.mean(values))
    if mean <= 1e-15:
        return 1.0
    cv = float(np.std(values) / mean)
    return float(1.0 / (1.0 + cv))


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
    return _cv_score(d_i)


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
    """Return a Shapely geometry S (alpha shape or convex hull fallback)."""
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


def solidity_circularity_perimeter(shape) -> tuple[float, float, float]:
    """Solidity, circularity, perimeter convexity."""
    if shape is None or shape.is_empty or shape.area <= 0:
        return 0.0, 0.0, 0.0
    area = float(shape.area)
    peri = float(shape.length)
    hull = shape.convex_hull
    hull_area = float(hull.area) if hull.area > 0 else area
    hull_peri = float(hull.length) if hull.length > 0 else peri
    solidity = float(np.clip(area / hull_area, 0.0, 1.0))
    if peri <= 1e-15:
        circ = 0.0
        per_conv = 0.0
    else:
        circ = float(np.clip(4.0 * np.pi * area / (peri * peri), 0.0, 1.0))
        per_conv = float(np.clip(hull_peri / peri, 0.0, 1.0))
    return solidity, circ, per_conv


def hole_metrics(shape) -> tuple[float, int]:
    """Hole area / hull area and number of interior rings."""
    if shape is None or shape.is_empty:
        return 0.0, 0
    hull = shape.convex_hull
    hull_area = float(hull.area)
    if hull_area <= 1e-15:
        return 0.0, 0

    n_holes = 0
    hole_area = 0.0
    geoms = [shape] if shape.geom_type == "Polygon" else list(getattr(shape, "geoms", []))
    for g in geoms:
        if g.geom_type != "Polygon":
            continue
        for ring in g.interiors:
            n_holes += 1
            try:
                hole_area += float(Polygon(ring).area)
            except Exception:
                continue
    # Also count void between shape and its hull (ring without explicit interior).
    void = max(0.0, hull_area - float(shape.area))
    # Prefer explicit interiors when present; else use hull void.
    if n_holes > 0:
        ratio = float(np.clip(hole_area / hull_area, 0.0, 1.0))
    else:
        ratio = float(np.clip(void / hull_area, 0.0, 1.0))
        # Treat substantial void as a topological hole signal even without interiors.
        if ratio > 0.05:
            n_holes = max(n_holes, 1)
    return ratio, int(n_holes)


def relative_thickness(shape, grid: int = 96) -> float:
    """Median distance-transform / equivalent disk radius."""
    if shape is None or shape.is_empty or shape.area <= 0:
        return 0.0
    minx, miny, maxx, maxy = shape.bounds
    if maxx <= minx or maxy <= miny:
        return 0.0
    xs = np.linspace(minx, maxx, grid)
    ys = np.linspace(miny, maxy, grid)
    dx = (maxx - minx) / max(grid - 1, 1)
    dy = (maxy - miny) / max(grid - 1, 1)
    pixel = max(dx, dy)
    if pixel <= 0:
        return 0.0

    xx, yy = np.meshgrid(xs, ys)
    try:
        from shapely import contains_xy

        mask = contains_xy(shape, xx, yy)
    except Exception:
        mask = np.zeros((grid, grid), dtype=bool)
        for i in range(grid):
            for j in range(grid):
                if shape.contains(Point(float(xx[i, j]), float(yy[i, j]))):
                    mask[i, j] = True
    if not np.any(mask):
        return 0.0

    dist_px = ndimage.distance_transform_edt(mask)
    vals = dist_px[mask] * pixel
    med = float(np.median(vals))
    equiv_r = float(np.sqrt(shape.area / np.pi))
    if equiv_r <= 1e-15:
        return 0.0
    return float(np.clip(med / equiv_r, 0.0, 1.0))


def empty_space_stats(
    xy: np.ndarray,
    shape,
    n_probe: int = 2000,
    rng: Optional[np.random.Generator] = None,
) -> tuple[float, float, np.ndarray]:
    """Return (C_coverage, empty_skew, empty distances)."""
    if shape is None or shape.is_empty or xy.shape[0] < 2:
        return 0.0, 0.0, np.array([])
    rng = rng or np.random.default_rng(0)
    minx, miny, maxx, maxy = shape.bounds
    if maxx <= minx or maxy <= miny:
        return 0.0, 0.0, np.array([])

    probes: list = []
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
        return 0.0, 0.0, np.array([])

    probes_arr = np.asarray(probes[:target])
    tree = cKDTree(xy)
    empty, _ = tree.query(probes_arr, k=1)
    q95 = float(np.quantile(empty, 0.95))
    skew = float(stats.skew(empty, bias=False)) if empty.size >= 3 else 0.0
    if not np.isfinite(skew):
        skew = 0.0

    d_nn, _ = tree.query(xy, k=2)
    med_knn = float(np.median(d_nn[:, 1]))
    if med_knn <= 1e-15:
        return 0.0, skew, empty
    c_cov = float(np.exp(-q95 / med_knn))
    return c_cov, skew, empty


def data_observer_coverage(X_data: np.ndarray, obs_xy: np.ndarray) -> float:
    """C_data_cov = exp(-Q95(dist(data→obs)) / median_obs_knn)."""
    if X_data is None or len(X_data) == 0 or obs_xy.shape[0] < 2:
        return 0.0
    tree = cKDTree(obs_xy)
    d_data, _ = tree.query(X_data, k=1)
    q95 = float(np.quantile(d_data, 0.95))
    d_nn, _ = tree.query(obs_xy, k=2)
    med = float(np.median(d_nn[:, 1]))
    if med <= 1e-15:
        return 0.0
    return float(np.exp(-q95 / med))


def voronoi_area_cv(xy: np.ndarray, shape) -> float:
    if shape is None or xy.shape[0] < 4:
        return float("nan")
    try:
        vor = Voronoi(xy)
    except Exception:
        return float("nan")

    areas = []
    for region_idx in vor.point_region:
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


def degree_regularity(adjacency: Mapping[int, Sequence[int]], nodes: Sequence[int]) -> float:
    if not nodes:
        return 0.0
    degrees = np.array([len(adjacency.get(i, [])) for i in nodes], dtype=np.float64)
    return _cv_score(degrees)


def tortuosity_score(
    xy: np.ndarray,
    nodes: Sequence[int],
    adjacency: Mapping[int, Sequence[int]],
    max_pairs: int = 1500,
    rng: Optional[np.random.Generator] = None,
) -> float:
    """C_tort = 1/(1+max(mean(d_G/d_E)-1, 0)) with weighted shortest paths."""
    n = len(nodes)
    if n < 2:
        return 1.0
    idx_map = {node: i for i, node in enumerate(nodes)}

    # Build undirected edge list with euclidean weights (local indices).
    neighbors: list[list[tuple[int, float]]] = [[] for _ in range(n)]
    for u in nodes:
        ui = idx_map[u]
        for v in adjacency.get(u, []):
            if v not in idx_map or v <= u:
                continue
            vi = idx_map[v]
            w = float(np.linalg.norm(xy[ui] - xy[vi]))
            if w <= 1e-15:
                continue
            neighbors[ui].append((vi, w))
            neighbors[vi].append((ui, w))

    # Dijkstra from each node (n is small, k≈80).
    dist_g = np.full((n, n), np.inf)
    for s in range(n):
        dist_g[s, s] = 0.0
        heap: list[tuple[float, int]] = [(0.0, s)]
        while heap:
            du, u = heapq.heappop(heap)
            if du > dist_g[s, u]:
                continue
            for v, w in neighbors[u]:
                nd = du + w
                if nd < dist_g[s, v]:
                    dist_g[s, v] = nd
                    heapq.heappush(heap, (nd, v))

    rng = rng or np.random.default_rng(0)
    pairs = [(i, j) for i in range(n) for j in range(i + 1, n) if np.isfinite(dist_g[i, j])]
    if not pairs:
        return 0.0
    if len(pairs) > max_pairs:
        choose = rng.choice(len(pairs), size=max_pairs, replace=False)
        pairs = [pairs[int(k)] for k in choose]

    ratios = []
    for i, j in pairs:
        de = float(np.linalg.norm(xy[i] - xy[j]))
        if de <= 1e-15:
            continue
        ratios.append(float(dist_g[i, j] / de))
    if not ratios:
        return 0.0
    t_mean = float(np.mean(ratios))
    return float(1.0 / (1.0 + max(t_mean - 1.0, 0.0)))


def mst_length_score(xy: np.ndarray) -> float:
    n = xy.shape[0]
    if n < 3:
        return 1.0 if n >= 1 else 0.0
    dmat = distance.squareform(distance.pdist(xy))
    mst = minimum_spanning_tree(dmat).toarray()
    lengths = mst[mst > 0]
    if lengths.size < 1:
        return 0.0
    return _cv_score(lengths)


def hit_count_score(counts: Optional[np.ndarray]) -> float:
    if counts is None or len(counts) == 0:
        return 0.0
    return _cv_score(np.asarray(counts, dtype=np.float64))


def component_metrics(
    xy: np.ndarray,
    *,
    chi: int,
    n_active_total: int,
    n_components: int,
    component_size: int,
    adjacency: Optional[Mapping[int, Sequence[int]]] = None,
    nodes: Optional[Sequence[int]] = None,
    X_data: Optional[np.ndarray] = None,
    counts: Optional[np.ndarray] = None,
    alpha_scale: float = 0.75,
    knn_q: int = 5,
    gamma: float = 1.0,
    seed: int = 0,
) -> Dict[str, Any]:
    """Compute shape/distribution/graph scores for one connected component."""
    out: Dict[str, Any] = {
        "n_observers": int(xy.shape[0]),
        "component_size": int(component_size),
        "n_components": int(n_components),
        "lcc_ratio": float(component_size / n_active_total) if n_active_total else 0.0,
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
        "voronoi_cv": float("nan"),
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
    if xy.shape[0] < 3:
        return out

    rng = np.random.default_rng(seed)
    shape = reconstruct_shape(xy, chi=chi, alpha_scale=alpha_scale)
    solidity, circ, per_conv = solidity_circularity_perimeter(shape)
    hole_ratio, n_holes = hole_metrics(shape)
    thickness = relative_thickness(shape)
    pca = pca_aspect_ratio(xy)
    c_local = knn_local_score(xy, q=knn_q)
    c_cov, empty_skew, _ = empty_space_stats(xy, shape, rng=rng)
    v_cv = voronoi_area_cv(xy, shape)
    c_mst = mst_length_score(xy)
    c_data = data_observer_coverage(X_data, xy) if X_data is not None else 0.0
    c_hits = hit_count_score(counts)

    if nodes is None:
        nodes = list(range(xy.shape[0]))
    if adjacency is None:
        adjacency = {i: [] for i in nodes}
    # Remap adjacency if nodes are absolute obs indices but xy is local.
    # Caller should pass adjacency keyed by the same ids as `nodes`, and xy
    # ordered as nodes. Build local index view for tortuosity.
    node_list = list(nodes)
    # xy is expected in the same order as node_list.
    c_degree = degree_regularity(adjacency, node_list)
    c_tort = tortuosity_score(xy, node_list, adjacency, rng=rng)

    lcc = out["lcc_ratio"]
    h_shape = _geo_mean([solidity, circ, pca])
    h_dist = _geo_mean([c_local, c_cov])
    h_graph = _geo_mean([lcc, c_degree, c_tort])
    core = _geo_mean(
        [solidity, circ, pca, c_local, c_cov],
        weights=[0.20, 0.20, 0.15, 0.20, 0.25],
    )
    h = (lcc**gamma) * core

    out.update(
        {
            "solidity": solidity,
            "circularity": circ,
            "perimeter_convexity": per_conv,
            "pca_iso": pca,
            "hole_ratio": hole_ratio,
            "n_holes": n_holes,
            "thickness": thickness,
            "c_local": c_local,
            "c_coverage": c_cov,
            "empty_skew": empty_skew,
            "voronoi_cv": v_cv,
            "c_mst": c_mst,
            "c_data_cov": c_data,
            "c_hits": c_hits,
            "c_degree": c_degree,
            "c_tort": c_tort,
            "h_shape": h_shape,
            "h_distribution": h_dist,
            "h_graph": h_graph,
            "h": h,
        }
    )
    return out
