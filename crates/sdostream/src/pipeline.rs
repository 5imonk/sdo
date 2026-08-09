//! Batch pipeline: **query → sample/replace (batch) → repair nearest → fit → predict**.
//!
//! - Phase 1: kNN with `y = max(x, candidate_k)` into `nearest` (or `x` when active tree is on).
//! - Phase 2: worst-first queue at chunk end time; sample/replace; collect `batch_new` (not re-queued).
//! - Phase 3: repair each row's `nearest` (batch inserts, stale removal).
//! - Phase 4: `update_observations` uses `nearest_x`; requeries if `nearest` is short.
//! - Phase 5: after fit, `ensure_active_threshold`; score via `knn_active(m)` when the active
//!   M-Tree is maintained, otherwise from repaired `nearest` (with live requery fallback).
//! - Phase 6: `update_age` updates theoretical `age` for all observers.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;
use sdo::ObserverIndex;

use crate::batch::RowQuery;
use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;
use crate::sampler::{batch_time, sample_mask};
use crate::search::{query_row, score_point, score_point_cached, update_nearest};

/// Wall-clock accumulators for parallel-learn phase attribution (profiling).
#[derive(Debug, Default, Clone)]
pub struct PhaseTimings {
    pub query: Duration,
    pub sort: Duration,
    pub fit: Duration,
    pub rest: Duration,
}

impl PhaseTimings {
    pub fn total(&self) -> Duration {
        self.query + self.sort + self.fit + self.rest
    }
}

#[derive(Clone, Copy)]
enum TimingBucket {
    Query,
    Sort,
    Fit,
    Rest,
}

fn timed<T>(
    timings: &mut Option<&mut PhaseTimings>,
    bucket: TimingBucket,
    f: impl FnOnce() -> T,
) -> T {
    let start = timings.is_some().then(Instant::now);
    let out = f();
    if let (Some(t), Some(t0)) = (timings.as_deref_mut(), start) {
        let dt = t0.elapsed();
        match bucket {
            TimingBucket::Query => t.query += dt,
            TimingBucket::Sort => t.sort += dt,
            TimingBucket::Fit => t.fit += dt,
            TimingBucket::Rest => t.rest += dt,
        }
    }
    out
}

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
/// Returns `None` when no replaceable observer remains in the queue (at most `k` replacements
/// per chunk; large `chunk_size` × `target_sampling_rate` can request more).
pub(crate) fn sample_and_replace(
    model: &mut SdoStreamModel,
    point: &[f64],
    now: f64,
    worst_q: &mut VecDeque<ObserverIndex>,
) -> Option<ObserverIndex> {
    let worst = loop {
        let cand = worst_q.pop_front()?;
        if model.has_observer(cand) {
            break cand;
        }
    };
    let handle = model
        .replace(worst, point.to_vec(), now)
        .expect("replace with new coords");
    Some(handle.observer_index)
}

fn phase_query(
    model: &SdoStreamModel,
    config: &SdoStreamConfig,
    points: &[&[f64]],
    precomputed_queries: Option<Vec<RowQuery>>,
    timings: &mut Option<&mut PhaseTimings>,
) -> Vec<Vec<(ObserverIndex, f64)>> {
    let n = points.len();
    match precomputed_queries {
        Some(queries) => {
            assert_eq!(queries.len(), n);
            queries.into_iter().map(|q| q.nearest).collect()
        }
        None => timed(timings, TimingBucket::Query, || {
            points
                .par_iter()
                .map(|&point| query_row(model, config, point))
                .collect()
        }),
    }
}

fn phase_sample_mask(
    n: usize,
    config: &SdoStreamConfig,
    timestamps: &[f64],
    last_batch_end_time: f64,
    rng: &mut ChaCha8Rng,
    timings: &mut Option<&mut PhaseTimings>,
) -> Vec<bool> {
    timed(timings, TimingBucket::Rest, || {
        let dt = batch_time(last_batch_end_time, timestamps[n - 1]);
        sample_mask(n, config.target_sampling_rate, dt, None, rng)
    })
}

fn phase_worst_queue(
    model: &SdoStreamModel,
    chunk_end_time: f64,
    timings: &mut Option<&mut PhaseTimings>,
) -> VecDeque<ObserverIndex> {
    timed(timings, TimingBucket::Sort, || {
        model.observers_worst_first(chunk_end_time).into()
    })
}

fn phase_sample_replace(
    model: &mut SdoStreamModel,
    points: &[&[f64]],
    timestamps: &[f64],
    sampled_flags: &mut [bool],
    worst_q: &mut VecDeque<ObserverIndex>,
) -> Vec<ObserverIndex> {
    let mut sampled = Vec::new();
    for (i, (&point, &now)) in points.iter().zip(timestamps.iter()).enumerate() {
        if !sampled_flags[i] {
            continue;
        }
        match sample_and_replace(model, point, now, worst_q) {
            Some(obs) => sampled.push(obs),
            None => {
                for flag in &mut sampled_flags[i..] {
                    *flag = false;
                }
                break;
            }
        }
    }
    sampled
}

fn phase_repair_nearest(
    nearest: &mut [Vec<(ObserverIndex, f64)>],
    model: &SdoStreamModel,
    points: &[&[f64]],
    sampled: &[ObserverIndex],
) {
    nearest
        .par_iter_mut()
        .zip(points.par_iter())
        .for_each(|(nearest_row, &point)| {
            update_nearest(nearest_row, model, point, sampled);
        });
}

fn phase_fit(
    model: &mut SdoStreamModel,
    nearest: &[Vec<(ObserverIndex, f64)>],
    points: &[&[f64]],
    timestamps: &[f64],
    timings: &mut Option<&mut PhaseTimings>,
) {
    timed(timings, TimingBucket::Fit, || {
        for (nearest_row, (&point, &now)) in
            nearest.iter().zip(points.iter().zip(timestamps.iter()))
        {
            model.update_observations(nearest_row, point, now);
        }
    });
}

fn phase_predict(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    points: &[&[f64]],
    nearest: &[Vec<(ObserverIndex, f64)>],
    sampled_flags: Vec<bool>,
    fit_only: bool,
) -> Vec<(f64, bool)> {
    if fit_only {
        return sampled_flags
            .into_iter()
            .map(|sampled| (0.0, sampled))
            .collect();
    }

    model.ensure_active_threshold();
    if model.maintain_active_tree() {
        points
            .par_iter()
            .zip(sampled_flags.into_par_iter())
            .map(|(&point, sampled)| (score_point(model, config, point), sampled))
            .collect()
    } else {
        points
            .par_iter()
            .zip(nearest.par_iter())
            .zip(sampled_flags.into_par_iter())
            .map(|((&point, nearest_row), sampled)| {
                (
                    score_point_cached(model, config, point, nearest_row),
                    sampled,
                )
            })
            .collect()
    }
}

/// One batch of rows: query → sample/replace → repair → fit → predict → age.
pub(crate) fn process_chunk(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    points: &[&[f64]],
    timestamps: &[f64],
    precomputed_queries: Option<Vec<RowQuery>>,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_batch_end_time: f64,
    mut timings: Option<&mut PhaseTimings>,
) -> Vec<(f64, bool)> {
    assert_eq!(points.len(), timestamps.len());
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }

    let mut nearest = phase_query(model, config, points, precomputed_queries, &mut timings);

    let mut sampled_flags = phase_sample_mask(
        n,
        config,
        timestamps,
        last_batch_end_time,
        rng,
        &mut timings,
    );

    let mut worst_q = phase_worst_queue(model, timestamps[n - 1], &mut timings);

    timed(&mut timings, TimingBucket::Rest, || {
        let sampled =
            phase_sample_replace(model, points, timestamps, &mut sampled_flags, &mut worst_q);
        phase_repair_nearest(&mut nearest, model, points, &sampled);
    });

    phase_fit(model, &nearest, points, timestamps, &mut timings);

    timed(&mut timings, TimingBucket::Rest, || {
        let outcomes = phase_predict(model, config, points, &nearest, sampled_flags, fit_only);
        model.update_age(timestamps);
        outcomes
    })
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
        None,
    );
    outcomes.pop().unwrap_or((0.0, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SdoStreamConfig;
    use crate::search::{query_row, update_nearest};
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
        model.update_observations(&nearest, &[0.0, 0.0], 1.0);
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
        let nx: Vec<_> = nearest1.iter().take(config.x()).copied().collect();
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
        let new0 = sample_and_replace(&mut model, &[0.0, 0.0], now, &mut worst_q).unwrap();
        let new1 = sample_and_replace(&mut model, &[1.0, 1.0], now, &mut worst_q).unwrap();

        assert!(!original.contains(&new0));
        assert!(!original.contains(&new1));
        assert_ne!(new0, new1);
        assert!(model.has_observer(new0));
        assert!(model.has_observer(new1));
        assert!(!model.has_observer(expected_first));
        assert!(!worst_q.iter().any(|&o| o == new0 || o == new1));
    }

    #[test]
    fn sample_stops_when_worst_queue_empty() {
        let mut model = full_model(2, 2);
        let now = 1.0;
        let mut worst_q: VecDeque<_> = model.observers_worst_first(now).into();
        assert!(sample_and_replace(&mut model, &[0.0, 0.0], now, &mut worst_q).is_some());
        assert!(sample_and_replace(&mut model, &[1.0, 1.0], now, &mut worst_q).is_some());
        assert!(sample_and_replace(&mut model, &[2.0, 2.0], now, &mut worst_q).is_none());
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

    #[test]
    fn predict_with_active_tree_ignores_nearest() {
        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};
        use crate::search::score_point;

        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0, 4.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![10.0, 9.0, 8.0, 1.0, 0.5]),
        };
        let config = SdoStreamConfig::new(5, 3, 0.4, 0, 10.0, 1)
            .with_initial(initial)
            .with_maintain_active_tree(true);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.ensure_active_threshold();

        let point = [0.25];
        let expected = score_point(&model, &config, &point);
        let garbage_nearest = vec![(999, 0.0), (998, 1.0)];
        let via_score_point = score_point_cached(&model, &config, &point, &garbage_nearest);
        assert!(
            (expected - via_score_point).abs() < 1e-12,
            "active-tree predict must ignore nearest: {expected} vs {via_score_point}"
        );

        let points: &[&[f64]] = &[&point];
        let timestamps = [1.0];
        let outcomes = process_chunk(
            &mut model,
            &config,
            points,
            &timestamps,
            None,
            false,
            &mut rng,
            0.0,
            None,
        );
        // After fit, scores may change; ensure path completes and uses active tree (no panic).
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].0.is_finite());
    }
}
