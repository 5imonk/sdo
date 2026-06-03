use sdo::SdoConfig;

use crate::error::{Result, SdoStreamError};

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
    /// Feature dimension; `0` until inferred from the first data point.
    pub n_features: usize,
    pub batch_mode: StreamBatchMode,
}

impl SdoStreamConfig {
    pub fn new(k: usize, x: usize, rho: f64, seed: u64, t: f64) -> Self {
        Self {
            base: SdoConfig { k, x, rho, seed },
            t,
            n_features: 0,
            batch_mode: StreamBatchMode::Incremental,
        }
    }

    pub fn with_batch_mode(mut self, mode: StreamBatchMode) -> Self {
        self.batch_mode = mode;
        self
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

    pub fn validate(&self) -> Result<()> {
        self.base.validate_core().map_err(SdoStreamError::from)?;
        if self.t <= 0.0 || !self.t.is_finite() {
            return Err(SdoStreamError::InvalidT { t: self.t });
        }
        if let StreamBatchMode::Parallel { chunk_size } = self.batch_mode {
            if chunk_size == 0 {
                return Err(SdoStreamError::InvalidChunkSize);
            }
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

    /// `k² / x / T` — dSalmon `sampling_prefactor`.
    pub fn sampling_prefactor(&self) -> f64 {
        (self.base.k * self.base.k) as f64 / self.base.x as f64 / self.t
    }
}
