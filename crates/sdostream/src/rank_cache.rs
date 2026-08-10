use std::collections::HashMap;

use sdo::ObserverIndex;

use crate::model::SdoStreamModel;
use crate::observer::{faded_obs_count, observer_is_worse};

/// Cached faded obs_count sum for a fixed query time `now`.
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
        for obs in model.stream_observer_indices() {
            let meta = model.stream_meta.get(&obs).expect("stream meta");
            let contrib = faded_obs_count(&model.core, meta, obs, model.fading, now);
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
        let _ = self.scale_to_now(model, now);
        let mut worst: Option<ObserverIndex> = None;
        for obs in model.stream_observer_indices() {
            worst = Some(match worst {
                None => obs,
                Some(w)
                    if observer_is_worse(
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
        let meta = model.stream_meta.get(&obs).expect("stream meta");
        let new_contrib = faded_obs_count(&model.core, meta, obs, model.fading, now);
        match self.contributions.insert(obs, new_contrib) {
            Some(old) => self.observations_sum += new_contrib - old,
            None => self.observations_sum += new_contrib,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::config::SdoStreamConfig;
    use crate::model::SdoStreamModel;
    use crate::observer::{batch_age, faded_obs_count};

    fn fading_t() -> f64 {
        -1.0 / 0.99_f64.ln()
    }

    fn empty_model(k: usize, x: usize, rho: f64, n_features: usize) -> SdoStreamModel {
        SdoStreamModel::new(&SdoStreamConfig::new(k, x, rho, 0, fading_t(), n_features))
    }

    fn observations_sum_uncached(model: &SdoStreamModel, now: f64) -> f64 {
        model
            .stream_observer_indices()
            .map(|obs| {
                let meta = model.stream_meta.get(&obs).expect("stream meta");
                faded_obs_count(&model.core, meta, obs, model.fading, now)
            })
            .sum()
    }

    #[test]
    fn cached_sum_and_worst_match_uncached() {
        let mut model = empty_model(4, 2, 0.1, 2);
        let h0 = model.insert(vec![0.0, 0.0], 0.0).unwrap();
        let h1 = model.insert(vec![1.0, 1.0], 1.0).unwrap();
        assert!(
            (model.observations_sum(1.0) - observations_sum_uncached(&model, 1.0)).abs() < 1e-9
        );

        model.update_observations(
            &[(h0.observer_index, 0.1), (h1.observer_index, 0.2)],
            &[0.5, 0.5],
            2.0,
            false,
        );
        assert!(
            (model.observations_sum(2.0) - observations_sum_uncached(&model, 2.0)).abs() < 1e-9
        );

        model
            .replace(h1.observer_index, vec![5.0, 5.0], 3.0)
            .unwrap();
        assert!(
            (model.observations_sum(3.0) - observations_sum_uncached(&model, 3.0)).abs() < 1e-9
        );
        assert_eq!(model.worst_index(3.0), model.worst_index_uncached(3.0));
    }

    #[test]
    fn batch_age_end_increases_all_ages_equally() {
        let mut model = empty_model(3, 2, 0.0, 2);
        model.insert(vec![0.0, 0.0], 0.0).unwrap();
        model.insert(vec![1.0, 0.0], 0.0).unwrap();
        model.insert(vec![0.0, 1.0], 0.0).unwrap();
        let times = [1.0, 2.0, 3.0];
        let t_end = 3.0;
        let expected_delta = batch_age(0.99, &times, t_end);
        let expected_age = 0.99_f64.powf(t_end) * 1.0 + expected_delta;
        model.update_age(&times);
        for meta in model.stream_meta.values() {
            assert!((meta.age - expected_age).abs() < 1e-9);
            assert_eq!(meta.age_at, t_end);
        }
    }

    #[test]
    fn batch_age_end_updates_idle_observers() {
        use rand_chacha::rand_core::SeedableRng;
        use rand_chacha::ChaCha8Rng;

        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};

        let mut rng = ChaCha8Rng::seed_from_u64(42);
        let spec = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0]),
            counts: InitialCounts::Given(vec![10.0, 8.0, 0.5, 0.1]),
            t0: 0.0,
        };
        let config = SdoStreamConfig::new(4, 2, 0.5, 42, fading_t(), 2).with_initial(spec);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.ensure_active_threshold_at(0.0);
        let idle = model
            .core
            .observers_sorted()
            .into_iter()
            .find(|&obs| !model.is_active(obs))
            .expect("idle observer");
        let age_before = model.stream_meta.get(&idle).unwrap().age;
        model.update_age(&[5.0]);
        let meta = model.stream_meta.get(&idle).unwrap();
        assert!(meta.age > age_before);
        assert_eq!(meta.age_at, 5.0);
    }

    #[test]
    fn worst_index_considers_idle_observers() {
        use rand_chacha::rand_core::SeedableRng;
        use rand_chacha::ChaCha8Rng;

        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};

        let mut rng = ChaCha8Rng::seed_from_u64(7);
        let spec = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0]),
            counts: InitialCounts::Given(vec![10.0, 8.0, 0.01, 0.01]),
            t0: 0.0,
        };
        let config = SdoStreamConfig::new(4, 2, 0.5, 7, fading_t(), 2).with_initial(spec);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.ensure_active_threshold_at(0.0);
        // Init sets age == obs_count (ratio 1). Boost actives so idle have worse obs/age.
        let actives: Vec<_> = model
            .stream_observer_indices()
            .filter(|&obs| model.is_active(obs))
            .collect();
        for &obs in &actives {
            let coords = model.core.coords(obs).unwrap();
            model.update_observations(&[(obs, 0.0)], &coords, 0.0, false);
        }
        model.ensure_active_threshold_at(0.0);
        let idle: Vec<_> = model
            .stream_observer_indices()
            .filter(|&obs| !model.is_active(obs))
            .collect();
        assert_eq!(idle.len(), 2);
        let worst = model.worst_index(0.0).expect("worst");
        assert!(
            idle.contains(&worst),
            "worst should be chosen from idle observers with lowest obs/age"
        );
        assert_eq!(model.worst_index(0.0), model.worst_index_uncached(0.0));
    }
}
