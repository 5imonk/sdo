use sdostream::{ComplementarityRatioAgg, CutoffConfig, SdoStreamConfig};

use crate::error::{Result, SdoStreamClustError};

/// Streaming SDOclust hyperparameters: stream config plus graph/DFS parameters.
///
/// Density cutoffs and complementarity IPW (`w(p)` / `w(o)`) live on [`SdoStreamConfig`].
#[derive(Debug, Clone)]
pub struct SdoStreamClustConfig {
    pub stream: SdoStreamConfig,
    /// Graph-cutoff χ input: either a proportion in `(0, 1]` or an absolute rank `≥ 3`.
    pub chi: f64,
    /// Mix weight in `[0, 1]`: `final = ζ · graph_cutoff + (1 − ζ) · neighbor_median`.
    pub zeta: f64,
    /// Extra active-graph ranks past χ, used only as cluster-edge candidates.
    ///
    /// A value in `(0, 1)` is a fraction of the resolved χ (`ceil(p · χ)`, at least 1).
    /// A non-negative integer (`0`, `1`, `2`, …) is an absolute extra-neighbor count
    /// (`0` keeps the list at χ). At `ζ = 1` the effective buffer is `0`.
    pub chi_buffer: f64,
    /// Minimum DFS component size (`e ≥ 1`) for a component to count as a cluster.
    pub e: usize,
    /// Replace the cluster label with [`crate::OUTLIER_LABEL`] when the relative score exceeds 0.5.
    pub label_outliers: bool,
    /// Weight each observer's label mass by its relative-score fit.
    ///
    /// Ignored when [`SdoStreamConfig::outlier_score_mode`] is absolute.
    pub weight_labels_by_fit: bool,
}

impl SdoStreamClustConfig {
    pub fn new(
        k: usize,
        x: usize,
        rho: f64,
        seed: u64,
        t: f64,
        n_features: usize,
        chi: f64,
        zeta: f64,
    ) -> Self {
        Self {
            stream: SdoStreamConfig::new(k, x, rho, seed, t, n_features),
            chi,
            zeta,
            chi_buffer: 1.0,
            e: 3,
            label_outliers: true,
            weight_labels_by_fit: true,
        }
    }

    /// Relative score is computed (output mode and/or outlier labels).
    pub fn needs_relative_score(&self) -> bool {
        self.stream.uses_relative_outlier() || self.label_outliers
    }

    /// Fit weighting needs the relative score. `Absolute` leaves this off.
    pub fn fit_weighting_enabled(&self) -> bool {
        self.weight_labels_by_fit
            && self.stream.outlier_score_mode != sdostream::OutlierScoreMode::Absolute
    }

    pub fn effective_chi(&self) -> usize {
        let chi = self.chi;
        if !chi.is_finite() {
            return 0;
        }
        if chi > 0.0 && chi <= 1.0 {
            return ((chi * self.stream.k() as f64).floor() as usize).max(3);
        }
        if chi >= 3.0 && chi.fract() == 0.0 {
            return chi as usize;
        }
        0
    }

    pub fn with_chi(mut self, chi: f64) -> Self {
        self.chi = chi;
        self
    }

    pub fn with_zeta(mut self, zeta: f64) -> Self {
        self.zeta = zeta;
        self
    }

    pub fn with_chi_buffer(mut self, chi_buffer: f64) -> Self {
        self.chi_buffer = chi_buffer;
        self
    }

    /// Extra ranks beyond χ. `0` when `ζ = 1`.
    pub fn effective_buffer(&self) -> usize {
        if self.zeta == 1.0 {
            return 0;
        }
        let chi = self.effective_chi();
        let b = self.chi_buffer;
        if !b.is_finite() || b < 0.0 {
            return 0;
        }
        if b > 0.0 && b < 1.0 {
            (b * chi as f64).ceil() as usize
        } else if b.fract() == 0.0 {
            b as usize
        } else {
            0
        }
    }

    /// Active-graph candidate length `min(χ + buffer, n_active − 1)`.
    pub fn effective_reach(&self) -> usize {
        let chi = self.effective_chi();
        let k_idle = (self.stream.rho() * self.stream.k() as f64).floor() as usize;
        let n_active = self.stream.k().saturating_sub(k_idle);
        let cap = n_active.saturating_sub(1);
        chi.saturating_add(self.effective_buffer()).min(cap)
    }

    pub fn with_e(mut self, e: usize) -> Self {
        self.e = e;
        self
    }

    /// Shared cutoff config: density rank `x` from stream + graph `χ`.
    pub fn cutoff_config(&self) -> CutoffConfig {
        CutoffConfig {
            x: self.stream.x(),
            chi: Some(self.effective_chi()),
            reach: Some(self.effective_reach()),
            active_x: self.needs_relative_score().then(|| self.stream.x()),
        }
    }

    pub fn with_label_outliers(mut self, enabled: bool) -> Self {
        self.label_outliers = enabled;
        self
    }

    pub fn with_weight_labels_by_fit(mut self, enabled: bool) -> Self {
        self.weight_labels_by_fit = enabled;
        self
    }

    pub fn with_batch_mode(mut self, mode: sdostream::StreamBatchMode) -> Self {
        self.stream = self.stream.with_batch_mode(mode);
        self
    }

    pub fn with_initial(mut self, initial: sdostream::InitialModelSpec) -> Self {
        self.stream = self.stream.with_initial(initial);
        self
    }

    pub fn with_target_sampling_rate(mut self, rate: f64) -> Self {
        self.stream = self.stream.with_target_sampling_rate(rate);
        self
    }

    /// Forward to stream complementarity sampling + observe flags.
    pub fn with_importance_weighted(mut self, enabled: bool) -> Self {
        self.stream = self.stream.with_importance_weighted(enabled);
        self
    }

    pub fn with_importance_weighted_sampling(mut self, enabled: bool) -> Self {
        self.stream = self.stream.with_importance_weighted_sampling(enabled);
        self
    }

    pub fn with_importance_weighted_observe(mut self, enabled: bool) -> Self {
        self.stream = self.stream.with_importance_weighted_observe(enabled);
        self
    }

    pub fn with_sample_repair(mut self, repair: sdostream::SampleRepair) -> Self {
        self.stream = self.stream.with_sample_repair(repair);
        self
    }

    pub fn with_neutral_ratio(mut self, neutral_ratio: f64) -> Self {
        self.stream = self.stream.with_neutral_ratio(neutral_ratio);
        self
    }

    pub fn with_max_weight(mut self, max_weight: f64) -> Self {
        self.stream = self.stream.with_max_weight(max_weight);
        self
    }

    pub fn with_complementarity_ratio_agg(mut self, agg: ComplementarityRatioAgg) -> Self {
        self.stream = self.stream.with_complementarity_ratio_agg(agg);
        self
    }

    pub fn with_sample_neutral_ratio(mut self, neutral_ratio: f64) -> Self {
        self.stream = self.stream.with_sample_neutral_ratio(neutral_ratio);
        self
    }

    pub fn with_sample_max_weight(mut self, max_weight: f64) -> Self {
        self.stream = self.stream.with_sample_max_weight(max_weight);
        self
    }

    pub fn with_sample_ratio_agg(mut self, agg: ComplementarityRatioAgg) -> Self {
        self.stream = self.stream.with_sample_ratio_agg(agg);
        self
    }

    pub fn with_observe_neutral_ratio(mut self, neutral_ratio: f64) -> Self {
        self.stream = self.stream.with_observe_neutral_ratio(neutral_ratio);
        self
    }

    pub fn with_observe_max_weight(mut self, max_weight: f64) -> Self {
        self.stream = self.stream.with_observe_max_weight(max_weight);
        self
    }

    pub fn with_observe_ratio_agg(mut self, agg: ComplementarityRatioAgg) -> Self {
        self.stream = self.stream.with_observe_ratio_agg(agg);
        self
    }

    pub fn importance_weighted_sampling(&self) -> bool {
        self.stream.importance_weighted_sampling
    }

    pub fn importance_weighted_observe(&self) -> bool {
        self.stream.importance_weighted_observe
    }

    pub fn chi(&self) -> f64 {
        self.chi
    }

    pub fn zeta(&self) -> f64 {
        self.zeta
    }

    pub fn e(&self) -> usize {
        self.e
    }

    pub fn stream(&self) -> &SdoStreamConfig {
        &self.stream
    }

    pub fn validate(&self) -> Result<()> {
        self.stream.validate()?;
        let prop = self.chi > 0.0 && self.chi <= 1.0;
        let absolute = self.chi >= 3.0 && self.chi.fract() == 0.0;
        if !self.chi.is_finite() || !(prop || absolute) {
            return Err(SdoStreamClustError::InvalidChi { chi: self.chi });
        }
        if !(0.0..=1.0).contains(&self.zeta) || !self.zeta.is_finite() {
            return Err(SdoStreamClustError::InvalidZeta { zeta: self.zeta });
        }
        if self.e == 0 {
            return Err(SdoStreamClustError::InvalidE { e: self.e });
        }
        let b = self.chi_buffer;
        let fraction = b > 0.0 && b < 1.0;
        let count = b >= 0.0 && b.fract() == 0.0;
        if !b.is_finite() || !(fraction || count) {
            return Err(SdoStreamClustError::InvalidChiBuffer { buffer: b });
        }
        if self.weight_labels_by_fit
            && self.stream.outlier_score_mode == sdostream::OutlierScoreMode::Absolute
        {
            log::warn!(
                "weight_labels_by_fit is set but outlier_score_mode is Absolute; label weights are ignored"
            );
        }
        if self.needs_relative_score() && !self.stream.uses_relative_outlier() {
            self.stream.validate_relative_scale()?;
        }
        if self.zeta == 1.0 && self.chi_buffer != 0.0 {
            log::warn!(
                "chi_buffer is {} but zeta is 1, so cluster edges stay at chi",
                self.chi_buffer
            );
        }
        Ok(())
    }
}
