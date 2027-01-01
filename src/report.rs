// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use anyhow::{Context, Result};
use plotters::prelude::*;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::grid::{
    mean_std, pad_repeats, pick_metric, repeat_reduce, HParams, RankMetric, RepeatAgg, SearchMode,
};
use crate::metrics::{ClusterScores, HorizonMeans};

/// Quote a CSV field when it contains a comma, quote, or newline.
pub fn csv_cell(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// RFC-4180 split of one CSV line. Quoted commas stay inside the field.
pub fn split_csv_line(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' {
            quoted = true;
        } else if ch == ',' {
            cells.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    cells.push(cur);
    cells
}

#[derive(Clone)]
pub struct PointEval {
    pub rel_path: String,
    pub n_rows: usize,
    pub n_features: usize,
    pub n_noise_true: usize,
    pub n_unassigned: usize,
    pub scores: ClusterScores,
    /// ROC AUC of the relative outlier score against true label `-1`.
    pub outlier_roc_auc: f64,
    /// Average precision of the same ranking.
    pub outlier_ap: f64,
    /// Precision at the true outlier count.
    pub outlier_p_at_k: f64,
    /// TPR at `--outlier-fpr`.
    pub outlier_tpr_at_fpr: f64,
    /// Mean of the tumbling-block scores.
    pub horizon: HorizonMeans,
    pub window: Option<ClusterScores>,
    /// Outlier scores of the same window. Empty when the window is off.
    pub window_outlier: Option<crate::metrics::OutlierDetection>,
    pub elapsed_s: f64,
}

pub struct FileResult {
    pub eval: PointEval,
    pub hist_svg: PathBuf,
    pub clusters_svg: PathBuf,
    pub scores_svg: PathBuf,
    pub scatter_html: Option<PathBuf>,
    pub horizon_blocks: Vec<crate::metrics::HorizonBlock>,
}

/// Median, min/max, and the repeat-aggregator KPI of the same series.
#[derive(Clone, Copy)]
pub struct ScoreSpan {
    pub median: f64,
    pub min: f64,
    pub max: f64,
    /// Repeat aggregator. Equals `median` when that aggregator is the plain median.
    pub kpi: f64,
}

/// One dataset row in `summary.csv`: plots plus the per-file score span.
pub struct SummaryFile {
    pub result: FileResult,
    pub ari: ScoreSpan,
    pub nmi: ScoreSpan,
    pub purity: ScoreSpan,
    pub ts: ScoreSpan,
}

#[derive(Clone, Copy)]
pub struct FullSpan {
    pub mean: f64,
    pub std: f64,
    pub median: f64,
    pub min: f64,
    pub max: f64,
    pub kpi: f64,
}

#[derive(Clone, Copy)]
pub struct ThinPair {
    pub median: f64,
    pub kpi: f64,
}

/// Search-row columns for the added KPIs. Missing columns on old files stay `NaN`.
#[derive(Clone, Copy)]
pub struct ExtraScores {
    pub v_measure: FullSpan,
    pub macro_f1: FullSpan,
    pub ami: FullSpan,
    pub cmm: FullSpan,
    pub h_ari: FullSpan,
    pub h_nmi: FullSpan,
    pub h_purity: FullSpan,
    pub h_v_measure: FullSpan,
    pub h_macro_f1: FullSpan,
    pub h_ami: FullSpan,
    pub h_cmm: FullSpan,
    pub outlier_p_at_k: ThinPair,
    pub outlier_tpr_at_fpr: ThinPair,
    pub h_outlier_roc_auc: ThinPair,
    pub h_outlier_ap: ThinPair,
    pub h_outlier_p_at_k: ThinPair,
    pub h_outlier_tpr_at_fpr: ThinPair,
    pub median_homogeneity: f64,
    pub median_completeness: f64,
    pub median_h_homogeneity: f64,
    pub median_h_completeness: f64,
}

const FULL_NAMES: &[&str] = &[
    "v_measure",
    "macro_f1",
    "ami",
    "cmm",
    "h_ari",
    "h_nmi",
    "h_purity",
    "h_v_measure",
    "h_macro_f1",
    "h_ami",
    "h_cmm",
];

const THIN_NAMES: &[&str] = &[
    "outlier_p_at_k",
    "outlier_tpr_at_fpr",
    "h_outlier_roc_auc",
    "h_outlier_ap",
    "h_outlier_p_at_k",
    "h_outlier_tpr_at_fpr",
];

fn nan_full() -> FullSpan {
    FullSpan {
        mean: f64::NAN,
        std: f64::NAN,
        median: f64::NAN,
        min: f64::NAN,
        max: f64::NAN,
        kpi: f64::NAN,
    }
}

fn nan_thin() -> ThinPair {
    ThinPair {
        median: f64::NAN,
        kpi: f64::NAN,
    }
}

impl ExtraScores {
    pub fn nan() -> Self {
        Self {
            v_measure: nan_full(),
            macro_f1: nan_full(),
            ami: nan_full(),
            cmm: nan_full(),
            h_ari: nan_full(),
            h_nmi: nan_full(),
            h_purity: nan_full(),
            h_v_measure: nan_full(),
            h_macro_f1: nan_full(),
            h_ami: nan_full(),
            h_cmm: nan_full(),
            outlier_p_at_k: nan_thin(),
            outlier_tpr_at_fpr: nan_thin(),
            h_outlier_roc_auc: nan_thin(),
            h_outlier_ap: nan_thin(),
            h_outlier_p_at_k: nan_thin(),
            h_outlier_tpr_at_fpr: nan_thin(),
            median_homogeneity: f64::NAN,
            median_completeness: f64::NAN,
            median_h_homogeneity: f64::NAN,
            median_h_completeness: f64::NAN,
        }
    }

    fn fulls(&self) -> [&FullSpan; 11] {
        [
            &self.v_measure,
            &self.macro_f1,
            &self.ami,
            &self.cmm,
            &self.h_ari,
            &self.h_nmi,
            &self.h_purity,
            &self.h_v_measure,
            &self.h_macro_f1,
            &self.h_ami,
            &self.h_cmm,
        ]
    }

    fn thins(&self) -> [&ThinPair; 6] {
        [
            &self.outlier_p_at_k,
            &self.outlier_tpr_at_fpr,
            &self.h_outlier_roc_auc,
            &self.h_outlier_ap,
            &self.h_outlier_p_at_k,
            &self.h_outlier_tpr_at_fpr,
        ]
    }

    pub fn header_suffix() -> String {
        let mut parts = Vec::new();
        for name in FULL_NAMES {
            for stat in ["mean", "std", "median", "min", "max", "kpi"] {
                parts.push(format!("{stat}_{name}"));
            }
        }
        for name in THIN_NAMES {
            parts.push(format!("median_{name}"));
            parts.push(format!("kpi_{name}"));
        }
        for name in [
            "homogeneity",
            "completeness",
            "h_homogeneity",
            "h_completeness",
        ] {
            parts.push(format!("median_{name}"));
        }
        parts.join(",")
    }

    pub fn csv(&self) -> String {
        let mut parts = Vec::new();
        for span in self.fulls() {
            for v in [span.mean, span.std, span.median, span.min, span.max, span.kpi] {
                parts.push(fmt_score(v));
            }
        }
        for pair in self.thins() {
            parts.push(fmt_score(pair.median));
            parts.push(fmt_score(pair.kpi));
        }
        for v in [
            self.median_homogeneity,
            self.median_completeness,
            self.median_h_homogeneity,
            self.median_h_completeness,
        ] {
            parts.push(fmt_score(v));
        }
        parts.join(",")
    }

    fn load(at: &impl Fn(&str) -> f64) -> Self {
        let full = |name: &str| FullSpan {
            mean: at(&format!("mean_{name}")),
            std: at(&format!("std_{name}")),
            median: at(&format!("median_{name}")),
            min: at(&format!("min_{name}")),
            max: at(&format!("max_{name}")),
            kpi: at(&format!("kpi_{name}")),
        };
        let thin = |name: &str| ThinPair {
            median: at(&format!("median_{name}")),
            kpi: at(&format!("kpi_{name}")),
        };
        Self {
            v_measure: full("v_measure"),
            macro_f1: full("macro_f1"),
            ami: full("ami"),
            cmm: full("cmm"),
            h_ari: full("h_ari"),
            h_nmi: full("h_nmi"),
            h_purity: full("h_purity"),
            h_v_measure: full("h_v_measure"),
            h_macro_f1: full("h_macro_f1"),
            h_ami: full("h_ami"),
            h_cmm: full("h_cmm"),
            outlier_p_at_k: thin("outlier_p_at_k"),
            outlier_tpr_at_fpr: thin("outlier_tpr_at_fpr"),
            h_outlier_roc_auc: thin("h_outlier_roc_auc"),
            h_outlier_ap: thin("h_outlier_ap"),
            h_outlier_p_at_k: thin("h_outlier_p_at_k"),
            h_outlier_tpr_at_fpr: thin("h_outlier_tpr_at_fpr"),
            median_homogeneity: at("median_homogeneity"),
            median_completeness: at("median_completeness"),
            median_h_homogeneity: at("median_h_homogeneity"),
            median_h_completeness: at("median_h_completeness"),
        }
    }

    pub fn kpi(&self, metric: RankMetric) -> Option<f64> {
        Some(match metric {
            RankMetric::VMeasure => self.v_measure.kpi,
            RankMetric::MacroF1 => self.macro_f1.kpi,
            RankMetric::Ami => self.ami.kpi,
            RankMetric::Cmm => self.cmm.kpi,
            RankMetric::HAri => self.h_ari.kpi,
            RankMetric::HNmi => self.h_nmi.kpi,
            RankMetric::HPurity => self.h_purity.kpi,
            RankMetric::HVMeasure => self.h_v_measure.kpi,
            RankMetric::HMacroF1 => self.h_macro_f1.kpi,
            RankMetric::HAmi => self.h_ami.kpi,
            RankMetric::HCmm => self.h_cmm.kpi,
            RankMetric::OutlierPAtK => self.outlier_p_at_k.kpi,
            RankMetric::OutlierTprAtFpr => self.outlier_tpr_at_fpr.kpi,
            RankMetric::HOutlierRocAuc => self.h_outlier_roc_auc.kpi,
            RankMetric::HOutlierAp => self.h_outlier_ap.kpi,
            RankMetric::HOutlierPAtK => self.h_outlier_p_at_k.kpi,
            RankMetric::HOutlierTprAtFpr => self.h_outlier_tpr_at_fpr.kpi,
            _ => return None,
        })
    }
}

fn seed_mean(files: &[PointEval], pick: fn(&PointEval) -> f64) -> f64 {
    let xs: Vec<f64> = files.iter().map(pick).collect();
    mean_std(&xs).0
}

fn kpi_series(means: &[f64], pad_to: Option<usize>, floor: f64) -> Vec<f64> {
    match pad_to {
        Some(n) if means.len() < n => pad_repeats(means, n, floor),
        _ => means.to_vec(),
    }
}

fn full_span(
    per_seed: &[Vec<PointEval>],
    pick: fn(&PointEval) -> f64,
    agg: RepeatAgg,
    param: f64,
    pad_to: Option<usize>,
    floor: f64,
) -> FullSpan {
    let means: Vec<f64> = per_seed.iter().map(|files| seed_mean(files, pick)).collect();
    let (median, min, max) = crate::grid::median_min_max(&means);
    let kpi = repeat_reduce(&kpi_series(&means, pad_to, floor), agg, param);
    let mut file_order: Vec<&str> = Vec::new();
    for files in per_seed {
        for ev in files {
            if !file_order.iter().any(|path| *path == ev.rel_path) {
                file_order.push(ev.rel_path.as_str());
            }
        }
    }
    let file_medians: Vec<f64> = file_order
        .iter()
        .map(|path| {
            let xs: Vec<f64> = per_seed
                .iter()
                .flat_map(|files| files.iter())
                .filter(|ev| ev.rel_path == *path)
                .map(pick)
                .collect();
            let (median, _, _) = crate::grid::median_min_max(&xs);
            median
        })
        .collect();
    let (mean, std) = mean_std(&file_medians);
    FullSpan {
        mean,
        std,
        median,
        min,
        max,
        kpi,
    }
}

fn thin_pair(
    per_seed: &[Vec<PointEval>],
    pick: fn(&PointEval) -> f64,
    agg: RepeatAgg,
    param: f64,
    pad_to: Option<usize>,
    floor: f64,
) -> ThinPair {
    let means: Vec<f64> = per_seed.iter().map(|files| seed_mean(files, pick)).collect();
    let (median, _, _) = crate::grid::median_min_max(&means);
    ThinPair {
        median,
        kpi: repeat_reduce(&kpi_series(&means, pad_to, floor), agg, param),
    }
}

/// Ranking score of one evaluated file. Horizon and outlier fields follow `--metric`.
pub fn point_rank_score(eval: &PointEval, metric: RankMetric) -> f64 {
    match metric {
        RankMetric::Ari => eval.scores.ari,
        RankMetric::Nmi => eval.scores.nmi,
        RankMetric::Purity => eval.scores.purity,
        RankMetric::VMeasure => eval.scores.v_measure,
        RankMetric::MacroF1 => eval.scores.macro_f1,
        RankMetric::Ami => eval.scores.ami,
        RankMetric::Cmm => eval.scores.cmm,
        RankMetric::OutlierRocAuc => eval.outlier_roc_auc,
        RankMetric::OutlierAp => eval.outlier_ap,
        RankMetric::OutlierPAtK => eval.outlier_p_at_k,
        RankMetric::OutlierTprAtFpr => eval.outlier_tpr_at_fpr,
        RankMetric::Ts => eval.scores.ts,
        RankMetric::HAri => eval.horizon.ari,
        RankMetric::HNmi => eval.horizon.nmi,
        RankMetric::HPurity => eval.horizon.purity,
        RankMetric::HVMeasure => eval.horizon.v_measure,
        RankMetric::HMacroF1 => eval.horizon.macro_f1,
        RankMetric::HAmi => eval.horizon.ami,
        RankMetric::HCmm => eval.horizon.cmm,
        RankMetric::HOutlierRocAuc => eval.horizon.roc_auc,
        RankMetric::HOutlierAp => eval.horizon.average_precision,
        RankMetric::HOutlierPAtK => eval.horizon.precision_at_k,
        RankMetric::HOutlierTprAtFpr => eval.horizon.tpr_at_fpr,
    }
}

pub fn extra_scores(
    per_seed: &[Vec<PointEval>],
    agg: RepeatAgg,
    param: f64,
    pad_to: Option<usize>,
) -> ExtraScores {
    let med = |pick: fn(&PointEval) -> f64| {
        let means: Vec<f64> = per_seed.iter().map(|files| seed_mean(files, pick)).collect();
        let (median, _, _) = crate::grid::median_min_max(&means);
        median
    };
    ExtraScores {
        v_measure: full_span(
            per_seed,
            |e| e.scores.v_measure,
            agg,
            param,
            pad_to,
            RankMetric::VMeasure.floor(),
        ),
        macro_f1: full_span(
            per_seed,
            |e| e.scores.macro_f1,
            agg,
            param,
            pad_to,
            RankMetric::MacroF1.floor(),
        ),
        ami: full_span(
            per_seed,
            |e| e.scores.ami,
            agg,
            param,
            pad_to,
            RankMetric::Ami.floor(),
        ),
        cmm: full_span(
            per_seed,
            |e| e.scores.cmm,
            agg,
            param,
            pad_to,
            RankMetric::Cmm.floor(),
        ),
        h_ari: full_span(
            per_seed,
            |e| e.horizon.ari,
            agg,
            param,
            pad_to,
            RankMetric::HAri.floor(),
        ),
        h_nmi: full_span(
            per_seed,
            |e| e.horizon.nmi,
            agg,
            param,
            pad_to,
            RankMetric::HNmi.floor(),
        ),
        h_purity: full_span(
            per_seed,
            |e| e.horizon.purity,
            agg,
            param,
            pad_to,
            RankMetric::HPurity.floor(),
        ),
        h_v_measure: full_span(
            per_seed,
            |e| e.horizon.v_measure,
            agg,
            param,
            pad_to,
            RankMetric::HVMeasure.floor(),
        ),
        h_macro_f1: full_span(
            per_seed,
            |e| e.horizon.macro_f1,
            agg,
            param,
            pad_to,
            RankMetric::HMacroF1.floor(),
        ),
        h_ami: full_span(
            per_seed,
            |e| e.horizon.ami,
            agg,
            param,
            pad_to,
            RankMetric::HAmi.floor(),
        ),
        h_cmm: full_span(
            per_seed,
            |e| e.horizon.cmm,
            agg,
            param,
            pad_to,
            RankMetric::HCmm.floor(),
        ),
        outlier_p_at_k: thin_pair(
            per_seed,
            |e| e.outlier_p_at_k,
            agg,
            param,
            pad_to,
            RankMetric::OutlierPAtK.floor(),
        ),
        outlier_tpr_at_fpr: thin_pair(
            per_seed,
            |e| e.outlier_tpr_at_fpr,
            agg,
            param,
            pad_to,
            RankMetric::OutlierTprAtFpr.floor(),
        ),
        h_outlier_roc_auc: thin_pair(
            per_seed,
            |e| e.horizon.roc_auc,
            agg,
            param,
            pad_to,
            RankMetric::HOutlierRocAuc.floor(),
        ),
        h_outlier_ap: thin_pair(
            per_seed,
            |e| e.horizon.average_precision,
            agg,
            param,
            pad_to,
            RankMetric::HOutlierAp.floor(),
        ),
        h_outlier_p_at_k: thin_pair(
            per_seed,
            |e| e.horizon.precision_at_k,
            agg,
            param,
            pad_to,
            RankMetric::HOutlierPAtK.floor(),
        ),
        h_outlier_tpr_at_fpr: thin_pair(
            per_seed,
            |e| e.horizon.tpr_at_fpr,
            agg,
            param,
            pad_to,
            RankMetric::HOutlierTprAtFpr.floor(),
        ),
        median_homogeneity: med(|e| e.scores.homogeneity),
        median_completeness: med(|e| e.scores.completeness),
        median_h_homogeneity: med(|e| e.horizon.homogeneity),
        median_h_completeness: med(|e| e.horizon.completeness),
    }
}

/// Trial KPI across seeds. `elapsed_s` is the mean file time across seeds, not a sum.
/// The scatter run is excluded.
pub struct TrialKpi {
    pub n_repeats: usize,
    pub viz_seed: Option<u64>,
    pub ari: ScoreSpan,
    pub nmi: ScoreSpan,
    pub purity: ScoreSpan,
    pub ts: ScoreSpan,
    /// Mean of the per-seed mean file times. Scatter is excluded.
    pub elapsed_s: f64,
    pub elapsed_min: f64,
    pub elapsed_max: f64,
}

pub struct SearchTrialRow {
    pub trial: usize,
    /// Set when TPE/DE scored this trial on one file. Empty for grid/random.
    pub file: String,
    pub hparams: HParams,
    /// Baseline draw, parallel to [`SearchMeta::param_columns`]. Empty for SDO.
    pub param_values: Vec<f64>,
    pub n_files: usize,
    /// Mean and sample std of the per-file medians (across files).
    pub mean_ari: f64,
    pub std_ari: f64,
    pub mean_nmi: f64,
    pub std_nmi: f64,
    pub mean_purity: f64,
    pub std_purity: f64,
    pub mean_ts: f64,
    pub std_ts: f64,
    /// Median / min / max across seeds of each seed's mean-across-files score.
    pub median_ari: f64,
    pub min_ari: f64,
    pub max_ari: f64,
    pub median_nmi: f64,
    pub min_nmi: f64,
    pub max_nmi: f64,
    pub median_purity: f64,
    pub min_purity: f64,
    pub max_purity: f64,
    pub median_ts: f64,
    pub min_ts: f64,
    pub max_ts: f64,
    /// Median across seeds of each seed's mean-across-files outlier score.
    pub median_outlier_roc_auc: f64,
    pub median_outlier_ap: f64,
    /// Repeat-aggregator KPI of the same per-seed means. Search ranks by these.
    pub kpi_ari: f64,
    pub kpi_nmi: f64,
    pub kpi_purity: f64,
    pub kpi_ts: f64,
    pub kpi_outlier_roc_auc: f64,
    pub kpi_outlier_ap: f64,
    pub extra: ExtraScores,
    pub mean_n_unassigned: f64,
    /// Mean of the per-seed mean file times.
    pub elapsed_s: f64,
    pub elapsed_min: f64,
    pub elapsed_max: f64,
    /// Seeds that actually ran. Below `n_repeats` when repeat pruning stopped the trial.
    pub repeats_done: usize,
    /// True when remaining repeats were skipped because the optimistic KPI could not beat the best.
    pub repeat_pruned: bool,
}

impl SearchTrialRow {
    pub fn rank_kpi(&self, metric: RankMetric) -> f64 {
        if let Some(value) = self.extra.kpi(metric) {
            return value;
        }
        pick_metric(
            metric,
            self.kpi_ari,
            self.kpi_nmi,
            self.kpi_purity,
            self.kpi_ts,
            self.kpi_outlier_roc_auc,
            self.kpi_outlier_ap,
        )
    }
}

pub struct SearchDetailRow {
    pub trial: usize,
    pub seed: u64,
    pub hparams: HParams,
    /// Resolved baseline parameters for this file. Empty for SDO.
    pub detail_values: Vec<f64>,
    pub eval: PointEval,
}

pub struct SearchMeta {
    /// `sdo`, `dbstream`, `denstream`, or `clustream`.
    pub algorithm: String,
    /// When non-empty, `search.csv` uses these columns instead of the SDO hyperparameters.
    pub param_columns: Vec<String>,
    /// Resolved per-file columns in `search_detail.csv`.
    pub detail_columns: Vec<String>,
    pub mode: SearchMode,
    pub metric: RankMetric,
    pub n_trials: usize,
    pub search_seed: u64,
    pub sample: String,
    pub tpe_startup: usize,
    pub tpe_gamma: f64,
    pub tpe_init: String,
    pub tpe_random: f64,
    pub de_population: String,
    /// Comma-separated `--log-scale` names, empty when every range is linear.
    pub log_scale: String,
    pub window: usize,
    pub horizon: usize,
    pub cmm_horizon: usize,
    pub outlier_fpr: f64,
    /// Leading points excluded from ARI / NMI / purity / TS.
    pub score_offset: usize,
    /// Model RNG seed (`--seed`), not the search sampler seed.
    /// KPI repeats use `seed`, `seed+1`, … (`n_repeats` times).
    pub seed: u64,
    pub n_repeats: usize,
    /// `--repeat-agg` and its scalar. `penalized-median` at `0` is the median.
    pub repeat_agg: String,
    pub repeat_agg_param: f64,
    pub batch_mode: String,
    pub chunk_size: usize,
    pub weighted_sampling: bool,
    pub weighted_observe: bool,
    /// `--sample-repair` (`full` matches the library default).
    pub sample_repair: String,
    /// `--initial-points` path when set.
    pub initial_points: Option<String>,
    /// `--ratio-agg` value (`geometric-mean` matches the library default).
    pub ratio_agg: String,
    /// `--observe-ratio-agg` (`geometric-mean` matches the library default).
    pub observe_ratio_agg: String,
    pub outlier_score: String,
    pub absolute_outlier_agg: String,
    pub relative_outlier_agg: String,
    pub label_outliers: bool,
    pub weight_labels_by_fit: bool,
    /// Relative score at `outlier_ref_ratio`. Not searched.
    pub outlier_ref_prob: f64,
    pub reverse_warmup: bool,
    /// `--compute-ts`. When false, Temporal Silhouette is skipped.
    pub compute_ts: bool,
    pub ts_window: usize,
    pub ts_neighbors: usize,
    pub ts_sigma: f64,
    /// Display path for `--data-dir` in generated run commands.
    pub data_dir: String,
    /// Display path for `--out-dir` in generated run commands.
    pub out_dir: String,
    /// Relative/absolute `--file` selector used for the search (mutually exclusive with `glob`).
    pub file: Option<String>,
    /// `--glob` selector used for the search (mutually exclusive with `file`).
    pub glob: Option<String>,
    /// Completed trials in this optimizer run. For TPE and DE this can be below `n_trials`.
    pub trials_done: usize,
    /// `budget`, `patience`, `plateau`, or `ceiling`. Empty for grid and random.
    pub stop_reason: String,
    pub stop_patience: Option<usize>,
    pub stop_min_delta: Option<f64>,
    pub stop_plateau_window: Option<usize>,
    pub stop_plateau_rel: Option<f64>,
    /// Drop remaining KPI repeats once the optimistic bound cannot beat the current best.
    pub repeat_prune: bool,
    /// Completed repeats before that prune check may fire.
    pub repeat_prune_after: usize,
}

fn optimizer_stop_line(meta: &SearchMeta) -> String {
    if meta.mode != crate::grid::SearchMode::Tpe && meta.mode != crate::grid::SearchMode::De {
        return String::new();
    }
    let num = |value: Option<usize>| value.map(|n| n.to_string()).unwrap_or_else(|| "off".into());
    let delta = meta
        .stop_min_delta
        .map(|value| value.to_string())
        .unwrap_or_else(|| "off".into());
    let rel = meta
        .stop_plateau_rel
        .map(|value| value.to_string())
        .unwrap_or_else(|| "off".into());
    format!(
        "trials-done: `{}` / `{}` · stop: `{}` · stop-patience: `{}` · stop-min-delta: `{}` · stop-plateau-window: `{}` · stop-plateau-rel: `{}` · repeat-prune: `{}` · repeat-prune-after: `{}`\n\n",
        meta.trials_done,
        meta.n_trials,
        meta.stop_reason,
        num(meta.stop_patience),
        delta,
        num(meta.stop_plateau_window),
        rel,
        meta.repeat_prune,
        meta.repeat_prune_after,
    )
}

pub fn plot_label_hist(path: &Path, y_pred: &[i64]) -> Result<()> {
    let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
    for &l in y_pred {
        *counts.entry(l).or_insert(0) += 1;
    }
    let labels: Vec<String> = counts.keys().map(|k| k.to_string()).collect();
    let values: Vec<usize> = counts.values().copied().collect();
    let max_y = values.iter().copied().max().unwrap_or(1).max(1);

    let root = SVGBackend::new(path, (720, 360)).into_drawing_area();
    root.fill(&WHITE)?;
    let mut chart = ChartBuilder::on(&root)
        .caption("Predicted labels", ("sans-serif", 18))
        .margin(12)
        .x_label_area_size(40)
        .y_label_area_size(50)
        .build_cartesian_2d(
            0usize..(labels.len() + 1).max(1),
            0usize..(max_y + max_y / 10 + 1),
        )?;
    chart
        .configure_mesh()
        .x_labels(labels.len().min(20))
        .x_label_formatter(&|i| labels.get(*i).cloned().unwrap_or_default())
        .y_desc("count")
        .draw()?;
    chart.draw_series(
        values
            .iter()
            .enumerate()
            .map(|(i, &v)| Rectangle::new([(i, 0), (i + 1, v)], BLUE.filled())),
    )?;
    root.present()?;
    Ok(())
}

pub fn plot_clusters_over_time(path: &Path, series: &[(usize, usize)]) -> Result<()> {
    let max_x = series.last().map(|(x, _)| *x).unwrap_or(1).max(1);
    let max_y = series.iter().map(|(_, y)| *y).max().unwrap_or(1).max(1);
    let root = SVGBackend::new(path, (720, 360)).into_drawing_area();
    root.fill(&WHITE)?;
    let mut chart = ChartBuilder::on(&root)
        .caption("Unique predicted clusters (cumulative)", ("sans-serif", 18))
        .margin(12)
        .x_label_area_size(40)
        .y_label_area_size(50)
        .build_cartesian_2d(0usize..max_x, 0usize..(max_y + 1))?;
    chart
        .configure_mesh()
        .x_desc("points")
        .y_desc("unique labels")
        .draw()?;
    chart.draw_series(LineSeries::new(series.iter().map(|(x, y)| (*x, *y)), RED))?;
    root.present()?;
    Ok(())
}

pub fn plot_scores_over_time(path: &Path, scores: &[f64], max_points: usize) -> Result<()> {
    if scores.is_empty() {
        let root = SVGBackend::new(path, (720, 360)).into_drawing_area();
        root.fill(&WHITE)?;
        root.present()?;
        return Ok(());
    }
    let step = (scores.len() / max_points.max(1)).max(1);
    let sampled: Vec<(usize, f64)> = scores
        .iter()
        .enumerate()
        .filter(|(i, _)| i % step == 0 || *i + 1 == scores.len())
        .map(|(i, s)| (i + 1, *s))
        .collect();
    let max_x = sampled.last().map(|(x, _)| *x).unwrap_or(1).max(1);
    let mut ymin = sampled
        .iter()
        .map(|(_, y)| *y)
        .fold(f64::INFINITY, f64::min);
    let mut ymax = sampled
        .iter()
        .map(|(_, y)| *y)
        .fold(f64::NEG_INFINITY, f64::max);
    if !ymin.is_finite() || !ymax.is_finite() || (ymax - ymin).abs() < 1e-12 {
        ymin = 0.0;
        ymax = 1.0;
    }
    let pad = (ymax - ymin) * 0.05;
    let root = SVGBackend::new(path, (720, 360)).into_drawing_area();
    root.fill(&WHITE)?;
    let mut chart = ChartBuilder::on(&root)
        .caption("Outlier score", ("sans-serif", 18))
        .margin(12)
        .x_label_area_size(40)
        .y_label_area_size(50)
        .build_cartesian_2d(0usize..max_x, (ymin - pad)..(ymax + pad))?;
    chart
        .configure_mesh()
        .x_desc("points")
        .y_desc("score")
        .draw()?;
    chart.draw_series(LineSeries::new(sampled, BLACK))?;
    root.present()?;
    Ok(())
}

fn fmt_opt(s: Option<ClusterScores>, f: impl Fn(&ClusterScores) -> f64) -> String {
    match s {
        Some(sc) if sc.n_eval > 0 && f(&sc).is_finite() => format!("{:.4}", f(&sc)),
        _ => "n/a".to_string(),
    }
}

fn fmt_score(v: f64) -> String {
    if v.is_finite() {
        format!("{v:.4}")
    } else {
        "n/a".to_string()
    }
}

fn point_tail(ev: &PointEval) -> String {
    let s = &ev.scores;
    let h = &ev.horizon;
    [
        s.homogeneity,
        s.completeness,
        s.v_measure,
        s.macro_f1,
        s.ami,
        s.cmm,
        ev.outlier_p_at_k,
        ev.outlier_tpr_at_fpr,
        h.ari,
        h.nmi,
        h.purity,
        h.homogeneity,
        h.completeness,
        h.v_measure,
        h.macro_f1,
        h.ami,
        h.cmm,
        h.roc_auc,
        h.average_precision,
        h.precision_at_k,
        h.tpr_at_fpr,
        ev.window.map(|s| s.v_measure).unwrap_or(f64::NAN),
        ev.window.map(|s| s.macro_f1).unwrap_or(f64::NAN),
        ev.window.map(|s| s.ami).unwrap_or(f64::NAN),
        ev.window.map(|s| s.cmm).unwrap_or(f64::NAN),
        ev.window.map(|s| s.ts).unwrap_or(f64::NAN),
        ev.window
            .map(|s| s.homogeneity)
            .unwrap_or(f64::NAN),
        ev.window
            .map(|s| s.completeness)
            .unwrap_or(f64::NAN),
        ev.window_outlier
            .map(|s| s.roc_auc)
            .unwrap_or(f64::NAN),
        ev.window_outlier
            .map(|s| s.average_precision)
            .unwrap_or(f64::NAN),
        ev.window_outlier
            .map(|s| s.precision_at_k)
            .unwrap_or(f64::NAN),
        ev.window_outlier
            .map(|s| s.tpr_at_fpr)
            .unwrap_or(f64::NAN),
    ]
    .into_iter()
    .map(fmt_score)
    .collect::<Vec<_>>()
    .join(",")
}

pub fn plot_score_hist(path: &Path, scores: &[f64]) -> Result<()> {
    let finite: Vec<f64> = scores.iter().copied().filter(|v| v.is_finite()).collect();
    let mut counts = [0usize; 20];
    if let (Some(lo), Some(hi)) = (
        finite.iter().copied().reduce(f64::min),
        finite.iter().copied().reduce(f64::max),
    ) {
        let span = (hi - lo).max(f64::EPSILON);
        for value in finite {
            let mut bin = ((value - lo) / span * 20.0).floor() as usize;
            if bin > 19 {
                bin = 19;
            }
            counts[bin] += 1;
        }
    }
    let labels: Vec<String> = (0..20).map(|i| i.to_string()).collect();
    let values: Vec<usize> = counts.to_vec();
    let max_y = values.iter().copied().max().unwrap_or(1).max(1);
    let root = SVGBackend::new(path, (720, 360)).into_drawing_area();
    root.fill(&WHITE)?;
    let mut chart = ChartBuilder::on(&root)
        .caption("Outlier score", ("sans-serif", 18))
        .margin(12)
        .x_label_area_size(40)
        .y_label_area_size(50)
        .build_cartesian_2d(0usize..21, 0usize..(max_y + max_y / 10 + 1))?;
    chart
        .configure_mesh()
        .x_labels(10)
        .x_label_formatter(&|i| labels.get(*i).cloned().unwrap_or_default())
        .y_desc("count")
        .draw()?;
    chart.draw_series(
        values
            .iter()
            .enumerate()
            .map(|(i, &v)| Rectangle::new([(i, 0), (i + 1, v)], BLUE.filled())),
    )?;
    root.present()?;
    Ok(())
}

pub fn write_score_predictions(path: &Path, y_true: &[i64], scores: &[f64]) -> Result<()> {
    let mut out = String::from("index,y_true,score\n");
    for (i, (&t, &s)) in y_true.iter().zip(scores).enumerate() {
        out.push_str(&format!("{i},{t},{s}\n"));
    }
    fs::write(path, out).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

pub fn write_predictions(
    path: &Path,
    y_true: &[i64],
    y_pred: &[i64],
    scores: &[f64],
) -> Result<()> {
    let mut out = String::from("index,y_true,y_pred,score\n");
    for (i, ((&t, &p), &s)) in y_true.iter().zip(y_pred).zip(scores).enumerate() {
        out.push_str(&format!("{i},{t},{p},{s}\n"));
    }
    fs::write(path, out).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

pub fn write_summaries(
    out_dir: &Path,
    results: &[SummaryFile],
    kpi: &TrialKpi,
    window: usize,
    score_offset: usize,
    hp: &HParams,
    batch_mode: &str,
    chunk_size: usize,
    weighted_sampling: bool,
    weighted_observe: bool,
    sample_repair: &str,
    ratio_agg: &str,
    observe_ratio_agg: &str,
    outlier_score: &str,
    absolute_outlier_agg: &str,
    relative_outlier_agg: &str,
    label_outliers: bool,
    weight_labels_by_fit: bool,
    outlier_ref_prob: f64,
    reverse_warmup: bool,
    task: &str,
    algorithm: &str,
) -> Result<()> {
    let mut csv = String::from(
        "file,n_rows,n_features,n_eval,n_noise_true,n_unassigned,n_true_clusters,n_pred_clusters,ari,nmi,purity,ts,outlier_roc_auc,outlier_ap,ari_min,ari_max,nmi_min,nmi_max,purity_min,purity_max,ts_min,ts_max,window_ari,window_nmi,window_purity,k,x,t,chi,zeta,rho,target_sampling_rate,neutral_ratio,max_weight,observe_neutral_ratio,observe_max_weight,outlier_ref_ratio,chi_buffer,batch_mode,chunk_size,e,weighted_sampling,weighted_observe,sample_repair,ratio_agg,observe_ratio_agg,outlier_score,absolute_outlier_agg,relative_outlier_agg,outlier_ref_prob,label_outliers,weight_labels_by_fit,reverse_warmup,elapsed_s,task,algorithm,homogeneity,completeness,v_measure,macro_f1,ami,cmm,outlier_p_at_k,outlier_tpr_at_fpr,h_ari,h_nmi,h_purity,h_homogeneity,h_completeness,h_v_measure,h_macro_f1,h_ami,h_cmm,h_outlier_roc_auc,h_outlier_ap,h_outlier_p_at_k,h_outlier_tpr_at_fpr,window_v_measure,window_macro_f1,window_ami,window_cmm,window_ts,window_homogeneity,window_completeness,window_outlier_roc_auc,window_outlier_ap,window_outlier_p_at_k,window_outlier_tpr_at_fpr\n",
    );
    let viz_seed_label = match kpi.viz_seed {
        Some(seed) => seed.to_string(),
        None => "none".to_string(),
    };
    let outlier = algorithm == "sdostream";
    let show_outlier = outlier || label_outliers;
    let title = if outlier {
        "sdostream evaluation"
    } else {
        "sdostream-c evaluation"
    };
    let mut md = format!("# {title}\n\n");
    let protocol = crate::schema::RunProtocol::named_protocol(algorithm);
    md.push_str(&format!(
        "Protocol: `{protocol}` · noise: true class `-1` · outlier: predicted anomaly · unassigned: `-2` · Window size: `{window}` · score-offset: `{score_offset}` · n-repeats: `{}` · viz-seed: `{viz_seed_label}` · batch-mode: `{}` · chunk-size: `{chunk_size}` · e: `{}` · weighted_sampling: `{weighted_sampling}` · weighted_observe: `{weighted_observe}` · sample_repair: `{sample_repair}` · ratio_agg: `{ratio_agg}` · observe_ratio_agg: `{observe_ratio_agg}` · outlier_score: `{outlier_score}` · absolute_outlier_agg: `{absolute_outlier_agg}` · relative_outlier_agg: `{relative_outlier_agg}` · outlier_ref_prob: `{outlier_ref_prob}` · label_outliers: `{label_outliers}` · weight_labels_by_fit: `{weight_labels_by_fit}` · reverse_warmup: `{reverse_warmup}`\n\n",
        kpi.n_repeats,
        batch_mode,
        hp.e
    ));
    md.push_str(&format!("{hp}\n\n"));
    if outlier {
        md.push_str("| file | n | ROC AUC | AP | P@k |\n");
        md.push_str("|---|---:|---:|---:|---:|\n");
    } else if show_outlier {
        md.push_str("| file | n | ARI | NMI | purity | V | TS |\n");
        md.push_str("|---|---:|---:|---:|---:|---:|---:|\n");
    } else {
        md.push_str("| file | n | ARI | NMI | purity | V | TS |\n");
        md.push_str("|---|---:|---:|---:|---:|---:|---:|\n");
    }

    let mut html = String::from(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><title>TITLE</title>
<style>
body { font-family: sans-serif; margin: 1.5rem; color: #222; }
table { border-collapse: collapse; margin: 1rem 0; }
th, td { border: 1px solid #ccc; padding: 0.35rem 0.6rem; }
th { background: #f4f4f4; }
.plots img { max-width: 720px; width: 100%; }
h2 { margin-top: 2rem; }
</style></head><body>
<h1>TITLE</h1>
"#,
    );
    html = html.replace("TITLE", title);
    html.push_str(&format!(
        "<p>Window size: <code>{window}</code> · score-offset: <code>{score_offset}</code> · n-repeats: <code>{}</code> · viz-seed: <code>{}</code> · batch-mode: <code>{}</code> · chunk-size: <code>{chunk_size}</code> · e: <code>{}</code> · weighted_sampling: <code>{weighted_sampling}</code> · weighted_observe: <code>{weighted_observe}</code> · sample_repair: <code>{}</code> · ratio_agg: <code>{}</code> · observe_ratio_agg: <code>{}</code> · outlier_score: <code>{}</code> · absolute_outlier_agg: <code>{}</code> · relative_outlier_agg: <code>{}</code> · outlier_ref_prob: <code>{outlier_ref_prob}</code> · label_outliers: <code>{label_outliers}</code> · weight_labels_by_fit: <code>{weight_labels_by_fit}</code> · reverse_warmup: <code>{reverse_warmup}</code></p>",
        kpi.n_repeats,
        escape(&viz_seed_label),
        escape(batch_mode),
        hp.e,
        escape(sample_repair),
        escape(ratio_agg),
        escape(observe_ratio_agg),
        escape(outlier_score),
        escape(absolute_outlier_agg),
        escape(relative_outlier_agg)
    ));
    html.push_str(&format!("<p><code>{}</code></p>", escape(&hp.to_string())));
    if outlier {
        html.push_str("<table><thead><tr><th>file</th><th>n</th><th>ROC AUC</th><th>AP</th><th>P@k</th></tr></thead><tbody>");
    } else {
        html.push_str("<table><thead><tr><th>file</th><th>n</th><th>ARI</th><th>NMI</th><th>purity</th><th>V</th><th>TS</th></tr></thead><tbody>");
    }

    for row in results {
        let r = &row.result;
        let ev = &r.eval;
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{:.4},{},{},{}\n",
            csv_cell(&ev.rel_path),
            ev.n_rows,
            ev.n_features,
            ev.scores.n_eval,
            ev.n_noise_true,
            ev.n_unassigned,
            ev.scores.n_true_clusters,
            ev.scores.n_pred_clusters,
            fmt_score(row.ari.kpi),
            fmt_score(row.nmi.kpi),
            fmt_score(row.purity.kpi),
            fmt_score(row.ts.kpi),
            fmt_score(ev.outlier_roc_auc),
            fmt_score(ev.outlier_ap),
            fmt_score(row.ari.min),
            fmt_score(row.ari.max),
            fmt_score(row.nmi.min),
            fmt_score(row.nmi.max),
            fmt_score(row.purity.min),
            fmt_score(row.purity.max),
            fmt_score(row.ts.min),
            fmt_score(row.ts.max),
            fmt_opt(ev.window, |s| s.ari),
            fmt_opt(ev.window, |s| s.nmi),
            fmt_opt(ev.window, |s| s.purity),
            hparam_csv(hp, outlier),
            batch_mode,
            chunk_size,
            if outlier {
                String::new()
            } else {
                hp.e.to_string()
            },
            weighted_sampling,
            weighted_observe,
            sample_repair,
            ratio_agg,
            observe_ratio_agg,
            outlier_score,
            absolute_outlier_agg,
            relative_outlier_agg,
            outlier_ref_prob,
            if outlier { String::new() } else { label_outliers.to_string() },
            if outlier {
                String::new()
            } else {
                weight_labels_by_fit.to_string()
            },
            reverse_warmup,
            ev.elapsed_s,
            task,
            algorithm,
            point_tail(ev),
        ));
        if outlier {
            md.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                ev.rel_path,
                ev.n_rows,
                fmt_score(ev.outlier_roc_auc),
                fmt_score(ev.outlier_ap),
                fmt_score(ev.outlier_p_at_k),
            ));
            html.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(&ev.rel_path),
                ev.n_rows,
                fmt_score(ev.outlier_roc_auc),
                fmt_score(ev.outlier_ap),
                fmt_score(ev.outlier_p_at_k),
            ));
        } else {
            md.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} | {} |\n",
                ev.rel_path,
                ev.n_rows,
                fmt_span_text(row.ari),
                fmt_span_text(row.nmi),
                fmt_span_text(row.purity),
                fmt_score(ev.scores.v_measure),
                fmt_span_text(row.ts),
            ));
            html.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(&ev.rel_path),
                ev.n_rows,
                fmt_span_html(row.ari),
                fmt_span_html(row.nmi),
                fmt_span_html(row.purity),
                fmt_score(ev.scores.v_measure),
                fmt_span_html(row.ts),
            ));
        }
    }
    html.push_str("</tbody></table>");

    for row in results {
        let r = &row.result;
        let e = &r.eval;
        html.push_str(&format!(
            "<h2>{}</h2><p>eval points (non-noise): {}, true clusters: {}, pred clusters: {}, unassigned: {}, outlier ROC AUC: {}, outlier AP: {}</p>",
            escape(&e.rel_path),
            e.scores.n_eval,
            e.scores.n_true_clusters,
            e.scores.n_pred_clusters,
            e.n_unassigned,
            fmt_score(e.outlier_roc_auc),
            fmt_score(e.outlier_ap),
        ));
        html.push_str("<div class=\"plots\">");
        for p in [&r.hist_svg, &r.clusters_svg, &r.scores_svg] {
            let rel = rel_href(out_dir, p);
            html.push_str(&format!("<p><img src=\"{rel}\" alt=\"{rel}\"></p>"));
        }
        if let Some(scatter) = &r.scatter_html {
            let rel = rel_href(out_dir, scatter);
            html.push_str(&format!(
                "<p><a href=\"{rel}\">scatter player (ground truth vs predicted)</a></p>"
            ));
            html.push_str(&format!(
                "<iframe src=\"{rel}\" title=\"scatter\" style=\"width:100%;max-width:1100px;height:780px;border:1px solid #ccc;\"></iframe>"
            ));
        }
        html.push_str("</div>");
    }
    html.push_str("</body></html>");

    let viz_seed_csv = match kpi.viz_seed {
        Some(seed) => seed.to_string(),
        None => String::new(),
    };
    let kpi_csv = format!(
        "n_repeats,viz_seed,median_ari,min_ari,max_ari,median_nmi,min_nmi,max_nmi,median_purity,min_purity,max_purity,median_ts,min_ts,max_ts,elapsed_s,elapsed_min,elapsed_max\n{},{},{},{},{},{},{},{},{},{},{},{},{},{},{:.4},{:.4},{:.4}\n",
        kpi.n_repeats,
        viz_seed_csv,
        fmt_score(kpi.ari.kpi),
        fmt_score(kpi.ari.min),
        fmt_score(kpi.ari.max),
        fmt_score(kpi.nmi.kpi),
        fmt_score(kpi.nmi.min),
        fmt_score(kpi.nmi.max),
        fmt_score(kpi.purity.kpi),
        fmt_score(kpi.purity.min),
        fmt_score(kpi.purity.max),
        fmt_score(kpi.ts.kpi),
        fmt_score(kpi.ts.min),
        fmt_score(kpi.ts.max),
        kpi.elapsed_s,
        kpi.elapsed_min,
        kpi.elapsed_max,
    );

    fs::write(out_dir.join("summary.csv"), csv)?;
    fs::write(out_dir.join("kpi.csv"), kpi_csv)?;
    fs::write(out_dir.join("summary.md"), md)?;
    fs::write(out_dir.join("index.html"), html)?;
    write_horizon_csv(out_dir, results)?;
    Ok(())
}

fn write_horizon_csv(out_dir: &Path, results: &[SummaryFile]) -> Result<()> {
    let mut csv = String::from(
        "file,end,ari,nmi,purity,homogeneity,completeness,v_measure,macro_f1,ami,cmm,outlier_roc_auc,outlier_ap,outlier_p_at_k,outlier_tpr_at_fpr\n",
    );
    for row in results {
        for block in &row.result.horizon_blocks {
            let s = &block.scores;
            let o = &block.outlier;
            csv.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
                csv_cell(&row.result.eval.rel_path),
                block.end,
                fmt_score(s.ari),
                fmt_score(s.nmi),
                fmt_score(s.purity),
                fmt_score(s.homogeneity),
                fmt_score(s.completeness),
                fmt_score(s.v_measure),
                fmt_score(s.macro_f1),
                fmt_score(s.ami),
                fmt_score(s.cmm),
                fmt_score(o.roc_auc),
                fmt_score(o.average_precision),
                fmt_score(o.precision_at_k),
                fmt_score(o.tpr_at_fpr),
            ));
        }
    }
    fs::write(out_dir.join("horizon.csv"), csv)?;
    Ok(())
}

fn repeats_label(done: usize, pruned: bool) -> String {
    if pruned {
        format!("{done} pruned")
    } else {
        done.to_string()
    }
}

fn fmt_span_text(span: ScoreSpan) -> String {
    let med = fmt_score(span.kpi);
    if fmt_score(span.min) == med && fmt_score(span.max) == med {
        med
    } else {
        format!("{med} ({}–{})", fmt_score(span.min), fmt_score(span.max))
    }
}

fn fmt_span_html(span: ScoreSpan) -> String {
    let med = fmt_score(span.kpi);
    if fmt_score(span.min) == med && fmt_score(span.max) == med {
        med
    } else {
        format!(
            "{med}<br><small>{}–{}</small>",
            fmt_score(span.min),
            fmt_score(span.max)
        )
    }
}

fn hparam_csv(h: &HParams, outlier: bool) -> String {
    let chi = if outlier { String::new() } else { h.chi.to_string() };
    let zeta = if outlier { String::new() } else { h.zeta.to_string() };
    let chi_buffer = if outlier {
        String::new()
    } else {
        h.chi_buffer.to_string()
    };
    format!(
        "{},{},{},{chi},{zeta},{},{},{},{},{},{},{},{chi_buffer}",
        h.k,
        h.x,
        h.t,
        h.rho,
        h.target_sampling_rate,
        h.neutral_ratio,
        h.max_weight,
        h.observe_neutral_ratio,
        h.observe_max_weight,
        h.outlier_ref_ratio,
    )
}

/// One-line `cargo run` for a trial (easy to copy from `search.md`).
fn trial_run_command(meta: &SearchMeta, hp: &HParams) -> String {
    let mut cmd = format!(
        "cargo run --release -- --data-dir {} --out-dir {}",
        meta.data_dir, meta.out_dir
    );
    match (&meta.file, &meta.glob) {
        (Some(file), _) => {
            cmd.push_str(" --file ");
            cmd.push_str(file);
        }
        (None, Some(glob)) => {
            cmd.push_str(" --glob ");
            cmd.push_str(glob);
        }
        (None, None) => {}
    }
    if !meta.weighted_sampling {
        cmd.push_str(" --weighted-sampling false");
    }
    if meta.weighted_observe {
        cmd.push_str(" --weighted-observe true");
    }
    if meta.sample_repair != "full" {
        cmd.push_str(" --sample-repair ");
        cmd.push_str(&meta.sample_repair);
    }
    if let Some(path) = &meta.initial_points {
        cmd.push_str(" --initial-points ");
        cmd.push_str(path);
    }
    if meta.batch_mode != "parallel" {
        cmd.push_str(" --batch-mode ");
        cmd.push_str(&meta.batch_mode);
    }
    if meta.chunk_size != 16 {
        cmd.push_str(&format!(" --chunk-size {}", meta.chunk_size));
    }
    if meta.window != 1000 {
        cmd.push_str(&format!(" --window {}", meta.window));
    }
    if meta.horizon != 1000 {
        cmd.push_str(&format!(" --horizon {}", meta.horizon));
    }
    if meta.cmm_horizon != 1000 {
        cmd.push_str(&format!(" --cmm-horizon {}", meta.cmm_horizon));
    }
    if (meta.outlier_fpr - 0.01).abs() > 1e-12 {
        cmd.push_str(&format!(" --outlier-fpr {}", meta.outlier_fpr));
    }
    if meta.score_offset != 0 {
        cmd.push_str(&format!(" --score-offset {}", meta.score_offset));
    }
    if meta.seed != 0 {
        cmd.push_str(&format!(" --seed {}", meta.seed));
    }
    if meta.n_repeats != 1 {
        cmd.push_str(&format!(" --n-repeats {}", meta.n_repeats));
    }
    if meta.repeat_agg != "penalized-median" {
        cmd.push_str(" --repeat-agg ");
        cmd.push_str(&meta.repeat_agg);
    }
    let emit_param = match RepeatAgg::parse(&meta.repeat_agg) {
        Some(agg) => meta.repeat_agg_param != agg.default_param(),
        None => true,
    };
    if emit_param {
        cmd.push_str(&format!(" --repeat-agg-param {}", meta.repeat_agg_param));
    }
    if hp.e != 3 {
        cmd.push_str(&format!(" --e {}", hp.e));
    }
    if meta.ratio_agg != "geometric-mean" {
        cmd.push_str(" --ratio-agg ");
        cmd.push_str(&meta.ratio_agg);
    }
    if meta.observe_ratio_agg != "geometric-mean" {
        cmd.push_str(" --observe-ratio-agg ");
        cmd.push_str(&meta.observe_ratio_agg);
    }
    if meta.outlier_score != "both" {
        cmd.push_str(" --outlier-score ");
        cmd.push_str(&meta.outlier_score);
    }
    if meta.absolute_outlier_agg != "median" {
        cmd.push_str(" --absolute-outlier-agg ");
        cmd.push_str(&meta.absolute_outlier_agg);
    }
    if meta.relative_outlier_agg != "geometric-mean" {
        cmd.push_str(" --relative-outlier-agg ");
        cmd.push_str(&meta.relative_outlier_agg);
    }
    if !meta.label_outliers {
        cmd.push_str(" --label-outliers false");
    }
    if !meta.weight_labels_by_fit {
        cmd.push_str(" --weight-labels-by-fit false");
    }
    if meta.outlier_ref_prob != 0.5 {
        cmd.push_str(&format!(" --outlier-ref-prob {}", meta.outlier_ref_prob));
    }
    if meta.reverse_warmup {
        cmd.push_str(" --reverse-warmup");
    }
    if !meta.compute_ts {
        cmd.push_str(" --compute-ts false");
    } else {
        if meta.ts_window != 100 {
            cmd.push_str(&format!(" --ts-window {}", meta.ts_window));
        }
        if meta.ts_neighbors != 1000 {
            cmd.push_str(&format!(" --ts-neighbors {}", meta.ts_neighbors));
        }
        if meta.ts_sigma != 1.0 {
            cmd.push_str(&format!(" --ts-sigma {}", meta.ts_sigma));
        }
    }
    cmd.push_str(&format!(
        " --k {} --x {} --t {} --chi {} --zeta {} --rho {} --target-sampling-rate {} --neutral-ratio {} --max-weight {} --observe-neutral-ratio {} --observe-max-weight {} --outlier-ref-ratio {} --chi-buffer {}",
        hp.k,
        hp.x,
        hp.t,
        hp.chi,
        hp.zeta,
        hp.rho,
        hp.target_sampling_rate,
        hp.neutral_ratio,
        hp.max_weight,
        hp.observe_neutral_ratio,
        hp.observe_max_weight,
        hp.outlier_ref_ratio,
        hp.chi_buffer
    ));
    cmd
}

pub fn write_search_reports(
    out_dir: &Path,
    trials: &[SearchTrialRow],
    details: &[SearchDetailRow],
    meta: &SearchMeta,
    prior_detail: &[String],
) -> Result<()> {
    if !meta.param_columns.is_empty() {
        return write_baseline_search_reports(out_dir, trials, details, meta, prior_detail);
    }
    let with_file = trials_have_file(trials);
    let mut csv = search_csv_header_for(with_file);
    let mut md = String::from("# SDOstream-clust hyperparameter search\n\n");
    md.push_str(&format!(
        "Mode: `{}` · metric: `{}` · trials: `{}` · search-seed: `{}` · log-scale: `{}` · window: `{}` · score-offset: `{}` · seed: `{}` · n-repeats: `{}` · batch-mode: `{}` · chunk-size: `{}` · weighted_sampling: `{}` · weighted_observe: `{}` · sample_repair: `{}` · ratio_agg: `{}` · observe_ratio_agg: `{}` · outlier_score: `{}` · absolute_outlier_agg: `{}` · relative_outlier_agg: `{}` · outlier_ref_prob: `{}` · label_outliers: `{}` · weight_labels_by_fit: `{}` · reverse_warmup: `{}` · repeat_agg: `{}` · repeat_agg_param: `{}`\n\n",
        meta.mode.as_str(),
        meta.metric.as_str(),
        meta.n_trials,
        meta.search_seed,
        log_scale_label(&meta.log_scale),
        meta.window,
        meta.score_offset,
        meta.seed,
        meta.n_repeats,
        meta.batch_mode,
        meta.chunk_size,
        meta.weighted_sampling,
        meta.weighted_observe,
        meta.sample_repair,
        meta.ratio_agg,
        meta.observe_ratio_agg,
        meta.outlier_score,
        meta.absolute_outlier_agg,
        meta.relative_outlier_agg,
        meta.outlier_ref_prob,
        meta.label_outliers,
        meta.weight_labels_by_fit,
        meta.reverse_warmup,
        meta.repeat_agg,
        meta.repeat_agg_param,
    ));
    md.push_str(&format!(
        "sample: `{}` · tpe-startup: `{}` · tpe-gamma: `{}` · tpe-init: `{}` · tpe-random: `{}` · de-population: `{}`\n\n",
        meta.sample,
        meta.tpe_startup,
        meta.tpe_gamma,
        meta.tpe_init,
        meta.tpe_random,
        meta.de_population,
    ));
    md.push_str(&optimizer_stop_line(meta));
    md.push_str(&extension_note(out_dir));
    md.push_str("| trial | k | x | t | chi | zeta | rho | rate | neutral | max_w | neutral_o | max_w_o | e | ARI | NMI | purity | TS | repeats |\n");
    md.push_str(
        "|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );

    let mut html = String::from(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><title>SDOstream-clust search</title>
<style>
body { font-family: sans-serif; margin: 1.5rem; color: #222; }
table { border-collapse: collapse; margin: 1rem 0; }
th, td { border: 1px solid #ccc; padding: 0.35rem 0.6rem; }
th { background: #f4f4f4; }
small { color: #666; }
</style></head><body>
<h1>SDOstream-clust hyperparameter search</h1>
"#,
    );
    html.push_str(&format!(
        "<p>Mode: <code>{}</code> · metric: <code>{}</code> · trials: <code>{}</code> · search-seed: <code>{}</code> · log-scale: <code>{}</code> · window: <code>{}</code> · score-offset: <code>{}</code> · seed: <code>{}</code> · n-repeats: <code>{}</code> · batch-mode: <code>{}</code> · chunk-size: <code>{}</code> · weighted_sampling: <code>{}</code> · weighted_observe: <code>{}</code> · sample_repair: <code>{}</code> · ratio_agg: <code>{}</code> · observe_ratio_agg: <code>{}</code> · reverse_warmup: <code>{}</code></p>",
        meta.mode.as_str(),
        meta.metric.as_str(),
        meta.n_trials,
        meta.search_seed,
        escape(log_scale_label(&meta.log_scale)),
        meta.window,
        meta.score_offset,
        meta.seed,
        meta.n_repeats,
        escape(&meta.batch_mode),
        meta.chunk_size,
        meta.weighted_sampling,
        meta.weighted_observe,
        escape(&meta.sample_repair),
        escape(&meta.ratio_agg),
        escape(&meta.observe_ratio_agg),
        meta.reverse_warmup,
    ));
    html.push_str("<p><a href=\"search.csv\">search.csv</a> · <a href=\"search_detail.csv\">search_detail.csv</a></p>");
    html.push_str("<table><thead><tr><th>trial</th><th>k</th><th>x</th><th>t</th><th>chi</th><th>zeta</th><th>rho</th><th>rate</th><th>neutral</th><th>max_w</th><th>neutral_o</th><th>max_w_o</th><th>e</th><th>ARI</th><th>NMI</th><th>purity</th><th>TS</th><th>repeats</th></tr></thead><tbody>");

    for t in trials {
        csv.push_str(&format!(
            "{},{}{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            t.trial,
            trial_file_csv(t, with_file),
            hparam_csv(&t.hparams, false),
            t.hparams.e,
            t.n_files,
            fmt_score(t.mean_ari),
            fmt_score(t.std_ari),
            fmt_score(t.mean_nmi),
            fmt_score(t.std_nmi),
            fmt_score(t.mean_purity),
            fmt_score(t.std_purity),
            fmt_score(t.median_ari),
            fmt_score(t.min_ari),
            fmt_score(t.max_ari),
            fmt_score(t.median_nmi),
            fmt_score(t.min_nmi),
            fmt_score(t.max_nmi),
            fmt_score(t.median_purity),
            fmt_score(t.min_purity),
            fmt_score(t.max_purity),
            fmt_score(t.mean_ts),
            fmt_score(t.std_ts),
            fmt_score(t.median_ts),
            fmt_score(t.min_ts),
            fmt_score(t.max_ts),
            fmt_score(t.median_outlier_roc_auc),
            fmt_score(t.median_outlier_ap),
            fmt_score(t.mean_n_unassigned),
            format!("{:.4}", t.elapsed_s),
            format!("{:.4}", t.elapsed_min),
            format!("{:.4}", t.elapsed_max),
            fmt_score(t.kpi_ari),
            fmt_score(t.kpi_nmi),
            fmt_score(t.kpi_purity),
            fmt_score(t.kpi_ts),
            fmt_score(t.kpi_outlier_roc_auc),
            fmt_score(t.kpi_outlier_ap),
            t.extra.csv(),
            t.repeats_done,
            t.repeat_pruned,
        ));
        md.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            t.trial,
            t.hparams.k,
            t.hparams.x,
            t.hparams.t,
            t.hparams.chi,
            t.hparams.zeta,
            t.hparams.rho,
            t.hparams.target_sampling_rate,
            t.hparams.neutral_ratio,
            t.hparams.max_weight,
            t.hparams.observe_neutral_ratio,
            t.hparams.observe_max_weight,
            t.hparams.e,
            fmt_span_text(ScoreSpan {
                median: t.median_ari,
                min: t.min_ari,
                max: t.max_ari,
                kpi: t.kpi_ari,
            }),
            fmt_span_text(ScoreSpan {
                median: t.median_nmi,
                min: t.min_nmi,
                max: t.max_nmi,
                kpi: t.kpi_nmi,
            }),
            fmt_span_text(ScoreSpan {
                median: t.median_purity,
                min: t.min_purity,
                max: t.max_purity,
                kpi: t.kpi_purity,
            }),
            fmt_span_text(ScoreSpan {
                median: t.median_ts,
                min: t.min_ts,
                max: t.max_ts,
                kpi: t.kpi_ts,
            }),
            repeats_label(t.repeats_done, t.repeat_pruned),
        ));
        html.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            t.trial,
            t.hparams.k,
            t.hparams.x,
            t.hparams.t,
            t.hparams.chi,
            t.hparams.zeta,
            t.hparams.rho,
            t.hparams.target_sampling_rate,
            t.hparams.neutral_ratio,
            t.hparams.max_weight,
            t.hparams.observe_neutral_ratio,
            t.hparams.observe_max_weight,
            t.hparams.e,
            fmt_span_html(ScoreSpan {
                median: t.median_ari,
                min: t.min_ari,
                max: t.max_ari,
                kpi: t.kpi_ari,
            }),
            fmt_span_html(ScoreSpan {
                median: t.median_nmi,
                min: t.min_nmi,
                max: t.max_nmi,
                kpi: t.kpi_nmi,
            }),
            fmt_span_html(ScoreSpan {
                median: t.median_purity,
                min: t.min_purity,
                max: t.max_purity,
                kpi: t.kpi_purity,
            }),
            fmt_span_html(ScoreSpan {
                median: t.median_ts,
                min: t.min_ts,
                max: t.max_ts,
                kpi: t.kpi_ts,
            }),
            repeats_label(t.repeats_done, t.repeat_pruned),
        ));
    }
    html.push_str("</tbody></table>");

    // Collapsed by default: keeps the table readable; expand to copy a one-line run.
    md.push_str("\n<details>\n<summary>Run commands (copy-paste)</summary>\n\n");
    md.push_str("```text\n");
    for t in trials {
        md.push_str(&format!("# trial {}\n", t.trial));
        md.push_str(&trial_run_command(meta, &t.hparams));
        md.push('\n');
        md.push('\n');
    }
    md.push_str("```\n\n</details>\n");

    html.push_str("<details><summary>Run commands (copy-paste)</summary><pre>");
    for t in trials {
        html.push_str(&format!(
            "# trial {}\n{}\n\n",
            t.trial,
            escape(&trial_run_command(meta, &t.hparams))
        ));
    }
    html.push_str("</pre></details></body></html>");

    let mut detail = String::from(
        "trial,seed,k,x,t,chi,zeta,rho,target_sampling_rate,neutral_ratio,max_weight,observe_neutral_ratio,observe_max_weight,outlier_ref_ratio,chi_buffer,e,file,n_rows,n_features,n_eval,n_noise_true,n_unassigned,n_true_clusters,n_pred_clusters,ari,nmi,purity,ts,outlier_roc_auc,outlier_ap,window_ari,window_nmi,window_purity,elapsed_s,homogeneity,completeness,v_measure,macro_f1,ami,cmm,outlier_p_at_k,outlier_tpr_at_fpr,h_ari,h_nmi,h_purity,h_homogeneity,h_completeness,h_v_measure,h_macro_f1,h_ami,h_cmm,h_outlier_roc_auc,h_outlier_ap,h_outlier_p_at_k,h_outlier_tpr_at_fpr,window_v_measure,window_macro_f1,window_ami,window_cmm,window_ts,window_homogeneity,window_completeness,window_outlier_roc_auc,window_outlier_ap,window_outlier_p_at_k,window_outlier_tpr_at_fpr\n",
    );
    for d in details {
        let e = &d.eval;
        detail.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            d.trial,
            d.seed,
            hparam_csv(&d.hparams, false),
            d.hparams.e,
            csv_cell(&e.rel_path),
            e.n_rows,
            e.n_features,
            e.scores.n_eval,
            e.n_noise_true,
            e.n_unassigned,
            e.scores.n_true_clusters,
            e.scores.n_pred_clusters,
            fmt_score(e.scores.ari),
            fmt_score(e.scores.nmi),
            fmt_score(e.scores.purity),
            fmt_score(e.scores.ts),
            fmt_score(e.outlier_roc_auc),
            fmt_score(e.outlier_ap),
            fmt_opt(e.window, |s| s.ari),
            fmt_opt(e.window, |s| s.nmi),
            fmt_opt(e.window, |s| s.purity),
            format!("{:.4}", e.elapsed_s),
            point_tail(e),
        ));
    }

    let kept_csv = einzel_data_lines(&out_dir.join("search.csv"));
    let kept_detail = einzel_data_lines(&out_dir.join("search_detail.csv"));
    let md_tail = einzel_tail(&out_dir.join("search.md"));
    let html_tail = einzel_tail(&out_dir.join("search.html"));
    for line in &kept_csv {
        csv.push_str(line);
        csv.push('\n');
    }
    for line in &kept_detail {
        detail.push_str(line);
        detail.push('\n');
    }
    push_prior_detail(&mut detail, prior_detail);
    md.push_str(&md_tail);
    if let Some(pos) = html.rfind("</body>") {
        html.insert_str(pos, &html_tail);
    } else {
        html.push_str(&html_tail);
    }

    fs::write(out_dir.join("search.csv"), csv)?;
    fs::write(out_dir.join("search_detail.csv"), detail)?;
    fs::write(out_dir.join("search.md"), md)?;
    fs::write(out_dir.join("search.html"), html)?;
    write_per_file_ranking(out_dir, meta)?;
    Ok(())
}

fn write_baseline_search_reports(
    out_dir: &Path,
    trials: &[SearchTrialRow],
    details: &[SearchDetailRow],
    meta: &SearchMeta,
    prior_detail: &[String],
) -> Result<()> {
    let params = meta.param_columns.join(",");
    let detail_params = if meta.detail_columns.is_empty() {
        params.clone()
    } else {
        meta.detail_columns.join(",")
    };
    let with_file = trials_have_file(trials);
    let file_col = if with_file { "file," } else { "" };
    let mut csv = format!(
        "trial,{file_col}{params},n_files,mean_ari,std_ari,mean_nmi,std_nmi,mean_purity,std_purity,median_ari,min_ari,max_ari,median_nmi,min_nmi,max_nmi,median_purity,min_purity,max_purity,mean_ts,std_ts,median_ts,min_ts,max_ts,median_outlier_roc_auc,median_outlier_ap,mean_n_unassigned,elapsed_s,elapsed_min,elapsed_max,kpi_ari,kpi_nmi,kpi_purity,kpi_ts,kpi_outlier_roc_auc,kpi_outlier_ap,{extra},repeats_done,repeat_pruned\n",
        params = params,
        extra = ExtraScores::header_suffix(),
    );
    let title = format!("{} hyperparameter search", meta.algorithm);
    let mut md = format!("# {title}\n\n");
    md.push_str(&format!(
        "Mode: `{}` · metric: `{}` · trials: `{}` · search-seed: `{}`\n\n",
        meta.mode.as_str(),
        meta.metric.as_str(),
        meta.n_trials,
        meta.search_seed,
    ));
    md.push_str(&optimizer_stop_line(meta));
    md.push_str(&extension_note(out_dir));
    md.push_str(
        "Quantiles `time_window_q` and `max_micro_q` sit in [0, 1]. Per file, the time window is that position in [10, 0.1 · n] and max micro-clusters is that position in [5κ, 20κ]. κ is the number of non-noise ground-truth labels. Resolved values are in `search_detail.csv`.\n\n",
    );
    md.push_str("| trial | ");
    md.push_str(&meta.param_columns.join(" | "));
    md.push_str(" | ARI | NMI | purity | repeats |\n|---:|");
    for _ in &meta.param_columns {
        md.push_str("---:|");
    }
    md.push_str("---:|---:|---:|---:|\n");

    let mut html = format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{title}</title></head><body><h1>{title}</h1><p><a href=\"search.csv\">search.csv</a></p><table><thead><tr><th>trial</th>"
    );
    for name in &meta.param_columns {
        html.push_str(&format!("<th>{}</th>", escape(name)));
    }
    html.push_str(
        "<th>ARI</th><th>NMI</th><th>purity</th><th>repeats</th></tr></thead><tbody>",
    );

    for t in trials {
        csv.push_str(&format!(
            "{},{}{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            t.trial,
            trial_file_csv(t, with_file),
            fmt_params(&t.param_values),
            t.n_files,
            fmt_score(t.mean_ari),
            fmt_score(t.std_ari),
            fmt_score(t.mean_nmi),
            fmt_score(t.std_nmi),
            fmt_score(t.mean_purity),
            fmt_score(t.std_purity),
            fmt_score(t.median_ari),
            fmt_score(t.min_ari),
            fmt_score(t.max_ari),
            fmt_score(t.median_nmi),
            fmt_score(t.min_nmi),
            fmt_score(t.max_nmi),
            fmt_score(t.median_purity),
            fmt_score(t.min_purity),
            fmt_score(t.max_purity),
            fmt_score(t.mean_ts),
            fmt_score(t.std_ts),
            fmt_score(t.median_ts),
            fmt_score(t.min_ts),
            fmt_score(t.max_ts),
            fmt_score(t.median_outlier_roc_auc),
            fmt_score(t.median_outlier_ap),
            fmt_score(t.mean_n_unassigned),
            format!("{:.4}", t.elapsed_s),
            format!("{:.4}", t.elapsed_min),
            format!("{:.4}", t.elapsed_max),
            fmt_score(t.kpi_ari),
            fmt_score(t.kpi_nmi),
            fmt_score(t.kpi_purity),
            fmt_score(t.kpi_ts),
            fmt_score(t.kpi_outlier_roc_auc),
            fmt_score(t.kpi_outlier_ap),
            t.extra.csv(),
            t.repeats_done,
            t.repeat_pruned,
        ));
        md.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            t.trial,
            fmt_params(&t.param_values).replace(',', " | "),
            fmt_score(t.kpi_ari),
            fmt_score(t.kpi_nmi),
            fmt_score(t.kpi_purity),
            repeats_label(t.repeats_done, t.repeat_pruned),
        ));
        html.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            t.trial,
            fmt_params(&t.param_values).replace(',', "</td><td>"),
            fmt_score(t.kpi_ari),
            fmt_score(t.kpi_nmi),
            fmt_score(t.kpi_purity),
            repeats_label(t.repeats_done, t.repeat_pruned),
        ));
    }
    html.push_str("</tbody></table></body></html>");

    let mut detail = format!(
        "trial,seed,{detail_params},file,n_rows,n_features,n_eval,n_noise_true,n_unassigned,n_true_clusters,n_pred_clusters,ari,nmi,purity,ts,outlier_roc_auc,outlier_ap,window_ari,window_nmi,window_purity,elapsed_s,homogeneity,completeness,v_measure,macro_f1,ami,cmm,outlier_p_at_k,outlier_tpr_at_fpr,h_ari,h_nmi,h_purity,h_homogeneity,h_completeness,h_v_measure,h_macro_f1,h_ami,h_cmm,h_outlier_roc_auc,h_outlier_ap,h_outlier_p_at_k,h_outlier_tpr_at_fpr,window_v_measure,window_macro_f1,window_ami,window_cmm,window_ts,window_homogeneity,window_completeness,window_outlier_roc_auc,window_outlier_ap,window_outlier_p_at_k,window_outlier_tpr_at_fpr\n"
    );
    for d in details {
        let e = &d.eval;
        detail.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            d.trial,
            d.seed,
            fmt_params(&d.detail_values),
            csv_cell(&e.rel_path),
            e.n_rows,
            e.n_features,
            e.scores.n_eval,
            e.n_noise_true,
            e.n_unassigned,
            e.scores.n_true_clusters,
            e.scores.n_pred_clusters,
            fmt_score(e.scores.ari),
            fmt_score(e.scores.nmi),
            fmt_score(e.scores.purity),
            fmt_score(e.scores.ts),
            fmt_score(e.outlier_roc_auc),
            fmt_score(e.outlier_ap),
            fmt_opt(e.window, |s| s.ari),
            fmt_opt(e.window, |s| s.nmi),
            fmt_opt(e.window, |s| s.purity),
            format!("{:.4}", e.elapsed_s),
            point_tail(e),
        ));
    }
    push_prior_detail(&mut detail, prior_detail);
    fs::write(out_dir.join("search.csv"), csv)?;
    fs::write(out_dir.join("search_detail.csv"), detail)?;
    fs::write(out_dir.join("search.md"), md)?;
    fs::write(out_dir.join("search.html"), html)?;
    write_per_file_ranking(out_dir, meta)?;
    Ok(())
}

fn fmt_params(values: &[f64]) -> String {
    values
        .iter()
        .map(|value| crate::baselines::search::fmt_param(*value))
        .collect::<Vec<_>>()
        .join(",")
}

fn search_csv_header() -> String {
    search_csv_header_for(false)
}

fn search_csv_header_for(with_file: bool) -> String {
    let file = if with_file { "file," } else { "" };
    format!(
        "trial,{file}k,x,t,chi,zeta,rho,target_sampling_rate,neutral_ratio,max_weight,observe_neutral_ratio,observe_max_weight,outlier_ref_ratio,chi_buffer,e,n_files,mean_ari,std_ari,mean_nmi,std_nmi,mean_purity,std_purity,median_ari,min_ari,max_ari,median_nmi,min_nmi,max_nmi,median_purity,min_purity,max_purity,mean_ts,std_ts,median_ts,min_ts,max_ts,median_outlier_roc_auc,median_outlier_ap,mean_n_unassigned,elapsed_s,elapsed_min,elapsed_max,kpi_ari,kpi_nmi,kpi_purity,kpi_ts,kpi_outlier_roc_auc,kpi_outlier_ap,{},repeats_done,repeat_pruned\n",
        ExtraScores::header_suffix()
    )
}

fn trial_repeat_pruned(out_dir: &Path, file: &str, trial: usize) -> bool {
    let Ok(text) = fs::read_to_string(out_dir.join("search.csv")) else {
        return false;
    };
    let mut lines = text.lines();
    let header = split_csv_line(lines.next().unwrap_or(""));
    let trial_i = header.iter().position(|h| h == "trial");
    let file_i = header.iter().position(|h| h == "file");
    let pruned_i = header.iter().position(|h| h == "repeat_pruned");
    let (Some(trial_i), Some(pruned_i)) = (trial_i, pruned_i) else {
        return false;
    };
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let cells = split_csv_line(line);
        let got_trial = cells
            .get(trial_i)
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        if got_trial != trial {
            continue;
        }
        if let Some(file_i) = file_i {
            let got_file = cells.get(file_i).map(String::as_str).unwrap_or("");
            if !file.is_empty() && got_file != file {
                continue;
            }
        }
        return cells
            .get(pruned_i)
            .map(|raw| matches!(raw.trim(), "true" | "1" | "True"))
            .unwrap_or(false);
    }
    false
}

fn trials_have_file(trials: &[SearchTrialRow]) -> bool {
    trials.iter().any(|row| !row.file.is_empty())
}

fn trial_file_csv(row: &SearchTrialRow, with_file: bool) -> String {
    if with_file {
        format!("{},", csv_cell(&row.file))
    } else {
        String::new()
    }
}

fn metric_detail_column(metric: RankMetric) -> &'static str {
    metric.csv_key()
}

fn parse_csv_score(raw: &str) -> f64 {
    let text = raw.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("n/a") || text.eq_ignore_ascii_case("nan") {
        f64::NAN
    } else {
        text.parse().unwrap_or(f64::NAN)
    }
}

/// Best trial of each file in `winners.csv`. Does not rewrite `search.csv`.
pub fn write_per_file_ranking(out_dir: &Path, meta: &SearchMeta) -> Result<()> {
    let text = match std::fs::read_to_string(out_dir.join("search_detail.csv")) {
        Ok(text) => text,
        Err(_) => return Ok(()),
    };
    let mut lines = text.lines();
    let header = split_csv_line(lines.next().unwrap_or(""));
    let col = |name: &str| header.iter().position(|h| h == name);
    let Some(trial_i) = col("trial") else {
        return Ok(());
    };
    let Some(file_i) = col("file") else {
        return Ok(());
    };
    let Some(score_i) = col(metric_detail_column(meta.metric)) else {
        return Ok(());
    };
    let seed_i = col("seed");
    let param_end = file_i;
    let param_start = seed_i.map(|i| i + 1).unwrap_or(1);
    let repeat_agg = RepeatAgg::parse(&meta.repeat_agg).unwrap_or(RepeatAgg::PenalizedMedian);
    let mut groups: Vec<((String, usize), BTreeMap<u64, Vec<f64>>, Vec<String>)> = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let cells = split_csv_line(line);
        let file = cells.get(file_i).cloned().unwrap_or_default();
        let trial: usize = cells.get(trial_i).and_then(|v| v.parse().ok()).unwrap_or(0);
        let seed: u64 = seed_i
            .and_then(|i| cells.get(i))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let score = cells
            .get(score_i)
            .map(|v| parse_csv_score(v))
            .unwrap_or(f64::NAN);
        let params: Vec<String> = cells
            .get(param_start..param_end)
            .unwrap_or(&[])
            .to_vec();
        if let Some(group) = groups
            .iter_mut()
            .find(|item| item.0 == (file.clone(), trial))
        {
            group.1.entry(seed).or_default().push(score);
        } else {
            let mut by_seed = BTreeMap::new();
            by_seed.insert(seed, vec![score]);
            groups.push(((file, trial), by_seed, params));
        }
    }
    let param_names: Vec<String> = header.get(param_start..param_end).unwrap_or(&[]).to_vec();
    let mut ranked: Vec<(String, usize, f64, String)> = Vec::new();
    for ((file, trial), by_seed, params) in &groups {
        let seed_means: Vec<f64> = by_seed
            .values()
            .map(|values| mean_std(values).0)
            .collect();
        let pruned = trial_repeat_pruned(out_dir, file, *trial);
        let kpi = if pruned && seed_means.len() < meta.n_repeats {
            repeat_reduce(
                &pad_repeats(&seed_means, meta.n_repeats, meta.metric.floor()),
                repeat_agg,
                meta.repeat_agg_param,
            )
        } else {
            repeat_reduce(&seed_means, repeat_agg, meta.repeat_agg_param)
        };
        ranked.push((file.clone(), *trial, kpi, params.join(",")));
    }
    let mut files_seen: Vec<String> = Vec::new();
    for (file, _, _, _) in &ranked {
        if !files_seen.iter().any(|item| item == file) {
            files_seen.push(file.clone());
        }
    }
    let mut winners = String::from("file,trial,kpi,");
    winners.push_str(&param_names.join(","));
    winners.push('\n');
    for file in files_seen {
        let best = ranked
            .iter()
            .filter(|row| row.0 == file)
            .max_by(|a, b| match (a.2.is_finite(), b.2.is_finite()) {
                (true, true) => a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal),
                (true, false) => std::cmp::Ordering::Greater,
                (false, true) => std::cmp::Ordering::Less,
                (false, false) => std::cmp::Ordering::Equal,
            });
        if let Some((file, trial, kpi, params)) = best {
            winners.push_str(&format!(
                "{},{trial},{},{params}\n",
                csv_cell(file),
                fmt_score(*kpi)
            ));
        }
    }
    std::fs::write(out_dir.join("winners.csv"), winners)?;
    Ok(())
}
const SEARCH_DETAIL_HEADER: &str = "trial,seed,k,x,t,chi,zeta,rho,target_sampling_rate,neutral_ratio,max_weight,observe_neutral_ratio,observe_max_weight,outlier_ref_ratio,chi_buffer,e,file,n_rows,n_features,n_eval,n_noise_true,n_unassigned,n_true_clusters,n_pred_clusters,ari,nmi,purity,ts,outlier_roc_auc,outlier_ap,window_ari,window_nmi,window_purity,elapsed_s,homogeneity,completeness,v_measure,macro_f1,ami,cmm,outlier_p_at_k,outlier_tpr_at_fpr,h_ari,h_nmi,h_purity,h_homogeneity,h_completeness,h_v_measure,h_macro_f1,h_ami,h_cmm,h_outlier_roc_auc,h_outlier_ap,h_outlier_p_at_k,h_outlier_tpr_at_fpr,window_v_measure,window_macro_f1,window_ami,window_cmm,window_ts,window_homogeneity,window_completeness,window_outlier_roc_auc,window_outlier_ap,window_outlier_p_at_k,window_outlier_tpr_at_fpr\n";

/// KPI einzel run (`eN`) joins `search.csv` / `search_detail.csv` so the box plot can use the same rows.
/// Visualization runs stay out: their elapsed time is not a KPI.
pub fn record_einzel_search(
    out_dir: &Path,
    trial: &str,
    hp: &HParams,
    seeds: &[u64],
    per_seed: &[Vec<PointEval>],
    repeat_agg: RepeatAgg,
    repeat_param: f64,
) -> Result<()> {
    if !trial.starts_with('e') || per_seed.is_empty() {
        return Ok(());
    }
    let mut file_order: Vec<String> = Vec::new();
    for files in per_seed {
        for ev in files {
            if !file_order.iter().any(|path| path == &ev.rel_path) {
                file_order.push(ev.rel_path.clone());
            }
        }
    }
    let mut file_ari = Vec::new();
    let mut file_nmi = Vec::new();
    let mut file_purity = Vec::new();
    let mut file_ts = Vec::new();
    let mut file_unassigned = Vec::new();
    for path in &file_order {
        let evals: Vec<&PointEval> = per_seed
            .iter()
            .flat_map(|files| files.iter())
            .filter(|ev| ev.rel_path == *path)
            .collect();
        file_ari.push(median_of(
            &evals.iter().map(|e| e.scores.ari).collect::<Vec<_>>(),
        ));
        file_nmi.push(median_of(
            &evals.iter().map(|e| e.scores.nmi).collect::<Vec<_>>(),
        ));
        file_purity.push(median_of(
            &evals.iter().map(|e| e.scores.purity).collect::<Vec<_>>(),
        ));
        file_ts.push(median_of(
            &evals.iter().map(|e| e.scores.ts).collect::<Vec<_>>(),
        ));
        let uns: Vec<f64> = evals.iter().map(|e| e.n_unassigned as f64).collect();
        file_unassigned.push(median_of(&uns));
    }
    let (mean_ari, std_ari) = mean_std(&file_ari);
    let (mean_nmi, std_nmi) = mean_std(&file_nmi);
    let (mean_purity, std_purity) = mean_std(&file_purity);
    let (mean_ts, std_ts) = mean_std(&file_ts);
    let mean_n_unassigned = if file_unassigned.is_empty() {
        f64::NAN
    } else {
        file_unassigned.iter().sum::<f64>() / file_unassigned.len() as f64
    };
    let mut seed_ari = Vec::new();
    let mut seed_nmi = Vec::new();
    let mut seed_purity = Vec::new();
    let mut seed_ts = Vec::new();
    let mut seed_roc = Vec::new();
    let mut seed_ap = Vec::new();
    let mut seed_elapsed = Vec::new();
    for files in per_seed {
        if files.is_empty() {
            continue;
        }
        let (ari, _) = mean_std(&files.iter().map(|e| e.scores.ari).collect::<Vec<_>>());
        let (nmi, _) = mean_std(&files.iter().map(|e| e.scores.nmi).collect::<Vec<_>>());
        let (purity, _) = mean_std(&files.iter().map(|e| e.scores.purity).collect::<Vec<_>>());
        let (ts, _) = mean_std(&files.iter().map(|e| e.scores.ts).collect::<Vec<_>>());
        let (roc, _) = mean_std(&files.iter().map(|e| e.outlier_roc_auc).collect::<Vec<_>>());
        let (ap, _) = mean_std(&files.iter().map(|e| e.outlier_ap).collect::<Vec<_>>());
        let (elapsed, _) = mean_std(&files.iter().map(|e| e.elapsed_s).collect::<Vec<_>>());
        seed_ari.push(ari);
        seed_nmi.push(nmi);
        seed_purity.push(purity);
        seed_ts.push(ts);
        seed_roc.push(roc);
        seed_ap.push(ap);
        seed_elapsed.push(elapsed);
    }
    let (elapsed_s, _) = mean_std(&seed_elapsed);
    let elapsed_min = seed_elapsed.iter().copied().fold(f64::INFINITY, f64::min);
    let elapsed_max = seed_elapsed
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let summary = format!(
        "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
        trial,
        hparam_csv(hp, false),
        hp.e,
        file_order.len(),
        fmt_score(mean_ari),
        fmt_score(std_ari),
        fmt_score(mean_nmi),
        fmt_score(std_nmi),
        fmt_score(mean_purity),
        fmt_score(std_purity),
        fmt_score(median_of(&seed_ari)),
        fmt_score(seed_ari.iter().copied().fold(f64::INFINITY, f64::min)),
        fmt_score(seed_ari.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
        fmt_score(median_of(&seed_nmi)),
        fmt_score(seed_nmi.iter().copied().fold(f64::INFINITY, f64::min)),
        fmt_score(seed_nmi.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
        fmt_score(median_of(&seed_purity)),
        fmt_score(seed_purity.iter().copied().fold(f64::INFINITY, f64::min)),
        fmt_score(seed_purity.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
        fmt_score(mean_ts),
        fmt_score(std_ts),
        fmt_score(median_of(&seed_ts)),
        fmt_score(seed_ts.iter().copied().fold(f64::INFINITY, f64::min)),
        fmt_score(seed_ts.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
        fmt_score(median_of(&seed_roc)),
        fmt_score(median_of(&seed_ap)),
        fmt_score(mean_n_unassigned),
        format!("{elapsed_s:.4}"),
        format!("{elapsed_min:.4}"),
        format!("{elapsed_max:.4}"),
        fmt_score(repeat_reduce(&seed_ari, repeat_agg, repeat_param)),
        fmt_score(repeat_reduce(&seed_nmi, repeat_agg, repeat_param)),
        fmt_score(repeat_reduce(&seed_purity, repeat_agg, repeat_param)),
        fmt_score(repeat_reduce(&seed_ts, repeat_agg, repeat_param)),
        fmt_score(repeat_reduce(&seed_roc, repeat_agg, repeat_param)),
        fmt_score(repeat_reduce(&seed_ap, repeat_agg, repeat_param)),
        extra_scores(per_seed, repeat_agg, repeat_param, None).csv(),
        seed_ari.len(),
        false,
    );

    let mut detail_lines = Vec::new();
    for (seed, files) in seeds.iter().zip(per_seed.iter()) {
        for ev in files {
            detail_lines.push(format!(
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
                trial,
                seed,
                hparam_csv(hp, false),
                hp.e,
                csv_cell(&ev.rel_path),
                ev.n_rows,
                ev.n_features,
                ev.scores.n_eval,
                ev.n_noise_true,
                ev.n_unassigned,
                ev.scores.n_true_clusters,
                ev.scores.n_pred_clusters,
                fmt_score(ev.scores.ari),
                fmt_score(ev.scores.nmi),
                fmt_score(ev.scores.purity),
                fmt_score(ev.scores.ts),
                fmt_score(ev.outlier_roc_auc),
                fmt_score(ev.outlier_ap),
                fmt_opt(ev.window, |s| s.ari),
                fmt_opt(ev.window, |s| s.nmi),
                fmt_opt(ev.window, |s| s.purity),
                format!("{:.4}", ev.elapsed_s),
                point_tail(ev),
            ));
        }
    }

    let search_header = fs::read_to_string(out_dir.join("search.csv"))
        .ok()
        .and_then(|text| text.lines().next().map(str::to_string))
        .unwrap_or_default();
    let trial_at = trial_column(&search_header);
    let mut rows = data_lines(&out_dir.join("search.csv"));
    rows.retain(|line| trial_field_at(line, trial_at) != trial);
    rows.push(summary.trim_end().to_string());
    let with_file = fs::read_to_string(out_dir.join("search.csv"))
        .ok()
        .and_then(|text| text.lines().next().map(str::to_string))
        .is_some_and(|header| split_csv_line(&header).iter().any(|name| name == "file"));
    let header = search_csv_header_for(with_file);
    let rows: Vec<String> = if with_file {
        rows.into_iter()
            .map(|line| {
                let cells = split_csv_line(&line);
                if cells.get(1).is_some_and(|cell| {
                    cell.parse::<usize>().is_err()
                        && !cell.is_empty()
                        && cell.parse::<f64>().is_err()
                }) {
                    line
                } else {
                    let trial = csv_cell(cells.first().map(String::as_str).unwrap_or(""));
                    let rest = cells
                        .iter()
                        .skip(1)
                        .map(|cell| csv_cell(cell))
                        .collect::<Vec<_>>()
                        .join(",");
                    format!("{trial},,{rest}")
                }
            })
            .collect()
    } else {
        rows
    };
    write_csv(&out_dir.join("search.csv"), &header, &rows)?;

    let mut details = data_lines(&out_dir.join("search_detail.csv"));
    details.retain(|line| trial_field(line) != trial);
    for line in &detail_lines {
        details.push(line.trim_end().to_string());
    }
    write_csv(
        &out_dir.join("search_detail.csv"),
        SEARCH_DETAIL_HEADER,
        &details,
    )?;
    refresh_einzel_section(out_dir, &rows)?;
    Ok(())
}

fn median_of(xs: &[f64]) -> f64 {
    let mut finite: Vec<f64> = xs.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() {
        return f64::NAN;
    }
    finite.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = finite.len() / 2;
    if finite.len() % 2 == 1 {
        finite[mid]
    } else {
        (finite[mid - 1] + finite[mid]) / 2.0
    }
}

fn extension_note(out_dir: &Path) -> String {
    let Ok(text) = fs::read_to_string(out_dir.join("search_appends.txt")) else {
        return String::new();
    };
    if text.trim().is_empty() {
        return String::new();
    }
    format!("Extensions:\n\n{text}\n")
}

fn push_prior_detail(detail: &mut String, prior_detail: &[String]) {
    for line in prior_detail {
        detail.push_str(line);
        if !line.ends_with('\n') {
            detail.push('\n');
        }
    }
}

/// Numeric search rows already on disk. Einzel rows (`eN`) stay out; the writer keeps those itself.
pub fn load_prior_trials(path: &Path) -> Result<Vec<SearchTrialRow>> {
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(Vec::new());
    };
    let mut lines = text.lines();
    let Some(header) = lines.next() else {
        return Ok(Vec::new());
    };
    let names: Vec<String> = split_csv_line(header)
        .into_iter()
        .map(|name| name.trim().to_string())
        .collect();
    let n_files_at = names
        .iter()
        .position(|name| name == "n_files")
        .context("search.csv ohne Spalte n_files")?;
    let mut rows = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let cells = split_csv_line(line);
        let trial_text = names
            .iter()
            .position(|name| name == "trial")
            .and_then(|idx| cells.get(idx))
            .map(String::as_str)
            .unwrap_or("")
            .trim();
        if trial_text.starts_with('e') {
            continue;
        }
        let Ok(trial) = trial_text.parse::<usize>() else {
            continue;
        };
        let at = |name: &str| -> f64 {
            names
                .iter()
                .position(|col| col == name)
                .and_then(|idx| cells.get(idx))
                .and_then(|raw| raw.trim().parse().ok())
                .unwrap_or(f64::NAN)
        };
        let at_usize = |name: &str| -> usize { at(name).round().max(0.0) as usize };
        let sdo = names.iter().any(|name| name == "k");
        let hparams = if sdo {
            HParams {
                k: at_usize("k"),
                x: at_usize("x"),
                t: at("t"),
                chi: at("chi"),
                zeta: at("zeta"),
                rho: at("rho"),
                target_sampling_rate: at("target_sampling_rate"),
                neutral_ratio: at("neutral_ratio"),
                max_weight: at("max_weight"),
                observe_neutral_ratio: {
                    let v = at("observe_neutral_ratio");
                    if v.is_nan() {
                        at("neutral_ratio")
                    } else {
                        v
                    }
                },
                observe_max_weight: {
                    let v = at("observe_max_weight");
                    if v.is_nan() {
                        at("max_weight")
                    } else {
                        v
                    }
                },
                outlier_ref_ratio: at("outlier_ref_ratio"),
                chi_buffer: at("chi_buffer"),
                e: at_usize("e"),
            }
        } else {
            HParams {
                k: 1,
                x: 1,
                t: 1.0,
                chi: 1.0,
                zeta: 0.0,
                rho: 0.0,
                target_sampling_rate: 1.0,
                neutral_ratio: 1.0,
                max_weight: 2.0,
                observe_neutral_ratio: 1.0,
                observe_max_weight: 2.0,
                outlier_ref_ratio: 1.0,
                chi_buffer: 1.0,
                e: 1,
            }
        };
        let param_values = if sdo {
            Vec::new()
        } else {
            cells
                .get(if names.iter().any(|name| name == "file") {
                    2
                } else {
                    1
                }..n_files_at)
                .unwrap_or(&[])
                .iter()
                .map(|raw| raw.trim().parse().unwrap_or(f64::NAN))
                .collect()
        };
        let file = names
            .iter()
            .position(|name| name == "file")
            .and_then(|idx| cells.get(idx))
            .map(String::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        rows.push(SearchTrialRow {
            trial,
            file,
            hparams,
            param_values,
            n_files: at_usize("n_files"),
            mean_ari: at("mean_ari"),
            std_ari: at("std_ari"),
            mean_nmi: at("mean_nmi"),
            std_nmi: at("std_nmi"),
            mean_purity: at("mean_purity"),
            std_purity: at("std_purity"),
            mean_ts: at("mean_ts"),
            std_ts: at("std_ts"),
            median_ari: at("median_ari"),
            min_ari: at("min_ari"),
            max_ari: at("max_ari"),
            median_nmi: at("median_nmi"),
            min_nmi: at("min_nmi"),
            max_nmi: at("max_nmi"),
            median_purity: at("median_purity"),
            min_purity: at("min_purity"),
            max_purity: at("max_purity"),
            median_ts: at("median_ts"),
            min_ts: at("min_ts"),
            max_ts: at("max_ts"),
            median_outlier_roc_auc: at("median_outlier_roc_auc"),
            median_outlier_ap: at("median_outlier_ap"),
            kpi_ari: at("kpi_ari"),
            kpi_nmi: at("kpi_nmi"),
            kpi_purity: at("kpi_purity"),
            kpi_ts: at("kpi_ts"),
            kpi_outlier_roc_auc: at("kpi_outlier_roc_auc"),
            kpi_outlier_ap: at("kpi_outlier_ap"),
            extra: ExtraScores::load(&at),
            mean_n_unassigned: at("mean_n_unassigned"),
            elapsed_s: at("elapsed_s"),
            elapsed_min: at("elapsed_min"),
            elapsed_max: at("elapsed_max"),
            repeats_done: {
                let n = at_usize("repeats_done");
                if n == 0 {
                    0
                } else {
                    n
                }
            },
            repeat_pruned: names
                .iter()
                .position(|col| col == "repeat_pruned")
                .and_then(|idx| cells.get(idx))
                .map(|raw| matches!(raw.trim(), "true" | "1" | "True"))
                .unwrap_or(false),
        });
    }
    Ok(rows)
}

pub fn prior_detail_lines(path: &Path) -> Vec<String> {
    data_lines(path)
        .into_iter()
        .filter(|line| {
            let trial = trial_field(line);
            !trial.is_empty() && !trial.starts_with('e')
        })
        .collect()
}

fn trial_field(line: &str) -> String {
    trial_field_at(line, None)
}

fn trial_field_at(line: &str, trial_at: Option<usize>) -> String {
    let cells = split_csv_line(line);
    let idx = trial_at.unwrap_or(0);
    cells
        .get(idx)
        .map(|cell| cell.trim().to_string())
        .unwrap_or_default()
}

fn trial_column(header: &str) -> Option<usize> {
    split_csv_line(header)
        .iter()
        .position(|name| name.trim() == "trial")
}

fn data_lines(path: &Path) -> Vec<String> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .skip(1)
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect()
}

fn einzel_data_lines(path: &Path) -> Vec<String> {
    let header = fs::read_to_string(path)
        .ok()
        .and_then(|text| text.lines().next().map(str::to_string))
        .unwrap_or_default();
    let trial_at = trial_column(&header);
    data_lines(path)
        .into_iter()
        .filter(|line| trial_field_at(line, trial_at).starts_with('e'))
        .collect()
}

fn einzel_tail(path: &Path) -> String {
    let Ok(text) = fs::read_to_string(path) else {
        return String::new();
    };
    let Some(index) = text.find("\n<!-- einzel -->\n") else {
        return String::new();
    };
    let mut tail = text[index..].to_string();
    if let Some(end) = tail.find("</body>") {
        tail.truncate(end);
    }
    tail
}

fn write_csv(path: &Path, header: &str, rows: &[String]) -> Result<()> {
    let mut out = String::from(header);
    for row in rows {
        out.push_str(row);
        out.push('\n');
    }
    fs::write(path, out).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

fn refresh_einzel_section(out_dir: &Path, rows: &[String]) -> Result<()> {
    let header_line = fs::read_to_string(out_dir.join("search.csv"))
        .ok()
        .and_then(|text| text.lines().next().map(str::to_string))
        .unwrap_or_else(search_csv_header);
    let trial_at = trial_column(&header_line);
    let einzel: Vec<&String> = rows
        .iter()
        .filter(|line| trial_field_at(line, trial_at).starts_with('e'))
        .collect();
    let mut md_rows = String::from(
        "\n<!-- einzel -->\n\n## Single runs\n\nKPI runs with repeats. Visualization runs are not listed; their runtime is not a KPI.\n\n| trial | k | x | t | ARI | NMI | purity | elapsed |\n|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    let mut html_rows = String::from(
        "\n<!-- einzel -->\n<h2>Single runs</h2><p>KPI runs with repeats. Visualization runs are not listed.</p><table><thead><tr><th>trial</th><th>k</th><th>x</th><th>t</th><th>ARI</th><th>NMI</th><th>purity</th><th>elapsed</th></tr></thead><tbody>",
    );
    let names = split_csv_line(header_line.trim());
    let cell = |col: &[String], name: &str| -> String {
        names
            .iter()
            .position(|item| item == name)
            .and_then(|idx| col.get(idx).cloned())
            .unwrap_or_default()
    };
    for line in &einzel {
        let col = split_csv_line(line);
        if names.iter().position(|name| name == "elapsed_s").is_none() {
            continue;
        }
        md_rows.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |\n",
            cell(&col, "trial"),
            cell(&col, "k"),
            cell(&col, "x"),
            cell(&col, "t"),
            cell(&col, "kpi_ari"),
            cell(&col, "kpi_nmi"),
            cell(&col, "kpi_purity"),
            cell(&col, "elapsed_s"),
        ));
        html_rows.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            escape(&cell(&col, "trial")),
            escape(&cell(&col, "k")),
            escape(&cell(&col, "x")),
            escape(&cell(&col, "t")),
            escape(&cell(&col, "kpi_ari")),
            escape(&cell(&col, "kpi_nmi")),
            escape(&cell(&col, "kpi_purity")),
            escape(&cell(&col, "elapsed_s")),
        ));
    }
    html_rows.push_str("</tbody></table>\n");
    if einzel.is_empty() {
        md_rows = String::new();
        html_rows = String::new();
    }

    let md_path = out_dir.join("search.md");
    let md_base = fs::read_to_string(&md_path).unwrap_or_else(|_| {
        "# SDOstream-clust\n\nSingle runs without a hyperparameter search.\n".to_string()
    });
    let md_base = strip_einzel_tail(&md_base);
    fs::write(&md_path, format!("{md_base}{md_rows}"))
        .with_context(|| format!("write {}", md_path.display()))?;

    let html_path = out_dir.join("search.html");
    let html_base = fs::read_to_string(&html_path).unwrap_or_else(|_| {
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>SDOstream-clust</title></head><body><h1>SDOstream-clust</h1></body></html>".to_string()
    });
    let mut html_base = strip_einzel_tail(&html_base);
    if let Some(pos) = html_base.rfind("</body>") {
        html_base.insert_str(pos, &html_rows);
    } else {
        html_base.push_str(&html_rows);
    }
    fs::write(&html_path, html_base).with_context(|| format!("write {}", html_path.display()))?;
    Ok(())
}

fn strip_einzel_tail(text: &str) -> String {
    let Some(index) = text.find("\n<!-- einzel -->\n") else {
        return text.to_string();
    };
    let after = &text[index..];
    match after.find("</body>") {
        Some(end) => format!("{}{}", &text[..index], &after[end..]),
        None => text[..index].to_string(),
    }
}

fn rel_href(root: &Path, file: &Path) -> String {
    match file.strip_prefix(root) {
        Ok(p) => p.to_string_lossy().replace('\\', "/"),
        Err(_) => file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.display().to_string()),
    }
}

fn log_scale_label(names: &str) -> &str {
    if names.is_empty() {
        "none"
    } else {
        names
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod csv_tests {
    use super::{csv_cell, split_csv_line};

    #[test]
    fn quoted_comma_stays_in_one_field() {
        let path = "example/a,b.arff";
        let line = format!("1,{},0.5", csv_cell(path));
        assert_eq!(split_csv_line(&line), vec!["1", path, "0.5"]);
    }
}

