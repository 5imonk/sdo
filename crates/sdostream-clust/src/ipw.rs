//! Importance-weighted sampling / scoring helpers for sdostream-clust.
//!
//! Weight `w = 1/(y · p_ŷ)` where `y` is the number of distinct hard observer labels
//! and `p_ŷ` is the faded frequency of a-priori predictions for that label among labels
//! currently held by at least one **active** observer.

use std::collections::{HashMap, HashSet};

use sdo::ObserverIndex;

use crate::batch::UNASSIGNED_LABEL;
use crate::label::ClusterLabelState;

/// Running a-priori prediction counts and IPW weight computation.
#[derive(Debug, Clone, Default)]
pub(crate) struct IpwState {
    /// Faded a-priori prediction mass per label (as of [`Self::touched_at`]).
    prediction_counts: HashMap<i64, f64>,
    /// Last time `prediction_counts` were faded.
    touched_at: Option<f64>,
}

impl IpwState {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Fade all prediction counts to `now` with stream fading `f` (same as obs_count / L_ω).
    pub(crate) fn fade_to(&mut self, fading: f64, now: f64) {
        if let Some(at) = self.touched_at {
            let dt = now - at;
            if dt != 0.0 && fading != 1.0 {
                let factor = fading.powf(dt);
                for w in self.prediction_counts.values_mut() {
                    *w *= factor;
                }
            }
        }
        self.touched_at = Some(now);
    }

    /// Sum of faded prediction mass over `active_labels` (labels on SDO-active observers).
    pub(crate) fn total_predictions(&self, active_labels: &HashSet<i64>) -> f64 {
        active_labels
            .iter()
            .map(|&lab| self.prediction_count(lab))
            .sum()
    }

    pub(crate) fn prediction_count(&self, label: i64) -> f64 {
        self.prediction_counts.get(&label).copied().unwrap_or(0.0)
    }

    /// Relative frequency among faded counts of currently active labels.
    pub(crate) fn p(&self, label: i64, active_labels: &HashSet<i64>) -> Option<f64> {
        if !active_labels.contains(&label) {
            return None;
        }
        let total = self.total_predictions(active_labels);
        if total <= 0.0 {
            return None;
        }
        let c = self.prediction_count(label);
        if c <= 0.0 {
            return None;
        }
        Some(c / total)
    }

    /// Record one a-priori prediction (caller must [`Self::fade_to`] first).
    pub(crate) fn record_prediction(&mut self, label: i64) {
        if label == UNASSIGNED_LABEL {
            return;
        }
        *self.prediction_counts.entry(label).or_insert(0.0) += 1.0;
    }

    /// Distinct hard labels over all live observers (active + idle).
    pub(crate) fn y(labels: &ClusterLabelState, live: impl IntoIterator<Item = ObserverIndex>) -> usize {
        let mut set = HashSet::new();
        for obs in live {
            if let Some(lab) = labels.hard_label(obs) {
                set.insert(lab);
            }
        }
        set.len()
    }

    /// Hard labels of SDO-active observers.
    pub(crate) fn active_labels(
        labels: &ClusterLabelState,
        observers: impl IntoIterator<Item = ObserverIndex>,
        is_active: impl Fn(ObserverIndex) -> bool,
    ) -> HashSet<i64> {
        let mut set = HashSet::new();
        for obs in observers {
            if !is_active(obs) {
                continue;
            }
            if let Some(lab) = labels.hard_label(obs) {
                set.insert(lab);
            }
        }
        set
    }

    /// IPW weight `1/(y·p)` for an a-priori label; `1.0` when cold / unknown / unassigned.
    pub(crate) fn weight(&self, prior_label: i64, y: usize, active_labels: &HashSet<i64>) -> f64 {
        if prior_label == UNASSIGNED_LABEL || y == 0 {
            return 1.0;
        }
        let Some(p) = self.p(prior_label, active_labels) else {
            return 1.0;
        };
        if p <= 0.0 || !p.is_finite() {
            return 1.0;
        }
        let w = 1.0 / (y as f64 * p);
        if w.is_finite() && w > 0.0 {
            w
        } else {
            1.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active(labels: &[i64]) -> HashSet<i64> {
        labels.iter().copied().collect()
    }

    #[test]
    fn weight_neutral_when_balanced() {
        let mut ipw = IpwState::new();
        ipw.fade_to(1.0, 0.0);
        ipw.record_prediction(1);
        ipw.record_prediction(2);
        let a = active(&[1, 2]);
        assert!((ipw.weight(1, 2, &a) - 1.0).abs() < 1e-12);
        assert!((ipw.weight(2, 2, &a) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn weight_boosts_rare_label() {
        let mut ipw = IpwState::new();
        ipw.fade_to(1.0, 0.0);
        for _ in 0..9 {
            ipw.record_prediction(1);
        }
        ipw.record_prediction(2);
        let a = active(&[1, 2]);
        assert!((ipw.weight(2, 2, &a) - 5.0).abs() < 1e-12);
        assert!((ipw.weight(1, 2, &a) - 1.0 / 1.8).abs() < 1e-12);
    }

    #[test]
    fn cold_start_weight_is_one() {
        let ipw = IpwState::new();
        let a = active(&[1, 2]);
        assert!((ipw.weight(1, 2, &a) - 1.0).abs() < 1e-12);
        assert!((ipw.weight(UNASSIGNED_LABEL, 2, &a) - 1.0).abs() < 1e-12);
        assert!((ipw.weight(1, 0, &a) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn unassigned_not_recorded() {
        let mut ipw = IpwState::new();
        ipw.fade_to(1.0, 0.0);
        ipw.record_prediction(UNASSIGNED_LABEL);
        assert_eq!(ipw.total_predictions(&active(&[1])), 0.0);
    }

    #[test]
    fn predictions_fade_like_observations() {
        let mut ipw = IpwState::new();
        ipw.fade_to(0.5, 0.0);
        ipw.record_prediction(1);
        ipw.fade_to(0.5, 1.0);
        assert!((ipw.prediction_count(1) - 0.5).abs() < 1e-12);
        ipw.record_prediction(1);
        assert!((ipw.prediction_count(1) - 1.5).abs() < 1e-12);
    }

    #[test]
    fn total_only_sums_active_labels() {
        let mut ipw = IpwState::new();
        ipw.fade_to(1.0, 0.0);
        ipw.record_prediction(1);
        ipw.record_prediction(2);
        assert!((ipw.total_predictions(&active(&[1])) - 1.0).abs() < 1e-12);
        assert!((ipw.total_predictions(&active(&[1, 2])) - 2.0).abs() < 1e-12);
        // Label 2 not on any active observer → no p, weight 1
        assert!((ipw.weight(2, 2, &active(&[1])) - 1.0).abs() < 1e-12);
    }
}
