// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Early stop for TPE and DE. `--n-trials` stays the maximum number of completed trials.

/// Scores at or above `ceiling - CEILING_EPS` count as the KPI maximum.
const CEILING_EPS: f64 = 1e-9;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StopPolicy {
    /// Completed trials without a new best (by at least `min_delta`) after burn-in.
    pub patience: Option<usize>,
    /// Absolute gain that counts as an improvement for patience.
    pub min_delta: f64,
    /// Lookback of the running best, in completed trials.
    pub plateau_window: Option<usize>,
    /// Stop when the relative gain of the best over that window is strictly below this.
    pub plateau_rel: f64,
    /// Completed trials before patience or plateau may fire. The ceiling ignores this.
    pub burn_in: usize,
    /// KPI maximum. `INFINITY` disables the rule. A hit stops immediately, including during burn-in.
    pub ceiling: f64,
}

impl Default for StopPolicy {
    fn default() -> Self {
        Self {
            patience: None,
            min_delta: 0.0,
            plateau_window: None,
            plateau_rel: 0.0,
            burn_in: 0,
            ceiling: f64::INFINITY,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    Budget,
    Patience,
    Plateau,
    Ceiling,
}

impl StopReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Budget => "budget",
            Self::Patience => "patience",
            Self::Plateau => "plateau",
            Self::Ceiling => "ceiling",
        }
    }
}

impl StopPolicy {
    pub fn active(self) -> bool {
        self.patience.is_some() || self.plateau_window.is_some()
    }

    fn at_ceiling(self, score: f64) -> bool {
        self.ceiling.is_finite() && score >= self.ceiling - CEILING_EPS
    }

    /// `Some` when a rule fires before the trial budget is exhausted.
    /// Scores are completed-trial KPIs in draw order, higher is better.
    /// The ceiling fires on the trial that reaches it, including during burn-in.
    pub fn early(self, scores: &[f64]) -> Option<StopReason> {
        if scores.is_empty() || (!self.active() && !self.ceiling.is_finite()) {
            return None;
        }
        let mut best = f64::NEG_INFINITY;
        let mut best_at = Vec::with_capacity(scores.len());
        let mut last_improve = 0usize;
        for (i, &score) in scores.iter().enumerate() {
            if self.at_ceiling(score) {
                return Some(StopReason::Ceiling);
            }
            if !self.active() {
                continue;
            }
            if score > best + self.min_delta {
                best = score;
                last_improve = i;
            } else if score > best {
                best = score;
            }
            best_at.push(best);
            if i + 1 < self.burn_in {
                continue;
            }
            if let Some(n) = self.patience {
                let anchor = last_improve.max(self.burn_in.saturating_sub(1));
                if i >= anchor.saturating_add(n) {
                    return Some(StopReason::Patience);
                }
            }
            if let Some(w) = self.plateau_window {
                let origin = self.burn_in.saturating_sub(1);
                if i >= origin.saturating_add(w) {
                    let then = best_at[i - w];
                    let rel = (best - then) / then.abs().max(1e-8);
                    if rel < self.plateau_rel {
                        return Some(StopReason::Plateau);
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(
        patience: Option<usize>,
        window: Option<usize>,
        rel: f64,
        burn_in: usize,
    ) -> StopPolicy {
        StopPolicy {
            patience,
            min_delta: 0.0,
            plateau_window: window,
            plateau_rel: rel,
            burn_in,
            ceiling: f64::INFINITY,
        }
    }

    #[test]
    fn ceiling_stops_on_the_trial_that_reaches_the_kpi_maximum() {
        let mut rule = policy(Some(5), None, 0.0, 4);
        rule.ceiling = 1.0;
        assert_eq!(rule.early(&[0.4]), None);
        assert_eq!(rule.early(&[1.0]), Some(StopReason::Ceiling));
        assert_eq!(rule.early(&[0.2, 1.0 - 5e-10]), Some(StopReason::Ceiling));
        assert_eq!(rule.early(&[0.2, 0.999]), None);
        rule.patience = None;
        assert_eq!(rule.early(&[0.5, 1.0]), Some(StopReason::Ceiling));
    }

    #[test]
    fn inactive_policy_never_stops() {
        let mut off = StopPolicy::default();
        off.min_delta = 0.0;
        assert_eq!(off.early(&[0.1, 0.1, 0.1]), None);
    }

    #[test]
    fn patience_stops_after_n_trials_without_a_new_best() {
        let scores = [0.4, 0.5, 0.5, 0.49, 0.48];
        assert_eq!(
            policy(Some(3), None, 0.0, 0).early(&scores),
            Some(StopReason::Patience)
        );
        assert_eq!(policy(Some(3), None, 0.0, 0).early(&scores[..4]), None);
    }

    #[test]
    fn min_delta_ignores_a_smaller_gain() {
        let mut rule = policy(Some(2), None, 0.0, 0);
        rule.min_delta = 0.1;
        assert_eq!(
            rule.early(&[0.50, 0.55, 0.56, 0.57]),
            Some(StopReason::Patience)
        );
        rule.min_delta = 0.0;
        assert_eq!(rule.early(&[0.50, 0.55, 0.70, 0.70]), None);
    }

    #[test]
    fn plateau_uses_relative_gain_of_the_best() {
        let flat = [0.20, 0.40, 0.40, 0.401, 0.401];
        assert_eq!(
            policy(None, Some(3), 0.01, 0).early(&flat),
            Some(StopReason::Plateau)
        );
        let rising = [0.20, 0.40, 0.50, 0.70, 0.90];
        assert_eq!(policy(None, Some(3), 0.01, 0).early(&rising), None);
    }

    #[test]
    fn burn_in_holds_the_stop() {
        let flat = [0.5, 0.5, 0.5, 0.5, 0.5];
        assert_eq!(
            policy(Some(2), None, 0.0, 0).early(&flat),
            Some(StopReason::Patience)
        );
        assert_eq!(policy(Some(2), None, 0.0, 5).early(&flat), None);
        assert_eq!(
            policy(Some(2), None, 0.0, 4).early(&[0.5, 0.5, 0.5, 0.5, 0.5, 0.5]),
            Some(StopReason::Patience)
        );
    }

    #[test]
    fn the_earlier_rule_wins() {
        let scores = [0.8, 0.8, 0.8, 0.8, 0.8, 0.8];
        assert_eq!(
            policy(Some(2), Some(4), 0.01, 0).early(&scores),
            Some(StopReason::Patience)
        );
        assert_eq!(
            policy(Some(5), Some(2), 0.01, 0).early(&scores),
            Some(StopReason::Plateau)
        );
    }
}
