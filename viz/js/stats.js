// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

/** Client-side stats for search-space analysis (ports of Rust grid helpers). */

import { KPI_CATALOG } from "./kpis.js";

export const HP_KEYS = [
  "k",
  "x",
  "t",
  "chi",
  "zeta",
  "rho",
  "target_sampling_rate",
  "neutral_ratio",
  "max_weight",
  "observe_neutral_ratio",
  "observe_max_weight",
  "outlier_ref_ratio",
  "chi_buffer",
  "e",
];

export const METRIC_KEYS = KPI_CATALOG.map((item) => [item.key, item.label]);

export const RATE_THRESHOLDS = [0.1, 0.15, 0.25, 0.35, 0.5];

const DETAIL_METRIC = Object.fromEntries(KPI_CATALOG.map((item) => [item.key, item.key]));

const FALLBACK_COLS = Object.fromEntries(KPI_CATALOG.map((item) => [item.key, item.columns]));

export function meanStd(xs) {
  const finite = xs.filter(Number.isFinite);
  if (!finite.length) return { mean: NaN, std: NaN };
  const n = finite.length;
  const mean = finite.reduce((a, b) => a + b, 0) / n;
  if (n === 1) return { mean, std: 0 };
  const variance = finite.reduce((sum, v) => sum + (v - mean) ** 2, 0) / (n - 1);
  return { mean, std: Math.sqrt(variance) };
}

export function medianMinMax(xs) {
  const finite = xs.filter(Number.isFinite).slice().sort((a, b) => a - b);
  if (!finite.length) return { median: NaN, min: NaN, max: NaN };
  const n = finite.length;
  const min = finite[0];
  const max = finite[n - 1];
  const median =
    n % 2 === 1 ? finite[(n - 1) / 2] : (finite[n / 2 - 1] + finite[n / 2]) / 2;
  return { median, min, max };
}

/** Floor used to fill repeats skipped by TPE/DE pruning. */
export function metricFloor(metric) {
  if (metric === "ari" || metric === "h_ari" || metric === "ami" || metric === "h_ami" || metric === "ts") {
    return -1;
  }
  return 0;
}

function prunedTrial(row) {
  const raw = row?.repeat_pruned;
  return raw === true || raw === "true" || raw === "1";
}

/** Port of `repeat_reduce` in src/grid.rs. */
export function repeatReduce(xs, agg, param) {
  const finite = xs.filter(Number.isFinite);
  if (!finite.length) return NaN;
  if (finite.length === 1) return finite[0];
  const p = Number.isFinite(param) ? param : 0;
  if (agg === "penalized-median") {
    const { median, min } = medianMinMax(finite);
    return median - p * (median - min);
  }
  if (agg === "mean-std") {
    const { mean, std } = meanStd(finite);
    return mean - p * std;
  }
  if (agg === "cvar") {
    const sorted = finite.slice().sort((a, b) => a - b);
    const n = sorted.length;
    const k = Math.min(n, Math.max(1, Math.ceil(p * n)));
    let sum = 0;
    for (let i = 0; i < k; i++) sum += sorted[i];
    return sum / k;
  }
  if (agg === "lower-bound") {
    const { mean, std } = meanStd(finite);
    return mean - (p * std) / Math.sqrt(finite.length);
  }
  return NaN;
}

function num(row, key) {
  const v = Number(row[key]);
  return Number.isFinite(v) ? v : NaN;
}

/**
 * Aggregate search_detail rows into one score per trial.
 * Pipeline: mean across files per seed, then repeatReduce across seeds.
 */
export function scoresFromDetail(detailRows, metric, agg, aggParam, searchRows) {
  const col = DETAIL_METRIC[metric] || metric;
  const byTrial = new Map();
  for (const row of detailRows) {
    const trial = String(row.trial);
    const seed = row.seed === undefined || row.seed === "" ? "0" : String(row.seed);
    const value = num(row, col);
    if (!Number.isFinite(value)) continue;
    if (!byTrial.has(trial)) byTrial.set(trial, new Map());
    const seeds = byTrial.get(trial);
    if (!seeds.has(seed)) seeds.set(seed, []);
    seeds.get(seed).push(value);
  }
  const pruned = new Set();
  let nRepeats = 0;
  for (const row of searchRows || []) {
    if (prunedTrial(row)) pruned.add(String(row.trial));
    const done = Number(row.repeats_done);
    if (Number.isFinite(done)) nRepeats = Math.max(nRepeats, done);
  }
  for (const seeds of byTrial.values()) nRepeats = Math.max(nRepeats, seeds.size);
  const floor = metricFloor(metric);
  const out = new Map();
  for (const [trial, seeds] of byTrial) {
    const perSeed = [];
    for (const values of seeds.values()) {
      if (!values.length) continue;
      perSeed.push(values.reduce((a, b) => a + b, 0) / values.length);
    }
    if (pruned.has(trial) && nRepeats > perSeed.length) {
      while (perSeed.length < nRepeats) perSeed.push(floor);
    }
    out.set(trial, repeatReduce(perSeed, agg, aggParam));
  }
  return out;
}

/** Fallback: pick first available pre-aggregated column from search.csv. */
export function scoresFromSearch(searchRows, metric) {
  const cols = FALLBACK_COLS[metric] || [`kpi_${metric}`, `median_${metric}`, `mean_${metric}`];
  const out = new Map();
  for (const row of searchRows) {
    const trial = String(row.trial);
    let score = NaN;
    for (const col of cols) {
      const v = num(row, col);
      if (Number.isFinite(v)) {
        score = v;
        break;
      }
    }
    out.set(trial, score);
  }
  return out;
}

/** Hyperparameter columns of one search.csv: between `trial` and `n_files`. */
export function hpColumns(headers) {
  const names = Array.isArray(headers) ? headers : [];
  const start = names.indexOf("trial");
  const end = names.indexOf("n_files");
  if (start >= 0 && end > start) {
    return names.slice(start + 1, end).filter((name) => name !== "file");
  }
  return HP_KEYS.slice();
}

export function joinTrials(searchRows, scoreByTrial, keys = HP_KEYS) {
  return searchRows.map((row) => {
    const trial = String(row.trial);
    const hparams = {};
    for (const key of keys) {
      const v = num(row, key);
      if (Number.isFinite(v)) hparams[key] = v;
    }
    const elapsed = num(row, "elapsed_s");
    return {
      trial,
      score: scoreByTrial.has(trial) ? scoreByTrial.get(trial) : NaN,
      elapsed,
      hparams,
      rate: Number.isFinite(hparams.target_sampling_rate) ? hparams.target_sampling_rate : NaN,
      k: Number.isFinite(hparams.k) ? hparams.k : NaN,
    };
  });
}

export function filterTrials(trials, { maxRate = Infinity } = {}) {
  return trials.filter((t) => {
    if (!Number.isFinite(t.score)) return false;
    if (Number.isFinite(maxRate) && Number.isFinite(t.rate) && t.rate > maxRate) return false;
    return true;
  });
}

export function histogramBins(values, binCount = 20) {
  const xs = values.filter(Number.isFinite);
  if (!xs.length) return { edges: [], counts: [], centers: [] };
  let lo = Math.min(...xs);
  let hi = Math.max(...xs);
  if (lo === hi) {
    lo -= 0.05;
    hi += 0.05;
  }
  const n = Math.max(2, binCount);
  const width = (hi - lo) / n;
  const counts = new Array(n).fill(0);
  for (const v of xs) {
    let i = Math.floor((v - lo) / width);
    if (i >= n) i = n - 1;
    if (i < 0) i = 0;
    counts[i]++;
  }
  const edges = [];
  const centers = [];
  for (let i = 0; i <= n; i++) edges.push(lo + i * width);
  for (let i = 0; i < n; i++) centers.push(lo + (i + 0.5) * width);
  return { edges, counts, centers, lo, hi, width };
}

function zScoreColumns(rows, keys) {
  const stats = {};
  for (const key of keys) {
    const xs = rows.map((r) => r.hparams[key]).filter(Number.isFinite);
    const { mean, std } = meanStd(xs);
    stats[key] = { mean, std: std > 1e-12 ? std : 1 };
  }
  return rows.map((r) => {
    const x = keys.map((key) => {
      const v = r.hparams[key];
      if (!Number.isFinite(v)) return 0;
      return (v - stats[key].mean) / stats[key].std;
    });
    const yRaw = r.score;
    return { x, y: Number.isFinite(yRaw) ? yRaw : 0 };
  });
}

/** Ordinary least squares with intercept; returns |β| per key (no intercept). */
export function olsImportance(trials, keys = HP_KEYS) {
  const present = keys.filter((key) => trials.some((t) => Number.isFinite(t.hparams[key])));
  const varying = present.filter((key) => {
    const xs = trials.map((t) => t.hparams[key]).filter(Number.isFinite);
    return meanStd(xs).std > 1e-12;
  });
  const zeros = present.map((key) => ({ key, weight: 0 }));
  if (!varying.length || trials.length < varying.length + 2) return zeros;
  const points = zScoreColumns(
    trials.filter((t) => Number.isFinite(t.score)),
    varying
  );
  const n = points.length;
  const p = varying.length;
  if (n < p + 1) return zeros;

  // Design matrix X (n × p+1) with intercept, solve XᵀX β = Xᵀy via Gaussian elimination.
  const dim = p + 1;
  const xtx = Array.from({ length: dim }, () => new Array(dim).fill(0));
  const xty = new Array(dim).fill(0);
  for (const pt of points) {
    const row = [1, ...pt.x];
    for (let i = 0; i < dim; i++) {
      xty[i] += row[i] * pt.y;
      for (let j = 0; j < dim; j++) xtx[i][j] += row[i] * row[j];
    }
  }
  const beta = solveLinear(xtx, xty);
  if (!beta) return zeros;
  const weight = Object.fromEntries(varying.map((key, i) => [key, Math.abs(beta[i + 1])]));
  return present.map((key) => ({ key, weight: weight[key] || 0 }));
}

function solveLinear(aIn, bIn) {
  const n = bIn.length;
  const a = aIn.map((row) => row.slice());
  const b = bIn.slice();
  for (let col = 0; col < n; col++) {
    let pivot = col;
    for (let r = col + 1; r < n; r++) {
      if (Math.abs(a[r][col]) > Math.abs(a[pivot][col])) pivot = r;
    }
    if (Math.abs(a[pivot][col]) < 1e-12) return null;
    if (pivot !== col) {
      [a[col], a[pivot]] = [a[pivot], a[col]];
      [b[col], b[pivot]] = [b[pivot], b[col]];
    }
    const div = a[col][col];
    for (let j = col; j < n; j++) a[col][j] /= div;
    b[col] /= div;
    for (let r = 0; r < n; r++) {
      if (r === col) continue;
      const f = a[r][col];
      for (let j = col; j < n; j++) a[r][j] -= f * a[col][j];
      b[r] -= f * b[col];
    }
  }
  return b;
}

export function pearsonMatrix(trials, keys = HP_KEYS) {
  const usable = keys.filter((key) => trials.some((t) => Number.isFinite(t.hparams[key])));
  const cols = usable.map((key) => trials.map((t) => t.hparams[key]));
  const m = usable.length;
  const matrix = Array.from({ length: m }, () => new Array(m).fill(0));
  for (let i = 0; i < m; i++) {
    matrix[i][i] = 1;
    for (let j = i + 1; j < m; j++) {
      const r = pearson(cols[i], cols[j]);
      matrix[i][j] = r;
      matrix[j][i] = r;
    }
  }
  return { keys: usable, matrix };
}

export function pearson(xs, ys) {
  const pairs = [];
  for (let i = 0; i < xs.length; i++) {
    if (Number.isFinite(xs[i]) && Number.isFinite(ys[i])) pairs.push([xs[i], ys[i]]);
  }
  if (pairs.length < 3) return NaN;
  const x = pairs.map((p) => p[0]);
  const y = pairs.map((p) => p[1]);
  const { mean: mx, std: sx } = meanStd(x);
  const { mean: my, std: sy } = meanStd(y);
  if (!(sx > 0) || !(sy > 0)) return NaN;
  let cov = 0;
  for (let i = 0; i < pairs.length; i++) cov += (x[i] - mx) * (y[i] - my);
  cov /= pairs.length - 1;
  return cov / (sx * sy);
}

export function topFraction(trials, frac = 0.8) {
  const scores = trials.map((t) => t.score).filter(Number.isFinite);
  if (!scores.length) return [];
  const best = Math.max(...scores);
  const thresh = best * frac;
  return trials.filter((t) => Number.isFinite(t.score) && t.score >= thresh);
}

export function topPercent(trials, pct = 0.5) {
  const ranked = trials.filter((t) => Number.isFinite(t.score)).slice().sort((a, b) => b.score - a.score);
  if (!ranked.length) return [];
  const n = Math.max(1, Math.ceil(ranked.length * pct));
  return ranked.slice(0, n);
}

/**
 * Best score for each observed k × rate threshold.
 * `inferred` is true when the cell equals a stricter (smaller) threshold.
 */
export function rateTable(trials, thresholds = RATE_THRESHOLDS) {
  const ks = [...new Set(trials.map((t) => t.k).filter(Number.isFinite))].sort((a, b) => a - b);
  const cells = {};
  let globalBest = -Infinity;
  for (const k of ks) {
    cells[k] = {};
    let prev = null;
    for (const thr of thresholds) {
      const candidates = trials.filter(
        (t) => t.k === k && Number.isFinite(t.rate) && t.rate <= thr + 1e-12 && Number.isFinite(t.score)
      );
      if (!candidates.length) {
        cells[k][thr] = null;
        continue;
      }
      const best = Math.max(...candidates.map((t) => t.score));
      const inferred = prev != null && Math.abs(best - prev) < 1e-12;
      cells[k][thr] = { score: best, inferred };
      prev = best;
      if (best > globalBest) globalBest = best;
    }
  }
  return { ks, thresholds, cells, globalBest };
}

export function defaultAggParam(agg, raw) {
  const trimmed = String(raw ?? "").trim();
  if (trimmed !== "" && Number.isFinite(Number(trimmed))) return Number(trimmed);
  if (agg === "mean-std") return 0.5;
  if (agg === "cvar") return 0.25;
  if (agg === "lower-bound") return 1;
  return 0;
}
