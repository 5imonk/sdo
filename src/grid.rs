// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use anyhow::{bail, Result};
use rand::Rng;
use rand_chacha::ChaCha8Rng;
use std::fmt;
use std::str::FromStr;

const MAX_RESAMPLE: usize = 100;
const MAX_GRID: usize = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Grid,
    Random,
    Tpe,
    De,
}

impl SearchMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::Random => "random",
            Self::Tpe => "tpe",
            Self::De => "de",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleKind {
    Uniform,
    Sobol,
}

impl SampleKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Uniform => "uniform",
            Self::Sobol => "sobol",
        }
    }
}

impl FromStr for SampleKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "uniform" => Ok(Self::Uniform),
            "sobol" => Ok(Self::Sobol),
            other => Err(format!("sample must be uniform or sobol, got {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TpeInit {
    Random,
    Sobol,
}

impl TpeInit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Random => "random",
            Self::Sobol => "sobol",
        }
    }
}

impl FromStr for TpeInit {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "random" => Ok(Self::Random),
            "sobol" => Ok(Self::Sobol),
            other => Err(format!("tpe-init must be random or sobol, got {other}")),
        }
    }
}

impl FromStr for SearchMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "grid" => Ok(Self::Grid),
            "random" => Ok(Self::Random),
            "tpe" => Ok(Self::Tpe),
            "de" => Ok(Self::De),
            other => Err(format!(
                "search mode must be grid, random, tpe, or de, got {other}"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RankMetric {
    Ari,
    Nmi,
    Purity,
    VMeasure,
    MacroF1,
    Ami,
    Cmm,
    OutlierRocAuc,
    OutlierAp,
    OutlierPAtK,
    OutlierTprAtFpr,
    Ts,
    HAri,
    HNmi,
    HPurity,
    HVMeasure,
    HMacroF1,
    HAmi,
    HCmm,
    HOutlierRocAuc,
    HOutlierAp,
    HOutlierPAtK,
    HOutlierTprAtFpr,
}

impl FromStr for RankMetric {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "ari" => Ok(Self::Ari),
            "nmi" => Ok(Self::Nmi),
            "purity" => Ok(Self::Purity),
            "v-measure" => Ok(Self::VMeasure),
            "macro-f1" => Ok(Self::MacroF1),
            "ami" => Ok(Self::Ami),
            "cmm" => Ok(Self::Cmm),
            "outlier-roc-auc" => Ok(Self::OutlierRocAuc),
            "outlier-ap" => Ok(Self::OutlierAp),
            "outlier-p-at-k" => Ok(Self::OutlierPAtK),
            "outlier-tpr-at-fpr" => Ok(Self::OutlierTprAtFpr),
            "ts" => Ok(Self::Ts),
            "h-ari" => Ok(Self::HAri),
            "h-nmi" => Ok(Self::HNmi),
            "h-purity" => Ok(Self::HPurity),
            "h-v-measure" => Ok(Self::HVMeasure),
            "h-macro-f1" => Ok(Self::HMacroF1),
            "h-ami" => Ok(Self::HAmi),
            "h-cmm" => Ok(Self::HCmm),
            "h-outlier-roc-auc" => Ok(Self::HOutlierRocAuc),
            "h-outlier-ap" => Ok(Self::HOutlierAp),
            "h-outlier-p-at-k" => Ok(Self::HOutlierPAtK),
            "h-outlier-tpr-at-fpr" => Ok(Self::HOutlierTprAtFpr),
            other => Err(format!("unknown metric {other}")),
        }
    }
}

impl RankMetric {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ari => "ari",
            Self::Nmi => "nmi",
            Self::Purity => "purity",
            Self::VMeasure => "v-measure",
            Self::MacroF1 => "macro-f1",
            Self::Ami => "ami",
            Self::Cmm => "cmm",
            Self::OutlierRocAuc => "outlier-roc-auc",
            Self::OutlierAp => "outlier-ap",
            Self::OutlierPAtK => "outlier-p-at-k",
            Self::OutlierTprAtFpr => "outlier-tpr-at-fpr",
            Self::Ts => "ts",
            Self::HAri => "h-ari",
            Self::HNmi => "h-nmi",
            Self::HPurity => "h-purity",
            Self::HVMeasure => "h-v-measure",
            Self::HMacroF1 => "h-macro-f1",
            Self::HAmi => "h-ami",
            Self::HCmm => "h-cmm",
            Self::HOutlierRocAuc => "h-outlier-roc-auc",
            Self::HOutlierAp => "h-outlier-ap",
            Self::HOutlierPAtK => "h-outlier-p-at-k",
            Self::HOutlierTprAtFpr => "h-outlier-tpr-at-fpr",
        }
    }

    /// Column stem in the CSVs (`outlier_roc_auc`, `h_ari`).
    pub fn csv_key(self) -> &'static str {
        match self {
            Self::Ari => "ari",
            Self::Nmi => "nmi",
            Self::Purity => "purity",
            Self::VMeasure => "v_measure",
            Self::MacroF1 => "macro_f1",
            Self::Ami => "ami",
            Self::Cmm => "cmm",
            Self::OutlierRocAuc => "outlier_roc_auc",
            Self::OutlierAp => "outlier_ap",
            Self::OutlierPAtK => "outlier_p_at_k",
            Self::OutlierTprAtFpr => "outlier_tpr_at_fpr",
            Self::Ts => "ts",
            Self::HAri => "h_ari",
            Self::HNmi => "h_nmi",
            Self::HPurity => "h_purity",
            Self::HVMeasure => "h_v_measure",
            Self::HMacroF1 => "h_macro_f1",
            Self::HAmi => "h_ami",
            Self::HCmm => "h_cmm",
            Self::HOutlierRocAuc => "h_outlier_roc_auc",
            Self::HOutlierAp => "h_outlier_ap",
            Self::HOutlierPAtK => "h_outlier_p_at_k",
            Self::HOutlierTprAtFpr => "h_outlier_tpr_at_fpr",
        }
    }

    /// Contingency-table scores. One pass fills ARI, NMI, purity, V-measure, and the rest.
    pub fn needs_contingency(self) -> bool {
        matches!(
            self,
            Self::Ari
                | Self::Nmi
                | Self::Purity
                | Self::VMeasure
                | Self::MacroF1
                | Self::Ami
        )
    }

    pub fn needs_ts(self) -> bool {
        matches!(self, Self::Ts)
    }

    pub fn needs_cmm(self) -> bool {
        matches!(self, Self::Cmm)
    }

    pub fn needs_horizon(self) -> bool {
        matches!(
            self,
            Self::HAri
                | Self::HNmi
                | Self::HPurity
                | Self::HVMeasure
                | Self::HMacroF1
                | Self::HAmi
                | Self::HCmm
                | Self::HOutlierRocAuc
                | Self::HOutlierAp
                | Self::HOutlierPAtK
                | Self::HOutlierTprAtFpr
        )
    }

    pub fn is_outlier(self) -> bool {
        matches!(
            self,
            Self::OutlierRocAuc
                | Self::OutlierAp
                | Self::OutlierPAtK
                | Self::OutlierTprAtFpr
                | Self::HOutlierRocAuc
                | Self::HOutlierAp
                | Self::HOutlierPAtK
                | Self::HOutlierTprAtFpr
        )
    }

    /// Highest value this KPI can take. Repeat aggregators never exceed it.
    pub fn ceiling(self) -> f64 {
        let _ = self;
        1.0
    }

    /// Lowest value this KPI can take. Skipped repeats are filled with this floor.
    /// ARI, AMI, and temporal silhouette can be negative; the other ranking scores sit in `[0, 1]`.
    pub fn floor(self) -> f64 {
        match self {
            Self::Ari | Self::HAri | Self::Ami | Self::HAmi | Self::Ts => -1.0,
            _ => 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum UsizeSpec {
    Fixed(usize),
    List(Vec<usize>),
    /// `log`: uniform in `ln`, then rounded to an integer. Both ends must be `>= 1`.
    Range { lo: usize, hi: usize, log: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub enum FloatSpec {
    Fixed(f64),
    List(Vec<f64>),
    /// `log`: uniform in `ln` (`exp` of a uniform draw). Both ends must be `> 0`.
    Range {
        lo: f64,
        hi: f64,
        log: bool,
    },
}

impl fmt::Display for UsizeSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fixed(value) => write!(f, "{value}"),
            Self::List(values) => write!(
                f,
                "{}",
                values
                    .iter()
                    .map(|value| value.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Self::Range { lo, hi, .. } => write!(f, "{lo}:{hi}"),
        }
    }
}

impl UsizeSpec {
    pub fn is_fixed(&self) -> bool {
        matches!(self, Self::Fixed(_))
    }

    pub fn is_range(&self) -> bool {
        matches!(self, Self::Range { .. })
    }

    pub fn as_fixed(&self) -> Result<usize> {
        match self {
            Self::Fixed(v) => Ok(*v),
            Self::List(_) => {
                bail!("expected a single value, got a comma-separated list (use --search)")
            }
            Self::Range { .. } => {
                bail!("expected a single value, got a range (use --search random or --search tpe)")
            }
        }
    }

    fn grid_values(&self) -> Result<&[usize]> {
        match self {
            Self::Fixed(v) => Ok(std::slice::from_ref(v)),
            Self::List(vs) => Ok(vs),
            Self::Range { lo, hi, .. } => {
                bail!(
                    "range {lo}:{hi} is only valid with --search random or --search tpe (use a comma list for grid)"
                )
            }
        }
    }

    /// Inclusive upper bound for `x` given sampled `k` (list entries filtered to `<= k`).
    #[cfg(test)]
    pub fn capped_for_k(&self, k: usize) -> Option<UsizeSpec> {
        match self {
            Self::Fixed(v) => {
                if *v <= k {
                    Some(Self::Fixed(*v))
                } else {
                    None
                }
            }
            Self::List(vs) => {
                let capped: Vec<usize> = vs.iter().copied().filter(|&v| v <= k).collect();
                if capped.is_empty() {
                    None
                } else if capped.len() == 1 {
                    Some(Self::Fixed(capped[0]))
                } else {
                    Some(Self::List(capped))
                }
            }
            Self::Range { lo, hi, log } => {
                let hi = (*hi).min(k);
                if *lo > hi {
                    None
                } else if *lo == hi {
                    Some(Self::Fixed(*lo))
                } else {
                    Some(Self::Range {
                        lo: *lo,
                        hi,
                        log: *log,
                    })
                }
            }
        }
    }

    fn sample(&self, rng: &mut ChaCha8Rng) -> usize {
        match self {
            Self::Fixed(v) => *v,
            Self::List(vs) => vs[rng.gen_range(0..vs.len())],
            Self::Range { lo, hi, log: false } => rng.gen_range(*lo..=*hi),
            Self::Range { lo, hi, log: true } => {
                let draw = rng.gen_range((*lo as f64).ln()..=(*hi as f64).ln()).exp();
                draw.round().clamp(*lo as f64, *hi as f64) as usize
            }
        }
    }

    pub fn is_log_range(&self) -> bool {
        matches!(self, Self::Range { log: true, .. })
    }

    /// Mark a `lo:hi` range as log-uniform. Fixed values and lists are rejected.
    /// Integer log needs `lo >= 1`.
    pub fn apply_log_scale(&mut self, name: &str) -> Result<()> {
        match self {
            Self::Range { lo, hi, log } => {
                if *lo < 1 || *hi < 1 {
                    bail!("{name}: log-scale range requires lo >= 1 and hi >= 1 (got {lo}:{hi})");
                }
                *log = true;
                Ok(())
            }
            _ => bail!("{name}: --log-scale applies only to a lo:hi range"),
        }
    }
}

impl fmt::Display for FloatSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fixed(value) => write!(f, "{value}"),
            Self::List(values) => write!(
                f,
                "{}",
                values
                    .iter()
                    .map(|value| value.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Self::Range { lo, hi, .. } => write!(f, "{lo}:{hi}"),
        }
    }
}

impl FloatSpec {
    pub fn is_fixed(&self) -> bool {
        matches!(self, Self::Fixed(_))
    }

    pub fn is_range(&self) -> bool {
        matches!(self, Self::Range { .. })
    }

    pub fn is_log_range(&self) -> bool {
        matches!(self, Self::Range { log: true, .. })
    }

    /// Mark a `lo:hi` range as log-uniform. Fixed values and lists are rejected.
    pub fn apply_log_scale(&mut self, name: &str) -> Result<()> {
        match self {
            Self::Range { lo, hi, log } => {
                if *lo <= 0.0 || *hi <= 0.0 {
                    bail!("{name}: log-scale range requires lo > 0 and hi > 0 (got {lo}:{hi})");
                }
                *log = true;
                Ok(())
            }
            _ => bail!("{name}: --log-scale applies only to a lo:hi range"),
        }
    }

    pub fn as_fixed(&self) -> Result<f64> {
        match self {
            Self::Fixed(v) => Ok(*v),
            Self::List(_) => {
                bail!("expected a single value, got a comma-separated list (use --search)")
            }
            Self::Range { .. } => {
                bail!("expected a single value, got a range (use --search random or --search tpe)")
            }
        }
    }

    fn grid_values(&self) -> Result<Vec<f64>> {
        match self {
            Self::Fixed(v) => Ok(vec![*v]),
            Self::List(vs) => Ok(vs.clone()),
            Self::Range { lo, hi, .. } => {
                bail!(
                    "range {lo}:{hi} is only valid with --search random or --search tpe (use a comma list for grid)"
                )
            }
        }
    }

    fn sample(&self, rng: &mut ChaCha8Rng) -> f64 {
        match self {
            Self::Fixed(v) => *v,
            Self::List(vs) => vs[rng.gen_range(0..vs.len())],
            Self::Range { lo, hi, log: false } => rng.gen_range(*lo..=*hi),
            Self::Range { lo, hi, log: true } => rng.gen_range(lo.ln()..=hi.ln()).exp(),
        }
    }
}

impl FromStr for UsizeSpec {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        parse_usize_spec(s)
    }
}

impl FromStr for FloatSpec {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        parse_float_spec(s)
    }
}

fn parse_usize_spec(s: &str) -> Result<UsizeSpec, String> {
    let s = s.trim();
    if s.is_empty() {
        return Err("empty hyperparameter spec".into());
    }
    if s.contains(':') && s.contains(',') {
        return Err(format!("cannot mix list and range in {s}"));
    }
    if let Some((lo, hi)) = split_range(s) {
        let lo = parse_usize_token(lo)?;
        let hi = parse_usize_token(hi)?;
        if lo > hi {
            return Err(format!("range lo > hi: {lo}:{hi}"));
        }
        if lo == hi {
            return Ok(UsizeSpec::Fixed(lo));
        }
        return Ok(UsizeSpec::Range { lo, hi, log: false });
    }
    if s.contains(',') {
        let mut vs = Vec::new();
        for part in s.split(',') {
            vs.push(parse_usize_token(part)?);
        }
        if vs.len() == 1 {
            return Ok(UsizeSpec::Fixed(vs[0]));
        }
        return Ok(UsizeSpec::List(vs));
    }
    Ok(UsizeSpec::Fixed(parse_usize_token(s)?))
}

fn parse_float_spec(s: &str) -> Result<FloatSpec, String> {
    let s = s.trim();
    if s.is_empty() {
        return Err("empty hyperparameter spec".into());
    }
    if s.contains(':') && s.contains(',') {
        return Err(format!("cannot mix list and range in {s}"));
    }
    if let Some((lo, hi)) = split_range(s) {
        let lo = parse_float_token(lo)?;
        let hi = parse_float_token(hi)?;
        if lo > hi {
            return Err(format!("range lo > hi: {lo}:{hi}"));
        }
        if (lo - hi).abs() < 1e-15 {
            return Ok(FloatSpec::Fixed(lo));
        }
        return Ok(FloatSpec::Range { lo, hi, log: false });
    }
    if s.contains(',') {
        let mut vs = Vec::new();
        for part in s.split(',') {
            vs.push(parse_float_token(part)?);
        }
        if vs.len() == 1 {
            return Ok(FloatSpec::Fixed(vs[0]));
        }
        return Ok(FloatSpec::List(vs));
    }
    Ok(FloatSpec::Fixed(parse_float_token(s)?))
}

fn split_range(s: &str) -> Option<(&str, &str)> {
    let mut parts = s.splitn(2, ':');
    let lo = parts.next()?;
    let hi = parts.next()?;
    if lo.is_empty() || hi.is_empty() || hi.contains(':') {
        return None;
    }
    Some((lo, hi))
}

fn parse_usize_token(s: &str) -> Result<usize, String> {
    s.trim()
        .parse::<usize>()
        .map_err(|_| format!("invalid integer {s}"))
}

fn parse_float_token(s: &str) -> Result<f64, String> {
    let v: f64 = s.trim().parse().map_err(|_| format!("invalid float {s}"))?;
    if !v.is_finite() {
        return Err(format!("non-finite float {s}"));
    }
    Ok(v)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HParams {
    pub k: usize,
    pub x: usize,
    pub t: f64,
    /// Graph-cutoff χ: proportion in `(0, 1]` of model size `k`, or absolute integer rank `≥ 3`.
    pub chi: f64,
    pub zeta: f64,
    pub rho: f64,
    pub target_sampling_rate: f64,
    pub neutral_ratio: f64,
    pub max_weight: f64,
    /// Observe-curve density ratio where `w(o) = 1`.
    pub observe_neutral_ratio: f64,
    /// Observe-curve asymptotic maximum of `w(o)`.
    pub observe_max_weight: f64,
    /// Multiple of the active-`x` cutoff at which the relative score equals `outlier_ref_prob`.
    pub outlier_ref_ratio: f64,
    /// Extra ranks past χ: fraction in `(0, 1)` or a non-negative integer count.
    pub chi_buffer: f64,
    /// Minimum DFS component size (`e ≥ 1`).
    pub e: usize,
}

/// Match Python/viz `format(x, ".12g")` → `float` (12 significant digits).
pub fn quantize_search_float(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    let exp = x.abs().log10().floor() as i32;
    let scale = 10f64.powi(12 - 1 - exp);
    (x * scale).round() / scale
}

/// `(0, 1)` is a fraction of resolved χ. A non-negative integer is an extra-neighbor count.
fn chi_buffer_is_valid(buffer: f64) -> bool {
    if !buffer.is_finite() || buffer < 0.0 {
        return false;
    }
    let fraction = buffer > 0.0 && buffer < 1.0;
    let count = buffer.fract() == 0.0;
    fraction || count
}

/// Library dual-mode χ: `(0, 1]` proportion of `k`, or absolute integer `≥ 3`.
fn chi_is_valid(chi: f64) -> bool {
    if !chi.is_finite() {
        return false;
    }
    let proportion = chi > 0.0 && chi <= 1.0;
    let absolute = chi >= 3.0 && chi.fract() == 0.0;
    proportion || absolute
}

impl HParams {
    /// Round float HPs to 12 significant digits (same as viz `parse_number` `.12g`).
    /// Keeps search trials bit-stable when replayed/activated through the UI.
    pub fn quantize_for_search(mut self) -> Self {
        self.t = quantize_search_float(self.t);
        self.chi = quantize_search_float(self.chi);
        self.zeta = quantize_search_float(self.zeta);
        self.rho = quantize_search_float(self.rho);
        self.target_sampling_rate = quantize_search_float(self.target_sampling_rate);
        self.neutral_ratio = quantize_search_float(self.neutral_ratio);
        self.max_weight = quantize_search_float(self.max_weight);
        self.observe_neutral_ratio = quantize_search_float(self.observe_neutral_ratio);
        self.observe_max_weight = quantize_search_float(self.observe_max_weight);
        self.outlier_ref_ratio = quantize_search_float(self.outlier_ref_ratio);
        self.chi_buffer = quantize_search_float(self.chi_buffer);
        self
    }

    pub fn is_valid(&self) -> bool {
        if self.k == 0 || self.x == 0 || self.x > self.k || self.e == 0 {
            return false;
        }
        if !(0.0..1.0).contains(&self.rho) {
            return false;
        }
        let k_idle = (self.rho * self.k as f64).floor() as usize;
        let n_active = self.k - k_idle;
        if n_active < self.x {
            return false;
        }
        if self.t <= 0.0 || !self.t.is_finite() {
            return false;
        }
        if !chi_is_valid(self.chi) {
            return false;
        }
        if !(0.0..=1.0).contains(&self.zeta) || !self.zeta.is_finite() {
            return false;
        }
        if self.target_sampling_rate <= 0.0 || !self.target_sampling_rate.is_finite() {
            return false;
        }
        if self.neutral_ratio <= 0.0 || !self.neutral_ratio.is_finite() {
            return false;
        }
        if self.max_weight <= 1.0 || !self.max_weight.is_finite() {
            return false;
        }
        if self.observe_neutral_ratio <= 0.0 || !self.observe_neutral_ratio.is_finite() {
            return false;
        }
        if self.observe_max_weight <= 1.0 || !self.observe_max_weight.is_finite() {
            return false;
        }
        if self.outlier_ref_ratio <= 0.0 || !self.outlier_ref_ratio.is_finite() {
            return false;
        }
        if !chi_buffer_is_valid(self.chi_buffer) {
            return false;
        }
        true
    }

    pub fn reject_reason(&self) -> Option<&'static str> {
        if self.k == 0 {
            return Some("k must be > 0");
        }
        if self.x == 0 || self.x > self.k {
            return Some("x must be in 1..=k");
        }
        if !(0.0..1.0).contains(&self.rho) {
            return Some("rho must be in [0, 1)");
        }
        let k_idle = (self.rho * self.k as f64).floor() as usize;
        if self.k - k_idle < self.x {
            return Some("too few active observers for x");
        }
        if self.t <= 0.0 || !self.t.is_finite() {
            return Some("t must be positive and finite");
        }
        if !chi_is_valid(self.chi) {
            return Some("chi must be in (0, 1] or an integer >= 3");
        }
        if !(0.0..=1.0).contains(&self.zeta) || !self.zeta.is_finite() {
            return Some("zeta must be in [0, 1]");
        }
        if self.target_sampling_rate <= 0.0 || !self.target_sampling_rate.is_finite() {
            return Some("target_sampling_rate must be positive");
        }
        if self.neutral_ratio <= 0.0 || !self.neutral_ratio.is_finite() {
            return Some("neutral_ratio must be positive");
        }
        if self.max_weight <= 1.0 || !self.max_weight.is_finite() {
            return Some("max_weight must be > 1");
        }
        if self.observe_neutral_ratio <= 0.0 || !self.observe_neutral_ratio.is_finite() {
            return Some("observe_neutral_ratio must be positive");
        }
        if self.observe_max_weight <= 1.0 || !self.observe_max_weight.is_finite() {
            return Some("observe_max_weight must be > 1");
        }
        if self.outlier_ref_ratio <= 0.0 || !self.outlier_ref_ratio.is_finite() {
            return Some("outlier_ref_ratio must be positive");
        }
        if !chi_buffer_is_valid(self.chi_buffer) {
            return Some("chi_buffer must be in (0, 1) or a non-negative integer");
        }
        if self.e == 0 {
            return Some("e must be >= 1");
        }
        None
    }
}

impl fmt::Display for HParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "k={} x={} t={} chi={} zeta={} rho={} target_sampling_rate={} neutral_ratio={} max_weight={} observe_neutral_ratio={} observe_max_weight={} outlier_ref_ratio={} chi_buffer={} e={}",
            self.k,
            self.x,
            self.t,
            self.chi,
            self.zeta,
            self.rho,
            self.target_sampling_rate,
            self.neutral_ratio,
            self.max_weight,
            self.observe_neutral_ratio,
            self.observe_max_weight,
            self.outlier_ref_ratio,
            self.chi_buffer,
            self.e
        )
    }
}

#[derive(Debug, Clone)]
pub struct SearchSpace {
    pub k: UsizeSpec,
    pub x: UsizeSpec,
    pub t: FloatSpec,
    pub chi: FloatSpec,
    pub zeta: FloatSpec,
    pub rho: FloatSpec,
    pub target_sampling_rate: FloatSpec,
    pub neutral_ratio: FloatSpec,
    pub max_weight: FloatSpec,
    pub observe_neutral_ratio: FloatSpec,
    pub observe_max_weight: FloatSpec,
    pub outlier_ref_ratio: FloatSpec,
    pub chi_buffer: FloatSpec,
    pub e: UsizeSpec,
}

impl SearchSpace {
    pub fn has_list_or_range(&self) -> bool {
        !self.k.is_fixed()
            || !self.x.is_fixed()
            || !self.t.is_fixed()
            || !self.chi.is_fixed()
            || !self.zeta.is_fixed()
            || !self.rho.is_fixed()
            || !self.target_sampling_rate.is_fixed()
            || !self.neutral_ratio.is_fixed()
            || !self.max_weight.is_fixed()
            || !self.observe_neutral_ratio.is_fixed()
            || !self.observe_max_weight.is_fixed()
            || !self.outlier_ref_ratio.is_fixed()
            || !self.chi_buffer.is_fixed()
            || !self.e.is_fixed()
    }

    /// Names are CLI flags without the leading dashes: `k`, `x`, `e`, `t`, `chi`,
    /// `zeta`, `rho`, `target-sampling-rate`, `neutral-ratio`, `max-weight`,
    /// `observe-neutral-ratio`, `observe-max-weight`, `outlier-ref-ratio`.
    pub fn apply_log_scale(&mut self, names: &[String]) -> Result<()> {
        for raw in names {
            let name = raw.trim();
            if name.is_empty() {
                bail!("empty --log-scale name");
            }
            match name {
                "k" => self.k.apply_log_scale(name)?,
                "x" => self.x.apply_log_scale(name)?,
                "e" => self.e.apply_log_scale(name)?,
                "t" => self.t.apply_log_scale(name)?,
                "chi" => self.chi.apply_log_scale(name)?,
                "zeta" => self.zeta.apply_log_scale(name)?,
                "rho" => self.rho.apply_log_scale(name)?,
                "target-sampling-rate" => self.target_sampling_rate.apply_log_scale(name)?,
                "neutral-ratio" => self.neutral_ratio.apply_log_scale(name)?,
                "max-weight" => self.max_weight.apply_log_scale(name)?,
                "observe-neutral-ratio" => self.observe_neutral_ratio.apply_log_scale(name)?,
                "observe-max-weight" => self.observe_max_weight.apply_log_scale(name)?,
                "outlier-ref-ratio" => self.outlier_ref_ratio.apply_log_scale(name)?,
                other => bail!(
                    "unknown --log-scale parameter {other} (expected k, x, e, t, chi, zeta, rho, target-sampling-rate, neutral-ratio, max-weight, observe-neutral-ratio, observe-max-weight, outlier-ref-ratio)"
                ),
            }
        }
        Ok(())
    }

    pub fn log_scale_names(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.k.is_log_range() {
            names.push("k");
        }
        if self.x.is_log_range() {
            names.push("x");
        }
        if self.e.is_log_range() {
            names.push("e");
        }
        if self.t.is_log_range() {
            names.push("t");
        }
        if self.chi.is_log_range() {
            names.push("chi");
        }
        if self.zeta.is_log_range() {
            names.push("zeta");
        }
        if self.rho.is_log_range() {
            names.push("rho");
        }
        if self.target_sampling_rate.is_log_range() {
            names.push("target-sampling-rate");
        }
        if self.neutral_ratio.is_log_range() {
            names.push("neutral-ratio");
        }
        if self.max_weight.is_log_range() {
            names.push("max-weight");
        }
        if self.observe_neutral_ratio.is_log_range() {
            names.push("observe-neutral-ratio");
        }
        if self.observe_max_weight.is_log_range() {
            names.push("observe-max-weight");
        }
        if self.outlier_ref_ratio.is_log_range() {
            names.push("outlier-ref-ratio");
        }
        names
    }

    pub fn has_range(&self) -> bool {
        self.k.is_range()
            || self.x.is_range()
            || self.t.is_range()
            || self.chi.is_range()
            || self.zeta.is_range()
            || self.rho.is_range()
            || self.target_sampling_rate.is_range()
            || self.neutral_ratio.is_range()
            || self.max_weight.is_range()
            || self.observe_neutral_ratio.is_range()
            || self.observe_max_weight.is_range()
            || self.outlier_ref_ratio.is_range()
            || self.chi_buffer.is_range()
            || self.e.is_range()
    }

    pub fn as_fixed(&self) -> Result<HParams> {
        Ok(HParams {
            k: self.k.as_fixed()?,
            x: self.x.as_fixed()?,
            t: self.t.as_fixed()?,
            chi: self.chi.as_fixed()?,
            zeta: self.zeta.as_fixed()?,
            rho: self.rho.as_fixed()?,
            target_sampling_rate: self.target_sampling_rate.as_fixed()?,
            neutral_ratio: self.neutral_ratio.as_fixed()?,
            max_weight: self.max_weight.as_fixed()?,
            observe_neutral_ratio: self.observe_neutral_ratio.as_fixed()?,
            observe_max_weight: self.observe_max_weight.as_fixed()?,
            outlier_ref_ratio: self.outlier_ref_ratio.as_fixed()?,
            chi_buffer: self.chi_buffer.as_fixed()?,
            e: self.e.as_fixed()?,
        })
    }

    /// Search draws only the fractional encoding. A fixed value may still be an integer count.
    pub fn ensure_relative_chi_buffer(&self) -> Result<()> {
        if self.chi_buffer.is_fixed() {
            return Ok(());
        }
        match &self.chi_buffer {
            FloatSpec::Range { lo, hi, .. } => {
                if *lo <= 0.0 || *hi >= 1.0 || *lo > *hi {
                    bail!("chi-buffer search range must lie in (0, 1)");
                }
            }
            FloatSpec::List(values) => {
                if values.iter().any(|v| !(*v > 0.0 && *v < 1.0)) {
                    bail!("chi-buffer search values must lie in (0, 1)");
                }
            }
            FloatSpec::Fixed(_) => {}
        }
        Ok(())
    }
}

pub fn expand_grid(space: &SearchSpace) -> Result<Vec<HParams>> {
    let ks = space.k.grid_values()?;
    let xs = space.x.grid_values()?;
    let ts = space.t.grid_values()?;
    let chis = space.chi.grid_values()?;
    let zetas = space.zeta.grid_values()?;
    let rhos = space.rho.grid_values()?;
    let rates = space.target_sampling_rate.grid_values()?;
    let neutrals = space.neutral_ratio.grid_values()?;
    let max_weights = space.max_weight.grid_values()?;
    let observe_neutrals = space.observe_neutral_ratio.grid_values()?;
    let observe_max_weights = space.observe_max_weight.grid_values()?;
    let outlier_refs = space.outlier_ref_ratio.grid_values()?;
    let chi_buffers = space.chi_buffer.grid_values()?;
    let es = space.e.grid_values()?;
    let mut product = 1usize;
    for len in [
        ks.len(),
        xs.len(),
        ts.len(),
        chis.len(),
        zetas.len(),
        rhos.len(),
        rates.len(),
        neutrals.len(),
        max_weights.len(),
        observe_neutrals.len(),
        observe_max_weights.len(),
        outlier_refs.len(),
        chi_buffers.len(),
        es.len(),
    ] {
        product = product
            .checked_mul(len)
            .filter(|n| *n <= MAX_GRID)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "grid has more than {MAX_GRID} combinations; use --search random, tpe, or de"
                )
            })?;
    }

    let mut out = Vec::new();
    let mut skipped = 0usize;
    for &k in ks {
        for &x in xs {
            for &t in &ts {
                for &chi in &chis {
                    for &zeta in &zetas {
                        for &rho in &rhos {
                            for &target_sampling_rate in &rates {
                                for &neutral_ratio in &neutrals {
                                    for &max_weight in &max_weights {
                                        for &observe_neutral_ratio in &observe_neutrals {
                                            for &observe_max_weight in &observe_max_weights {
                                                for &outlier_ref_ratio in &outlier_refs {
                                                    for &chi_buffer in &chi_buffers {
                                                        for &e in es {
                                                            let hp = HParams {
                                                                k,
                                                                x,
                                                                t,
                                                                chi,
                                                                zeta,
                                                                rho,
                                                                target_sampling_rate,
                                                                neutral_ratio,
                                                                max_weight,
                                                                observe_neutral_ratio,
                                                                observe_max_weight,
                                                                outlier_ref_ratio,
                                                                chi_buffer,
                                                                e,
                                                            }
                                                            .quantize_for_search();
                                                            if hp.is_valid() {
                                                                out.push(hp);
                                                            } else {
                                                                skipped += 1;
                                                                eprintln!(
                                                                    "skip invalid combo ({:?}): {}",
                                                                    hp.reject_reason()
                                                                        .unwrap_or("invalid"),
                                                                    hp
                                                                );
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if out.is_empty() {
        bail!("grid produced no valid hyperparameter combinations (skipped {skipped})");
    }
    Ok(out)
}

pub fn sample_random(
    space: &SearchSpace,
    n_trials: usize,
    rng: &mut ChaCha8Rng,
) -> Result<Vec<HParams>> {
    if n_trials == 0 {
        bail!("--n-trials must be > 0");
    }
    let mut out = Vec::with_capacity(n_trials);
    for i in 0..n_trials {
        match sample_one_valid(space, rng) {
            Some(hp) => out.push(hp),
            None => eprintln!(
                "skip trial {}: no valid sample after {MAX_RESAMPLE} draws",
                i + 1
            ),
        }
    }
    if out.is_empty() {
        bail!("random search produced no valid hyperparameter combinations");
    }
    Ok(out)
}

fn sample_one_valid(space: &SearchSpace, rng: &mut ChaCha8Rng) -> Option<HParams> {
    for _ in 0..MAX_RESAMPLE {
        let hp = HParams {
            k: space.k.sample(rng),
            x: space.x.sample(rng),
            t: space.t.sample(rng),
            chi: space.chi.sample(rng),
            zeta: space.zeta.sample(rng),
            rho: space.rho.sample(rng),
            target_sampling_rate: space.target_sampling_rate.sample(rng),
            neutral_ratio: space.neutral_ratio.sample(rng),
            max_weight: space.max_weight.sample(rng),
            observe_neutral_ratio: space.observe_neutral_ratio.sample(rng),
            observe_max_weight: space.observe_max_weight.sample(rng),
            outlier_ref_ratio: space.outlier_ref_ratio.sample(rng),
            chi_buffer: space.chi_buffer.sample(rng),
            e: space.e.sample(rng),
        }
        .quantize_for_search();
        if hp.is_valid() {
            return Some(hp);
        }
    }
    None
}

pub fn mean_std(xs: &[f64]) -> (f64, f64) {
    let finite: Vec<f64> = xs.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() {
        return (f64::NAN, f64::NAN);
    }
    let n = finite.len() as f64;
    let mean = finite.iter().sum::<f64>() / n;
    if finite.len() == 1 {
        return (mean, 0.0);
    }
    let var = finite.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0);
    (mean, var.sqrt())
}

/// Median, minimum, and maximum. Non-finite values are dropped.
/// An even count uses the mean of the two central values.
pub fn median_min_max(xs: &[f64]) -> (f64, f64, f64) {
    let mut finite: Vec<f64> = xs.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() {
        return (f64::NAN, f64::NAN, f64::NAN);
    }
    finite.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = finite.len();
    let min = finite[0];
    let max = finite[n - 1];
    let median = if n % 2 == 1 {
        finite[n / 2]
    } else {
        (finite[n / 2 - 1] + finite[n / 2]) / 2.0
    };
    (median, min, max)
}

/// How repeated seeds collapse into one trial KPI. Higher scores are better.
/// `PenalizedMedian` at `λ = 0` is the median. `MeanStd` at `λ = 0` and
/// `LowerBound` at `t = 0` are the mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatAgg {
    PenalizedMedian,
    MeanStd,
    Cvar,
    LowerBound,
}

impl RepeatAgg {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PenalizedMedian => "penalized-median",
            Self::MeanStd => "mean-std",
            Self::Cvar => "cvar",
            Self::LowerBound => "lower-bound",
        }
    }

    /// Used when the matching CLI parameter is omitted.
    pub fn default_param(self) -> f64 {
        match self {
            Self::PenalizedMedian => 0.0,
            Self::MeanStd => 0.5,
            Self::Cvar => 0.25,
            Self::LowerBound => 1.0,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "penalized-median" => Some(Self::PenalizedMedian),
            "mean-std" => Some(Self::MeanStd),
            "cvar" => Some(Self::Cvar),
            "lower-bound" => Some(Self::LowerBound),
            _ => None,
        }
    }
}

/// Collapse finite seed scores. One value is returned unchanged. Empty input is NaN.
/// `Cvar` averages the lowest `ceil(param * n)` scores (at least one).
pub fn repeat_reduce(xs: &[f64], agg: RepeatAgg, param: f64) -> f64 {
    let mut finite: Vec<f64> = xs.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() {
        return f64::NAN;
    }
    if finite.len() == 1 {
        return finite[0];
    }
    match agg {
        RepeatAgg::PenalizedMedian => {
            let (median, min, _) = median_min_max(&finite);
            median - param * (median - min)
        }
        RepeatAgg::MeanStd => {
            let (mean, std) = mean_std(&finite);
            mean - param * std
        }
        RepeatAgg::Cvar => {
            finite.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let n = finite.len();
            let k = ((param * n as f64).ceil() as usize).clamp(1, n);
            finite[..k].iter().sum::<f64>() / k as f64
        }
        RepeatAgg::LowerBound => {
            let (mean, std) = mean_std(&finite);
            mean - param * std / (finite.len() as f64).sqrt()
        }
    }
}

/// Append `fill` until `xs` has `n` values. Existing values stay in front.
pub fn pad_repeats(xs: &[f64], n: usize, fill: f64) -> Vec<f64> {
    let mut out: Vec<f64> = xs.iter().copied().filter(|v| v.is_finite()).collect();
    while out.len() < n {
        out.push(fill);
    }
    out
}

/// Aggregator after filling missing repeats with `fill`.
pub fn repeat_reduce_padded(
    observed: &[f64],
    n: usize,
    fill: f64,
    agg: RepeatAgg,
    param: f64,
) -> f64 {
    repeat_reduce(&pad_repeats(observed, n, fill), agg, param)
}

/// Upper bound of the n-repeat KPI if every missing seed lands in `[floor, ceiling]`.
/// Always at least as large as any feasible completion.
pub fn repeat_optimistic_bound(
    observed: &[f64],
    n: usize,
    agg: RepeatAgg,
    param: f64,
    floor: f64,
    ceiling: f64,
) -> f64 {
    let finite: Vec<f64> = observed.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() {
        return f64::NAN;
    }
    if n == 0 {
        return f64::NAN;
    }
    if finite.len() >= n {
        return repeat_reduce(&finite, agg, param);
    }
    match agg {
        RepeatAgg::Cvar => repeat_reduce_padded(&finite, n, ceiling, agg, param),
        RepeatAgg::PenalizedMedian => {
            if param <= 1.0 {
                repeat_reduce_padded(&finite, n, ceiling, agg, param)
            } else {
                median_min_max(&pad_repeats(&finite, n, ceiling)).0
            }
        }
        RepeatAgg::MeanStd | RepeatAgg::LowerBound => {
            let max_mean = max_mean_fill(&finite, n, ceiling);
            let min_std = min_std_fill(&finite, n, floor, ceiling);
            if agg == RepeatAgg::MeanStd {
                max_mean - param * min_std
            } else {
                max_mean - param * min_std / (n as f64).sqrt()
            }
        }
    }
}

fn max_mean_fill(observed: &[f64], n: usize, ceiling: f64) -> f64 {
    let missing = n.saturating_sub(observed.len()) as f64;
    (observed.iter().sum::<f64>() + missing * ceiling) / n as f64
}

/// Smallest sample std after placing every missing value in `[floor, ceiling]`.
/// The minimum sits at one shared value: the observed mean, clipped to the range.
fn min_std_fill(observed: &[f64], n: usize, floor: f64, ceiling: f64) -> f64 {
    if n <= 1 {
        return 0.0;
    }
    let missing = n.saturating_sub(observed.len());
    if missing == 0 {
        return mean_std(observed).1;
    }
    let mean_obs = observed.iter().sum::<f64>() / observed.len() as f64;
    let centre = mean_obs.clamp(floor, ceiling);
    let mut filled = observed.to_vec();
    filled.extend(std::iter::repeat(centre).take(missing));
    mean_std(&filled).1
}

pub fn pick_metric(
    metric: RankMetric,
    ari: f64,
    nmi: f64,
    purity: f64,
    ts: f64,
    outlier_roc_auc: f64,
    outlier_ap: f64,
) -> f64 {
    match metric {
        RankMetric::Ari => ari,
        RankMetric::Nmi => nmi,
        RankMetric::Purity => purity,
        RankMetric::Ts => ts,
        RankMetric::OutlierRocAuc => outlier_roc_auc,
        RankMetric::OutlierAp => outlier_ap,
        _ => f64::NAN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    #[test]
    fn parse_list_and_range() {
        assert_eq!(UsizeSpec::from_str("100").unwrap(), UsizeSpec::Fixed(100));
        assert_eq!(
            UsizeSpec::from_str("50,100").unwrap(),
            UsizeSpec::List(vec![50, 100])
        );
        assert_eq!(
            UsizeSpec::from_str("50:200").unwrap(),
            UsizeSpec::Range {
                lo: 50,
                hi: 200,
                log: false,
            }
        );
        assert!(UsizeSpec::from_str("50:200,300").is_err());
        assert_eq!(
            FloatSpec::from_str("0.1:0.9").unwrap(),
            FloatSpec::Range {
                lo: 0.1,
                hi: 0.9,
                log: false
            }
        );
    }

    #[test]
    fn search_mode_parses_tpe() {
        assert_eq!(SearchMode::from_str("tpe").unwrap(), SearchMode::Tpe);
        assert_eq!(SearchMode::Tpe.as_str(), "tpe");
        assert!(SearchMode::from_str("bayes").is_err());
    }

    #[test]
    fn grid_product_skips_x_gt_k() {
        let space = SearchSpace {
            k: UsizeSpec::List(vec![3, 10]),
            x: UsizeSpec::List(vec![5, 2]),
            t: FloatSpec::Fixed(10.0),
            chi: FloatSpec::Fixed(0.15),
            zeta: FloatSpec::Fixed(0.5),
            rho: FloatSpec::Fixed(0.1),
            target_sampling_rate: FloatSpec::Fixed(0.2),
            neutral_ratio: FloatSpec::Fixed(1.0),
            max_weight: FloatSpec::Fixed(2.0),
            observe_neutral_ratio: FloatSpec::Fixed(1.0),
            observe_max_weight: FloatSpec::Fixed(2.0),
            outlier_ref_ratio: FloatSpec::Fixed(5.0),
            chi_buffer: FloatSpec::Fixed(1.0),
            e: UsizeSpec::Fixed(3),
        };
        let trials = expand_grid(&space).unwrap();
        assert_eq!(trials.len(), 3);
        assert!(trials.iter().all(|h| h.x <= h.k));
    }

    #[test]
    fn range_rejected_in_grid() {
        let space = SearchSpace {
            k: UsizeSpec::Range {
                lo: 50,
                hi: 200,
                log: false,
            },
            x: UsizeSpec::Fixed(5),
            t: FloatSpec::Fixed(10.0),
            chi: FloatSpec::Fixed(0.15),
            zeta: FloatSpec::Fixed(0.5),
            rho: FloatSpec::Fixed(0.1),
            target_sampling_rate: FloatSpec::Fixed(0.2),
            neutral_ratio: FloatSpec::Fixed(1.0),
            max_weight: FloatSpec::Fixed(2.0),
            observe_neutral_ratio: FloatSpec::Fixed(1.0),
            observe_max_weight: FloatSpec::Fixed(2.0),
            outlier_ref_ratio: FloatSpec::Fixed(5.0),
            chi_buffer: FloatSpec::Fixed(1.0),
            e: UsizeSpec::Fixed(3),
        };
        assert!(expand_grid(&space).is_err());
    }

    #[test]
    fn grid_product_stops_above_cap() {
        let space = SearchSpace {
            k: UsizeSpec::List((1..=1001).collect()),
            x: UsizeSpec::List((1..=1001).collect()),
            t: FloatSpec::Fixed(10.0),
            chi: FloatSpec::Fixed(0.15),
            zeta: FloatSpec::Fixed(0.5),
            rho: FloatSpec::Fixed(0.1),
            target_sampling_rate: FloatSpec::Fixed(0.2),
            neutral_ratio: FloatSpec::Fixed(1.0),
            max_weight: FloatSpec::Fixed(2.0),
            observe_neutral_ratio: FloatSpec::Fixed(1.0),
            observe_max_weight: FloatSpec::Fixed(2.0),
            outlier_ref_ratio: FloatSpec::Fixed(5.0),
            chi_buffer: FloatSpec::Fixed(1.0),
            e: UsizeSpec::Fixed(3),
        };
        let err = expand_grid(&space).unwrap_err().to_string();
        assert!(err.contains("1000000"), "{err}");
    }

    #[test]
    fn chi_buffer_search_stays_fractional() {
        let mut space = SearchSpace {
            k: UsizeSpec::Fixed(100),
            x: UsizeSpec::Fixed(5),
            t: FloatSpec::Fixed(250.0),
            chi: FloatSpec::Fixed(0.15),
            zeta: FloatSpec::Fixed(0.5),
            rho: FloatSpec::Fixed(0.1),
            target_sampling_rate: FloatSpec::Fixed(0.2),
            neutral_ratio: FloatSpec::Fixed(1.0),
            max_weight: FloatSpec::Fixed(2.0),
            observe_neutral_ratio: FloatSpec::Fixed(1.0),
            observe_max_weight: FloatSpec::Fixed(2.0),
            outlier_ref_ratio: FloatSpec::Fixed(5.0),
            chi_buffer: FloatSpec::Fixed(1.0),
            e: UsizeSpec::Fixed(3),
        };
        assert!(space.ensure_relative_chi_buffer().is_ok());
        space.chi_buffer = FloatSpec::Range {
            lo: 0.1,
            hi: 0.8,
            log: false,
        };
        assert!(space.ensure_relative_chi_buffer().is_ok());
        space.chi_buffer = FloatSpec::Range {
            lo: 0.1,
            hi: 1.0,
            log: false,
        };
        assert!(space.ensure_relative_chi_buffer().is_err());
        let mut hp = HParams {
            k: 100,
            x: 5,
            t: 250.0,
            chi: 0.15,
            zeta: 0.5,
            rho: 0.1,
            target_sampling_rate: 0.2,
            neutral_ratio: 1.0,
            max_weight: 2.0,
            observe_neutral_ratio: 1.0,
            observe_max_weight: 2.0,
            outlier_ref_ratio: 1.0,
            chi_buffer: 1.0,
            e: 3,
        };
        hp.chi_buffer = 1.0;
        assert!(hp.is_valid());
        hp.chi_buffer = 1.5;
        assert!(!hp.is_valid());
    }

    #[test]
    fn chi_rejects_gap_between_one_and_three() {
        let mut hp = HParams {
            k: 100,
            x: 5,
            t: 250.0,
            chi: 2.0,
            zeta: 0.5,
            rho: 0.1,
            target_sampling_rate: 0.2,
            neutral_ratio: 1.0,
            max_weight: 2.0,
            observe_neutral_ratio: 1.0,
            observe_max_weight: 2.0,
            outlier_ref_ratio: 1.0,
            chi_buffer: 1.0,
            e: 3,
        };
        assert!(!hp.is_valid());
        hp.chi = 0.15;
        assert!(hp.is_valid());
        hp.chi = 15.0;
        assert!(hp.is_valid());
    }

    #[test]
    fn quantize_search_float_matches_viz_12g() {
        // Same truncations as scripts/viz_server.py parse_number `.12g`.
        assert_eq!(quantize_search_float(874.4180425662668), 874.418042566);
        assert_eq!(quantize_search_float(0.07267976208873148), 0.0726797620887);
        assert_eq!(quantize_search_float(0.15), 0.15);
        assert_eq!(quantize_search_float(15.0), 15.0);
        let again = quantize_search_float(quantize_search_float(390.9343456498468));
        assert_eq!(again, quantize_search_float(390.9343456498468));
        let hp = HParams {
            k: 100,
            x: 5,
            t: 874.4180425662668,
            chi: 0.07267976208873148,
            zeta: 0.24274006810081167,
            rho: 0.08457556083301168,
            target_sampling_rate: 0.4393240285947153,
            neutral_ratio: 1.0,
            max_weight: 2.0,
            observe_neutral_ratio: 1.0,
            observe_max_weight: 2.0,
            outlier_ref_ratio: 1.0,
            chi_buffer: 1.0,
            e: 3,
        }
        .quantize_for_search();
        assert_eq!(hp.t, 874.418042566);
        assert_eq!(hp, hp.quantize_for_search());
    }

    #[test]
    fn random_search_seed_reproducible() {
        let space = SearchSpace {
            k: UsizeSpec::Range {
                lo: 50,
                hi: 200,
                log: false,
            },
            x: UsizeSpec::Range {
                lo: 3,
                hi: 10,
                log: false,
            },
            t: FloatSpec::Range {
                lo: 50.0,
                hi: 500.0,
                log: false,
            },
            chi: FloatSpec::Range {
                lo: 0.05,
                hi: 0.3,
                log: false,
            },
            zeta: FloatSpec::Range {
                lo: 0.1,
                hi: 0.9,
                log: false,
            },
            rho: FloatSpec::Range {
                lo: 0.05,
                hi: 0.3,
                log: false,
            },
            target_sampling_rate: FloatSpec::Fixed(0.2),
            neutral_ratio: FloatSpec::Fixed(1.0),
            max_weight: FloatSpec::Fixed(2.0),
            observe_neutral_ratio: FloatSpec::Fixed(1.0),
            observe_max_weight: FloatSpec::Fixed(2.0),
            outlier_ref_ratio: FloatSpec::Fixed(5.0),
            chi_buffer: FloatSpec::Fixed(1.0),
            e: UsizeSpec::Fixed(3),
        };
        let mut a = ChaCha8Rng::seed_from_u64(1);
        let mut b = ChaCha8Rng::seed_from_u64(1);
        let first = sample_one_valid(&space, &mut a).unwrap();
        let second = sample_one_valid(&space, &mut b).unwrap();
        assert_eq!(first, second);
        let trials = sample_random(&space, 5, &mut ChaCha8Rng::seed_from_u64(7)).unwrap();
        assert_eq!(trials.len(), 5);
        assert!(trials.iter().all(HParams::is_valid));
    }

    #[test]
    fn log_range_median_near_geometric_mean() {
        let spec = FloatSpec::Range {
            lo: 0.01,
            hi: 100.0,
            log: true,
        };
        let mut rng = ChaCha8Rng::seed_from_u64(3);
        let mut xs = Vec::with_capacity(4000);
        for _ in 0..4000 {
            let v = spec.sample(&mut rng);
            assert!((0.01..=100.0).contains(&v), "{v}");
            xs.push(v);
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let median = xs[xs.len() / 2];
        let geometric = (0.01_f64 * 100.0).sqrt();
        let arithmetic = (0.01 + 100.0) / 2.0;
        assert!(
            (median - geometric).abs() < (median - arithmetic).abs(),
            "median={median} geometric={geometric} arithmetic={arithmetic}"
        );
    }

    #[test]
    fn median_min_max_odd_even_and_non_finite() {
        let (med, min, max) = median_min_max(&[1.0]);
        assert_eq!((med, min, max), (1.0, 1.0, 1.0));
        let (med, min, max) = median_min_max(&[3.0, 1.0, 2.0]);
        assert_eq!((med, min, max), (2.0, 1.0, 3.0));
        let (med, min, max) = median_min_max(&[4.0, 1.0, 3.0, 2.0]);
        assert_eq!((med, min, max), (2.5, 1.0, 4.0));
        let (med, min, max) = median_min_max(&[f64::NAN, 5.0, f64::INFINITY]);
        assert_eq!((med, min, max), (5.0, 5.0, 5.0));
        let (med, min, max) = median_min_max(&[f64::NAN]);
        assert!(med.is_nan() && min.is_nan() && max.is_nan());
    }

    #[test]
    fn repeat_reduce_matches_the_named_operators() {
        let xs = [0.2, 0.4, 0.6, 0.8, 1.0];
        assert_eq!(repeat_reduce(&xs, RepeatAgg::PenalizedMedian, 0.0), 0.6);
        assert!((repeat_reduce(&xs, RepeatAgg::PenalizedMedian, 0.25) - 0.5).abs() < 1e-12);
        let (mean, std) = mean_std(&xs);
        assert!((repeat_reduce(&xs, RepeatAgg::MeanStd, 0.0) - mean).abs() < 1e-12);
        assert!((repeat_reduce(&xs, RepeatAgg::MeanStd, 0.5) - (mean - 0.5 * std)).abs() < 1e-12);
        assert!((repeat_reduce(&xs, RepeatAgg::Cvar, 0.25) - 0.3).abs() < 1e-12);
        assert!((repeat_reduce(&xs, RepeatAgg::LowerBound, 0.0) - mean).abs() < 1e-12);
        let bound = mean - std / (5.0_f64).sqrt();
        assert!((repeat_reduce(&xs, RepeatAgg::LowerBound, 1.0) - bound).abs() < 1e-12);
        assert_eq!(repeat_reduce(&[0.4], RepeatAgg::Cvar, 0.25), 0.4);
        assert!(repeat_reduce(&[f64::NAN], RepeatAgg::MeanStd, 0.5).is_nan());
    }

    #[test]
    fn ranking_metric_floors_match_the_signed_scores() {
        assert_eq!(RankMetric::Ari.floor(), -1.0);
        assert_eq!(RankMetric::HAmi.floor(), -1.0);
        assert_eq!(RankMetric::Ts.floor(), -1.0);
        assert_eq!(RankMetric::Nmi.floor(), 0.0);
        assert_eq!(RankMetric::Cmm.floor(), 0.0);
        assert_eq!(RankMetric::OutlierRocAuc.floor(), 0.0);
        assert_eq!(RankMetric::Ari.ceiling(), 1.0);
    }

    fn fill_missing(observed: &[f64], missing: &[f64]) -> Vec<f64> {
        let mut xs = observed.to_vec();
        xs.extend_from_slice(missing);
        xs
    }

    #[test]
    fn optimistic_bound_covers_every_feasible_completion() {
        let observed = [0.15, 0.22, 0.18];
        let n = 5;
        let floor = 0.0;
        let ceiling = 1.0;
        let cases = [
            (RepeatAgg::PenalizedMedian, 0.0),
            (RepeatAgg::PenalizedMedian, 0.4),
            (RepeatAgg::PenalizedMedian, 1.5),
            (RepeatAgg::MeanStd, 0.5),
            (RepeatAgg::MeanStd, 2.0),
            (RepeatAgg::Cvar, 0.25),
            (RepeatAgg::Cvar, 1.0),
            (RepeatAgg::LowerBound, 1.0),
        ];
        let grid = [0.0, 0.25, 0.5, 0.75, 1.0];
        for (agg, param) in cases {
            let bound = repeat_optimistic_bound(&observed, n, agg, param, floor, ceiling);
            let pess = repeat_reduce_padded(&observed, n, floor, agg, param);
            assert!(
                pess <= bound + 1e-12,
                "{agg:?} {param}: pessimistic {pess} > bound {bound}"
            );
            for &a in &grid {
                for &b in &grid {
                    let kpi = repeat_reduce(&fill_missing(&observed, &[a, b]), agg, param);
                    assert!(
                        kpi <= bound + 1e-12,
                        "{agg:?} {param}: completion {kpi} > bound {bound} ({a}, {b})"
                    );
                }
            }
        }
    }

    #[test]
    fn mean_std_ceiling_fill_is_not_always_the_maximum() {
        let observed = [0.0, 0.0];
        let n = 3;
        let ceiling_fill = repeat_reduce_padded(&observed, n, 1.0, RepeatAgg::MeanStd, 2.0);
        let bound = repeat_optimistic_bound(&observed, n, RepeatAgg::MeanStd, 2.0, 0.0, 1.0);
        let equal = repeat_reduce(&[0.0, 0.0, 0.0], RepeatAgg::MeanStd, 2.0);
        assert!(equal > ceiling_fill);
        assert!(bound + 1e-12 >= equal);
    }

    #[test]
    fn prune_only_when_even_the_ceiling_cannot_beat_the_best() {
        let observed = [0.10, 0.12];
        let n = 5;
        let best = 0.80;
        let bound = repeat_optimistic_bound(
            &observed,
            n,
            RepeatAgg::Cvar,
            1.0,
            0.0,
            1.0,
        );
        assert!(bound <= best, "bound {bound} should miss best {best}");
        let hopeful = [0.90, 0.91];
        let high = repeat_optimistic_bound(&hopeful, n, RepeatAgg::Cvar, 1.0, 0.0, 1.0);
        assert!(high > best, "bound {high} can still beat {best}");
    }

    #[test]
    fn log_scale_rejects_fixed_and_non_positive() {
        let mut fixed = FloatSpec::Fixed(1.0);
        assert!(fixed.apply_log_scale("t").is_err());
        let mut non_positive = FloatSpec::Range {
            lo: 0.0,
            hi: 2.0,
            log: false,
        };
        assert!(non_positive.apply_log_scale("t").is_err());
    }

    #[test]
    fn integer_log_scale_marks_k() {
        let mut space = SearchSpace {
            k: UsizeSpec::Range {
                lo: 50,
                hi: 200,
                log: false,
            },
            x: UsizeSpec::Fixed(5),
            t: FloatSpec::Fixed(10.0),
            chi: FloatSpec::Fixed(0.15),
            zeta: FloatSpec::Fixed(0.5),
            rho: FloatSpec::Fixed(0.1),
            target_sampling_rate: FloatSpec::Fixed(0.2),
            neutral_ratio: FloatSpec::Fixed(1.0),
            max_weight: FloatSpec::Fixed(2.0),
            observe_neutral_ratio: FloatSpec::Fixed(1.0),
            observe_max_weight: FloatSpec::Fixed(2.0),
            outlier_ref_ratio: FloatSpec::Fixed(5.0),
            chi_buffer: FloatSpec::Fixed(1.0),
            e: UsizeSpec::Fixed(3),
        };
        space.apply_log_scale(&["k".into()]).unwrap();
        assert!(space.k.is_log_range());
        assert_eq!(space.log_scale_names(), vec!["k"]);
        let mut rng = ChaCha8Rng::seed_from_u64(3);
        for _ in 0..40 {
            let k = space.k.sample(&mut rng);
            assert!((50..=200).contains(&k), "{k}");
        }
    }
}
