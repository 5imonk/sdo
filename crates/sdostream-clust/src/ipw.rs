//! Importance-weighted sampling / scoring helpers for sdostream-clust.
//!
//! Weight `w = 1/(y · p_ŷ)` where `y` is the number of distinct hard observer labels
//! and `p_ŷ` is the historical frequency of a-priori predictions for that label.

use std::collections::{HashMap, HashSet};

use sdo::ObserverIndex;

use crate::batch::UNASSIGNED_LABEL;
use crate::label::ClusterLabelState;

/// Running a-priori prediction counts and IPW weight computation.
#[derive(Debug, Clone, Default)]
pub(crate) struct IpwState {
    /// Count of a-priori predictions per label (before the current point when reading `p`).
    prediction_counts: HashMap<i64, f64>,
    total_predictions: f64,
}

impl IpwState {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn total_predictions(&self) -> f64 {
        self.total_predictions
    }

    pub(crate) fn prediction_count(&self, label: i64) -> f64 {
        self.prediction_counts.get(&label).copied().unwrap_or(0.0)
    }

    /// Relative frequency of a-priori label `c` among past predictions (`None` if no history).
    pub(crate) fn p(&self, label: i64) -> Option<f64> {
        if self.total_predictions <= 0.0 {
            return None;
        }
        let c = self.prediction_count(label);
        if c <= 0.0 {
            return None;
        }
        Some(c / self.total_predictions)
    }

    /// Record one a-priori prediction (call after weight was computed from pre-update counts).
    pub(crate) fn record_prediction(&mut self, label: i64) {
        if label == UNASSIGNED_LABEL {
            return;
        }
        *self.prediction_counts.entry(label).or_insert(0.0) += 1.0;
        self.total_predictions += 1.0;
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

    /// IPW weight `1/(y·p)` for an a-priori label; `1.0` when cold / unknown / unassigned.
    pub(crate) fn weight(&self, prior_label: i64, y: usize) -> f64 {
        if prior_label == UNASSIGNED_LABEL || y == 0 {
            return 1.0;
        }
        let Some(p) = self.p(prior_label) else {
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

    #[test]
    fn weight_neutral_when_balanced() {
        let mut ipw = IpwState::new();
        // Two labels equally often → p=0.5, y=2 → w=1
        ipw.record_prediction(1);
        ipw.record_prediction(2);
        assert!((ipw.weight(1, 2) - 1.0).abs() < 1e-12);
        assert!((ipw.weight(2, 2) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn weight_boosts_rare_label() {
        let mut ipw = IpwState::new();
        for _ in 0..9 {
            ipw.record_prediction(1);
        }
        ipw.record_prediction(2);
        // p2=0.1, y=2 → w=1/(2*0.1)=5
        assert!((ipw.weight(2, 2) - 5.0).abs() < 1e-12);
        // p1=0.9 → w=1/(2*0.9)=1/1.8
        assert!((ipw.weight(1, 2) - 1.0 / 1.8).abs() < 1e-12);
    }

    #[test]
    fn cold_start_weight_is_one() {
        let ipw = IpwState::new();
        assert!((ipw.weight(1, 2) - 1.0).abs() < 1e-12);
        assert!((ipw.weight(UNASSIGNED_LABEL, 2) - 1.0).abs() < 1e-12);
        assert!((ipw.weight(1, 0) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn unassigned_not_recorded() {
        let mut ipw = IpwState::new();
        ipw.record_prediction(UNASSIGNED_LABEL);
        assert_eq!(ipw.total_predictions(), 0.0);
    }
}
