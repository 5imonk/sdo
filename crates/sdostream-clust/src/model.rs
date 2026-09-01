use std::collections::HashSet;

use rand_chacha::ChaCha8Rng;
use sdostream::{batch_age, ObserverIndex, SdoStreamModel};

use crate::config::SdoStreamClustConfig;
use crate::cutoff::CutoffCache;
use crate::error::Result;
use crate::label::ClusterLabelState;

/// Clustering stream model: [`SdoStreamModel`] plus cutoffs, DFS components, and labels.
pub struct SdoStreamClustModel {
    pub(crate) stream: SdoStreamModel,
    cutoffs: CutoffCache,
    labels: ClusterLabelState,
    chi: usize,
    zeta: f64,
    nearest_radius_safeguard: f64,
    nearest_chi_safeguard: usize,
}

impl SdoStreamClustModel {
    pub fn from_initial(config: &SdoStreamClustConfig, rng: &mut ChaCha8Rng) -> Result<Self> {
        config.validate()?;
        let stream = SdoStreamModel::from_initial(&config.stream, rng)?;
        Ok(Self {
            stream,
            cutoffs: CutoffCache::new(),
            labels: ClusterLabelState::new(),
            chi: config.chi,
            zeta: config.zeta,
            nearest_radius_safeguard: config.nearest_radius_safeguard,
            nearest_chi_safeguard: config.nearest_chi_safeguard,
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

    /// Warm active cutoff, DFS components, assign semantic labels, update L_ω with batch age.
    pub fn fit(&mut self, now: f64, timestamps: &[f64]) {
        self.stream.fit(now);
        self.cutoffs.refresh_clusters(
            &mut self.stream,
            self.chi,
            self.zeta,
            self.nearest_radius_safeguard,
            self.nearest_chi_safeguard,
            now,
        );

        let contrib = if timestamps.is_empty() {
            1.0
        } else {
            batch_age(self.stream.fading(), timestamps, now)
        };
        let live: HashSet<ObserverIndex> = self.stream.observer_indices().into_iter().collect();
        self.labels.assign_and_update(
            self.cutoffs.clusters(),
            &live,
            self.stream.fading(),
            contrib,
            now,
        );
    }

    /// Local cutoff for an active observer (`None` if idle / missing).
    pub fn local_cutoff(&mut self, obs: ObserverIndex, now: f64) -> Option<f64> {
        self.cutoffs.local_cutoff(
            &mut self.stream,
            obs,
            self.chi,
            self.zeta,
            self.nearest_radius_safeguard,
            self.nearest_chi_safeguard,
            now,
        )
    }

    /// Lagged global cutoff (median of locals from the last cluster refresh).
    pub fn global_cutoff(&mut self, now: f64) -> f64 {
        self.cutoffs.global_cutoff(
            &mut self.stream,
            self.chi,
            self.zeta,
            self.nearest_radius_safeguard,
            self.nearest_chi_safeguard,
            now,
        )
    }

    /// Weighted cutoff: `ζ · local + (1 − ζ) · global`.
    pub fn final_cutoff(&mut self, obs: ObserverIndex, now: f64) -> Option<f64> {
        self.cutoffs.final_cutoff(
            &mut self.stream,
            obs,
            self.chi,
            self.zeta,
            self.nearest_radius_safeguard,
            self.nearest_chi_safeguard,
            now,
        )
    }

    /// Connected components among active observers from the last [`Self::fit`].
    pub fn clusters(&self) -> &[Vec<ObserverIndex>] {
        self.cutoffs.clusters()
    }

    /// Semantic labels parallel to [`Self::clusters`].
    pub fn cluster_labels(&self) -> &[i64] {
        self.labels.cluster_labels()
    }

    /// Semantic cluster label of an active observer after the last [`Self::fit`].
    pub fn cluster_of(&self, obs: ObserverIndex) -> Option<i64> {
        self.labels.cluster_of(obs)
    }

    /// Label a point from repaired `nearest` (up to `x` actives); fallback kNN if short.
    pub fn label_from_nearest(
        &self,
        point: &[f64],
        nearest: &[(ObserverIndex, f64)],
        skip: Option<ObserverIndex>,
    ) -> i64 {
        let x = self.stream.x();
        let mut usable = 0usize;
        for &(obs, _) in nearest {
            if skip == Some(obs) {
                continue;
            }
            if self.stream.is_active(obs) {
                usable += 1;
                if usable >= x {
                    break;
                }
            }
        }
        if usable >= x {
            self.labels
                .label_from_nearest(nearest, |obs| self.stream.is_active(obs), x, skip)
        } else {
            let fallback = self.stream.knn_active(point, x);
            self.labels
                .label_from_nearest(&fallback, |obs| self.stream.is_active(obs), x, skip)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_abs_diff_eq;
    use rand_chacha::rand_core::SeedableRng;
    use sdostream::{batch_age, InitialCounts, InitialModelSpec, InitialPoints};

    fn two_blob() -> SdoStreamClustModel {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 10.0, 10.1, 10.2]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamClustConfig::new(6, 3, 0.0, 0, 10.0, 1, 2, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        SdoStreamClustModel::from_initial(&config, &mut rng).unwrap()
    }

    #[test]
    fn batch_age_increments_cluster_observations() {
        let mut model = two_blob();
        let times = [0.0_f64, 0.5, 1.0];
        let expected = batch_age(model.stream.fading(), &times, 1.0);
        model.fit(1.0, &times);
        let obs = model.clusters()[0][0];
        let label = model.cluster_of(obs).unwrap();
        let raw = model.labels.raw_observations(obs).unwrap();
        assert_abs_diff_eq!(raw[&label], expected, epsilon = 1e-12);
    }

    #[test]
    fn larger_component_keeps_seeded_label() {
        let mut model = two_blob();
        model.fit(0.0, &[]);
        let near: Vec<_> = model
            .stream
            .observer_indices()
            .into_iter()
            .filter(|&o| model.stream.coords(o).map(|c| c[0] < 1.0).unwrap_or(false))
            .collect();
        assert_eq!(near.len(), 3);
        for &o in &near {
            model.labels.seed_history(o, 7, 10.0, 0.0);
        }
        model.fit(1.0, &[]);
        for &o in &near {
            assert_eq!(model.cluster_of(o), Some(7));
        }
    }
}
