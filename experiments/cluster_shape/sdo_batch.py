"""Batch SDO clustering without stream, IPW, or zeta.

Pipeline: sample k observers → observe (+1 or rank-decay p^r to x-NN) →
active via rho → local cutoff (chi-th active neighbor distance) →
[optional cleanup via local_cutoff_x] → mutual cutoff graph → DFS.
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
    weight_at_proximity: float = 0.5
    """Sampling weight when min(d/local_x) equals proximity (tanh midpoint)."""
    weight_scale: Optional[float] = None
    """tanh scale ``tau``; None → use proximity (floored at 1e-6)."""
    observe_decay: Optional[float] = None
    """If set, rank-r neighbor among x-NN gets weight ``decay**r`` instead of +1."""

    def n_active(self) -> int:
        return self.k - int(np.floor(self.rho * self.k))

    def resolve_chi(self) -> int:
        n_act = self.n_active()
        chi = int(round(self.chi_prop * self.k))
        upper = max(1, n_act - 1)
        return max(1, min(max(chi, 3), upper))

    def resolve_weight_tau(self) -> float:
        tau = self.proximity if self.weight_scale is None else float(self.weight_scale)
        return tau if tau > 0 else 1e-6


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
    rejected_mask: Optional[np.ndarray] = None
    """True for slots rejected in the first cleanup pass (set on ``before``)."""
    resampled_mask: Optional[np.ndarray] = None
    """True for slots whose data index differs from pre-cleanup ``obs_idx``."""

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


def accumulate_hits(
    X: np.ndarray,
    obs_xy: np.ndarray,
    x: int,
    decay: float | None = None,
) -> np.ndarray:
    """Each data point credits its x nearest observers.

    With ``decay is None``, each of the x-NN gets +1. Otherwise rank ``r``
    (0 = nearest) gets weight ``decay**r``.
    """
    k_obs = obs_xy.shape[0]
    x_eff = min(x, k_obs)
    tree = cKDTree(obs_xy)
    _, nn = tree.query(X, k=x_eff)
    if x_eff == 1:
        nn = nn.reshape(-1, 1)
    if decay is None:
        counts = np.zeros(k_obs, dtype=np.int64)
        for idxs in nn:
            counts[idxs] += 1
        return counts
    weights = np.asarray(decay, dtype=np.float64) ** np.arange(x_eff, dtype=np.float64)
    counts = np.zeros(k_obs, dtype=np.float64)
    for idxs in nn:
        counts[idxs] += weights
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
    ci = float(counts[i])
    cj = float(counts[j])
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


def _local_x_after_insert(
    j_xy: np.ndarray,
    d_cand: float,
    old_local_x: float,
    surv_tree: cKDTree,
    n_surv: int,
    x: int,
) -> float:
    """Hypothetic ``local_cutoff_x`` of survivor j after inserting candidate."""
    if not np.isfinite(old_local_x) or old_local_x <= 0:
        return float(old_local_x)
    if d_cand >= old_local_x:
        return float(old_local_x)
    kn = min(max(int(x), 1) + 1, n_surv)
    dists, _ = surv_tree.query(j_xy, k=kn)
    if kn == 1:
        return float(d_cand)
    dists = np.asarray(dists, dtype=np.float64).reshape(-1)
    other = dists[1:]
    merged = np.sort(np.append(other, d_cand))
    col = min(max(int(x), 1), len(merged)) - 1
    return float(merged[col])


def _candidate_ok(
    cand_xy: np.ndarray,
    surv_tree: cKDTree | None,
    surv_xy: np.ndarray,
    surv_local_x: np.ndarray,
    surv_counts: np.ndarray,
    proximity: float,
    x: int,
) -> Tuple[bool, float, np.ndarray, np.ndarray]:
    """Check whether inserting ``cand_xy`` would reject cand or any x-NN.

    Computes the candidate's ``local_cutoff_x``, hypothetically updates
    ``local_cutoff_x`` of its x nearest survivors, then applies the score-based
    reject rule on ``{candidate} ∪ {x-NN}``. Candidate score is treated as -1
    (never outranks an existing survivor).

    Returns ``(ok, cand_local_x, nn_idxs, nn_hyp_local_x)``. On empty survivors
    ``ok`` is True and the arrays are empty.
    """
    empty_i = np.empty(0, dtype=np.int64)
    empty_f = np.empty(0, dtype=np.float64)
    n_surv = int(surv_xy.shape[0])
    if surv_tree is None or n_surv == 0:
        return True, float("nan"), empty_i, empty_f

    kn = min(max(int(x), 1), n_surv)
    dists, idxs = surv_tree.query(cand_xy, k=kn)
    if kn == 1:
        dists = np.asarray([dists], dtype=np.float64)
        idxs = np.asarray([idxs], dtype=np.int64)
    else:
        dists = np.asarray(dists, dtype=np.float64)
        idxs = np.asarray(idxs, dtype=np.int64)

    cand_local_x = float(dists[kn - 1])
    nn_hyp = np.empty(kn, dtype=np.float64)
    for t in range(kn):
        ji = int(idxs[t])
        nn_hyp[t] = _local_x_after_insert(
            surv_xy[ji],
            float(dists[t]),
            float(surv_local_x[ji]),
            surv_tree,
            n_surv,
            x,
        )

    # Candidate vs each x-NN (survivors always outrank score -1).
    for t in range(kn):
        lj = float(nn_hyp[t])
        if not np.isfinite(lj) or lj <= 0:
            continue
        if float(dists[t]) < proximity * lj:
            return False, cand_local_x, idxs, nn_hyp

    # Each x-NN vs other points in the local set (candidate never outranks).
    for ti in range(kn):
        i = int(idxs[ti])
        ci = float(surv_counts[i])
        for tj in range(kn):
            if ti == tj:
                continue
            j = int(idxs[tj])
            cj = float(surv_counts[j])
            if cj != ci:
                if cj <= ci:
                    continue
            elif j >= i:
                continue
            lj = float(nn_hyp[tj])
            if not np.isfinite(lj) or lj <= 0:
                continue
            d_ij = float(np.linalg.norm(surv_xy[i] - surv_xy[j]))
            if d_ij < proximity * lj:
                return False, cand_local_x, idxs, nn_hyp

    return True, cand_local_x, idxs, nn_hyp


def sampling_ratio_from_nn(
    dists: np.ndarray,
    idxs: np.ndarray,
    surv_local_x: np.ndarray,
) -> float:
    """``r = min_j (d_j / local_x[j])`` over valid neighbor pairs; else 0."""
    r = np.inf
    found = False
    for t in range(len(idxs)):
        ji = int(idxs[t])
        if ji < 0 or ji >= len(surv_local_x):
            continue
        lj = float(surv_local_x[ji])
        if not np.isfinite(lj) or lj <= 0:
            continue
        d = float(dists[t])
        if not np.isfinite(d):
            continue
        r = min(r, d / lj)
        found = True
    return float(r) if found else 0.0


def sampling_ratio(
    cand_xy: np.ndarray,
    surv_tree: cKDTree | None,
    surv_local_x: np.ndarray,
    x: int,
) -> float:
    """min(d/local_x) of candidate vs its x nearest survivors."""
    n_surv = int(surv_local_x.shape[0])
    if surv_tree is None or n_surv == 0:
        return 0.0
    kn = min(max(int(x), 1), n_surv)
    dists, idxs = surv_tree.query(cand_xy, k=kn)
    if kn == 1:
        dists = np.asarray([dists], dtype=np.float64)
        idxs = np.asarray([idxs], dtype=np.int64)
    else:
        dists = np.asarray(dists, dtype=np.float64)
        idxs = np.asarray(idxs, dtype=np.int64)
    return sampling_ratio_from_nn(dists, idxs, surv_local_x)


def sampling_weight(
    r: float,
    proximity: float,
    mid: float = 0.5,
    tau: float = 0.25,
) -> float:
    """tanh weight; ``w(proximity) = mid``, asymptotes toward 0 and 1.

    ``z = tanh((r - proximity) / tau)``
    - ``r >= proximity``: ``w = mid + (1 - mid) * z``
    - ``r <  proximity``: ``w = mid * (1 + z)``
    """
    mid_c = float(np.clip(mid, 1e-6, 1.0 - 1e-6))
    tau_c = float(tau) if tau > 0 else 1e-6
    if not np.isfinite(r):
        return 0.0
    z = float(np.tanh((r - proximity) / tau_c))
    if r >= proximity:
        return float(mid_c + (1.0 - mid_c) * z)
    return float(mid_c * (1.0 + z))


def _append_survivor(
    cand_xy: np.ndarray,
    cand_lx: float,
    nn_idxs: np.ndarray,
    nn_hyp: np.ndarray,
    finite_xy: np.ndarray,
    finite_local_x: np.ndarray,
    finite_counts: np.ndarray,
    surv_tree: cKDTree | None,
) -> Tuple[np.ndarray, np.ndarray, np.ndarray, cKDTree | None]:
    """Update survivor proximity set after accepting a candidate."""
    if surv_tree is not None and len(nn_idxs) > 0:
        for t, ji in enumerate(nn_idxs):
            finite_local_x[int(ji)] = float(nn_hyp[t])
    if np.isfinite(cand_lx) and cand_lx > 0:
        if len(finite_xy) == 0:
            finite_xy = cand_xy.reshape(1, -1).astype(np.float64)
            finite_local_x = np.asarray([cand_lx], dtype=np.float64)
            finite_counts = np.asarray([-1], dtype=np.int64)
        else:
            finite_xy = np.vstack([finite_xy, cand_xy])
            finite_local_x = np.append(finite_local_x, cand_lx)
            finite_counts = np.append(finite_counts, -1)
        surv_tree = cKDTree(finite_xy)
    return finite_xy, finite_local_x, finite_counts, surv_tree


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
    weight_at_proximity: float = 0.5,
    weight_scale: Optional[float] = None,
) -> np.ndarray:
    """Reject close observers (x-NN + local_x) and replace rejected slots.

    Among ``max_tries`` random candidates, prefer the ``_candidate_ok`` point
    with highest tanh sampling weight ``w(min d/local_x)``. Fallback: highest
    weight among all tries, then any free index.
    Always returns a length-k index array (k stays constant).
    """
    obs_xy = X[obs_idx]
    keep = _reject_close_observers(counts, local_x, nn_idx, nn_dist, proximity)
    if keep.all():
        return obs_idx.copy()

    tau = proximity if weight_scale is None else float(weight_scale)
    if tau <= 0:
        tau = 1e-6
    mid = float(weight_at_proximity)

    new_idx = obs_idx.copy()
    rejected = np.flatnonzero(~keep)
    survivor_slots = np.flatnonzero(keep)
    survivor_xy = obs_xy[survivor_slots]
    survivor_local_x = local_x[survivor_slots]
    survivor_counts = counts[survivor_slots]
    occupied = set(int(i) for i in new_idx[keep])

    finite = np.isfinite(survivor_local_x) & (survivor_local_x > 0)
    finite_xy = np.asarray(survivor_xy[finite], dtype=np.float64)
    finite_local_x = np.asarray(survivor_local_x[finite], dtype=np.float64)
    finite_counts = np.asarray(survivor_counts[finite], dtype=np.int64)
    surv_tree: cKDTree | None = (
        cKDTree(finite_xy) if len(finite_xy) > 0 else None
    )

    n_rows = X.shape[0]
    for slot in rejected:
        best_ok_cand: int | None = None
        best_ok_w = -1.0
        best_ok_lx = float("nan")
        best_ok_nn: np.ndarray = np.empty(0, dtype=np.int64)
        best_ok_hyp: np.ndarray = np.empty(0, dtype=np.float64)

        best_any_cand: int | None = None
        best_any_w = -1.0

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
            ok, cand_lx, nn_idxs, nn_hyp = _candidate_ok(
                cand_xy,
                surv_tree,
                finite_xy,
                finite_local_x,
                finite_counts,
                proximity,
                x,
            )
            r = sampling_ratio(cand_xy, surv_tree, finite_local_x, x)
            w = sampling_weight(r, proximity, mid=mid, tau=tau)

            if w > best_any_w:
                best_any_w = w
                best_any_cand = cand
            if ok and w > best_ok_w:
                best_ok_w = w
                best_ok_cand = cand
                best_ok_lx = cand_lx
                best_ok_nn = nn_idxs
                best_ok_hyp = nn_hyp

        if best_ok_cand is not None and best_ok_cand not in occupied:
            cand = best_ok_cand
            cand_xy = X[cand]
            new_idx[slot] = cand
            occupied.add(cand)
            finite_xy, finite_local_x, finite_counts, surv_tree = _append_survivor(
                cand_xy,
                best_ok_lx,
                best_ok_nn,
                best_ok_hyp,
                finite_xy,
                finite_local_x,
                finite_counts,
                surv_tree,
            )
        elif best_any_cand is not None and best_any_cand not in occupied:
            new_idx[slot] = best_any_cand
            occupied.add(best_any_cand)
        else:
            free = [i for i in range(n_rows) if i not in occupied]
            if free:
                cand = int(rng.choice(free))
                new_idx[slot] = cand
                occupied.add(cand)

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
    rejected_mask: Optional[np.ndarray] = None,
    resampled_mask: Optional[np.ndarray] = None,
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
        rejected_mask=rejected_mask,
        resampled_mask=resampled_mask,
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
        weight_at_proximity=cfg.weight_at_proximity,
        weight_scale=cfg.weight_scale,
        observe_decay=cfg.observe_decay,
    )

    obs_idx = sample_observers(n_rows, k, rng)
    obs_xy = X[obs_idx]
    counts = accumulate_hits(X, obs_xy, cfg_eff.x, decay=cfg_eff.observe_decay)
    active = active_mask(counts, cfg_eff.rho)
    chi = cfg_eff.resolve_chi()
    local = local_cutoffs(obs_xy, active, chi)
    local_x, nn_idx, nn_dist = observer_local_cutoffs_x(obs_xy, cfg_eff.x)

    before: Optional[ClustResult] = None
    resampled_mask: Optional[np.ndarray] = None
    if cfg_eff.cleanup:
        rejected_mask = ~_reject_close_observers(
            counts, local_x, nn_idx, nn_dist, cfg_eff.proximity
        )
        before = _build_result(
            obs_idx,
            obs_xy,
            counts,
            active,
            chi,
            local,
            local_x,
            rejected_mask=rejected_mask,
        )
        before_obs_idx = obs_idx.copy()
        # Single cleanup pass: reject close observers, resample slots once.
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
            weight_at_proximity=cfg_eff.weight_at_proximity,
            weight_scale=cfg_eff.weight_scale,
        )
        obs_xy = X[obs_idx]
        counts = accumulate_hits(X, obs_xy, cfg_eff.x, decay=cfg_eff.observe_decay)
        active = active_mask(counts, cfg_eff.rho)
        local = local_cutoffs(obs_xy, active, chi)
        local_x, _, _ = observer_local_cutoffs_x(obs_xy, cfg_eff.x)
        resampled_mask = obs_idx != before_obs_idx

    return _build_result(
        obs_idx,
        obs_xy,
        counts,
        active,
        chi,
        local,
        local_x,
        before=before,
        resampled_mask=resampled_mask,
    )
