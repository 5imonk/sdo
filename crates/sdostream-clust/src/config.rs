use sdostream::{ActiveTreeStrategy, SdoStreamConfig};

use crate::error::{Result, SdoStreamClustError};

/// Streaming SDOclust hyperparameters: stream config plus cutoff mix parameters.
#[derive(Debug, Clone)]
pub struct SdoStreamClustConfig {
    pub stream: SdoStreamConfig,
    /// Rank of the nearest active neighbor used for the local cutoff (`χ ≥ 1`).
    pub chi: usize,
    /// Mix weight in `[0, 1]`: `final = ζ · local + (1 − ζ) · global`.
    pub zeta: f64,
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

    pub fn with_tree_kind(mut self, kind: ActiveTreeStrategy) -> Self {
        self.stream = self.stream.with_tree_kind(kind);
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

    pub fn with_maintain_active_tree(mut self, maintain: bool) -> Self {
        self.stream = self.stream.with_maintain_active_tree(maintain);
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

    pub fn tree_kind(&self) -> ActiveTreeStrategy {
        self.stream.tree_kind()
    }

    pub fn validate(&self) -> Result<()> {
        self.stream.validate()?;
        if self.chi == 0 {
            return Err(SdoStreamClustError::InvalidChi { chi: self.chi });
        }
        if !(0.0..=1.0).contains(&self.zeta) || !self.zeta.is_finite() {
            return Err(SdoStreamClustError::InvalidZeta { zeta: self.zeta });
        }
        Ok(())
    }
}
