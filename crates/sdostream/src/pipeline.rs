//! Batch pipeline: **query → sample/replace (batch) → repair nearest → fit → predict**.
//!
//! - Phase 1: kNN with `x` neighbors into `nearest`.
//! - Phase 2: after `sample_mask`, build a worst-first queue of length `m` (skip if `m == 0`);
//!   sample/replace; collect `batch_new` (not re-queued).
//! - Phase 3: repair each row's `nearest` (batch inserts, stale removal).
//! - Phase 4: `update_observations` uses `nearest_x`; requeries if `nearest` is short.
//! - Phase 5: after fit, `ensure_active_threshold_at`; score from repaired `nearest` when it has
//!   `m` actives, otherwise filtered live kNN (`knn_active(m)`).
//! - Phase 6: `update_age` updates theoretical `age` for all observers.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use rand::Rng;
use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;
use sdo::ObserverIndex;

use crate::complementarity::{
    complementarity_weight, observer_complementarity_weights, ComplementarityParams,
};
use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;
use crate::sampler::{batch_time, sample_count, sample_keys, sample_mask, sample_rank_key};
use crate::search::{query_point, repair, score};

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

/// Phase 2: replace next queued worst observer with `point` (caller already decided to sample).
///
/// New observers are not pushed back onto `worst_q`, so they cannot be re-replaced in this chunk.
/// Returns `None` when no replaceable observer remains in the queue (at most `k` replacements
/// per chunk; large `chunk_size` × `target_sampling_rate` can request more).
#[doc(hidden)]
pub fn replace(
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

/// Query kNN for each point.
#[doc(hidden)]
pub fn query(
    model: &SdoStreamModel,
    points: &[&[f64]],
    fit_only: bool,
    timings: &mut Option<&mut PhaseTimings>,
) -> Vec<Vec<(ObserverIndex, f64)>> {
    timed(timings, TimingBucket::Query, || {
        points
            .par_iter()
            .map(|&point| query_point(model, point, fit_only))
            .collect()
    })
}

/// Sample/replace mask: `true` if row should be sampled/replaced.
#[doc(hidden)]
pub fn mask(
    config: &SdoStreamConfig,
    timestamps: &[f64],
    last_batch_end_time: f64,
    weights: Option<&[f64]>,
    rng: &mut ChaCha8Rng,
    timings: &mut Option<&mut PhaseTimings>,
) -> Vec<bool> {
    let n = timestamps.len();
    timed(timings, TimingBucket::Rest, || {
        let dt = batch_time(last_batch_end_time, timestamps[n - 1]);
        sample_mask(n, config.target_sampling_rate, dt, weights, rng)
    })
}

/// Up to `limit` live observers, worst-first (normalized by `obs_count/age`) at `now` (batch replace queue).
#[doc(hidden)]
pub fn queue(
    model: &SdoStreamModel,
    chunk_end_time: f64,
    limit: usize,
    timings: &mut Option<&mut PhaseTimings>,
) -> VecDeque<ObserverIndex> {
    timed(timings, TimingBucket::Sort, || {
        model.observers_worst_first(chunk_end_time, limit).into()
    })
}

/// sample/replace each row with the next worst observer from `queue`.
#[doc(hidden)]
pub fn sample_replace(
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
        match replace(model, point, now, worst_q) {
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

/// Phase 2: complementarity-IPW or unweighted mask + replace.
pub fn sample(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    nearest: &mut [Vec<(ObserverIndex, f64)>],
    points: &[&[f64]],
    timestamps: &[f64],
    fit_only: bool,
    last_batch_end_time: f64,
    rng: &mut ChaCha8Rng,
    timings: &mut Option<&mut PhaseTimings>,
) -> (Vec<bool>, Vec<ObserverIndex>) {
    let result = if config.importance_weighted_sampling && !fit_only {
        sample_iterative_complementarity(
            model,
            config,
            nearest,
            points,
            timestamps,
            last_batch_end_time,
            rng,
            timings,
        )
    } else {
        let mut sampled_flags = mask(config, timestamps, last_batch_end_time, None, rng, timings);
        let n_sample = sampled_flags.iter().filter(|&&b| b).count();
        let sampled = if n_sample == 0 {
            Vec::new()
        } else {
            let mut worst_q = queue(model, timestamps[timestamps.len() - 1], n_sample, timings);
            timed(timings, TimingBucket::Rest, || {
                sample_replace(model, points, timestamps, &mut sampled_flags, &mut worst_q)
            })
        };
        (sampled_flags, sampled)
    };
    // Drop for_removal markers; hard-repair any nearest lists that broke during the batch.
    model.end_cutoff_sampling_batch();
    result
}

/// Repair each row's `nearest` (batch inserts, stale removal).
pub fn update(
    nearest: &mut [Vec<(ObserverIndex, f64)>],
    model: &SdoStreamModel,
    points: &[&[f64]],
    sampled: &[ObserverIndex],
) {
    nearest
        .par_iter_mut()
        .zip(points.par_iter())
        .for_each(|(nearest_row, &point)| {
            repair(nearest_row, model, point, sampled);
        });
}

/// Observe each row; optional complementarity-IPW hit weights (`w(o)`).
pub fn observe(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    nearest: &[Vec<(ObserverIndex, f64)>],
    points: &[&[f64]],
    timestamps: &[f64],
    fit_only: bool,
    timings: &mut Option<&mut PhaseTimings>,
) {
    let weighted = config.importance_weighted_observe && !fit_only;
    if weighted {
        model.refresh_density();
    }
    let observer_weights: Option<HashMap<ObserverIndex, f64>> = weighted
        .then(|| observer_complementarity_weights(model, config.neutral_ratio, config.max_weight));
    timed(timings, TimingBucket::Fit, || {
        for (nearest_row, (&point, &now)) in
            nearest.iter().zip(points.iter().zip(timestamps.iter()))
        {
            match observer_weights.as_ref() {
                Some(weights) => model.observe_with(nearest_row, point, now, fit_only, |obs| {
                    weights.get(&obs).copied().unwrap_or(1.0)
                }),
                None => model.observe(nearest_row, point, now, fit_only, 1.0),
            }
        }
    });
}

/// Predict each row's score.
pub fn predict(
    model: &mut SdoStreamModel,
    points: &[&[f64]],
    nearest: &[Vec<(ObserverIndex, f64)>],
    sampled_flags: Vec<bool>,
    fit_only: bool,
    chunk_end_time: f64,
) -> Vec<(f64, bool)> {
    if fit_only {
        return sampled_flags
            .into_iter()
            .map(|sampled| (0.0, sampled))
            .collect();
    }

    model.fit(chunk_end_time);
    points
        .par_iter()
        .zip(nearest.par_iter())
        .zip(sampled_flags.into_par_iter())
        .map(|((&point, nearest_row), sampled)| (score(nearest_row, model, point), sampled))
        .collect()
}

/// Run wall-clock timing into a [`PhaseTimings`] bucket (for external orchestrators).
#[doc(hidden)]
pub fn with_timing<T>(
    timings: &mut Option<&mut PhaseTimings>,
    rest: bool,
    f: impl FnOnce() -> T,
) -> T {
    if rest {
        timed(timings, TimingBucket::Rest, f)
    } else {
        f()
    }
}

/// Among `available`, pick index with lowest IPW key `s_i / w_i` (ties → smaller index).
fn pick_lowest_rank(
    available: &[usize],
    keys: &[f64],
    weight_of: impl Fn(usize) -> f64,
) -> Option<usize> {
    available.iter().copied().min_by(|&a, &b| {
        let ka = sample_rank_key(keys[a], Some(weight_of(a)));
        let kb = sample_rank_key(keys[b], Some(weight_of(b)));
        ka.partial_cmp(&kb)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.cmp(&b))
    })
}

/// Append up to `need` worst-first observers, excluding batch-new (not re-replaceable).
fn refill_worst_q(
    model: &SdoStreamModel,
    chunk_end_time: f64,
    need: usize,
    batch_new: &[ObserverIndex],
    worst_q: &mut VecDeque<ObserverIndex>,
    timings: &mut Option<&mut PhaseTimings>,
) {
    if need == 0 {
        return;
    }
    let exclude: HashSet<ObserverIndex> = batch_new.iter().copied().collect();
    let fetch = need.saturating_add(exclude.len());
    let candidates = timed(timings, TimingBucket::Sort, || {
        model.observers_worst_first(chunk_end_time, fetch)
    });
    let mut added = 0;
    for obs in candidates {
        if exclude.contains(&obs) || worst_q.iter().any(|&o| o == obs) {
            continue;
        }
        worst_q.push_back(obs);
        added += 1;
        if added >= need {
            break;
        }
    }
}

/// Refresh `w` only for unsampled rows (sampled weights are set to 1); redraw `l` on full `n`.
fn recompute_ipw_budget(
    model: &SdoStreamModel,
    nearest: &[Vec<(ObserverIndex, f64)>],
    sampled_flags: &[bool],
    config: &SdoStreamConfig,
    n: usize,
    dt: f64,
    w: &mut [f64],
    rng: &mut ChaCha8Rng,
    timings: &mut Option<&mut PhaseTimings>,
) -> usize {
    debug_assert_eq!(w.len(), n);
    debug_assert_eq!(nearest.len(), n);
    debug_assert_eq!(sampled_flags.len(), n);
    let params = ComplementarityParams::new(config.neutral_ratio, config.max_weight);
    for (i, neighbors) in nearest.iter().enumerate() {
        if !sampled_flags[i] {
            w[i] = complementarity_weight(neighbors, |obs| model.model_density(obs), params);
        } else {
            w[i] = 1.0;
        }
    }
    timed(timings, TimingBucket::Rest, || {
        sample_count(n, config.target_sampling_rate, dt, Some(w), rng)
    })
}

/// Iterative complementarity sampling: reuse query `nearest`, refresh `w`/`l` after each replace.
fn sample_iterative_complementarity(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    nearest: &mut [Vec<(ObserverIndex, f64)>],
    points: &[&[f64]],
    timestamps: &[f64],
    last_batch_end_time: f64,
    rng: &mut ChaCha8Rng,
    timings: &mut Option<&mut PhaseTimings>,
) -> (Vec<bool>, Vec<ObserverIndex>) {
    let n = points.len();
    let mut sampled_flags = vec![false; n];
    if n == 0 {
        return (sampled_flags, Vec::new());
    }

    let dt = batch_time(last_batch_end_time, timestamps[n - 1]);
    let t_end = timestamps[n - 1];
    // Same seed for every budget redraw; only unsampled weights/`p` may change `l`.
    let ipw_budget_seed = rng.gen::<u64>();
    let mut w = vec![0.0; n];
    model.refresh_density();
    let mut l = recompute_ipw_budget(
        model,
        nearest,
        &sampled_flags,
        config,
        n,
        dt,
        &mut w,
        &mut ChaCha8Rng::seed_from_u64(ipw_budget_seed),
        timings,
    );
    if l == 0 {
        return (sampled_flags, Vec::new());
    }

    let keys = sample_keys(n, rng);
    let mut available: Vec<usize> = (0..n).collect();
    let mut worst_q = queue(model, t_end, l, timings);
    let mut sampled = Vec::with_capacity(n);

    // `l` is redrawn after each replace; sampled `w` set to 1 if sampled; stop when remaining budget is 0.
    while l > sampled.len() {
        if available.is_empty() {
            break;
        }
        if worst_q.is_empty() {
            let need = l.saturating_sub(sampled.len());
            refill_worst_q(model, t_end, need, &sampled, &mut worst_q, timings);
            if worst_q.is_empty() {
                break;
            }
        }

        let i = pick_lowest_rank(&available, &keys, |idx| w[idx]).expect("available non-empty");

        match replace(model, points[i], timestamps[i], &mut worst_q) {
            Some(obs) => {
                available.retain(|&j| j != i);
                sampled_flags[i] = true;
                sampled.push(obs);
                update(nearest, model, points, &[obs]);
                // Nearest lists already updated incrementally in replace(); only re-read cutoffs.
                model.refresh_density();
                l = recompute_ipw_budget(
                    model,
                    nearest,
                    &sampled_flags,
                    config,
                    n,
                    dt,
                    &mut w,
                    &mut ChaCha8Rng::seed_from_u64(ipw_budget_seed),
                    timings,
                );
            }
            None => {
                // Queue drained of live observers; next iteration refills or stops.
                continue;
            }
        }
    }

    (sampled_flags, sampled)
}

/// Intermediate batch state after query → sample → repair → observe (before predict/age).
pub struct ProcessCore {
    pub nearest: Vec<Vec<(ObserverIndex, f64)>>,
    pub sampled_flags: Vec<bool>,
    pub sampled: Vec<ObserverIndex>,
}

/// Query → sample/replace → repair nearest → observe (optional IPW). No predict/age.
pub fn process_core(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    points: &[&[f64]],
    timestamps: &[f64],
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_batch_end_time: f64,
    mut timings: Option<&mut PhaseTimings>,
) -> ProcessCore {
    assert_eq!(points.len(), timestamps.len());
    let n = points.len();
    if n == 0 {
        return ProcessCore {
            nearest: Vec::new(),
            sampled_flags: Vec::new(),
            sampled: Vec::new(),
        };
    }

    model.fit(last_batch_end_time);
    let mut nearest = query(model, points, fit_only, &mut timings);

    let (sampled_flags, sampled) = sample(
        model,
        config,
        &mut nearest,
        points,
        timestamps,
        fit_only,
        last_batch_end_time,
        rng,
        &mut timings,
    );

    timed(&mut timings, TimingBucket::Rest, || {
        update(&mut nearest, model, points, &sampled);
    });

    observe(
        model,
        config,
        &nearest,
        points,
        timestamps,
        fit_only,
        &mut timings,
    );

    ProcessCore {
        nearest,
        sampled_flags,
        sampled,
    }
}

/// One batch of rows: query → sample/replace → repair → observe → fit → predict → age.
pub fn process(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    points: &[&[f64]],
    timestamps: &[f64],
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_batch_end_time: f64,
    mut timings: Option<&mut PhaseTimings>,
) -> Vec<(f64, bool)> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    let core = process_core(
        model,
        config,
        points,
        timestamps,
        fit_only,
        rng,
        last_batch_end_time,
        timings.as_deref_mut(),
    );
    timed(&mut timings, TimingBucket::Rest, || {
        let outcomes = predict(
            model,
            points,
            &core.nearest,
            core.sampled_flags,
            fit_only,
            timestamps[n - 1],
        );
        model.age(timestamps);
        outcomes
    })
}

/// Single row via `process_chunk` (incremental).
pub fn process_point(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    session: StreamSession,
) -> (f64, bool) {
    let mut outcomes = process(
        model,
        config,
        &[point],
        &[now],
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
    use crate::search::{query_point, repair};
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
        model.observe(&nearest, &[0.0, 0.0], 1.0, false, 1.0);
        assert!(!model.has_observer(obs0));
    }

    #[test]
    fn repair_drops_stale_observer() {
        let mut model = full_model(3, 2);
        let obs0 = model.core.iter_nodes().next().map(|(idx, _)| idx).unwrap();
        let point = [0.0, 0.0];
        let mut nearest = vec![(obs0, 0.1)];
        model.replace(obs0, vec![5.0, 5.0], 1.0).unwrap();
        repair(&mut nearest, &model, &point, &[]);
        assert!(nearest.iter().all(|&(o, _)| model.has_observer(o)));
        assert!(!nearest.iter().any(|&(o, _)| o == obs0));
    }

    #[test]
    fn batch_new_observer_can_enter_other_row_nearest() {
        let mut model = full_model(5, 2);
        let config = SdoStreamConfig::new(5, 3, 0.0, 0, 1000.0, 2);
        let p0 = [0.0, 0.0];
        let p1 = [0.01, 0.01];
        model.fit(0.0);
        let mut nearest0 = query_point(&model, &p0, false);
        let mut nearest1 = query_point(&model, &p1, false);

        let worst = model.worst_index(1.0).unwrap();
        let handle = model.replace(worst, p0.to_vec(), 1.0).unwrap();
        let new_obs = handle.observer_index;
        let batch_new = [new_obs];

        repair(&mut nearest0, &model, &p0, &batch_new);
        repair(&mut nearest1, &model, &p1, &batch_new);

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
        let mut worst_q: VecDeque<_> = model.observers_worst_first(now, original.len()).into();
        assert_eq!(worst_q.len(), original.len());

        let expected_first = *worst_q.front().unwrap();
        let new0 = replace(&mut model, &[0.0, 0.0], now, &mut worst_q).unwrap();
        let new1 = replace(&mut model, &[1.0, 1.0], now, &mut worst_q).unwrap();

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
        let mut worst_q: VecDeque<_> = model.observers_worst_first(now, model.len()).into();
        assert!(replace(&mut model, &[0.0, 0.0], now, &mut worst_q).is_some());
        assert!(replace(&mut model, &[1.0, 1.0], now, &mut worst_q).is_some());
        assert!(replace(&mut model, &[2.0, 2.0], now, &mut worst_q).is_none());
    }

    #[test]
    fn observers_worst_first_head_not_beaten_by_worst_index() {
        use crate::observer::observer_is_worse;

        let model = full_model(5, 2);
        let now = 0.0;
        let head = *model.observers_worst_first(now, 1).first().unwrap();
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
    fn observers_worst_first_limit_matches_full_prefix() {
        let model = full_model(5, 2);
        let now = 0.0;
        let full = model.observers_worst_first(now, model.len());
        assert!(model.observers_worst_first(now, 0).is_empty());
        for limit in 1..=full.len() {
            let partial = model.observers_worst_first(now, limit);
            assert_eq!(partial, full[..limit]);
        }
    }

    #[test]
    fn score_point_cached_falls_back_when_nearest_lacks_actives() {
        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};
        use crate::search::query_and_score;

        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0, 4.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![10.0, 9.0, 8.0, 1.0, 0.5]),
        };
        let config = SdoStreamConfig::new(5, 3, 0.4, 0, 10.0, 1).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.fit(0.0);

        let point = [0.25];
        let expected = query_and_score(&model, &point);
        let garbage_nearest = vec![(999, 0.0), (998, 1.0)];
        let via_cached = score(&garbage_nearest, &model, &point);
        assert!(
            (expected - via_cached).abs() < 1e-12,
            "cached score must fall back to filtered knn: {expected} vs {via_cached}"
        );

        let points: &[&[f64]] = &[&point];
        let timestamps = [1.0];
        let outcomes = process(
            &mut model,
            &config,
            points,
            &timestamps,
            false,
            &mut rng,
            0.0,
            None,
        );
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].0.is_finite());
    }
}
