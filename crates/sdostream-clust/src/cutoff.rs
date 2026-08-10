use std::collections::HashMap;

use sdo::ObserverIndex;
use sdostream::SdoStreamModel;

/// Lazy per-observer local distance cutoffs and cached global median.
#[derive(Debug, Default, Clone)]
pub(crate) struct CutoffCache {
    local: HashMap<ObserverIndex, f64>,
    global: Option<f64>,
    seen_epoch: u64,
}

impl CutoffCache {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn ensure_epoch(&mut self, model: &SdoStreamModel) {
        let epoch = model.active_epoch();
        if epoch != self.seen_epoch {
            self.local.clear();
            self.global = None;
            self.seen_epoch = epoch;
        }
    }

    /// Distance to the `chi`-th nearest **other** active observer, or `None` if `obs` is idle.
    pub(crate) fn local_cutoff(
        &mut self,
        model: &mut SdoStreamModel,
        obs: ObserverIndex,
        chi: usize,
        now: f64,
    ) -> Option<f64> {
        model.fit(now);
        self.ensure_epoch(model);
        if !model.is_active(obs) {
            return None;
        }
        if let Some(&cached) = self.local.get(&obs) {
            return Some(cached);
        }
        let h = compute_local_cutoff(model, obs, chi);
        self.local.insert(obs, h);
        // Global depends on the full active set; invalidate until recomputed.
        self.global = None;
        Some(h)
    }

    /// Median of local cutoffs over all currently active observers.
    pub(crate) fn global_cutoff(
        &mut self,
        model: &mut SdoStreamModel,
        chi: usize,
        now: f64,
    ) -> f64 {
        model.fit(now);
        self.ensure_epoch(model);
        if let Some(g) = self.global {
            return g;
        }
        let actives = model.active_observer_indices();
        let mut locals = Vec::with_capacity(actives.len());
        for obs in actives {
            let h = if let Some(&cached) = self.local.get(&obs) {
                cached
            } else {
                let h = compute_local_cutoff(model, obs, chi);
                self.local.insert(obs, h);
                h
            };
            locals.push(h);
        }
        let g = median_f64(&mut locals);
        self.global = Some(g);
        g
    }

    /// `zeta * local + (1 - zeta) * global` for an active observer.
    pub(crate) fn final_cutoff(
        &mut self,
        model: &mut SdoStreamModel,
        obs: ObserverIndex,
        chi: usize,
        zeta: f64,
        now: f64,
    ) -> Option<f64> {
        let local = self.local_cutoff(model, obs, chi, now)?;
        let global = self.global_cutoff(model, chi, now);
        Some(zeta * local + (1.0 - zeta) * global)
    }
}

fn compute_local_cutoff(model: &SdoStreamModel, obs: ObserverIndex, chi: usize) -> f64 {
    let Some(coords) = model.coords(obs) else {
        return 0.0;
    };
    // Request chi+1 so we can skip self when the query point coincides with an observer.
    let neighbors = model.knn_active(&coords, chi + 1);
    let others: Vec<f64> = neighbors
        .into_iter()
        .filter_map(|(idx, dist)| (idx != obs).then_some(dist))
        .collect();
    if others.is_empty() {
        return 0.0;
    }
    if others.len() >= chi {
        others[chi - 1]
    } else {
        // Reference fallback: farthest available other-active distance.
        *others.last().expect("others non-empty")
    }
}

fn median_f64(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::median_f64;

    #[test]
    fn median_odd_even() {
        let mut odd = vec![3.0, 1.0, 2.0];
        assert!((median_f64(&mut odd) - 2.0).abs() < 1e-12);
        let mut even = vec![4.0, 1.0, 2.0, 3.0];
        assert!((median_f64(&mut even) - 2.5).abs() < 1e-12);
        let mut empty: Vec<f64> = vec![];
        assert_eq!(median_f64(&mut empty), 0.0);
    }
}
