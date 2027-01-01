// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use std::collections::HashMap;

use sdo::{ObserverIndex, SdoModel};

/// Per-stream observer state: fit-driven `obs_count` and batch-driven `age`.
#[derive(Debug, Clone, Copy)]
pub struct StreamMeta {
    /// Last time `obs_count` was updated (fit).
    pub obs_at: f64,
    /// Theoretical cumulative observation count (updated at batch end).
    pub age: f64,
    /// Reference time for `age` (last batch end or init).
    pub age_at: f64,
}

/// Sum of unit observations in a batch, faded to `t_end`: Σ f^(t_end - t).
pub fn batch_age(fading: f64, times: &[f64], t_end: f64) -> f64 {
    times.iter().map(|&t| fading.powf(t_end - t)).sum()
}

/// Faded fit observation count at `now`.
pub fn faded_obs_count(
    model: &SdoModel,
    meta: &StreamMeta,
    obs: ObserverIndex,
    fading: f64,
    now: f64,
) -> f64 {
    let count = model.count(obs).unwrap_or(0.0);
    count * fading.powf(now - meta.obs_at)
}

/// Faded theoretical age at `now`.
pub fn faded_age(meta: &StreamMeta, fading: f64, now: f64) -> f64 {
    meta.age * fading.powf(now - meta.age_at)
}

/// Returns true if `a` is worse than `b` for replacement (`obs/age` lower).
pub fn observer_is_worse(
    model: &SdoModel,
    stream_meta: &HashMap<ObserverIndex, StreamMeta>,
    a: ObserverIndex,
    b: ObserverIndex,
    fading: f64,
    now: f64,
) -> bool {
    let ma = stream_meta.get(&a).expect("stream meta for a");
    let mb = stream_meta.get(&b).expect("stream meta for b");
    let obs_a = faded_obs_count(model, ma, a, fading, now);
    let obs_b = faded_obs_count(model, mb, b, fading, now);
    let age_a = faded_age(ma, fading, now);
    let age_b = faded_age(mb, fading, now);
    obs_a * age_b < obs_b * age_a
}

/// Sort key for replacement: faded `obs/age`. Lower is worse.
///
/// A single key per observer is a total order. Cross-multiplying the two sides is not:
/// rounded products can cycle across three observers and abort `sort`.
fn replacement_rank(obs: f64, age: f64) -> f64 {
    if age == 0.0 {
        if obs == 0.0 {
            0.0
        } else if obs.is_sign_negative() {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        }
    } else {
        obs / age
    }
}

/// Up to `limit` live observers, worst-first by faded `obs/age` at `now` (batch replace queue).
///
/// `limit == 0` yields an empty vec. When `limit` is smaller than the observer count, only the
/// `limit` worst are selected (partial partition + sort of that prefix).
pub fn observers_worst_first(
    core: &SdoModel,
    stream_meta: &HashMap<ObserverIndex, StreamMeta>,
    fading: f64,
    now: f64,
    indices: impl IntoIterator<Item = ObserverIndex>,
    limit: usize,
) -> Vec<ObserverIndex> {
    if limit == 0 {
        return Vec::new();
    }
    let mut indices: Vec<ObserverIndex> = indices.into_iter().collect();
    if indices.is_empty() {
        return indices;
    }
    let rank = |obs: ObserverIndex| {
        let meta = stream_meta.get(&obs).expect("stream meta");
        replacement_rank(
            faded_obs_count(core, meta, obs, fading, now),
            faded_age(meta, fading, now),
        )
    };
    let cmp =
        |a: &ObserverIndex, b: &ObserverIndex| sdo::cmp_f64(rank(*a), rank(*b)).then(a.cmp(b));
    let m = limit.min(indices.len());
    if m < indices.len() {
        indices.select_nth_unstable_by(m - 1, cmp);
        indices.truncate(m);
    }
    indices.sort_by(cmp);
    indices
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdo::SdoModel;

    #[test]
    fn batch_age_sums_faded_points() {
        let f = 0.99_f64;
        let times = [1.0, 2.0, 2.0];
        let t_end = 2.0;
        let expected = f.powf(1.0) + 1.0 + 1.0;
        assert!((batch_age(f, &times, t_end) - expected).abs() < 1e-12);
    }

    #[test]
    fn faded_obs_count_decays_with_time() {
        let fading = 0.99;
        let mut model = SdoModel::new(&sdo::SdoConfig::new(1, 1, 0.1, 1, 0));
        let handle = model.insert_observer(vec![0.0], 10.0, &0u64).unwrap();
        let meta = StreamMeta {
            obs_at: 0.0,
            age: 10.0,
            age_at: 0.0,
        };
        let obs = handle.observer_index;
        let at_10 = faded_obs_count(&model, &meta, obs, fading, 10.0);
        let at_20 = faded_obs_count(&model, &meta, obs, fading, 20.0);
        assert!(at_20 < at_10);
    }

    #[test]
    fn observer_is_worse_uses_obs_over_age() {
        let fading = 0.99;
        let mut core = SdoModel::new(&sdo::SdoConfig::new(2, 1, 0.0, 1, 0));
        let h0 = core.insert_observer(vec![0.0], 2.0, &0u64).unwrap();
        let h1 = core.insert_observer(vec![1.0], 6.0, &1u64).unwrap();
        let mut meta = HashMap::new();
        meta.insert(
            h0.observer_index,
            StreamMeta {
                obs_at: 0.0,
                age: 10.0,
                age_at: 0.0,
            },
        );
        meta.insert(
            h1.observer_index,
            StreamMeta {
                obs_at: 0.0,
                age: 10.0,
                age_at: 0.0,
            },
        );
        // obs/age: 2/10 vs 6/10 at now=0 -> h0 is worse
        assert!(observer_is_worse(
            &core,
            &meta,
            h0.observer_index,
            h1.observer_index,
            fading,
            0.0,
        ));
        assert!(!observer_is_worse(
            &core,
            &meta,
            h1.observer_index,
            h0.observer_index,
            fading,
            0.0,
        ));
        let worst = observers_worst_first(
            &core,
            &meta,
            fading,
            0.0,
            [h1.observer_index, h0.observer_index],
            2,
        );
        assert_eq!(worst, vec![h0.observer_index, h1.observer_index]);
    }

    #[test]
    fn worst_first_zero_age_does_not_panic() {
        let mut core = SdoModel::new(&sdo::SdoConfig::new(2, 1, 0.0, 1, 0));
        let h0 = core.insert_observer(vec![0.0], 0.0, &0u64).unwrap();
        let h1 = core.insert_observer(vec![1.0], 0.0, &1u64).unwrap();
        let mut meta = HashMap::new();
        for obs in [h0.observer_index, h1.observer_index] {
            meta.insert(
                obs,
                StreamMeta {
                    obs_at: 0.0,
                    age: 0.0,
                    age_at: 0.0,
                },
            );
        }
        let order = observers_worst_first(
            &core,
            &meta,
            0.99,
            0.0,
            [h1.observer_index, h0.observer_index],
            2,
        );
        assert_eq!(order, vec![h0.observer_index, h1.observer_index]);
    }
}
