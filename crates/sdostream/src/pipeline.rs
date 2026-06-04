//! Batch pipeline: **query → sample/replace (batch) → repair nearest → fit → predict**.
//!
//! - Phase 1: kNN with `y = max(x, candidate_k)` into `nearest`.
//! - Phase 2: probabilistic sample/replace for all rows; collect `batch_new_observers`.
//! - Phase 3: repair each row's `nearest` (batch inserts, stale removal).
//! - Phase 4: `apply_fit_nearest` uses `nearest_x`; requeries if `nearest` is short.
//! - Phase 5: `predict_score` uses `nearest_active_x`; requeries if short or too few active.
//! - Phase 6: `apply_batch_age_end` updates theoretical `age` for all observers.

use rand::Rng;
use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;
use sdo::ObserverIndex;

use crate::batch::RowQuery;
use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;
use crate::sampler::sample_probability;
use crate::search::{predict_score, query_row, repair_nearest};

/// Session state for batch timing and row index.
#[derive(Debug, Clone, Copy)]
pub struct StreamSession {
    pub last_index: i64,
    pub last_batch_end_time: f64,
}

impl StreamSession {
    pub fn advance_after_row(&mut self, now: f64) {
        self.last_batch_end_time = now;
        self.last_index += 1;
    }

    pub fn advance_after_batch(&mut self, last_time: f64, n_rows: usize) {
        self.last_batch_end_time = last_time;
        self.last_index += n_rows as i64;
    }
}

/// Phase 1: kNN query (read-only model).
pub(crate) fn query_row_phase(
    model: &SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
) -> RowQuery {
    RowQuery {
        nearest: query_row(model, config, point),
    }
}

/// Phase 1 for a chunk (parallel, model snapshot).
pub(crate) fn query_chunk(
    model: &SdoStreamModel,
    config: &SdoStreamConfig,
    data: &[f64],
    n_cols: usize,
    row_indices: &[usize],
) -> Vec<RowQuery> {
    row_indices
        .par_iter()
        .map(|&i| {
            let start = i * n_cols;
            let row = &data[start..start + n_cols];
            query_row_phase(model, config, row)
        })
        .collect()
}

/// Phase 2: sample/replace with batch-derived probability. Returns new observer index if sampled.
pub(crate) fn sample_row(
    model: &mut SdoStreamModel,
    point: &[f64],
    now: f64,
    sample_p: f64,
    rng: &mut ChaCha8Rng,
) -> Option<ObserverIndex> {
    if rng.gen::<f64>() >= sample_p {
        return None;
    }
    let worst = model
        .worst_index(now)
        .expect("full model always has a worst observer");
    let handle = model
        .replace(worst, point.to_vec(), now)
        .expect("replace with new coords");
    Some(handle.observer_index)
}

/// One batch of rows: query (or use precomputed) → sample all → repair all → fit → predict.
pub(crate) fn process_batch(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    points: &[&[f64]],
    times: &[f64],
    precomputed_queries: Option<Vec<RowQuery>>,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    batch_times: &[f64],
) -> Vec<(f64, bool)> {
    assert_eq!(points.len(), times.len());
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }

    let mut nearest: Vec<Vec<(ObserverIndex, f64)>> = match precomputed_queries {
        Some(queries) => {
            assert_eq!(queries.len(), n);
            queries.into_iter().map(|q| q.nearest).collect()
        }
        None => points
            .iter()
            .map(|&point| query_row(model, config, point))
            .collect(),
    };

    let sample_p = sample_probability(config.target_sampling_rate, batch_times);
    let mut batch_new = Vec::new();
    let mut sampled_flags = vec![false; n];

    for (i, (&point, &now)) in points.iter().zip(times.iter()).enumerate() {
        if let Some(obs) = sample_row(model, point, now, sample_p, rng) {
            batch_new.push(obs);
            sampled_flags[i] = true;
        }
    }

    for (nearest_row, &point) in nearest.iter_mut().zip(points.iter()) {
        repair_nearest(nearest_row, model, point, &batch_new);
    }

    for (nearest_row, (&point, &now)) in nearest.iter().zip(points.iter().zip(times.iter())) {
        model.apply_fit_nearest(nearest_row, point, now);
    }

    let mut outcomes = Vec::with_capacity(n);
    for (i, (&point, nearest_row)) in points.iter().zip(nearest.iter()).enumerate() {
        let score = if fit_only {
            0.0
        } else {
            predict_score(model, config, point, nearest_row)
        };
        outcomes.push((score, sampled_flags[i]));
    }

    model.apply_batch_age_end(times);
    outcomes
}

/// Single row via `process_batch` (incremental).
pub(crate) fn process_row(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    session: StreamSession,
) -> (f64, bool) {
    let batch_times = [session.last_batch_end_time, now];
    let mut outcomes = process_batch(
        model,
        config,
        &[point],
        &[now],
        None,
        fit_only,
        rng,
        &batch_times,
    );
    outcomes.pop().unwrap_or((0.0, false))
}

/// Single-point API wrapper.
pub(crate) fn process_row_with_session(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_index: i64,
    last_batch_end_time: f64,
) -> (f64, bool) {
    process_row(
        model,
        config,
        point,
        now,
        fit_only,
        rng,
        StreamSession {
            last_index,
            last_batch_end_time,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init::InitialModelSpec;
    use crate::search::{nearest_x, query_row, repair_nearest};
    use rand_chacha::rand_core::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    fn full_model(k: usize, n_features: usize) -> SdoStreamModel {
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        SdoStreamModel::from_initial(
            k,
            1,
            0.0,
            n_features,
            0.99,
            &InitialModelSpec::default(),
            &mut rng,
        )
        .unwrap()
    }

    #[test]
    fn fit_skips_removed_observer() {
        let mut model = full_model(2, 2);
        let obs0 = model
            .core
            .iter_active_nodes()
            .next()
            .map(|(idx, _)| idx)
            .unwrap();
        let nearest = vec![(obs0, 0.1), (obs0, 0.2)];
        model.replace(obs0, vec![5.0, 5.0], 1.0).unwrap();
        model.apply_fit_nearest(&nearest, &[0.0, 0.0], 1.0);
        assert!(!model.has_observer(obs0));
    }

    #[test]
    fn repair_drops_stale_observer() {
        let mut model = full_model(3, 2);
        let obs0 = model
            .core
            .iter_active_nodes()
            .next()
            .map(|(idx, _)| idx)
            .unwrap();
        let point = [0.0, 0.0];
        let mut nearest = vec![(obs0, 0.1)];
        model.replace(obs0, vec![5.0, 5.0], 1.0).unwrap();
        repair_nearest(&mut nearest, &model, &point, &[]);
        assert!(nearest.iter().all(|&(o, _)| model.has_observer(o)));
        assert!(!nearest.iter().any(|&(o, _)| o == obs0));
    }

    #[test]
    fn batch_new_observer_can_enter_other_row_nearest() {
        let mut model = full_model(5, 2);
        let config = SdoStreamConfig::new(5, 3, 0.0, 0, 1000.0, 2);
        let p0 = [0.0, 0.0];
        let p1 = [0.01, 0.01];
        let mut nearest0 = query_row(&model, &config, &p0);
        let mut nearest1 = query_row(&model, &config, &p1);

        let worst = model.worst_index(1.0).unwrap();
        let handle = model.replace(worst, p0.to_vec(), 1.0).unwrap();
        let new_obs = handle.observer_index;
        let batch_new = [new_obs];

        repair_nearest(&mut nearest0, &model, &p0, &batch_new);
        repair_nearest(&mut nearest1, &model, &p1, &batch_new);

        assert!(
            nearest1.iter().any(|&(o, _)| o == new_obs),
            "batch new observer should be incorporable into another row when closer"
        );
        let nx = nearest_x(&nearest1, config.x());
        assert!(nx.iter().any(|&(o, _)| o == new_obs) || nearest1[0].0 == new_obs);
    }
}
