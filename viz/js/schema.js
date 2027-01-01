// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

/** Dashboard schema exported by the eval binary. */

let cached = null;

export async function loadSchema() {
  if (cached) return cached;
  const res = await fetch("/api/schema");
  if (!res.ok) throw new Error(await res.text());
  cached = await res.json();
  return cached;
}

export function schemaAlgorithm(schema, name) {
  return (schema?.algorithms || []).find((item) => item.name === name) || null;
}

export function applySchemaDefaults(params, schema) {
  const proto = schema?.protocol_defaults || {};
  const opt = schema?.optimizer_defaults || {};
  const assign = (key, value) => {
    if (value == null) return;
    params[key] = typeof params[key] === "boolean" ? Boolean(value) : String(value);
  };
  assign("batch_mode", proto.batch_mode);
  assign("chunk_size", proto.chunk_size);
  assign("window", proto.window);
  assign("horizon", proto.horizon);
  assign("cmm_horizon", proto.cmm_horizon);
  assign("score_offset", proto.score_offset);
  assign("outlier_fpr", proto.outlier_fpr);
  assign("seed", proto.seed);
  assign("n_repeats", proto.n_repeats);
  assign("repeat_agg", proto.repeat_agg);
  assign("n_trials", opt.n_trials);
  assign("search_seed", opt.search_seed);
  assign("sample", opt.sample);
  assign("tpe_startup", opt.tpe_startup);
  assign("tpe_gamma", opt.tpe_gamma);
  assign("tpe_init", opt.tpe_init);
  assign("tpe_random", opt.tpe_random);
  assign("de_population", opt.de_population);
  if (typeof opt.repeat_prune === "boolean") params.repeat_prune = opt.repeat_prune;
  assign("repeat_prune_after", opt.repeat_prune_after);
  const algo = schemaAlgorithm(schema, params.algorithm || "sdostream-c");
  for (const field of algo?.fields || []) {
    const key = String(field.name || "").replaceAll("-", "_");
    if (field.default == null) continue;
    if (typeof params[key] === "boolean" || field.default === "true" || field.default === "false") {
      params[key] = field.default === true || field.default === "true";
    } else if (field.default !== "") {
      params[key] = String(field.default);
    }
  }
  return params;
}

function dependsActive(depends, params) {
  if (!depends) return true;
  const sampling = params.weighted_sampling !== false;
  const observe = params.weighted_observe === true;
  const score = params.outlier_score || "both";
  const labels = params.label_outliers !== false;
  const zeta = Number(params.zeta);
  if (depends === "weighted-sampling") return sampling;
  if (depends === "weighted-observe") return observe;
  if (depends === "zeta < 1") return !(zeta >= 1);
  if (depends === "relative score, or absolute with label-outliers") {
    return score !== "absolute" || labels;
  }
  if (depends === "not absolute") return score !== "absolute";
  if (depends === "absolute or both") return score !== "relative";
  return true;
}

export function schemaFieldActive(schema, params, key) {
  const algo = schemaAlgorithm(schema, params.algorithm || "sdostream-c");
  const flag = String(key || "").replaceAll("_", "-");
  const field = (algo?.fields || []).find((item) => item.name === flag || item.name === key);
  if (!field) return true;
  return dependsActive(field.depends_on, params);
}

export function coreOffer(schema, algorithm) {
  return schemaAlgorithm(schema, algorithm)?.core_offer || [];
}
