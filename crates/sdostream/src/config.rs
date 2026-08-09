use sdo::{SdoConfig, ActiveTreeStrategy};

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
}

impl SdoStreamConfig {
    pub fn new(k: usize, x: usize, rho: f64, seed: u64, t: f64, n_features: usize) -> Self {
        Self {
            base: SdoConfig::new(k, x, rho, n_features, seed),
            t,
            batch_mode: StreamBatchMode::Incremental,
            initial: InitialModelSpec::default(),
            target_sampling_rate: 2.0,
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

    pub fn with_maintain_active_tree(mut self, maintain: bool) -> Self {
        self.base = self.base.with_maintain_active_tree(maintain);
        self
    }

    pub fn with_tree_kind(mut self, kind: ActiveTreeStrategy) -> Self {
        self.base.tree_kind = kind;
        self
    }

    pub fn maintain_active_tree(&self) -> bool {
        self.base.maintain_active_tree()
    }

    pub fn tree_kind(&self) -> ActiveTreeStrategy {
        self.base.tree_kind()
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
