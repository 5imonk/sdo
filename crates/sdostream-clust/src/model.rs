use std::collections::HashMap;

use rand_chacha::ChaCha8Rng;
use sdostream::{batch_age, ObserverIndex, SdoStreamModel};

use crate::complementarity::{
    complementarity_ratio_and_weight, complementarity_weight, ComplementarityParams, NEUTRAL_WEIGHT,
};
use crate::config::SdoStreamClustConfig;
use crate::cutoff::CutoffCache;
use crate::error::Result;
use crate::label::ClusterLabelState;

/// One live observer projected for scatter visualization.
#[derive(Debug, Clone, PartialEq)]
pub struct ObserverScatterPoint {
    /// Feature coordinate for the scatter x-axis (viz only).
    pub x: f64,
    /// Feature coordinate or stream-index fallback for the scatter y-axis (viz only).
    pub y: f64,
    pub active: bool,
    /// Argmax of historical L_ω (active or idle).
    pub hard_label: i64,
    /// Current DFS-component semantic label after the last fit, if any.
    pub cluster_of: Option<i64>,
    /// Stable observer identity (monotonic, never reused).
    pub observer_index: ObserverIndex,
    /// Complementarity ratio `r = min_j d / cutoff_x` (argument of `tanh`); `None` if cold.
    pub complementarity_ratio: Option<f64>,
    /// Complementarity weight `w(o)` from current density neighbors.
    pub complementarity_weight: f64,
    /// Faded fit observation count at snapshot time.
    pub observations: f64,
    /// `observations / faded_age` (replacement ratio); `None` if age ≤ 0.
    pub normalized_observations: Option<f64>,
    /// Raw cluster-observation history L_ω as `(label, weight)` pairs.
    pub cluster_observations: Vec<(i64, f64)>,
    /// Normalized L_ω (sums to 1 when non-empty).
    pub normalized_cluster_observations: Vec<(i64, f64)>,
}

/// Clustering stream model: [`SdoStreamModel`] plus cutoffs, DFS components, and labels.
pub struct SdoStreamClustModel {
    pub(crate) stream: SdoStreamModel,
    cutoffs: CutoffCache,
    labels: ClusterLabelState,
    chi: usize,
    zeta: f64,
    e: usize,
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
            chi: config.effective_chi(),
            zeta: config.zeta,
            e: config.e,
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

    pub fn e(&self) -> usize {
        self.e
    }

    /// Warm active cutoff, DFS components, assign semantic labels, update L_ω with batch age.
    pub fn fit(&mut self, now: f64, timestamps: &[f64]) {
        self.stream.fit(now);
        let x = self.stream.x();
        self.cutoffs.refresh_clusters(
            &mut self.stream,
            self.chi,
            x,
            self.zeta,
            self.e,
            self.nearest_radius_safeguard,
            self.nearest_chi_safeguard,
            now,
        );

        let contrib = if timestamps.is_empty() {
            1.0
        } else {
            batch_age(self.stream.fading(), timestamps, now)
        };
        let live: std::collections::HashSet<ObserverIndex> =
            self.stream.observer_indices().into_iter().collect();
        self.labels.assign_and_update(
            self.cutoffs.clusters(),
            &live,
            self.stream.fading(),
            contrib,
            now,
        );
    }

    /// Repair density-neighbor lists after sample/replace (active + idle) for complementarity.
    pub fn refresh_density_neighbors(&mut self, now: f64) {
        let x = self.stream.x();
        self.cutoffs.refresh_density_neighbors(
            &mut self.stream,
            self.chi,
            x,
            self.nearest_radius_safeguard,
            self.nearest_chi_safeguard,
            now,
        );
    }

    /// Graph cutoff for an active observer (`None` if idle / missing).
    pub fn graph_cutoff(&mut self, obs: ObserverIndex, now: f64) -> Option<f64> {
        let x = self.stream.x();
        self.cutoffs.graph_cutoff(
            &mut self.stream,
            obs,
            self.chi,
            x,
            self.zeta,
            self.e,
            self.nearest_radius_safeguard,
            self.nearest_chi_safeguard,
            now,
        )
    }

    /// Lagged global cutoff (median of graph cutoffs from the last cluster refresh).
    pub fn global_cutoff(&mut self, now: f64) -> f64 {
        let x = self.stream.x();
        self.cutoffs.global_cutoff(
            &mut self.stream,
            self.chi,
            x,
            self.zeta,
            self.e,
            self.nearest_radius_safeguard,
            self.nearest_chi_safeguard,
            now,
        )
    }

    /// Weighted cutoff: `ζ · graph_cutoff + (1 − ζ) · global`.
    pub fn final_cutoff(&mut self, obs: ObserverIndex, now: f64) -> Option<f64> {
        let x = self.stream.x();
        self.cutoffs.final_cutoff(
            &mut self.stream,
            obs,
            self.chi,
            x,
            self.zeta,
            self.e,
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

    /// Argmax of historical L_ω for an observer (active or idle).
    pub fn observer_hard_label(&self, obs: ObserverIndex) -> Option<i64> {
        self.labels.hard_label(obs)
    }

    /// Live observers as [`ObserverScatterPoint`] rows for scatter viz.
    ///
    /// `y_idx = None` uses `fallback_y` (stream index on a 1-D plot).
    /// `now` fades obs_count/age; `neutral_ratio` / `max_weight` feed complementarity `w(o)`.
    pub fn observer_scatter_snapshot(
        &self,
        x_idx: usize,
        y_idx: Option<usize>,
        fallback_y: f64,
        now: f64,
        neutral_ratio: f64,
        max_weight: f64,
    ) -> Vec<ObserverScatterPoint> {
        use crate::batch::UNASSIGNED_LABEL;
        let x_nn = self.stream.x();
        let params = ComplementarityParams::new(neutral_ratio, max_weight);
        let mut out = Vec::new();
        for obs in self.stream.observer_indices() {
            let Some(coords) = self.stream.coords(obs) else {
                continue;
            };
            if x_idx >= coords.len() {
                continue;
            }
            let x = coords[x_idx];
            let y = match y_idx {
                Some(yi) if yi < coords.len() => coords[yi],
                _ => fallback_y,
            };
            let active = self.stream.is_active(obs);
            let hard_label = self.labels.hard_label(obs).unwrap_or(UNASSIGNED_LABEL);
            let cluster_of = self.labels.cluster_of(obs);
            let (complementarity_ratio, complementarity_weight) =
                match self.cutoffs.nearest_x(obs, x_nn) {
                    Some(neighbors) => complementarity_ratio_and_weight(
                        neighbors,
                        |other| self.cutoffs.model_density(other),
                        params,
                    ),
                    None => (None, NEUTRAL_WEIGHT),
                };
            let observations = self.stream.faded_obs_count(obs, now).unwrap_or(0.0);
            let normalized_observations = self.stream.faded_age(obs, now).and_then(|age| {
                if age > 0.0 && age.is_finite() {
                    Some(observations / age)
                } else {
                    None
                }
            });
            out.push(ObserverScatterPoint {
                x,
                y,
                active,
                hard_label,
                cluster_of,
                observer_index: obs,
                complementarity_ratio,
                complementarity_weight,
                observations,
                normalized_observations,
                cluster_observations: self.labels.raw_distribution(obs),
                normalized_cluster_observations: self.labels.normalized_distribution(obs),
            });
        }
        out
    }

    /// Sampling weights `w(p)` from current density cutoffs (active + idle kNN).
    pub fn point_complementarity_weights(
        &self,
        points: &[&[f64]],
        neutral_ratio: f64,
        max_weight: f64,
    ) -> Vec<f64> {
        let x = self.stream.x();
        let params = ComplementarityParams::new(neutral_ratio, max_weight);
        points
            .iter()
            .map(|point| {
                let neighbors = self.stream.knn(point, x);
                complementarity_weight(
                    &neighbors,
                    |obs| self.cutoffs.model_density(obs),
                    params,
                )
            })
            .collect()
    }

    /// Observe/hit weight `w(o)` for one observer from cached density neighbors.
    pub fn observer_complementarity_weight(
        &self,
        obs: ObserverIndex,
        neutral_ratio: f64,
        max_weight: f64,
    ) -> f64 {
        let x = self.stream.x();
        let Some(neighbors) = self.cutoffs.nearest_x(obs, x) else {
            return NEUTRAL_WEIGHT;
        };
        complementarity_weight(
            neighbors,
            |other| self.cutoffs.model_density(other),
            ComplementarityParams::new(neutral_ratio, max_weight),
        )
    }

    /// Precompute `w(o)` for every live observer.
    pub fn observer_complementarity_weights(
        &self,
        neutral_ratio: f64,
        max_weight: f64,
    ) -> HashMap<ObserverIndex, f64> {
        let x = self.stream.x();
        let params = ComplementarityParams::new(neutral_ratio, max_weight);
        self.stream
            .observer_indices()
            .into_iter()
            .map(|obs| {
                let w = match self.cutoffs.nearest_x(obs, x) {
                    Some(neighbors) => complementarity_weight(
                        neighbors,
                        |other| self.cutoffs.model_density(other),
                        params,
                    ),
                    None => NEUTRAL_WEIGHT,
                };
                (obs, w)
            })
            .collect()
    }

    /// Model-density cutoff (x-th other live observer) from the last refresh / fit.
    pub fn model_density(&self, obs: ObserverIndex) -> Option<f64> {
        self.cutoffs.model_density(obs)
    }

    /// A-priori point label from repaired `nearest` (same soft L_ω aggregation as
    /// [`Self::label_from_nearest`], without kNN fallback).
    pub fn prior_label_from_nearest(
        &self,
        nearest: &[(ObserverIndex, f64)],
        skip: Option<ObserverIndex>,
    ) -> i64 {
        let x = self.stream.x();
        self.labels
            .label_from_nearest(nearest, |obs| self.stream.is_active(obs), x, skip)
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
    use sdostream::{InitialCounts, InitialModelSpec, InitialPoints};

    fn two_blob() -> SdoStreamClustModel {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3, 10.0, 10.1, 10.2, 10.3]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamClustConfig::new(8, 3, 0.0, 0, 10.0, 1, 3.0, 0.0).with_initial(initial);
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
        assert_eq!(near.len(), 4);
        for &o in &near {
            model.labels.seed_history(o, 7, 10.0, 0.0);
        }
        model.fit(1.0, &[]);
        for &o in &near {
            assert_eq!(model.cluster_of(o), Some(7));
        }
    }

    #[test]
    fn point_near_blob_has_lower_complementarity_than_gap() {
        let mut model = two_blob();
        model.fit(0.0, &[]);
        let near = model.point_complementarity_weights(&[&[0.05]], 1.0, 2.0)[0];
        let gap = model.point_complementarity_weights(&[&[5.0]], 1.0, 2.0)[0];
        assert!(near < gap, "near={near} gap={gap}");
        assert!(near > 0.0 && near < 2.0);
        assert!(gap > 0.0 && gap < 2.0);
    }

    #[test]
    fn observer_in_dense_blob_has_lower_weight_than_isolated() {
        // Five observers packed near 0, one isolated at 100.
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.01, 0.02, 0.03, 0.04, 100.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamClustConfig::new(6, 2, 0.0, 0, 10.0, 1, 3.0, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = SdoStreamClustModel::from_initial(&config, &mut rng).unwrap();
        model.fit(0.0, &[]);
        model.refresh_density_neighbors(0.0);

        let mut packed = None;
        let mut isolated = None;
        for obs in model.stream.observer_indices() {
            let x = model.stream.coords(obs).unwrap()[0];
            let w = model.observer_complementarity_weight(obs, 1.0, 2.0);
            if x > 50.0 {
                isolated = Some(w);
            } else if packed.is_none() {
                packed = Some(w);
            }
        }
        let packed = packed.expect("packed observer");
        let isolated = isolated.expect("isolated observer");
        assert!(packed < isolated, "packed={packed} isolated={isolated}");
    }

    #[test]
    fn observer_scatter_snapshot_covers_k() {
        let mut model = two_blob();
        model.fit(0.0, &[]);
        let k = model.stream.len();
        let snap = model.observer_scatter_snapshot(0, None, 0.0, 0.0, 1.0, 2.0);
        assert_eq!(snap.len(), k);
        let n_active = snap.iter().filter(|p| p.active).count();
        assert!(n_active > 0 && n_active <= k);
        assert!(snap.iter().all(|p| p.observations.is_finite()));
        assert!(snap
            .iter()
            .all(|p| p.complementarity_weight.is_finite() && p.complementarity_weight > 0.0));
    }

    #[test]
    fn cold_point_weights_are_neutral_without_cutoffs() {
        let model = two_blob();
        let w = model.point_complementarity_weights(&[&[0.0]], 1.0, 2.0);
        assert!((w[0] - NEUTRAL_WEIGHT).abs() < 1e-12);
    }
}
