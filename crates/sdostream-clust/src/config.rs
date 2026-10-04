use sdostream::SdoStreamConfig;

use crate::error::{Result, SdoStreamClustError};

/// Streaming SDOclust hyperparameters: stream config plus cutoff mix parameters.
#[derive(Debug, Clone)]
pub struct SdoStreamClustConfig {
    pub stream: SdoStreamConfig,
    /// Rank of the nearest active neighbor used for the graph cutoff (`χ ≥ 1`).
    pub chi: usize,
    /// Mix weight in `[0, 1]`: `final = ζ · graph_cutoff + (1 − ζ) · global`.
    pub zeta: f64,
    /// Extra radius factor `ε ≥ 0`: nearest lists cover `global · (1 + ε)`.
    pub nearest_radius_safeguard: f64,
    /// Extra active neighbors kept beyond `χ` (prefix length for local/DFS).
    pub nearest_chi_safeguard: usize,
    /// Complementarity-weighted sampling and observe. Off → unit weights.
    pub importance_weighted: bool,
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
        chi: usize,
        zeta: f64,
    ) -> Self {
        Self {
            stream: SdoStreamConfig::new(k, x, rho, seed, t, n_features),
            chi,
            zeta,
            nearest_radius_safeguard: 0.2,
            nearest_chi_safeguard: 0,
            importance_weighted: true,
            neutral_ratio: 1.0,
            max_weight: 2.0,
        }
    }

    pub fn with_chi(mut self, chi: usize) -> Self {
        self.chi = chi;
        self
    }

    pub fn with_zeta(mut self, zeta: f64) -> Self {
        self.zeta = zeta;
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

    pub fn with_importance_weighted(mut self, enabled: bool) -> Self {
        self.importance_weighted = enabled;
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

    pub fn chi(&self) -> usize {
        self.chi
    }

    pub fn zeta(&self) -> f64 {
        self.zeta
    }

    pub fn stream(&self) -> &SdoStreamConfig {
        &self.stream
    }

    pub fn validate(&self) -> Result<()> {
        self.stream.validate()?;
        if self.chi == 0 {
            return Err(SdoStreamClustError::InvalidChi { chi: self.chi });
        }
        if !(0.0..=1.0).contains(&self.zeta) || !self.zeta.is_finite() {
            return Err(SdoStreamClustError::InvalidZeta { zeta: self.zeta });
        }
        if !self.nearest_radius_safeguard.is_finite() || self.nearest_radius_safeguard < 0.0 {
            return Err(SdoStreamClustError::InvalidNearestRadiusSafeguard {
                epsilon: self.nearest_radius_safeguard,
            });
        }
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
        Ok(())
    }
}
