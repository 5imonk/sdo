// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

/** One KPI list for settings, search, reports, and visualization. */

export const CLUSTER_FAVORITE_CAP = 5;
export const OUTLIER_FAVORITE_CAP = 3;

export const DEFAULT_CLUSTER_FAVORITES = ["ari", "nmi", "purity", "v_measure", "ts"];
export const DEFAULT_OUTLIER_FAVORITES = ["outlier_roc_auc", "outlier_ap", "outlier_p_at_k"];

/** @type {{ key: string, label: string, cli: string, family: "sdostream-c" | "sdostream", rank: boolean, columns: string[] }[]} */
export const KPI_CATALOG = [
  kpi("ari", "ARI", "ari", "sdostream-c", true),
  kpi("nmi", "NMI", "nmi", "sdostream-c", true),
  kpi("purity", "Purity", "purity", "sdostream-c", true),
  kpi("v_measure", "V-measure", "v-measure", "sdostream-c", true),
  kpi("macro_f1", "Macro-F1", "macro-f1", "sdostream-c", true),
  kpi("ami", "AMI", "ami", "sdostream-c", true),
  kpi("cmm", "CMM", "cmm", "sdostream-c", true),
  kpi("ts", "TS", "ts", "sdostream-c", true),
  kpi("homogeneity", "Homogeneity", "", "sdostream-c", false, ["median_homogeneity", "homogeneity"]),
  kpi("completeness", "Completeness", "", "sdostream-c", false, ["median_completeness", "completeness"]),
  kpi("h_ari", "h-ARI", "h-ari", "sdostream-c", true),
  kpi("h_nmi", "h-NMI", "h-nmi", "sdostream-c", true),
  kpi("h_purity", "h-Purity", "h-purity", "sdostream-c", true),
  kpi("h_v_measure", "h-V-measure", "h-v-measure", "sdostream-c", true),
  kpi("h_macro_f1", "h-Macro-F1", "h-macro-f1", "sdostream-c", true),
  kpi("h_ami", "h-AMI", "h-ami", "sdostream-c", true),
  kpi("h_cmm", "h-CMM", "h-cmm", "sdostream-c", true),
  kpi("h_homogeneity", "h-Homogeneity", "", "sdostream-c", false, ["median_h_homogeneity", "h_homogeneity"]),
  kpi("h_completeness", "h-Completeness", "", "sdostream-c", false, ["median_h_completeness", "h_completeness"]),
  kpi("outlier_roc_auc", "ROC-AUC", "outlier-roc-auc", "sdostream", true),
  kpi("outlier_ap", "AP", "outlier-ap", "sdostream", true),
  kpi("outlier_p_at_k", "P@k", "outlier-p-at-k", "sdostream", true),
  kpi("outlier_tpr_at_fpr", "TPR@FPR", "outlier-tpr-at-fpr", "sdostream", true),
  kpi("h_outlier_roc_auc", "h-ROC-AUC", "h-outlier-roc-auc", "sdostream", true),
  kpi("h_outlier_ap", "h-AP", "h-outlier-ap", "sdostream", true),
  kpi("h_outlier_p_at_k", "h-P@k", "h-outlier-p-at-k", "sdostream", true),
  kpi("h_outlier_tpr_at_fpr", "h-TPR@FPR", "h-outlier-tpr-at-fpr", "sdostream", true),
];

function kpi(key, label, cli, family, rank, columns) {
  return {
    key,
    label,
    cli: cli || key,
    family,
    rank,
    columns: columns || [`kpi_${key}`, `median_${key}`, `mean_${key}`, key],
  };
}

export function kpiByKey(key) {
  return KPI_CATALOG.find((item) => item.key === key || item.cli === key);
}

export function familyOf(key) {
  return kpiByKey(key)?.family || "";
}

export function normalizeFavorites(raw) {
  const cluster = pick(raw?.["sdostream-c"] || raw?.cluster, "sdostream-c", CLUSTER_FAVORITE_CAP, DEFAULT_CLUSTER_FAVORITES);
  const outlier = pick(raw?.sdostream || raw?.outlier, "sdostream", OUTLIER_FAVORITE_CAP, DEFAULT_OUTLIER_FAVORITES);
  return { "sdostream-c": cluster, sdostream: outlier };
}

function pick(list, family, cap, fallback) {
  const allowed = new Set(KPI_CATALOG.filter((item) => item.family === family).map((item) => item.key));
  const chosen = [];
  for (const key of Array.isArray(list) ? list : []) {
    if (allowed.has(key) && !chosen.includes(key)) chosen.push(key);
    if (chosen.length >= cap) break;
  }
  if (!chosen.length) return fallback.slice();
  return chosen;
}

let cached = null;

export async function loadFavorites() {
  if (cached) return cached;
  try {
    const res = await fetch("/api/settings");
    if (res.ok) {
      const body = await res.json();
      cached = normalizeFavorites(body.kpi_favorites);
      return cached;
    }
  } catch {
    /* defaults */
  }
  cached = normalizeFavorites(null);
  return cached;
}

export function clearFavoriteCache() {
  cached = null;
}

/** Favorites of one variant that this run is allowed to show. */
export function visibleFavorites(favorites, family, { labelOutliers = true } = {}) {
  const keys = favorites?.[family] || [];
  if (family === "sdostream-c" && !labelOutliers) return keys;
  return keys;
}

export function searchMetrics(favorites, family, { labelOutliers = true } = {}) {
  const cluster = favoriteEntries(favorites, "sdostream-c").filter((item) => item.rank);
  const outlier = favoriteEntries(favorites, "sdostream").filter((item) => item.rank);
  if (family === "sdostream") return outlier;
  return labelOutliers ? cluster.concat(outlier) : cluster;
}

export function favoriteEntries(favorites, family) {
  return (favorites?.[family] || []).map((key) => kpiByKey(key)).filter(Boolean);
}
