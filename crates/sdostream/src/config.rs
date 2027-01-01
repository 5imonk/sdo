// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use sdo::SdoConfig;

use crate::complementarity::{ComplementarityParams, ComplementarityRatioAgg};

/// Shared defaults when neither IPW curve is set explicitly.
pub const DEFAULT_NEUTRAL_RATIO: f64 = 1.0;
/// Shared defaults when neither IPW curve is set explicitly.
pub const DEFAULT_MAX_WEIGHT: f64 = 2.0;

/// Optional complementarity curve (`neutral_ratio`, `max_weight`, ratio aggregation).
///
/// `None` means that field was not set. A curve is explicit once any field is `Some`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ComplementarityCurve {
    pub neutral_ratio: Option<f64>,
    pub max_weight: Option<f64>,
    pub ratio_agg: Option<ComplementarityRatioAgg>,
}

impl ComplementarityCurve {
    /// At least one of the three fields was set.
    pub fn is_explicit(self) -> bool {
        self.neutral_ratio.is_some() || self.max_weight.is_some() || self.ratio_agg.is_some()
    }

    fn filled(self) -> (f64, f64, ComplementarityRatioAgg) {
        (
            self.neutral_ratio.unwrap_or(DEFAULT_NEUTRAL_RATIO),
            self.max_weight.unwrap_or(DEFAULT_MAX_WEIGHT),
            self.ratio_agg
                .unwrap_or(ComplementarityRatioAgg::GeometricMean),
        )
    }
}

/// Which outlier scores [`crate::search::score`] writes into the outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutlierScoreMode {
    /// Absolute distance aggregate and relative complementarity-style score.
    #[default]
    Both,
    /// Only the absolute distance aggregate.
    Absolute,
    /// Only the relative score.
    Relative,
}
use crate::cutoff::CutoffConfig;
use crate::error::{Result, SdoStreamError};
use crate::init::InitialModelSpec;

/// How batch [`crate::stream::SdoStream::learn`] processes rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamBatchMode {
    /// Point-by-point: exact semantics (default).
    Incremental,
    /// Chunked batching: query / re-query / predict use Rayon when `chunk_size > 1`;
    /// phase-1 query uses the model snapshot at chunk start. Prefer `chunk_size` in
    /// roughly `128..=512` on desktop; `1` behaves like Incremental but still shares
    /// the chunked pipeline (and skips Rayon for single-row chunks).
    Parallel { chunk_size: usize },
}

impl Default for StreamBatchMode {
    fn default() -> Self {
        StreamBatchMode::Incremental
    }
}

/// How mid-batch sampling repairs complementarity weights `w(p)` after a replace.
///
/// Observe neighbor lists stay correct in every mode. [`SampleRepair::Full`] patches them
/// eagerly inside `sample`. [`SampleRepair::Candidate`] and [`SampleRepair::Frozen`] leave
/// that to one post-sample `requery`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SampleRepair {
    /// After every replace: patch every row's `nearest`, lazily refresh dirty `w(p)`
    /// (neighbor-list change or density-affected neighbor), redraw budget `l`.
    #[default]
    Full,
    /// Refresh `w` only for the current winner, and only when an observer inserted earlier
    /// in this chunk would enter that row's **start** nearest. No budget redraw.
    Candidate,
    /// Keep the initial `w` and `l` for the whole chunk.
    Frozen,
}

/// Streaming SDO hyperparameters: shared [`SdoConfig`] plus memory length `T`.
#[derive(Debug, Clone)]
pub struct SdoStreamConfig {
    pub base: SdoConfig,
    /// Memory length `T`; fading factor `f = exp(-1/T)`.
    pub t: f64,
    pub batch_mode: StreamBatchMode,
    /// Initial full model: k observers at construction time.
    pub initial: InitialModelSpec,
    /// Target sampling rate (samples per time unit).
    /// Expected samples per batch ≈ `rate * (t_batch_end − t_prev_batch_end)`.
    pub target_sampling_rate: f64,
    /// Complementarity-weighted sampling (`w(p)`): rank keys `s_i / w_i` in the sequential sample loop.
    /// Applies to both `fit` and `fit_predict` when enabled.
    pub importance_weighted_sampling: bool,
    /// Mid-batch repair of `w(p)` when sampling IPW is on. Ignored when IPW is off
    /// except that [`SampleRepair::Full`] still maintains live `nearest` inside `sample`.
    pub sample_repair: SampleRepair,
    /// Complementarity-weighted observe hits (`w(o)`). Off → `+1`.
    pub importance_weighted_observe: bool,
    /// Sampling curve `w(p)`. Unset fields use the shared default, or the whole
    /// observe curve when none of these three fields is set.
    pub sample_curve: ComplementarityCurve,
    /// Observe curve `w(o)`. Unset fields use the shared default, or the whole
    /// sampling curve when none of these three fields is set.
    pub observe_curve: ComplementarityCurve,
    /// Which scores are returned. Both are computed when the mode asks for them.
    pub outlier_score_mode: OutlierScoreMode,
    /// Aggregator for the absolute outlier score (default: median = `m`-th distance).
    pub absolute_outlier_agg: ComplementarityRatioAgg,
    /// Aggregator for relative-score ratios `d / cutoff` (default: geometric mean).
    pub relative_outlier_agg: ComplementarityRatioAgg,
    /// Relative score at `r = outlier_ref_ratio` (default `0.5`).
    ///
    /// Coupled with [`Self::outlier_ref_ratio`]: both set the single scale
    /// `γ = artanh(outlier_ref_prob) / outlier_ref_ratio`. Fix this and tune the ratio.
    pub outlier_ref_prob: f64,
    /// Multiple of the active-`x` cutoff at which the relative score equals
    /// [`Self::outlier_ref_prob`] (default `5.0`). Must be finite and `> 0`.
    pub outlier_ref_ratio: f64,
}

impl SdoStreamConfig {
    pub fn new(k: usize, x: usize, rho: f64, seed: u64, t: f64, n_features: usize) -> Self {
        Self {
            base: SdoConfig::new(k, x, rho, n_features, seed),
            t,
            batch_mode: StreamBatchMode::Incremental,
            initial: InitialModelSpec::default(),
            target_sampling_rate: 2.0,
            importance_weighted_sampling: true,
            sample_repair: SampleRepair::Full,
            importance_weighted_observe: false,
            sample_curve: ComplementarityCurve::default(),
            observe_curve: ComplementarityCurve::default(),
            outlier_score_mode: OutlierScoreMode::Both,
            absolute_outlier_agg: ComplementarityRatioAgg::Median,
            relative_outlier_agg: ComplementarityRatioAgg::GeometricMean,
            outlier_ref_prob: 0.5,
            outlier_ref_ratio: 5.0,
        }
    }

    /// Relative score is part of the configured output.
    pub fn uses_relative_outlier(&self) -> bool {
        self.outlier_score_mode != OutlierScoreMode::Absolute
    }

    /// Active neighbors required to score one point.
    ///
    /// Median of sorted distances is the `m`-th neighbor (`m = ceil(x/2)`).
    /// Every other absolute aggregator, and any relative score, needs all `x`.
    pub fn outlier_neighbor_need(&self) -> usize {
        let x = self.x();
        if self.uses_relative_outlier()
            || self.absolute_outlier_agg != ComplementarityRatioAgg::Median
        {
            x
        } else {
            sdo::search::median_active_count(x)
        }
    }

    /// Cutoff config for pure stream: live density rank `x`, optional active-x rank.
    pub fn density_cutoff_config(&self) -> CutoffConfig {
        CutoffConfig {
            x: self.x(),
            chi: None,
            reach: None,
            active_x: self.uses_relative_outlier().then(|| self.x()),
        }
    }

    pub fn with_target_sampling_rate(mut self, rate: f64) -> Self {
        self.target_sampling_rate = rate;
        self
    }

    pub fn with_batch_mode(mut self, mode: StreamBatchMode) -> Self {
        self.batch_mode = mode;
        self
    }

    pub fn with_initial(mut self, initial: InitialModelSpec) -> Self {
        self.initial = initial;
        self
    }

    pub fn with_importance_weighted(mut self, enabled: bool) -> Self {
        self.importance_weighted_sampling = enabled;
        self.importance_weighted_observe = enabled;
        self
    }

    pub fn with_importance_weighted_sampling(mut self, enabled: bool) -> Self {
        self.importance_weighted_sampling = enabled;
        self
    }

    pub fn with_sample_repair(mut self, repair: SampleRepair) -> Self {
        self.sample_repair = repair;
        self
    }

    pub fn with_importance_weighted_observe(mut self, enabled: bool) -> Self {
        self.importance_weighted_observe = enabled;
        self
    }

    /// Set `neutral_ratio` on both the sampling and the observe curve.
    pub fn with_neutral_ratio(mut self, neutral_ratio: f64) -> Self {
        self.sample_curve.neutral_ratio = Some(neutral_ratio);
        self.observe_curve.neutral_ratio = Some(neutral_ratio);
        self
    }

    /// Set `max_weight` on both the sampling and the observe curve.
    pub fn with_max_weight(mut self, max_weight: f64) -> Self {
        self.sample_curve.max_weight = Some(max_weight);
        self.observe_curve.max_weight = Some(max_weight);
        self
    }

    /// Set ratio aggregation on both the sampling and the observe curve.
    pub fn with_complementarity_ratio_agg(mut self, agg: ComplementarityRatioAgg) -> Self {
        self.sample_curve.ratio_agg = Some(agg);
        self.observe_curve.ratio_agg = Some(agg);
        self
    }

    pub fn with_sample_neutral_ratio(mut self, neutral_ratio: f64) -> Self {
        self.sample_curve.neutral_ratio = Some(neutral_ratio);
        self
    }

    pub fn with_sample_max_weight(mut self, max_weight: f64) -> Self {
        self.sample_curve.max_weight = Some(max_weight);
        self
    }

    pub fn with_sample_ratio_agg(mut self, agg: ComplementarityRatioAgg) -> Self {
        self.sample_curve.ratio_agg = Some(agg);
        self
    }

    pub fn with_observe_neutral_ratio(mut self, neutral_ratio: f64) -> Self {
        self.observe_curve.neutral_ratio = Some(neutral_ratio);
        self
    }

    pub fn with_observe_max_weight(mut self, max_weight: f64) -> Self {
        self.observe_curve.max_weight = Some(max_weight);
        self
    }

    pub fn with_observe_ratio_agg(mut self, agg: ComplementarityRatioAgg) -> Self {
        self.observe_curve.ratio_agg = Some(agg);
        self
    }

    /// Resolved `(neutral_ratio, max_weight, agg)` for `w(p)`.
    pub fn resolved_sample_curve(&self) -> (f64, f64, ComplementarityRatioAgg) {
        self.resolved_curves().0
    }

    /// Resolved `(neutral_ratio, max_weight, agg)` for `w(o)`.
    pub fn resolved_observe_curve(&self) -> (f64, f64, ComplementarityRatioAgg) {
        self.resolved_curves().1
    }

    pub fn sample_complementarity_params(&self) -> ComplementarityParams {
        let (neutral_ratio, max_weight, agg) = self.resolved_sample_curve();
        ComplementarityParams::new(neutral_ratio, max_weight, agg)
    }

    pub fn observe_complementarity_params(&self) -> ComplementarityParams {
        let (neutral_ratio, max_weight, agg) = self.resolved_observe_curve();
        ComplementarityParams::new(neutral_ratio, max_weight, agg)
    }

    fn resolved_curves(
        &self,
    ) -> (
        (f64, f64, ComplementarityRatioAgg),
        (f64, f64, ComplementarityRatioAgg),
    ) {
        let sample_set = self.sample_curve.is_explicit();
        let observe_set = self.observe_curve.is_explicit();
        match (sample_set, observe_set) {
            (false, false) => {
                let defaults = ComplementarityCurve::default().filled();
                (defaults, defaults)
            }
            (true, false) => {
                let sample = self.sample_curve.filled();
                (sample, sample)
            }
            (false, true) => {
                let observe = self.observe_curve.filled();
                (observe, observe)
            }
            (true, true) => (self.sample_curve.filled(), self.observe_curve.filled()),
        }
    }

    pub fn with_outlier_score_mode(mut self, mode: OutlierScoreMode) -> Self {
        self.outlier_score_mode = mode;
        self
    }

    pub fn with_absolute_outlier_agg(mut self, agg: ComplementarityRatioAgg) -> Self {
        self.absolute_outlier_agg = agg;
        self
    }

    pub fn with_relative_outlier_agg(mut self, agg: ComplementarityRatioAgg) -> Self {
        self.relative_outlier_agg = agg;
        self
    }

    pub fn with_outlier_ref_prob(mut self, outlier_ref_prob: f64) -> Self {
        self.outlier_ref_prob = outlier_ref_prob;
        self
    }

    pub fn with_outlier_ref_ratio(mut self, outlier_ref_ratio: f64) -> Self {
        self.outlier_ref_ratio = outlier_ref_ratio;
        self
    }

    /// Density/`CutoffCache` and complementarity params are used when either IPW path is on.
    pub fn uses_complementarity(&self) -> bool {
        self.importance_weighted_sampling || self.importance_weighted_observe
    }

    pub fn k(&self) -> usize {
        self.base.k
    }

    pub fn x(&self) -> usize {
        self.base.x
    }

    pub fn rho(&self) -> f64 {
        self.base.rho
    }

    pub fn seed(&self) -> u64 {
        self.base.seed
    }

    pub fn n_features(&self) -> usize {
        self.base.n_features
    }

    pub fn validate(&self) -> Result<()> {
        self.base.validate_core().map_err(SdoStreamError::from)?;
        if self.t <= 0.0 || !self.t.is_finite() {
            return Err(SdoStreamError::InvalidT { t: self.t });
        }
        if self.n_features() == 0 {
            return Err(SdoStreamError::DimensionUnset);
        }
        if self.target_sampling_rate <= 0.0 || !self.target_sampling_rate.is_finite() {
            return Err(SdoStreamError::InvalidTargetSamplingRate {
                rate: self.target_sampling_rate,
            });
        }
        if let StreamBatchMode::Parallel { chunk_size } = self.batch_mode {
            if chunk_size == 0 {
                return Err(SdoStreamError::InvalidChunkSize);
            }
        }
        if self.importance_weighted_sampling {
            self.validate_curve(self.resolved_sample_curve())?;
        }
        if self.importance_weighted_observe {
            self.validate_curve(self.resolved_observe_curve())?;
        }
        if self.uses_relative_outlier() {
            self.validate_relative_scale()?;
        }
        if !self.importance_weighted_sampling && self.sample_repair != SampleRepair::Full {
            log::warn!(
                "sample_repair is {:?} but importance_weighted_sampling is off; only Full still updates nearest inside sample",
                self.sample_repair
            );
        }
        self.initial.validate(self.k(), self.n_features())?;
        Ok(())
    }

    /// `outlier_ref_prob` / `outlier_ref_ratio` must define a finite scale `γ`.
    ///
    /// Stream `validate` calls this when the output mode includes the relative score.
    /// Clustering calls it again when outlier labels need that score in `Absolute` mode.
    pub fn validate_relative_scale(&self) -> Result<()> {
        if !self.outlier_ref_prob.is_finite()
            || self.outlier_ref_prob <= 0.0
            || self.outlier_ref_prob >= 1.0
        {
            return Err(SdoStreamError::InvalidOutlierRefProb {
                prob: self.outlier_ref_prob,
            });
        }
        if !self.outlier_ref_ratio.is_finite() || self.outlier_ref_ratio <= 0.0 {
            return Err(SdoStreamError::InvalidOutlierRefRatio {
                ratio: self.outlier_ref_ratio,
            });
        }
        Ok(())
    }

    fn validate_curve(
        &self,
        (neutral_ratio, max_weight, _): (f64, f64, ComplementarityRatioAgg),
    ) -> Result<()> {
        if !neutral_ratio.is_finite() || neutral_ratio <= 0.0 {
            return Err(SdoStreamError::InvalidNeutralRatio { neutral_ratio });
        }
        if !max_weight.is_finite() || max_weight <= 1.0 {
            return Err(SdoStreamError::InvalidMaxWeight { max_weight });
        }
        Ok(())
    }

    /// `f = exp(-1/T)`.
    pub fn fading(&self) -> f64 {
        (-1.0 / self.t).exp()
    }

    /// Fraction of **active** observers (`1 - rho`).
    pub fn active_fraction(&self) -> f64 {
        1.0 - self.base.rho
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> SdoStreamConfig {
        SdoStreamConfig::new(4, 2, 0.5, 0, 100.0, 2)
    }

    #[test]
    fn unset_curves_share_defaults() {
        let c = cfg();
        let sample = c.resolved_sample_curve();
        let observe = c.resolved_observe_curve();
        assert_eq!(sample, observe);
        assert_eq!(sample.0, DEFAULT_NEUTRAL_RATIO);
        assert_eq!(sample.1, DEFAULT_MAX_WEIGHT);
        assert_eq!(sample.2, ComplementarityRatioAgg::GeometricMean);
    }

    #[test]
    fn unset_curve_inherits_the_other() {
        let sample_only = cfg()
            .with_sample_neutral_ratio(3.0)
            .with_sample_max_weight(4.0);
        assert_eq!(sample_only.resolved_sample_curve().0, 3.0);
        assert_eq!(
            sample_only.resolved_observe_curve(),
            sample_only.resolved_sample_curve()
        );

        let observe_only = cfg()
            .with_observe_ratio_agg(ComplementarityRatioAgg::Max)
            .with_observe_max_weight(8.0);
        assert_eq!(
            observe_only.resolved_sample_curve(),
            observe_only.resolved_observe_curve()
        );
        assert_eq!(observe_only.resolved_sample_curve().1, 8.0);
        assert_eq!(
            observe_only.resolved_sample_curve().2,
            ComplementarityRatioAgg::Max
        );
    }

    #[test]
    fn both_explicit_stay_independent() {
        let c = cfg()
            .with_sample_neutral_ratio(2.0)
            .with_observe_max_weight(5.0);
        let (sn, sm, sa) = c.resolved_sample_curve();
        let (on, om, oa) = c.resolved_observe_curve();
        assert_eq!(sn, 2.0);
        assert_eq!(sm, DEFAULT_MAX_WEIGHT);
        assert_eq!(sa, ComplementarityRatioAgg::GeometricMean);
        assert_eq!(on, DEFAULT_NEUTRAL_RATIO);
        assert_eq!(om, 5.0);
        assert_eq!(oa, ComplementarityRatioAgg::GeometricMean);
    }

    #[test]
    fn shared_setters_mark_both() {
        let c = cfg().with_neutral_ratio(1.5).with_max_weight(3.0);
        assert_eq!(c.resolved_sample_curve(), c.resolved_observe_curve());
        assert_eq!(c.resolved_sample_curve().0, 1.5);
        assert_eq!(c.resolved_sample_curve().1, 3.0);
    }

    #[test]
    fn validate_only_enabled_curve() {
        let bad_observe = cfg()
            .with_importance_weighted_observe(false)
            .with_sample_neutral_ratio(1.0)
            .with_observe_max_weight(1.0);
        assert!(bad_observe.validate().is_ok());

        let bad_observe_on = bad_observe.with_importance_weighted_observe(true);
        assert!(bad_observe_on.validate().is_err());
    }
}
