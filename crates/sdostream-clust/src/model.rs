use std::collections::HashSet;

use rand_chacha::ChaCha8Rng;
use sdostream::{batch_age, ObserverIndex, SdoStreamModel};

use crate::config::SdoStreamClustConfig;
use crate::cutoff::CutoffCache;
use crate::error::Result;
use crate::ipw::IpwState;
use crate::label::ClusterLabelState;

/// Clustering stream model: [`SdoStreamModel`] plus cutoffs, DFS components, and labels.
pub struct SdoStreamClustModel {
    pub(crate) stream: SdoStreamModel,
    cutoffs: CutoffCache,
    labels: ClusterLabelState,
    ipw: IpwState,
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
            ipw: IpwState::new(),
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

    /// Argmax of historical L_ω for an observer (active or idle).
    pub fn observer_hard_label(&self, obs: ObserverIndex) -> Option<i64> {
        self.labels.hard_label(obs)
    }

    /// Live observers as `(x, y, is_active, hard_label)` for scatter viz.
    ///
    /// `y_idx = None` uses `fallback_y` (stream index on a 1-D plot).
    pub fn observer_scatter_snapshot(
        &self,
        x_idx: usize,
        y_idx: Option<usize>,
        fallback_y: f64,
    ) -> Vec<(f64, f64, bool, i64)> {
        use crate::batch::UNASSIGNED_LABEL;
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
            let label = self.labels.hard_label(obs).unwrap_or(UNASSIGNED_LABEL);
            out.push((x, y, active, label));
        }
        out
    }

    /// Number of distinct hard observer labels (active + idle) for IPW `y`.
    pub fn ipw_y(&self) -> usize {
        IpwState::y(&self.labels, self.stream.observer_indices())
    }

    fn ipw_active_labels(&self) -> HashSet<i64> {
        IpwState::active_labels(
            &self.labels,
            self.stream.observer_indices(),
            |obs| self.stream.is_active(obs),
        )
    }

    /// Faded a-priori prediction mass over labels held by active observers.
    pub fn ipw_prediction_total(&self) -> f64 {
        self.ipw.total_predictions(&self.ipw_active_labels())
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

    /// IPW weight for an a-priori label given current `y` and prediction frequencies.
    ///
    /// Uses faded counts **before** recording this prediction. Cold / unassigned /
    /// label not on any active observer → `1.0`.
    pub fn ipw_weight(&self, prior_label: i64, y: usize) -> f64 {
        self.ipw
            .weight(prior_label, y, &self.ipw_active_labels())
    }

    /// Fade prediction counts to `now` then record an a-priori prediction.
    pub fn record_prior_prediction(&mut self, prior_label: i64, now: f64) {
        self.ipw.fade_to(self.stream.fading(), now);
        self.ipw.record_prediction(prior_label);
    }

    /// Per-row a-priori labels and IPW weights (records each prediction into IPW state).
    pub fn prior_labels_and_weights(
        &mut self,
        nearest: &[Vec<(ObserverIndex, f64)>],
        timestamps: &[f64],
    ) -> (Vec<i64>, Vec<f64>) {
        assert_eq!(nearest.len(), timestamps.len());
        let y = self.ipw_y();
        let fading = self.stream.fading();
        let mut priors = Vec::with_capacity(nearest.len());
        let mut weights = Vec::with_capacity(nearest.len());
        for (nearest_row, &now) in nearest.iter().zip(timestamps.iter()) {
            self.ipw.fade_to(fading, now);
            let prior = self.prior_label_from_nearest(nearest_row, None);
            let w = self.ipw_weight(prior, y);
            self.ipw.record_prediction(prior);
            priors.push(prior);
            weights.push(w);
        }
        (priors, weights)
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

    use crate::batch::UNASSIGNED_LABEL;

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

    #[test]
    fn ipw_y_counts_distinct_hard_labels() {
        let mut model = two_blob();
        model.fit(0.0, &[]);
        assert_eq!(model.ipw_y(), model.cluster_labels().len());
        assert!(model.ipw_y() >= 1);
    }

    #[test]
    fn observer_scatter_snapshot_covers_k() {
        let mut model = two_blob();
        model.fit(0.0, &[]);
        let k = model.stream.len();
        let snap = model.observer_scatter_snapshot(0, None, 0.0);
        assert_eq!(snap.len(), k);
        let n_active = snap.iter().filter(|&&(_, _, a, _)| a).count();
        assert!(n_active > 0 && n_active <= k);
    }

    #[test]
    fn prior_and_weight_cold_then_records() {
        let mut model = two_blob();
        model.stream.fit(0.0);
        // No usable neighbors → prior unassigned, w=1; unassigned not recorded
        let nearest = vec![Vec::new()];
        let (priors, weights) = model.prior_labels_and_weights(&nearest, &[0.0]);
        assert_eq!(priors, vec![UNASSIGNED_LABEL]);
        assert!((weights[0] - 1.0).abs() < 1e-12);
        assert_eq!(model.ipw_prediction_total(), 0.0);
    }

    #[test]
    fn prior_after_fit_records_and_weights() {
        let mut model = two_blob();
        model.fit(0.0, &[]);
        let y = model.ipw_y();
        assert!(y >= 1);

        // Build nearest from first cluster's observers (all same hard label).
        let obs = model.clusters()[0][0];
        let nearest = vec![vec![(obs, 0.0)]];
        let (priors, weights) = model.prior_labels_and_weights(&nearest, &[0.0]);
        assert_ne!(priors[0], UNASSIGNED_LABEL);
        // First prediction for this label: no history → w=1, then recorded
        assert!((weights[0] - 1.0).abs() < 1e-12);
        assert!((model.ipw_prediction_total() - 1.0).abs() < 1e-12);

        // Second prediction same label with y labels → p=1 → w=1/y
        let (priors2, weights2) = model.prior_labels_and_weights(&nearest, &[0.0]);
        assert_eq!(priors2[0], priors[0]);
        assert!((weights2[0] - 1.0 / y as f64).abs() < 1e-12);
    }
}
