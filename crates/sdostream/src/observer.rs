use std::collections::HashMap;

use sdo::{ObserverIndex, SdoModel};

/// Per-stream observer timestamps (key = stable `ObserverIndex`).
#[derive(Debug, Clone, Copy)]
pub struct StreamMeta {
    pub time_touched: f64,
    pub time_added: f64,
}

/// Faded observation count at `common_touched`.
pub fn faded_observations(
    model: &SdoModel,
    meta: &StreamMeta,
    obs: ObserverIndex,
    fading: f64,
    _now: f64,
    common_touched: f64,
) -> f64 {
    let count = model.count(obs).unwrap_or(0.0);
    count * fading.powf(common_touched - meta.time_touched)
}

/// Age term `1 - f^(now - time_added)` for average-quality comparison.
pub fn age_factor(meta: &StreamMeta, fading: f64, now: f64) -> f64 {
    1.0 - fading.powf(now - meta.time_added)
}

/// Sort key: higher faded `P` first, then lower `observer_index` (dSalmon `ObserverCompare`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FadedSortKey {
    pub faded_p: f64,
    pub observer_index: ObserverIndex,
}

impl Eq for FadedSortKey {}

impl PartialOrd for FadedSortKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for FadedSortKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.faded_p
            .partial_cmp(&other.faded_p)
            .unwrap_or(std::cmp::Ordering::Equal)
            .reverse()
            .then_with(|| self.observer_index.cmp(&other.observer_index))
    }
}

/// Returns true if `a` is worse than `b` for replacement (dSalmon `ObserverAvCompare`).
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
    let common = ma.time_touched.max(mb.time_touched).max(now);
    let obs_a = faded_observations(model, ma, a, fading, now, common);
    let obs_b = faded_observations(model, mb, b, fading, now, common);
    let age_a = age_factor(ma, fading, now);
    let age_b = age_factor(mb, fading, now);
    obs_a * age_b < obs_b * age_a
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdo::SdoModel;

    #[test]
    fn faded_observations_decay_with_time() {
        let fading = 0.99;
        let mut model = SdoModel::new_empty(1, 1, 0.1, 1);
        let handle = model.insert_observer(vec![0.0], 10.0).unwrap();
        let meta = StreamMeta {
            time_touched: 0.0,
            time_added: 0.0,
        };
        let obs = handle.observer_index;
        let at_10 = faded_observations(&model, &meta, obs, fading, 10.0, 10.0);
        let at_20 = faded_observations(&model, &meta, obs, fading, 20.0, 20.0);
        assert!(at_20 < at_10);
    }
}
