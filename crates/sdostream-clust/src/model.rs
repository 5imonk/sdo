use rand_chacha::ChaCha8Rng;
use sdostream::{ObserverIndex, SdoStreamModel};

use crate::config::SdoStreamClustConfig;
use crate::cutoff::CutoffCache;
use crate::error::Result;

/// Clustering stream model: [`SdoStreamModel`] plus lazy distance cutoffs.
pub struct SdoStreamClustModel {
    pub(crate) stream: SdoStreamModel,
    cutoffs: CutoffCache,
    chi: usize,
    zeta: f64,
}

impl SdoStreamClustModel {
    pub fn from_initial(config: &SdoStreamClustConfig, rng: &mut ChaCha8Rng) -> Result<Self> {
        config.validate()?;
        let stream = SdoStreamModel::from_initial(&config.stream, rng)?;
        Ok(Self {
            stream,
            cutoffs: CutoffCache::new(),
            chi: config.chi,
            zeta: config.zeta,
        })
    }

    pub fn stream(&self) -> &SdoStreamModel {
        &self.stream
    }

    pub fn stream_mut(&mut self) -> &mut SdoStreamModel {
        &mut self.stream
    }

    pub fn chi(&self) -> usize {
        self.chi
    }

    pub fn zeta(&self) -> f64 {
        self.zeta
    }

    pub fn fit(&mut self, last_batch_end_time: f64) {
        self.stream.fit(last_batch_end_time);
    }

    /// Local cutoff for an active observer (`None` if idle / missing).
    pub fn local_cutoff(&mut self, obs: ObserverIndex, now: f64) -> Option<f64> {
        self.cutoffs
            .local_cutoff(&mut self.stream, obs, self.chi, now)
    }

    /// Global cutoff: median of local cutoffs of all active observers.
    pub fn global_cutoff(&mut self, now: f64) -> f64 {
        self.cutoffs.global_cutoff(&mut self.stream, self.chi, now)
    }

    /// Weighted cutoff: `ζ · local + (1 − ζ) · global`.
    pub fn final_cutoff(&mut self, obs: ObserverIndex, now: f64) -> Option<f64> {
        self.cutoffs
            .final_cutoff(&mut self.stream, obs, self.chi, self.zeta, now)
    }
}
