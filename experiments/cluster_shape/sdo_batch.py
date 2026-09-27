"""Batch SDO clustering without stream, IPW, or zeta.

Pipeline: sample k observers → observe (+1 to x-NN) → active via rho →
local cutoff (chi-th active neighbor distance) → mutual cutoff graph → DFS.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Dict, List, Tuple

import numpy as np
from scipy.spatial import cKDTree


@dataclass
class ClustConfig:
    k: int = 80
    x: int = 5
    rho: float = 0.1
    chi_prop: float = 0.1
    seed: int = 0

    def n_active(self) -> int:
        return self.k - int(np.floor(self.rho * self.k))

    def resolve_chi(self) -> int:
        n_act = self.n_active()
        chi = int(round(self.chi_prop * self.k))
        return max(1, min(chi, max(1, n_act - 1)))


@dataclass
class ClustResult:
    obs_idx: np.ndarray
    obs_xy: np.ndarray
    counts: np.ndarray
    active: np.ndarray
    chi: int
    local_cutoff: np.ndarray
    clusters: List[List[int]]
    """Each cluster is a list of indices into obs_xy (active observers only)."""
    adjacency: Dict[int, List[int]] = field(default_factory=dict)
    """Mutual-cutoff adjacency keyed by observer index into obs_xy."""

    @property
    def n_components(self) -> int:
        return len(self.clusters)

    @property
    def lcc_ratio(self) -> float:
        if not self.clusters:
            return 0.0
        n_active = int(self.active.sum())
        if n_active == 0:
            return 0.0
        return max(len(c) for c in self.clusters) / n_active

    def largest_cluster_xy(self) -> np.ndarray:
        if not self.clusters:
            return np.empty((0, self.obs_xy.shape[1]))
        largest = max(self.clusters, key=len)
        return self.obs_xy[largest]

    def component_adjacency(self, comp: List[int]) -> Dict[int, List[int]]:
        """Adjacency restricted to one component (absolute obs indices)."""
        members = set(comp)
        return {
            i: [j for j in self.adjacency.get(i, []) if j in members]
            for i in comp
        }


def sample_observers(n_rows: int, k: int, rng: np.random.Generator) -> np.ndarray:
    k = min(k, n_rows)
    return rng.choice(n_rows, size=k, replace=False)


def accumulate_hits(X: np.ndarray, obs_xy: np.ndarray, x: int) -> np.ndarray:
    """Each data point increments its x nearest observers by +1."""
    k_obs = obs_xy.shape[0]
    x_eff = min(x, k_obs)
    tree = cKDTree(obs_xy)
    _, nn = tree.query(X, k=x_eff)
    if x_eff == 1:
        nn = nn.reshape(-1, 1)
    counts = np.zeros(k_obs, dtype=np.int64)
    for idxs in nn:
        counts[idxs] += 1
    return counts


def active_mask(counts: np.ndarray, rho: float) -> np.ndarray:
    """Top n_active by count; ties broken by smaller index (matches Rust)."""
    k = counts.shape[0]
    n_act = k - int(np.floor(rho * k))
    n_act = max(1, min(n_act, k))
    # Sort by (-count, index) so higher count first, then smaller index.
    order = np.lexsort((np.arange(k), -counts))
    active = np.zeros(k, dtype=bool)
    active[order[:n_act]] = True
    return active


def local_cutoffs(obs_xy: np.ndarray, active: np.ndarray, chi: int) -> np.ndarray:
    """Per-observer distance to the chi-th active neighbor. Idle → nan."""
    k = obs_xy.shape[0]
    locals_ = np.full(k, np.nan)
    active_idx = np.flatnonzero(active)
    if len(active_idx) < 2:
        return locals_
    act_xy = obs_xy[active_idx]
    tree = cKDTree(act_xy)
    # Query k=chi+1 because the nearest neighbor of a point is itself (dist 0).
    kn = min(chi + 1, len(active_idx))
    dists, _ = tree.query(act_xy, k=kn)
    if kn == 1:
        dists = dists.reshape(-1, 1)
    # Column chi is the chi-th other neighbor (0 = self).
    col = min(chi, kn - 1)
    for i, oi in enumerate(active_idx):
        locals_[oi] = dists[i, col]
    return locals_


def mutual_cutoff_components(
    obs_xy: np.ndarray,
    active: np.ndarray,
    local: np.ndarray,
) -> Tuple[List[List[int]], Dict[int, List[int]]]:
    """Mutual local-cutoff graph among actives → DFS CCs + adjacency map."""
    active_idx = np.flatnonzero(active)
    n = len(active_idx)
    adjacency: Dict[int, List[int]] = {int(i): [] for i in active_idx}

    if n == 0:
        return [], adjacency
    if n == 1:
        oi = int(active_idx[0])
        return [[oi]], adjacency

    act_xy = obs_xy[active_idx]
    act_local = local[active_idx]
    diff = act_xy[:, None, :] - act_xy[None, :, :]
    dist = np.sqrt(np.sum(diff * diff, axis=-1))

    adj_local: List[List[int]] = [[] for _ in range(n)]
    for i in range(n):
        for j in range(i + 1, n):
            d = dist[i, j]
            if d < act_local[i] and d < act_local[j]:
                adj_local[i].append(j)
                adj_local[j].append(i)
                oi = int(active_idx[i])
                oj = int(active_idx[j])
                adjacency[oi].append(oj)
                adjacency[oj].append(oi)

    visited = np.zeros(n, dtype=bool)
    clusters: List[List[int]] = []
    for start in range(n):
        if visited[start]:
            continue
        stack = [start]
        visited[start] = True
        comp_local: List[int] = []
        while stack:
            u = stack.pop()
            comp_local.append(u)
            for v in adj_local[u]:
                if not visited[v]:
                    visited[v] = True
                    stack.append(v)
        clusters.append([int(active_idx[i]) for i in comp_local])

    clusters.sort(key=len, reverse=True)
    return clusters, adjacency


def fit_clust(X: np.ndarray, cfg: ClustConfig | None = None) -> ClustResult:
    """Run batch SDO sampling, observing, and local-cutoff clustering."""
    if cfg is None:
        cfg = ClustConfig()
    X = np.asarray(X, dtype=np.float64)
    if X.ndim != 2:
        raise ValueError("X must be 2D (n_samples, n_features)")
    n_rows = X.shape[0]
    if n_rows < 2:
        raise ValueError("need at least 2 samples")

    rng = np.random.default_rng(cfg.seed)
    k = min(cfg.k, n_rows)
    cfg_eff = ClustConfig(
        k=k, x=cfg.x, rho=cfg.rho, chi_prop=cfg.chi_prop, seed=cfg.seed
    )

    obs_idx = sample_observers(n_rows, k, rng)
    obs_xy = X[obs_idx]
    counts = accumulate_hits(X, obs_xy, cfg_eff.x)
    active = active_mask(counts, cfg_eff.rho)
    chi = cfg_eff.resolve_chi()
    local = local_cutoffs(obs_xy, active, chi)
    clusters, adjacency = mutual_cutoff_components(obs_xy, active, local)

    return ClustResult(
        obs_idx=obs_idx,
        obs_xy=obs_xy,
        counts=counts,
        active=active,
        chi=chi,
        local_cutoff=local,
        clusters=clusters,
        adjacency=adjacency,
    )
