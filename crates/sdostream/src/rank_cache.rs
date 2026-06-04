use std::collections::HashMap;

use sdo::ObserverIndex;

use crate::model::SdoStreamModel;
use crate::observer::observer_is_worse;

/// Cached faded observation sum for a fixed query time `now`.
///
/// Updated incrementally on insert/replace/fit; full rebuild as fallback when dirty.
pub(crate) struct RankCache {
    dirty: bool,
    now: f64,
    observations_sum: f64,
    contributions: HashMap<ObserverIndex, f64>,
}

impl RankCache {
    pub fn new() -> Self {
        Self {
            dirty: true,
            now: f64::NAN,
            observations_sum: 0.0,
            contributions: HashMap::new(),
        }
    }

    pub(crate) fn seed_at(&mut self, model: &SdoStreamModel, now: f64) {
        self.rebuild(model, now);
    }

    fn rebuild(&mut self, model: &SdoStreamModel, now: f64) {
        self.now = now;
        self.contributions.clear();
        self.observations_sum = 0.0;
        for (obs, _) in model.core.iter_active_nodes() {
            let meta = model.stream_meta.get(&obs).expect("stream meta");
            let count = model.core.count(obs).unwrap_or(0.0);
            let contrib = count * model.fading.powf(now - meta.time_touched);
            self.contributions.insert(obs, contrib);
            self.observations_sum += contrib;
        }
        self.dirty = false;
    }

    fn scale_to_now(&mut self, model: &SdoStreamModel, now: f64) {
        if self.now == now {
            return;
        }
        if !self.contributions.is_empty() || self.observations_sum != 0.0 {
            let factor = model.fading.powf(now - self.now);
            self.observations_sum *= factor;
            for v in self.contributions.values_mut() {
                *v *= factor;
            }
        }
        self.now = now;
    }

    pub fn observations_sum(&mut self, model: &SdoStreamModel, now: f64) -> f64 {
        if self.dirty {
            self.rebuild(model, now);
        } else {
            self.scale_to_now(model, now);
        }
        self.observations_sum
    }

    pub fn worst_index(&mut self, model: &SdoStreamModel, now: f64) -> Option<ObserverIndex> {
        let mut worst: Option<ObserverIndex> = None;
        for (obs, _) in model.core.iter_active_nodes() {
            worst = Some(match worst {
                None => obs,
                Some(w) if observer_is_worse(
                    &model.core,
                    &model.stream_meta,
                    obs,
                    w,
                    model.fading,
                    now,
                ) =>
                {
                    obs
                }
                Some(w) => w,
            });
        }
        worst
    }

    pub fn on_insert(&mut self, model: &SdoStreamModel, obs: ObserverIndex, now: f64) {
        if self.dirty {
            return;
        }
        self.scale_to_now(model, now);
        let contrib = 1.0;
        self.contributions.insert(obs, contrib);
        self.observations_sum += contrib;
    }

    pub fn on_remove(&mut self, obs: ObserverIndex) {
        if self.dirty {
            return;
        }
        if let Some(contrib) = self.contributions.remove(&obs) {
            self.observations_sum -= contrib;
        }
    }

    pub fn on_fit_observer(&mut self, model: &SdoStreamModel, obs: ObserverIndex, now: f64) {
        if self.dirty {
            return;
        }
        self.scale_to_now(model, now);
        let count = model.core.count(obs).unwrap_or(0.0);
        let new_contrib = count;
        match self.contributions.insert(obs, new_contrib) {
            Some(old) => self.observations_sum += new_contrib - old,
            None => self.observations_sum += new_contrib,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::model::SdoStreamModel;

    #[test]
    fn cached_sum_and_worst_match_uncached() {
        let mut model = SdoStreamModel::new_empty(4, 2, 0.1, 2, 0.99);
        let h0 = model.insert(vec![0.0, 0.0], 0.0).unwrap();
        let h1 = model.insert(vec![1.0, 1.0], 1.0).unwrap();
        assert!((model.observations_sum(1.0) - model.observations_sum_uncached(1.0)).abs() < 1e-9);

        model.apply_fit_nearest(
            &[(h0.observer_index, 0.1), (h1.observer_index, 0.2)],
            &[0.5, 0.5],
            2.0,
        );
        assert!((model.observations_sum(2.0) - model.observations_sum_uncached(2.0)).abs() < 1e-9);

        model.replace(h1.observer_index, vec![5.0, 5.0], 3.0).unwrap();
        assert!((model.observations_sum(3.0) - model.observations_sum_uncached(3.0)).abs() < 1e-9);
        assert_eq!(model.worst_index(3.0), model.worst_index_uncached(3.0));
    }
}
