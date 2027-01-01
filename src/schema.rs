// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Per-algorithm parameter classes, shared run protocol, and optimizer fields.
//!
//! Clap still owns the flag names. These structs are the validated values, the
//! redundancy rules, and the schema the dashboard reads.

use serde::Serialize;

use crate::grid::{HParams, SearchMode};

/// Neighbor-ratio operator. Same tokens as the CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RatioAggName {
    Max,
    Min,
    Mean,
    Median,
    GeometricMean,
}

impl RatioAggName {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "max" => Some(Self::Max),
            "min" => Some(Self::Min),
            "mean" => Some(Self::Mean),
            "median" => Some(Self::Median),
            "geometric-mean" => Some(Self::GeometricMean),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Max => "max",
            Self::Min => "min",
            Self::Mean => "mean",
            Self::Median => "median",
            Self::GeometricMean => "geometric-mean",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutlierScoreName {
    Both,
    Absolute,
    Relative,
}

impl OutlierScoreName {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "both" => Some(Self::Both),
            "absolute" => Some(Self::Absolute),
            "relative" => Some(Self::Relative),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Absolute => "absolute",
            Self::Relative => "relative",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SampleRepairName {
    Full,
    Candidate,
    Frozen,
}

impl SampleRepairName {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "full" => Some(Self::Full),
            "candidate" => Some(Self::Candidate),
            "frozen" => Some(Self::Frozen),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Candidate => "candidate",
            Self::Frozen => "frozen",
        }
    }
}

/// Shared evaluation switches. Algorithm pages do not repeat these.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunProtocol {
    pub task: String,
    pub algorithm: String,
    pub batch_mode: String,
    pub chunk_size: usize,
    pub window: usize,
    pub horizon: usize,
    pub cmm_horizon: usize,
    pub score_offset: usize,
    pub outlier_fpr: f64,
    pub compute_ts: bool,
    pub ts_window: usize,
    pub ts_neighbors: usize,
    pub ts_sigma: f64,
    pub seed: u64,
    pub n_repeats: usize,
    pub repeat_agg: String,
    pub repeat_agg_param: Option<f64>,
    pub protocol: String,
}

impl RunProtocol {
    pub fn named_protocol(algorithm: &str) -> &'static str {
        match algorithm {
            "dbstream" | "denstream" | "clustream" => "predict-then-train",
            _ => "train-then-predict",
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.batch_mode != "parallel" && self.batch_mode != "incremental" {
            return Err("batch-mode must be parallel or incremental".into());
        }
        if self.chunk_size == 0 {
            return Err("chunk-size must be >= 1".into());
        }
        if self.n_repeats == 0 {
            return Err("n-repeats must be >= 1".into());
        }
        if !(self.outlier_fpr.is_finite() && self.outlier_fpr >= 0.0 && self.outlier_fpr <= 1.0) {
            return Err("outlier-fpr must be in [0, 1]".into());
        }
        Ok(())
    }
}

/// Single-objective search. Grid is a method of this class, not a second schema.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OptimizerParams {
    pub search: Option<String>,
    pub n_trials: Option<usize>,
    pub search_seed: u64,
    pub metric: String,
    pub sample: String,
    pub tpe_startup: usize,
    pub tpe_gamma: f64,
    pub tpe_init: String,
    pub tpe_random: f64,
    pub de_population: usize,
    pub stop_patience: Option<usize>,
    pub stop_min_delta: f64,
    pub stop_plateau_window: Option<usize>,
    pub stop_plateau_rel: Option<f64>,
    pub repeat_prune: bool,
    pub repeat_prune_after: usize,
}

impl OptimizerParams {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(mode) = self.search.as_deref() {
            if SearchMode::from_token(mode).is_none() {
                return Err("search must be grid, random, tpe, or de".into());
            }
            if mode != "grid" {
                if let Some(n) = self.n_trials {
                    if !(1..=10_000).contains(&n) {
                        return Err("n-trials must lie in 1..=10000".into());
                    }
                }
            }
        }
        if self.stop_plateau_window.is_some() != self.stop_plateau_rel.is_some() {
            return Err("stop-plateau-window and stop-plateau-rel must be set together".into());
        }
        Ok(())
    }
}

impl SearchMode {
    fn from_token(text: &str) -> Option<Self> {
        match text {
            "grid" => Some(Self::Grid),
            "random" => Some(Self::Random),
            "tpe" => Some(Self::Tpe),
            "de" => Some(Self::De),
            _ => None,
        }
    }
}

/// SDOstream-clust. Search core stays in [`HParams`]; switches live here too.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SdoClustParams {
    pub k: usize,
    pub x: usize,
    pub t: f64,
    pub chi: f64,
    pub zeta: f64,
    pub chi_buffer: f64,
    pub e: usize,
    pub rho: f64,
    pub target_sampling_rate: f64,
    pub weighted_sampling: bool,
    pub neutral_ratio: f64,
    pub max_weight: f64,
    pub ratio_agg: RatioAggName,
    pub sample_repair: SampleRepairName,
    pub weighted_observe: bool,
    pub observe_neutral_ratio: f64,
    pub observe_max_weight: f64,
    pub observe_ratio_agg: RatioAggName,
    pub outlier_score: OutlierScoreName,
    pub outlier_ref_ratio: f64,
    pub outlier_ref_prob: f64,
    pub absolute_outlier_agg: RatioAggName,
    pub relative_outlier_agg: RatioAggName,
    pub label_outliers: bool,
    pub weight_labels_by_fit: bool,
}

impl Default for SdoClustParams {
    fn default() -> Self {
        Self {
            k: 100,
            x: 5,
            t: 250.0,
            chi: 0.15,
            zeta: 0.5,
            chi_buffer: 1.0,
            e: 3,
            rho: 0.1,
            target_sampling_rate: 0.2,
            weighted_sampling: true,
            neutral_ratio: 1.0,
            max_weight: 2.0,
            ratio_agg: RatioAggName::GeometricMean,
            sample_repair: SampleRepairName::Full,
            weighted_observe: false,
            observe_neutral_ratio: 1.0,
            observe_max_weight: 2.0,
            observe_ratio_agg: RatioAggName::GeometricMean,
            outlier_score: OutlierScoreName::Both,
            outlier_ref_ratio: 5.0,
            outlier_ref_prob: 0.5,
            absolute_outlier_agg: RatioAggName::Median,
            relative_outlier_agg: RatioAggName::GeometricMean,
            label_outliers: true,
            weight_labels_by_fit: true,
        }
    }
}

impl SdoClustParams {
    pub fn core(&self) -> HParams {
        HParams {
            k: self.k,
            x: self.x,
            t: self.t,
            chi: self.chi,
            zeta: self.zeta,
            rho: self.rho,
            target_sampling_rate: self.target_sampling_rate,
            neutral_ratio: self.neutral_ratio,
            max_weight: self.max_weight,
            observe_neutral_ratio: self.observe_neutral_ratio,
            observe_max_weight: self.observe_max_weight,
            outlier_ref_ratio: self.outlier_ref_ratio,
            chi_buffer: self.chi_buffer,
            e: self.e,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        self.core()
            .reject_reason()
            .map(|reason| Err(reason.to_string()))
            .unwrap_or(Ok(()))?;
        if !(self.outlier_ref_prob > 0.0 && self.outlier_ref_prob < 1.0) {
            return Err("outlier-ref-prob must be in (0, 1)".into());
        }
        Ok(())
    }

    /// Fields that stay stored but do not affect the run.
    pub fn redundant(&self) -> Vec<(&'static str, &'static str)> {
        let mut out = Vec::new();
        if !self.weighted_sampling {
            out.extend([
                ("neutral-ratio", "weighted-sampling is off"),
                ("max-weight", "weighted-sampling is off"),
                ("ratio-agg", "weighted-sampling is off"),
                ("sample-repair", "weighted-sampling is off"),
            ]);
        }
        if !self.weighted_observe {
            out.extend([
                ("observe-neutral-ratio", "weighted-observe is off"),
                ("observe-max-weight", "weighted-observe is off"),
                ("observe-ratio-agg", "weighted-observe is off"),
            ]);
        }
        if self.zeta >= 1.0 {
            out.push(("chi-buffer", "zeta is 1"));
        }
        let relative = matches!(
            self.outlier_score,
            OutlierScoreName::Relative | OutlierScoreName::Both
        );
        if !relative && !self.label_outliers {
            out.push(("outlier-ref-ratio", "absolute score and labels are off"));
            out.push(("outlier-ref-prob", "absolute score and labels are off"));
        }
        if matches!(self.outlier_score, OutlierScoreName::Relative) {
            out.push(("absolute-outlier-agg", "outlier-score is relative"));
        }
        if matches!(self.outlier_score, OutlierScoreName::Absolute) && !self.label_outliers {
            out.push(("relative-outlier-agg", "absolute score and labels are off"));
        }
        if matches!(self.outlier_score, OutlierScoreName::Absolute) {
            out.push(("weight-labels-by-fit", "outlier-score is absolute"));
        }
        out
    }

    pub fn is_redundant(&self, name: &str) -> bool {
        self.redundant().iter().any(|(field, _)| *field == name)
    }
}

/// SDOstream. Same observer model, without cluster cutoffs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SdoParams {
    pub k: usize,
    pub x: usize,
    pub t: f64,
    pub rho: f64,
    pub target_sampling_rate: f64,
    pub weighted_sampling: bool,
    pub neutral_ratio: f64,
    pub max_weight: f64,
    pub ratio_agg: RatioAggName,
    pub sample_repair: SampleRepairName,
    pub weighted_observe: bool,
    pub observe_neutral_ratio: f64,
    pub observe_max_weight: f64,
    pub observe_ratio_agg: RatioAggName,
    pub outlier_score: OutlierScoreName,
    pub outlier_ref_ratio: f64,
    pub outlier_ref_prob: f64,
    pub absolute_outlier_agg: RatioAggName,
    pub relative_outlier_agg: RatioAggName,
    pub label_outliers: bool,
    pub weight_labels_by_fit: bool,
}

impl Default for SdoParams {
    fn default() -> Self {
        let full = SdoClustParams::default();
        Self {
            k: full.k,
            x: full.x,
            t: full.t,
            rho: full.rho,
            target_sampling_rate: full.target_sampling_rate,
            weighted_sampling: full.weighted_sampling,
            neutral_ratio: full.neutral_ratio,
            max_weight: full.max_weight,
            ratio_agg: full.ratio_agg,
            sample_repair: full.sample_repair,
            weighted_observe: full.weighted_observe,
            observe_neutral_ratio: full.observe_neutral_ratio,
            observe_max_weight: full.observe_max_weight,
            observe_ratio_agg: full.observe_ratio_agg,
            outlier_score: full.outlier_score,
            outlier_ref_ratio: full.outlier_ref_ratio,
            outlier_ref_prob: full.outlier_ref_prob,
            absolute_outlier_agg: full.absolute_outlier_agg,
            relative_outlier_agg: full.relative_outlier_agg,
            label_outliers: full.label_outliers,
            weight_labels_by_fit: full.weight_labels_by_fit,
        }
    }
}

impl SdoParams {
    pub fn as_clust(&self) -> SdoClustParams {
        let mut full = SdoClustParams::default();
        full.k = self.k;
        full.x = self.x;
        full.t = self.t;
        full.rho = self.rho;
        full.target_sampling_rate = self.target_sampling_rate;
        full.weighted_sampling = self.weighted_sampling;
        full.neutral_ratio = self.neutral_ratio;
        full.max_weight = self.max_weight;
        full.ratio_agg = self.ratio_agg;
        full.sample_repair = self.sample_repair;
        full.weighted_observe = self.weighted_observe;
        full.observe_neutral_ratio = self.observe_neutral_ratio;
        full.observe_max_weight = self.observe_max_weight;
        full.observe_ratio_agg = self.observe_ratio_agg;
        full.outlier_score = self.outlier_score;
        full.outlier_ref_ratio = self.outlier_ref_ratio;
        full.outlier_ref_prob = self.outlier_ref_prob;
        full.absolute_outlier_agg = self.absolute_outlier_agg;
        full.relative_outlier_agg = self.relative_outlier_agg;
        full.label_outliers = self.label_outliers;
        full.weight_labels_by_fit = self.weight_labels_by_fit;
        full
    }

    pub fn validate(&self) -> Result<(), String> {
        self.as_clust().validate()
    }

    pub fn redundant(&self) -> Vec<(&'static str, &'static str)> {
        self.as_clust()
            .redundant()
            .into_iter()
            .filter(|(name, _)| *name != "chi-buffer")
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DbstreamParams {
    pub clustering_threshold: f64,
    pub fading_factor: f64,
    pub intersection_factor: f64,
    pub minimum_weight: f64,
    pub cleanup_interval: usize,
}

impl Default for DbstreamParams {
    fn default() -> Self {
        Self {
            clustering_threshold: 1.0,
            fading_factor: 0.1,
            intersection_factor: 0.5,
            minimum_weight: 0.5,
            cleanup_interval: 10,
        }
    }
}

impl DbstreamParams {
    pub fn validate(&self) -> Result<(), String> {
        if !(self.clustering_threshold.is_finite() && self.clustering_threshold > 0.0) {
            return Err("clustering-threshold must be positive".into());
        }
        if !(self.fading_factor.is_finite() && self.fading_factor > 0.0) {
            return Err("fading-factor must be positive".into());
        }
        if !(0.0..=1.0).contains(&self.intersection_factor) {
            return Err("intersection-factor must be in [0, 1]".into());
        }
        if !(self.minimum_weight.is_finite() && self.minimum_weight >= 0.0) {
            return Err("minimum-weight must be >= 0".into());
        }
        if self.cleanup_interval == 0 {
            return Err("cleanup-interval must be >= 1".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DenstreamParams {
    pub decaying_factor: f64,
    pub beta: f64,
    pub epsilon: f64,
    pub mu: f64,
    pub stream_speed: usize,
    pub n_samples_init: usize,
}

impl Default for DenstreamParams {
    fn default() -> Self {
        Self {
            decaying_factor: 0.5,
            beta: 0.5,
            epsilon: 0.1,
            mu: 20.0,
            stream_speed: 10,
            n_samples_init: 40,
        }
    }
}

impl DenstreamParams {
    pub fn validate(&self) -> Result<(), String> {
        if !(self.decaying_factor.is_finite() && self.decaying_factor != 0.0) {
            return Err("decaying-factor must not be 0".into());
        }
        if !(self.beta.is_finite() && self.beta > 0.0) {
            return Err("beta must be positive".into());
        }
        if !(self.epsilon.is_finite() && self.epsilon > 0.0) {
            return Err("epsilon must be positive".into());
        }
        if !(self.mu.is_finite() && self.mu > 0.0) {
            return Err("mu must be positive".into());
        }
        if self.beta * self.mu <= 1.0 {
            return Err("beta * mu must exceed 1".into());
        }
        if self.stream_speed == 0 || self.n_samples_init == 0 {
            return Err("stream-speed and n-samples-init must be >= 1".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClustreamParams {
    pub micro_cluster_r_factor: f64,
    pub halflife: f64,
    pub sigma: f64,
    pub clu_mu: f64,
    pub time_gap: usize,
    /// `None` means a per-file quantile. A search must set a number.
    pub time_window: Option<usize>,
    pub max_micro_clusters: Option<usize>,
    /// `None` follows κ. Allowed only for a single evaluation.
    pub n_macro_clusters: Option<usize>,
}

impl Default for ClustreamParams {
    fn default() -> Self {
        Self {
            micro_cluster_r_factor: 2.0,
            halflife: 0.5,
            sigma: 1.0,
            clu_mu: 0.0,
            time_gap: 10,
            time_window: None,
            max_micro_clusters: None,
            n_macro_clusters: None,
        }
    }
}

impl ClustreamParams {
    pub fn validate(&self, search: bool) -> Result<(), String> {
        if !(self.micro_cluster_r_factor.is_finite() && self.micro_cluster_r_factor > 0.0) {
            return Err("micro-cluster-r-factor must be positive".into());
        }
        if !(self.halflife.is_finite() && self.halflife > 0.0) {
            return Err("halflife must be positive".into());
        }
        if !(self.sigma.is_finite() && self.sigma > 0.0) {
            return Err("sigma must be positive".into());
        }
        if !self.clu_mu.is_finite() {
            return Err("clu-mu must be finite".into());
        }
        if self.time_gap == 0 {
            return Err("time-gap must be >= 1".into());
        }
        if search && self.n_macro_clusters.is_none() {
            return Err("search requires n-macro-clusters".into());
        }
        if self.n_macro_clusters == Some(0) {
            return Err("n-macro-clusters must be >= 1".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldSchema {
    pub name: &'static str,
    pub default: String,
    pub searchable: bool,
    pub core: bool,
    pub depends_on: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AlgorithmSchema {
    pub name: &'static str,
    pub task: &'static str,
    pub protocol: &'static str,
    pub core_offer: &'static [&'static str],
    pub fields: Vec<FieldSchema>,
}

fn field(
    name: &'static str,
    default: &str,
    searchable: bool,
    core: bool,
    depends_on: Option<&'static str>,
) -> FieldSchema {
    FieldSchema {
        name,
        default: default.to_string(),
        searchable,
        core,
        depends_on,
    }
}

pub fn algorithm_schema(name: &str) -> Option<AlgorithmSchema> {
    match name {
        "sdostream-c" => Some(AlgorithmSchema {
            name: "sdostream-c",
            task: "cluster",
            protocol: "train-then-predict",
            core_offer: &["k", "x", "rho", "t", "target-sampling-rate", "chi", "zeta"],
            fields: sdo_clust_fields(true),
        }),
        "sdostream" => Some(AlgorithmSchema {
            name: "sdostream",
            task: "outlier",
            protocol: "train-then-predict",
            core_offer: &["k", "x", "rho", "t", "target-sampling-rate", "outlier-ref-ratio"],
            fields: sdo_clust_fields(false),
        }),
        "dbstream" => Some(AlgorithmSchema {
            name: "dbstream",
            task: "cluster",
            protocol: "predict-then-train",
            core_offer: &[
                "clustering-threshold",
                "fading-factor",
                "intersection-factor",
                "minimum-weight",
            ],
            fields: vec![
                field("clustering-threshold", "1", true, true, None),
                field("fading-factor", "0.1", true, true, None),
                field("intersection-factor", "0.5", true, true, None),
                field("minimum-weight", "0.5", true, true, None),
                field("cleanup-interval", "10", true, false, None),
            ],
        }),
        "denstream" => Some(AlgorithmSchema {
            name: "denstream",
            task: "cluster",
            protocol: "predict-then-train",
            core_offer: &["decaying-factor", "beta", "epsilon"],
            fields: vec![
                field("decaying-factor", "0.5", true, true, None),
                field("beta", "0.5", true, true, Some("beta * mu > 1")),
                field("epsilon", "0.1", true, true, None),
                field("mu", "20", true, false, Some("beta * mu > 1")),
                field("stream-speed", "10", true, false, None),
                field("n-samples-init", "40", true, false, None),
            ],
        }),
        "clustream" => Some(AlgorithmSchema {
            name: "clustream",
            task: "cluster",
            protocol: "predict-then-train",
            core_offer: &["micro-cluster-r-factor", "halflife", "sigma", "clu-mu"],
            fields: vec![
                field("micro-cluster-r-factor", "2", true, true, None),
                field("halflife", "0.5", true, true, None),
                field("sigma", "1", true, true, None),
                field("clu-mu", "0", true, true, None),
                field("time-gap", "10", true, false, None),
                field("time-window", "", true, false, None),
                field("max-micro-clusters", "", true, false, None),
                field("n-macro-clusters", "", true, false, None),
            ],
        }),
        _ => None,
    }
}

fn sdo_clust_fields(cluster: bool) -> Vec<FieldSchema> {
    let mut fields = vec![
        field("k", "100", true, true, None),
        field("x", "5", true, true, Some("active observers")),
        field("t", "250", true, true, None),
        field("rho", "0.1", true, true, Some("k")),
        field("target-sampling-rate", "0.2", true, true, None),
        field("weighted-sampling", "true", false, false, None),
        field("neutral-ratio", "1", true, false, Some("weighted-sampling")),
        field("max-weight", "2", true, false, Some("weighted-sampling")),
        field("ratio-agg", "geometric-mean", false, false, Some("weighted-sampling")),
        field("sample-repair", "full", false, false, Some("weighted-sampling")),
        field("weighted-observe", "false", false, false, None),
        field(
            "observe-neutral-ratio",
            "1",
            true,
            false,
            Some("weighted-observe"),
        ),
        field("observe-max-weight", "2", true, false, Some("weighted-observe")),
        field(
            "observe-ratio-agg",
            "geometric-mean",
            false,
            false,
            Some("weighted-observe"),
        ),
        field("outlier-score", "both", false, false, None),
        field(
            "outlier-ref-ratio",
            "5",
            true,
            !cluster,
            Some("relative score, or absolute with label-outliers"),
        ),
        field("outlier-ref-prob", "0.5", false, false, Some("outlier-ref-ratio")),
        field("absolute-outlier-agg", "median", false, false, Some("absolute or both")),
        field(
            "relative-outlier-agg",
            "geometric-mean",
            false,
            false,
            Some("relative score, or absolute with label-outliers"),
        ),
        field("label-outliers", "true", false, false, None),
        field("weight-labels-by-fit", "true", false, false, Some("not absolute")),
    ];
    if cluster {
        fields.splice(
            3..3,
            [
                field("chi", "0.15", true, true, Some("k")),
                field("zeta", "0.5", true, true, None),
                field("chi-buffer", "1", true, false, Some("zeta < 1")),
                field("e", "3", true, false, None),
            ],
        );
    }
    fields
}

#[derive(Debug, Clone, Serialize)]
pub struct DashboardSchema {
    pub algorithms: Vec<AlgorithmSchema>,
    pub protocol_defaults: RunProtocolDefaults,
    pub optimizer_defaults: OptimizerDefaults,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunProtocolDefaults {
    pub batch_mode: &'static str,
    pub chunk_size: usize,
    pub window: usize,
    pub horizon: usize,
    pub cmm_horizon: usize,
    pub score_offset: usize,
    pub outlier_fpr: f64,
    pub seed: u64,
    pub n_repeats: usize,
    pub repeat_agg: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct OptimizerDefaults {
    pub n_trials: usize,
    pub search_seed: u64,
    pub sample: &'static str,
    pub tpe_startup: usize,
    pub tpe_gamma: f64,
    pub tpe_init: &'static str,
    pub tpe_random: f64,
    pub de_population: usize,
    pub repeat_prune: bool,
    pub repeat_prune_after: usize,
}

pub fn dashboard_schema() -> DashboardSchema {
    DashboardSchema {
        algorithms: ["sdostream-c", "sdostream", "dbstream", "denstream", "clustream"]
            .into_iter()
            .filter_map(algorithm_schema)
            .collect(),
        protocol_defaults: RunProtocolDefaults {
            batch_mode: "parallel",
            chunk_size: 16,
            window: 1000,
            horizon: 1000,
            cmm_horizon: 1000,
            score_offset: 0,
            outlier_fpr: 0.01,
            seed: 0,
            n_repeats: 1,
            repeat_agg: "penalized-median",
        },
        optimizer_defaults: OptimizerDefaults {
            n_trials: 20,
            search_seed: 0,
            sample: "uniform",
            tpe_startup: 10,
            tpe_gamma: 0.4,
            tpe_init: "random",
            tpe_random: 0.25,
            de_population: 20,
            repeat_prune: true,
            repeat_prune_after: 2,
        },
    }
}

pub fn dashboard_schema_json() -> String {
    serde_json::to_string_pretty(&dashboard_schema()).unwrap_or_else(|_| "{}".into())
}

/// Map a dashboard or schema field name onto the redundancy key.
pub fn field_depends_active(
    algorithm: &str,
    field: &str,
    weighted_sampling: bool,
    weighted_observe: bool,
    outlier_score: &str,
    label_outliers: bool,
    zeta: f64,
) -> bool {
    let Some(schema) = algorithm_schema(algorithm) else {
        return true;
    };
    let Some(spec) = schema.fields.iter().find(|item| item.name == field) else {
        return true;
    };
    match spec.depends_on {
        Some("weighted-sampling") => weighted_sampling,
        Some("weighted-observe") => weighted_observe,
        Some("zeta < 1") => zeta < 1.0,
        Some("relative score, or absolute with label-outliers") => {
            outlier_score != "absolute" || label_outliers
        }
        Some("not absolute") => outlier_score != "absolute",
        Some("absolute or both") => outlier_score != "relative",
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_off_marks_curve_redundant() {
        let mut params = SdoClustParams::default();
        params.weighted_sampling = false;
        assert!(params.is_redundant("neutral-ratio"));
        assert!(params.is_redundant("max-weight"));
        assert!(params.is_redundant("ratio-agg"));
        assert!(params.is_redundant("sample-repair"));
        assert!(!params.is_redundant("k"));
        params.validate().unwrap();
    }

    #[test]
    fn observe_off_marks_observe_curve_redundant() {
        let params = SdoClustParams::default();
        assert!(!params.weighted_observe);
        assert!(params.is_redundant("observe-neutral-ratio"));
        assert!(params.is_redundant("observe-ratio-agg"));
    }

    #[test]
    fn clustream_search_rejects_empty_macro_count() {
        let params = ClustreamParams::default();
        params.validate(false).unwrap();
        let err = params.validate(true).unwrap_err();
        assert!(err.contains("n-macro-clusters"));
        let mut search = params;
        search.n_macro_clusters = Some(4);
        search.validate(true).unwrap();
    }

    #[test]
    fn denstream_rejects_beta_mu() {
        let mut params = DenstreamParams::default();
        params.beta = 0.1;
        params.mu = 5.0;
        assert!(params.validate().is_err());
    }

    #[test]
    fn schema_lists_five_algorithms() {
        let schema = dashboard_schema();
        assert_eq!(schema.algorithms.len(), 5);
        assert!(algorithm_schema("sdostream-c")
            .unwrap()
            .core_offer
            .contains(&"chi"));
    }
}
