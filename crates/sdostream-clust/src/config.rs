use sdostream::{CutoffConfig, SdoStreamConfig};

use crate::error::{Result, SdoStreamClustError};

/// Streaming SDOclust hyperparameters: stream config plus graph/DFS parameters.
///
/// Density cutoffs and complementarity IPW (`w(p)` / `w(o)`) live on [`SdoStreamConfig`].
#[derive(Debug, Clone)]
pub struct SdoStreamClustConfig {
    pub stream: SdoStreamConfig,
    /// Graph-cutoff χ input: either a proportion in `(0, 1]` or an absolute rank `≥ 3`.
    pub chi: f64,
    /// Mix weight in `[0, 1]`: `final = ζ · graph_cutoff + (1 − ζ) · global`.
    pub zeta: f64,
    /// Minimum DFS component size (`e ≥ 1`) for a component to count as a cluster.
    pub e: usize,
    /// Extra radius factor `ε ≥ 0` for the **graph** nearest lists.
    pub nearest_radius_safeguard: f64,
    /// Extra active neighbors kept beyond `χ` for the graph lists.
    pub nearest_chi_safeguard: usize,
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
        }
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

    pub fn with_e(mut self, e: usize) -> Self {
        self.e = e;
        self
    }

    pub fn with_nearest_safeguard(mut self, epsilon: f64, extra_chi: usize) -> Self {
        self.nearest_radius_safeguard = epsilon;
        self.nearest_chi_safeguard = extra_chi;
        self
    }

    /// Shared nearest-list config: density ranks from stream + graph `χ` / safeguards.
    pub fn cutoff_config(&self) -> CutoffConfig {
        CutoffConfig {
            x: self.stream.x(),
            x_safeguard: self.stream.density_rank_safeguard,
            chi: Some(self.effective_chi()),
            chi_safeguard: self.nearest_chi_safeguard,
            radius_safeguard: self.nearest_radius_safeguard,
        }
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

    pub fn with_neutral_ratio(mut self, neutral_ratio: f64) -> Self {
        self.stream = self.stream.with_neutral_ratio(neutral_ratio);
        self
    }

    pub fn with_max_weight(mut self, max_weight: f64) -> Self {
        self.stream = self.stream.with_max_weight(max_weight);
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
        if !self.nearest_radius_safeguard.is_finite() || self.nearest_radius_safeguard < 0.0 {
            return Err(SdoStreamClustError::InvalidNearestRadiusSafeguard {
                epsilon: self.nearest_radius_safeguard,
            });
        }
        Ok(())
    }
}
