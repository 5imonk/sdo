//! Batch pipeline: **query → sample/replace (batch) → repair nearest → fit → predict**.
//!
//! - Phase 1: kNN with `y = max(x, candidate_k)` into `nearest`.
//! - Phase 2: worst-first queue at chunk end time; sample/replace; collect `batch_new` (not re-queued).
//! - Phase 3: repair each row's `nearest` (batch inserts, stale removal).
//! - Phase 4: `update_model_fit` uses `nearest_x`; requeries if `nearest` is short.
//! - Phase 5: ensure active threshold once, then score with active `nearest(m)` if `>= m`.
//! - Phase 6: `apply_batch_age_end` updates theoretical `age` for all observers.

use std::collections::VecDeque;

use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;
use sdo::ObserverIndex;

use crate::batch::RowQuery;
use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;
use crate::sampler::{batch_time, sample_mask};
use crate::search::{predict_score_cached, query_row, update_nearest};

/// Session state for batch timing and row index.
#[derive(Debug, Clone, Copy)]
pub struct StreamSession {
    pub last_index: i64,
    pub last_batch_end_time: f64,
}

impl StreamSession {
    pub fn advance(&mut self, last_time: f64, n_rows: usize) {
        self.last_batch_end_time = last_time;
        self.last_index += n_rows as i64;
    }

    pub fn advance_point(&mut self, now: f64) {
        self.advance(now, 1);
    }
}

/// Phase 1: kNN query (read-only model).
pub(crate) fn query_point(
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
            query_point(model, config, row)
        })
        .collect()
}

/// Phase 2: replace next queued worst observer with `point` (caller already decided to sample).
///
/// New observers are not pushed back onto `worst_q`, so they cannot be re-replaced in this chunk.
pub(crate) fn replace_sampled_point(
    model: &mut SdoStreamModel,
    point: &[f64],
    now: f64,
    worst_q: &mut VecDeque<ObserverIndex>,
) -> ObserverIndex {
    let worst = loop {
        let cand = worst_q
            .pop_front()
            .expect("worst queue exhausted before sampling finished");
        if model.has_observer(cand) {
            break cand;
        }
    };
    let handle = model
        .replace(worst, point.to_vec(), now)
        .expect("replace with new coords");
    handle.observer_index
}

/// One batch of rows: query (or use precomputed) → sample all → repair all → fit → predict.
pub(crate) fn process_chunk(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    points: &[&[f64]],
    timestamps: &[f64],
    precomputed_queries: Option<Vec<RowQuery>>,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_batch_end_time: f64,
) -> Vec<(f64, bool)> {
    assert_eq!(points.len(), timestamps.len());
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
            .par_iter()
            .map(|&point| query_row(model, config, point))
            .collect(),
    };

    let dt = batch_time(last_batch_end_time, timestamps[n - 1]);
    let sampled_flags = sample_mask(n, config.target_sampling_rate, dt, None, rng);

    let mut worst_q: VecDeque<ObserverIndex> =
        model.observers_worst_first(timestamps[n - 1]).into();
    let mut batch_new = Vec::new();
    for (i, (&point, &now)) in points.iter().zip(timestamps.iter()).enumerate() {
        if sampled_flags[i] {
            let obs = replace_sampled_point(model, point, now, &mut worst_q);
            batch_new.push(obs);
        }
    }

    // Update the nearest list for each row/point in parallel.
    nearest
        .par_iter_mut()
        .zip(points.par_iter())
        .for_each(|(nearest_row, &point)| {
            update_nearest(nearest_row, model, point, &batch_new);
        });

    for (nearest_row, (&point, &now)) in nearest.iter().zip(points.iter().zip(timestamps.iter())) {
        model.update_model_fit(nearest_row, point, now);
    }

    let outcomes: Vec<(f64, bool)> = if fit_only {
        sampled_flags
            .into_iter()
            .map(|sampled| (0.0, sampled))
            .collect()
    } else {
        model.ensure_active_threshold();
        points
            .par_iter()
            .zip(nearest.par_iter())
            .zip(sampled_flags.into_par_iter())
            .map(|((&point, nearest_row), sampled)| {
                (
                    predict_score_cached(model, config, point, nearest_row),
                    sampled,
                )
            })
            .collect()
    };

    model.update_age(timestamps);
    outcomes
}

/// Single row via `process_chunk` (incremental).
pub(crate) fn process_point(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    session: StreamSession,
) -> (f64, bool) {
    let mut outcomes = process_chunk(
        model,
        config,
        &[point],
        &[now],
        None,
        fit_only,
        rng,
        session.last_batch_end_time,
    );
    outcomes.pop().unwrap_or((0.0, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SdoStreamConfig;
    use crate::search::{nearest_x, query_row, update_nearest};
    use rand_chacha::rand_core::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    fn full_model(k: usize, n_features: usize) -> SdoStreamModel {
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let config = SdoStreamConfig::new(k, 1, 0.0, 0, -1.0 / 0.99_f64.ln(), n_features);
        SdoStreamModel::from_initial(&config, &mut rng).unwrap()
    }

    #[test]
    fn fit_skips_removed_observer() {
        let mut model = full_model(2, 2);
        let obs0 = model.core.iter_nodes().next().map(|(idx, _)| idx).unwrap();
        let nearest = vec![(obs0, 0.1), (obs0, 0.2)];
        model.replace(obs0, vec![5.0, 5.0], 1.0).unwrap();
        model.update_model_fit(&nearest, &[0.0, 0.0], 1.0);
        assert!(!model.has_observer(obs0));
    }

    #[test]
    fn repair_drops_stale_observer() {
        let mut model = full_model(3, 2);
        let obs0 = model.core.iter_nodes().next().map(|(idx, _)| idx).unwrap();
        let point = [0.0, 0.0];
        let mut nearest = vec![(obs0, 0.1)];
        model.replace(obs0, vec![5.0, 5.0], 1.0).unwrap();
        update_nearest(&mut nearest, &model, &point, &[]);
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

        update_nearest(&mut nearest0, &model, &p0, &batch_new);
        update_nearest(&mut nearest1, &model, &p1, &batch_new);

        assert!(
            nearest1.iter().any(|&(o, _)| o == new_obs),
            "batch new observer should be incorporable into another row when closer"
        );
        let nx = nearest_x(&nearest1, config.x());
        assert!(nx.iter().any(|&(o, _)| o == new_obs) || nearest1[0].0 == new_obs);
    }

    #[test]
    fn chunk_replacements_skip_newly_inserted() {
        let mut model = full_model(5, 2);
        let now = 1.0;
        let original: Vec<_> = model.stream_observer_indices().collect();
        let mut worst_q: VecDeque<_> = model.observers_worst_first(now).into();
        assert_eq!(worst_q.len(), original.len());

        let expected_first = *worst_q.front().unwrap();
        let new0 = replace_sampled_point(&mut model, &[0.0, 0.0], now, &mut worst_q);
        let new1 = replace_sampled_point(&mut model, &[1.0, 1.0], now, &mut worst_q);

        assert!(!original.contains(&new0));
        assert!(!original.contains(&new1));
        assert_ne!(new0, new1);
        assert!(model.has_observer(new0));
        assert!(model.has_observer(new1));
        assert!(!model.has_observer(expected_first));
        assert!(!worst_q.iter().any(|&o| o == new0 || o == new1));
    }

    #[test]
    fn observers_worst_first_head_not_beaten_by_worst_index() {
        use crate::observer::observer_is_worse;

        let model = full_model(5, 2);
        let now = 0.0;
        let head = *model.observers_worst_first(now).first().unwrap();
        let wi = model.worst_index(now).unwrap();
        assert!(!observer_is_worse(
            &model.core,
            &model.stream_meta,
            wi,
            head,
            model.fading(),
            now,
        ));
    }
}
