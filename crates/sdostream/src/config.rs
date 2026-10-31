use sdo::SdoConfig;

use crate::cutoff::CutoffConfig;
use crate::error::{Result, SdoStreamError};
use crate::init::InitialModelSpec;

/// How batch [`crate::stream::SdoStream::learn`] processes rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamBatchMode {
    /// Point-by-point: exact semantics (default).
    Incremental,
    /// Chunked: phase 1 and 3 use rayon; phase 1 uses model snapshot at chunk start.
    Parallel { chunk_size: usize },
}

impl Default for StreamBatchMode {
    fn default() -> Self {
        StreamBatchMode::Incremental
    }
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
    /// Density cutoff safeguards (`AllLive`, rank = `x`).
    pub density_rank_safeguard: usize,
    pub density_radius_safeguard: f64,
    /// Complementarity-weighted sampling (`w(p)`): iterative IPW with density refresh.
    pub importance_weighted_sampling: bool,
    /// Complementarity-weighted observe hits (`w(o)`). Off → `+1`.
    pub importance_weighted_observe: bool,
    /// Density ratio `r` at which complementarity weight is neutral (`w = 1`).
    pub neutral_ratio: f64,
    /// Asymptotic maximum complementarity weight.
    pub max_weight: f64,
}

impl SdoStreamConfig {
    pub fn new(k: usize, x: usize, rho: f64, seed: u64, t: f64, n_features: usize) -> Self {
        Self {
            base: SdoConfig::new(k, x, rho, n_features, seed),
            t,
            batch_mode: StreamBatchMode::Incremental,
            initial: InitialModelSpec::default(),
            target_sampling_rate: 2.0,
            density_rank_safeguard: 1,
            density_radius_safeguard: 0.2,
            importance_weighted_sampling: true,
            importance_weighted_observe: false,
            neutral_ratio: 1.0,
            max_weight: 2.0,
        }
    }

    /// Cutoff config for pure stream / density (no graph condition 1).
    pub fn density_cutoff_config(&self) -> CutoffConfig {
        CutoffConfig {
            x: self.x(),
            x_safeguard: self.density_rank_safeguard,
            chi: None,
            chi_safeguard: 0,
            radius_safeguard: self.density_radius_safeguard,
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

    pub fn with_density_safeguard(mut self, epsilon: f64, extra_rank: usize) -> Self {
        self.density_radius_safeguard = epsilon;
        self.density_rank_safeguard = extra_rank;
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
        let use_comp = self.uses_complementarity();
        if use_comp {
            if !self.density_radius_safeguard.is_finite() || self.density_radius_safeguard < 0.0 {
                return Err(SdoStreamError::InvalidDensityRadiusSafeguard {
                    epsilon: self.density_radius_safeguard,
                });
            }
            if !self.neutral_ratio.is_finite() || self.neutral_ratio <= 0.0 {
                return Err(SdoStreamError::InvalidNeutralRatio {
                    neutral_ratio: self.neutral_ratio,
                });
            }
            if !self.max_weight.is_finite() || self.max_weight <= 1.0 {
                return Err(SdoStreamError::InvalidMaxWeight {
                    max_weight: self.max_weight,
                });
            }
        }
        self.initial.validate(self.k(), self.n_features())?;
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
