//! Per-row pipeline: **predict → sample → fit** (order differs from legacy dSalmon).
//!
//! - Phase 1: one kNN query (`max(x, y)`), score + `nearest` for later fit.
//! - Phase 2: sampling via `preview_nearest_sum` (fade+1 without writing counts).
//! - Phase 3: count update from stored kNN; skips observers replaced in phase 2.

use rand::Rng;
use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;

use crate::batch::RowPredict;
use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;
use crate::search::{score_from_knn_or_fallback, stream_candidate_k};

/// Session state for sampling (dSalmon `last_*`).
#[derive(Debug, Clone, Copy)]
pub struct StreamSession {
    pub last_index: i64,
    pub last_added_index: i64,
    pub last_added_time: f64,
}

impl StreamSession {
    pub fn advance_after_row(&mut self, now: f64, sampled: bool) {
        if sampled {
            self.last_added_index = self.last_index;
            self.last_added_time = now;
        }
        self.last_index += 1;
    }
}

fn observations_sum_at(model: &SdoStreamModel, now: f64, use_cache: bool) -> f64 {
    if use_cache {
        model.observations_sum(now)
    } else {
        model.observations_sum_uncached(now)
    }
}

fn predict_from_knn(
    model: &SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    fit_only: bool,
    observations_sum: f64,
) -> RowPredict {
    if model.is_empty() {
        return RowPredict::empty();
    }

    let x = config.x();
    let y = stream_candidate_k(model);
    let need = x.max(y);
    let knn = model.knn(point, need);
    let nearest: Vec<_> = knn.iter().take(x).copied().collect();
    let preview_nearest_sum = model.preview_nearest_sum(&nearest, now);

    let score = if fit_only {
        0.0
    } else {
        score_from_knn_or_fallback(model, &knn, &nearest)
    };

    RowPredict {
        score,
        nearest,
        preview_nearest_sum,
        observations_sum,
    }
}

/// Phase 1: kNN + score (read-only model).
pub(crate) fn predict_row(
    model: &SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    fit_only: bool,
) -> RowPredict {
    let observations_sum = observations_sum_at(model, now, false);
    predict_from_knn(model, config, point, now, fit_only, observations_sum)
}

/// Phase 1 for a chunk (parallel over row indices, same model snapshot).
pub(crate) fn predict_chunk(
    model: &SdoStreamModel,
    config: &SdoStreamConfig,
    data: &[f64],
    n_cols: usize,
    row_indices: &[usize],
    times: &[f64],
    fit_only: bool,
) -> Vec<RowPredict> {
    row_indices
        .par_iter()
        .map(|&i| {
            let start = i * n_cols;
            let row = &data[start..start + n_cols];
            let now = times[i];
            predict_row(model, config, row, now, fit_only)
        })
        .collect()
}

/// Phase 2: sampling decision and model mutation. Returns whether the point was sampled.
pub(crate) fn sample_row(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    predict: &RowPredict,
    point: &[f64],
    now: f64,
    rng: &mut ChaCha8Rng,
    session: StreamSession,
) -> bool {
    let k = config.k();
    let sampling_prefactor = config.sampling_prefactor();

    if model.is_empty() {
        model
            .insert(point.to_vec(), now)
            .expect("first insert cannot duplicate key");
        return true;
    }

    let observations_sum = predict.observations_sum + predict.nearest.len() as f64;

    // P(sample) ∝ preview_nearest_sum * (now - last_added_time)
    //            / (observations_sum + |nearest|) / (last_index - last_added_index)
    let u: f64 = rng.gen();
    let add_as_observer = (u * observations_sum * (session.last_index - session.last_added_index) as f64)
        < (sampling_prefactor * predict.preview_nearest_sum * (now - session.last_added_time));

    if add_as_observer {
        if model.len() < k {
            model
                .insert(point.to_vec(), now)
                .expect("insert under capacity");
        } else {
            let worst = model
                .worst_index(now)
                .expect("non-empty model has worst observer");
            model
                .replace(worst, point.to_vec(), now)
                .expect("replace with new coords");
        }
        true
    } else {
        false
    }
}

/// One row: predict → sample → fit (incremental exact semantics).
pub(crate) fn process_row(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    session: StreamSession,
) -> (f64, bool) {
    if model.is_empty() {
        let sampled = sample_row(model, config, &RowPredict::empty(), point, now, rng, session);
        return (0.0, sampled);
    }

    let observations_sum = observations_sum_at(model, now, true);
    let predict = predict_from_knn(model, config, point, now, fit_only, observations_sum);
    let sampled = sample_row(model, config, &predict, point, now, rng, session);

    if !fit_only {
        model.apply_fit_nearest(&predict.nearest, now);
    }

    (predict.score, sampled)
}

/// Single-point API wrapper (predict → sample → fit).
pub(crate) fn process_row_with_session(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_index: i64,
    last_added_index: i64,
    last_added_time: f64,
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
            last_added_index,
            last_added_time,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_skips_removed_observer() {
        let mut model = SdoStreamModel::new_empty(2, 1, 0.0, 2, 0.99);
        let h0 = model.insert(vec![0.0, 0.0], 0.0).unwrap();
        let _h1 = model.insert(vec![10.0, 10.0], 0.0).unwrap();
        let obs0 = h0.observer_index;
        let nearest = vec![(obs0, 0.1)];
        model.replace(obs0, vec![5.0, 5.0], 1.0).unwrap();
        model.apply_fit_nearest(&nearest, 1.0);
        assert!(!model.has_observer(obs0));
    }
}
