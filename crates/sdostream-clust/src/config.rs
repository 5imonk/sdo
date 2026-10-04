use sdostream::SdoStreamConfig;

use crate::error::{Result, SdoStreamClustError};

/// Streaming SDOclust hyperparameters: stream config plus cutoff mix parameters.
#[derive(Debug, Clone)]
pub struct SdoStreamClustConfig {
    pub stream: SdoStreamConfig,
    /// Graph-cutoff χ input: either a proportion in `(0, 1]` or an absolute rank `≥ 3`.
    ///
    /// Resolved via [`Self::effective_chi`]: proportion → `max(3, ⌊chi · k⌋)`,
    /// absolute integer → `chi as usize`.
    pub chi: f64,
    /// Mix weight in `[0, 1]`: `final = ζ · graph_cutoff + (1 − ζ) · global`.
    pub zeta: f64,
    /// Minimum DFS component size (`e ≥ 1`) for a component to count as a cluster.
    pub e: usize,
    /// Extra radius factor `ε ≥ 0`: nearest lists cover `global · (1 + ε)`.
    pub nearest_radius_safeguard: f64,
    /// Extra active neighbors kept beyond `χ` (prefix length for local/DFS).
    pub nearest_chi_safeguard: usize,
    /// Complementarity-weighted sampling (`w(p)` in IPW mask). Off → unit sample weights.
    pub importance_weighted_sampling: bool,
    /// Complementarity-weighted observe hits (`w(o)` on `obs_count`). Off → `+1`.
    pub importance_weighted_observe: bool,
    /// Density ratio `r` at which complementarity weight is neutral (`w = 1`).
    pub neutral_ratio: f64,
    /// Asymptotic maximum complementarity weight (`w → max_weight` for large `r`).
    pub max_weight: f64,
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
            e: 3,
            nearest_radius_safeguard: 0.2,
            nearest_chi_safeguard: 0,
            importance_weighted_sampling: true,
            importance_weighted_observe: false,
            neutral_ratio: 1.0,
            max_weight: 2.0,
        }
    }

    /// Resolve raw [`Self::chi`] to an integer neighbor rank.
    ///
    /// - `0 < chi ≤ 1` → `max(3, ⌊chi · k⌋)`
    /// - `chi ≥ 3` and integral → `chi as usize`
    ///
    /// Call [`Self::validate`] first; invalid inputs may yield `0`.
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

    pub fn with_e(mut self, e: usize) -> Self {
        self.e = e;
        self
    }

    pub fn with_nearest_safeguard(mut self, epsilon: f64, extra_chi: usize) -> Self {
        self.nearest_radius_safeguard = epsilon;
        self.nearest_chi_safeguard = extra_chi;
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

    /// Set both complementarity sampling and observe to `enabled`.
    pub fn with_importance_weighted(mut self, enabled: bool) -> Self {
        self.importance_weighted_sampling = enabled;
        self.importance_weighted_observe = enabled;
        self
    }

    pub fn with_importance_weighted_sampling(mut self, enabled: bool) -> Self {
        self.importance_weighted_sampling = enabled;
        self
    }

    pub fn with_importance_weighted_observe(mut self, enabled: bool) -> Self {
        self.importance_weighted_observe = enabled;
        self
    }

    pub fn with_neutral_ratio(mut self, neutral_ratio: f64) -> Self {
        self.neutral_ratio = neutral_ratio;
        self
    }

    pub fn with_max_weight(mut self, max_weight: f64) -> Self {
        self.max_weight = max_weight;
        self
    }

    /// Raw χ input (proportion or absolute).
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
        if !self.nearest_radius_safeguard.is_finite() || self.nearest_radius_safeguard < 0.0 {
            return Err(SdoStreamClustError::InvalidNearestRadiusSafeguard {
                epsilon: self.nearest_radius_safeguard,
            });
        }
        let use_complementarity =
            self.importance_weighted_sampling || self.importance_weighted_observe;
        if use_complementarity {
            if !self.neutral_ratio.is_finite() || self.neutral_ratio <= 0.0 {
                return Err(SdoStreamClustError::InvalidNeutralRatio {
                    neutral_ratio: self.neutral_ratio,
                });
            }
            if !self.max_weight.is_finite() || self.max_weight <= 1.0 {
                return Err(SdoStreamClustError::InvalidMaxWeight {
                    max_weight: self.max_weight,
                });
            }
        }
        Ok(())
    }
}
