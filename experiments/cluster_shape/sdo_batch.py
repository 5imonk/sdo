"""Batch SDO clustering without stream, IPW, or zeta.

Pipeline: sample k observers → observe (+1 to x-NN) → active via rho →
local cutoff (chi-th active neighbor distance) → [optional cleanup via
local_cutoff_x] → mutual cutoff graph → DFS.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Dict, List, Optional, Tuple

import numpy as np
from scipy.spatial import cKDTree


@dataclass
class ClustConfig:
    k: int = 80
    x: int = 5
    rho: float = 0.1
    chi_prop: float = 0.1
    seed: int = 0
    cleanup: bool = False
    proximity: float = 0.25
    cleanup_max_tries: int = 200

    def n_active(self) -> int:
        return self.k - int(np.floor(self.rho * self.k))

    def resolve_chi(self) -> int:
        n_act = self.n_active()
        chi = int(round(self.chi_prop * self.k))
        upper = max(1, n_act - 1)
        return max(1, min(max(chi, 3), upper))


@dataclass
class ClustResult:
    obs_idx: np.ndarray
    obs_xy: np.ndarray
    counts: np.ndarray
    active: np.ndarray
    chi: int
    local_cutoff: np.ndarray
    """Distance to chi-th active neighbor (graph / shape metrics)."""
    local_cutoff_x: np.ndarray
    """Distance to ClustConfig.x-th other observer (cleanup proximity)."""
    clusters: List[List[int]]
    """Each cluster is a list of indices into obs_xy (active observers only)."""
    adjacency: Dict[int, List[int]] = field(default_factory=dict)
    """Mutual-cutoff adjacency keyed by observer index into obs_xy."""
    before: Optional["ClustResult"] = None
    """Pre-cleanup snapshot when cleanup was applied; else None."""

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
    """Per-observer distance to the chi-th active neighbor (all observers).

    Idle observers get the same definition: distance to the chi-th nearest
    active neighbor. When querying an active point, column 0 is self (dist 0),
    so the chi-th *other* neighbor is at column ``chi``. When querying an idle
    point, column 0 is already the nearest active, so we use column ``chi - 1``.
    """
    k = obs_xy.shape[0]
    locals_ = np.full(k, np.nan)
    active_idx = np.flatnonzero(active)
    n_act = len(active_idx)
    if n_act < 1:
        return locals_

    act_xy = obs_xy[active_idx]
    tree = cKDTree(act_xy)

    # Active: need chi+1 neighbors (include self at dist 0).
    kn_act = min(chi + 1, n_act)
    dists_act, _ = tree.query(act_xy, k=kn_act)
    if kn_act == 1:
        dists_act = np.asarray(dists_act).reshape(-1, 1)
    col_act = min(chi, kn_act - 1)
    for i, oi in enumerate(active_idx):
        locals_[oi] = dists_act[i, col_act]

    idle_idx = np.flatnonzero(~active)
    if len(idle_idx) == 0:
        return locals_

    # Idle: all neighbors are others; chi-th active neighbor is column chi-1.
    kn_idle = min(chi, n_act)
    if kn_idle < 1:
        return locals_
    idle_xy = obs_xy[idle_idx]
    dists_idle, _ = tree.query(idle_xy, k=kn_idle)
    if kn_idle == 1:
        dists_idle = np.asarray(dists_idle).reshape(-1, 1)
    col_idle = kn_idle - 1  # chi-th other = index chi-1 when chi <= n_act
    # When n_act < chi, kn_idle = n_act so last column is the farthest available.
    for i, oi in enumerate(idle_idx):
        locals_[oi] = dists_idle[i, col_idle]
    return locals_


def observer_local_cutoffs_x(
    obs_xy: np.ndarray, x: int
) -> Tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Per-observer distance to the x-th other observer + NN lists.

    Returns ``(local_x, nn_idx, nn_dist)`` where ``nn_idx`` / ``nn_dist`` have
    shape ``(k, x_eff)`` listing the nearest other observers (column 0 = nearest).
    ``local_x[i]`` is the distance to the x-th other (last available if ``k`` is
    small). Neighbors are among all observer slots, not only active.
    """
    k = obs_xy.shape[0]
    x_eff = min(max(int(x), 1), max(k - 1, 1)) if k >= 2 else 1
    local_x = np.full(k, np.nan)
    nn_idx = np.full((k, x_eff), -1, dtype=np.int64)
    nn_dist = np.full((k, x_eff), np.nan)
    if k < 2:
        return local_x, nn_idx, nn_dist

    kn = min(x_eff + 1, k)
    tree = cKDTree(obs_xy)
    dists, idxs = tree.query(obs_xy, k=kn)
    if kn == 1:
        dists = np.asarray(dists).reshape(-1, 1)
        idxs = np.asarray(idxs).reshape(-1, 1)

    n_other = kn - 1
    for i in range(k):
        for t in range(n_other):
            nn_idx[i, t] = int(idxs[i, t + 1])
            nn_dist[i, t] = float(dists[i, t + 1])
        # x-th other neighbor is at query column x_eff (capped to kn-1).
        col = min(x_eff, kn - 1)
        local_x[i] = float(dists[i, col])
    return local_x, nn_idx, nn_dist


def _higher_score(counts: np.ndarray, i: int, j: int) -> bool:
    """True if j outranks i under (-count, index) ordering."""
    ci = int(counts[i])
    cj = int(counts[j])
    if cj != ci:
        return cj > ci
    return j < i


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


def _reject_close_observers(
    counts: np.ndarray,
    local_x: np.ndarray,
    nn_idx: np.ndarray,
    nn_dist: np.ndarray,
    proximity: float,
) -> np.ndarray:
    """Reject i if any of its x-NN has higher score and d < proximity·local_x[j].

    Returns a boolean mask ``keep`` (True = survivor). Threshold uses the
    higher-scored neighbor's ``local_cutoff_x``.
    """
    k = counts.shape[0]
    keep = np.ones(k, dtype=bool)
    n_nn = nn_idx.shape[1]
    for i in range(k):
        for t in range(n_nn):
            j = int(nn_idx[i, t])
            if j < 0:
                continue
            if not _higher_score(counts, i, j):
                continue
            lj = local_x[j]
            if not np.isfinite(lj) or lj <= 0:
                continue
            d = float(nn_dist[i, t])
            if d < proximity * lj:
                keep[i] = False
                break
    return keep


def _candidate_ok(
    cand_xy: np.ndarray,
    surv_tree: cKDTree | None,
    surv_local_x: np.ndarray,
    proximity: float,
    x: int,
) -> bool:
    """True if none of the x nearest finite-local survivors is too close.

    Too close means ``d < proximity · local_cutoff_x[j]`` for survivor j.
    """
    n_surv = int(surv_local_x.shape[0])
    if surv_tree is None or n_surv == 0:
        return True
    kn = min(max(int(x), 1), n_surv)
    dists, idxs = surv_tree.query(cand_xy, k=kn)
    if kn == 1:
        dists = np.asarray([dists], dtype=np.float64)
        idxs = np.asarray([idxs], dtype=np.int64)
    else:
        dists = np.asarray(dists, dtype=np.float64)
        idxs = np.asarray(idxs, dtype=np.int64)
    for d, ji in zip(dists, idxs):
        lj = float(surv_local_x[int(ji)])
        if not np.isfinite(lj) or lj <= 0:
            continue
        if float(d) < proximity * lj:
            return False
    return True


def _min_dist_to_survivors(cand_xy: np.ndarray, survivor_xy: np.ndarray) -> float:
    if len(survivor_xy) == 0:
        return np.inf
    diffs = survivor_xy - cand_xy
    return float(np.sqrt(np.sum(diffs * diffs, axis=-1)).min())


def cleanup_and_resample(
    X: np.ndarray,
    obs_idx: np.ndarray,
    counts: np.ndarray,
    local_x: np.ndarray,
    nn_idx: np.ndarray,
    nn_dist: np.ndarray,
    proximity: float,
    x: int,
    max_tries: int,
    rng: np.random.Generator,
) -> np.ndarray:
    """Reject close observers (x-NN + local_x) and replace rejected slots.

    Uses pre-cleanup ``local_cutoff_x`` of survivors for proximity checks.
    Always returns a length-k index array (k stays constant).
    """
    obs_xy = X[obs_idx]
    keep = _reject_close_observers(counts, local_x, nn_idx, nn_dist, proximity)
    if keep.all():
        return obs_idx.copy()

    new_idx = obs_idx.copy()
    rejected = np.flatnonzero(~keep)
    survivor_slots = np.flatnonzero(keep)
    survivor_xy = obs_xy[survivor_slots]
    survivor_local_x = local_x[survivor_slots]
    occupied = set(int(i) for i in new_idx[keep])

    # Proximity tree only over survivors with finite local_x (stable while we
    # append newly accepted points with nan local — they only block via occupied).
    finite = np.isfinite(survivor_local_x) & (survivor_local_x > 0)
    finite_xy = survivor_xy[finite]
    finite_local_x = survivor_local_x[finite]
    surv_tree: cKDTree | None = (
        cKDTree(finite_xy) if len(finite_xy) > 0 else None
    )

    n_rows = X.shape[0]
    for slot in rejected:
        best_cand: int | None = None
        best_min_d = -1.0
        found = False
        for _ in range(max_tries):
            available = n_rows - len(occupied)
            if available <= 0:
                break
            cand = int(rng.integers(0, n_rows))
            if cand in occupied:
                for _ in range(16):
                    cand = int(rng.integers(0, n_rows))
                    if cand not in occupied:
                        break
                else:
                    continue
            cand_xy = X[cand]
            if _candidate_ok(cand_xy, surv_tree, finite_local_x, proximity, x):
                new_idx[slot] = cand
                occupied.add(cand)
                found = True
                break
            min_d = _min_dist_to_survivors(cand_xy, finite_xy)
            if min_d > best_min_d:
                best_min_d = min_d
                best_cand = cand
        if not found:
            if best_cand is not None and best_cand not in occupied:
                new_idx[slot] = best_cand
                occupied.add(best_cand)
            else:
                free = [i for i in range(n_rows) if i not in occupied]
                if free:
                    cand = int(rng.choice(free))
                    new_idx[slot] = cand
                    occupied.add(cand)
        # Newly accepted points grow occupied only; proximity still uses finite_xy.

    return new_idx


def _build_result(
    obs_idx: np.ndarray,
    obs_xy: np.ndarray,
    counts: np.ndarray,
    active: np.ndarray,
    chi: int,
    local: np.ndarray,
    local_x: np.ndarray,
    before: Optional[ClustResult] = None,
) -> ClustResult:
    clusters, adjacency = mutual_cutoff_components(obs_xy, active, local)
    return ClustResult(
        obs_idx=obs_idx,
        obs_xy=obs_xy,
        counts=counts,
        active=active,
        chi=chi,
        local_cutoff=local,
        local_cutoff_x=local_x,
        clusters=clusters,
        adjacency=adjacency,
        before=before,
    )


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
        k=k,
        x=cfg.x,
        rho=cfg.rho,
        chi_prop=cfg.chi_prop,
        seed=cfg.seed,
        cleanup=cfg.cleanup,
        proximity=cfg.proximity,
        cleanup_max_tries=cfg.cleanup_max_tries,
    )

    obs_idx = sample_observers(n_rows, k, rng)
    obs_xy = X[obs_idx]
    counts = accumulate_hits(X, obs_xy, cfg_eff.x)
    active = active_mask(counts, cfg_eff.rho)
    chi = cfg_eff.resolve_chi()
    local = local_cutoffs(obs_xy, active, chi)
    local_x, nn_idx, nn_dist = observer_local_cutoffs_x(obs_xy, cfg_eff.x)

    before: Optional[ClustResult] = None
    if cfg_eff.cleanup:
        before = _build_result(
            obs_idx, obs_xy, counts, active, chi, local, local_x
        )
        obs_idx = cleanup_and_resample(
            X,
            obs_idx,
            counts,
            local_x,
            nn_idx,
            nn_dist,
            proximity=cfg_eff.proximity,
            x=cfg_eff.x,
            max_tries=cfg_eff.cleanup_max_tries,
            rng=rng,
        )
        obs_xy = X[obs_idx]
        counts = accumulate_hits(X, obs_xy, cfg_eff.x)
        active = active_mask(counts, cfg_eff.rho)
        local = local_cutoffs(obs_xy, active, chi)
        local_x, _, _ = observer_local_cutoffs_x(obs_xy, cfg_eff.x)

    return _build_result(
        obs_idx, obs_xy, counts, active, chi, local, local_x, before=before
    )
