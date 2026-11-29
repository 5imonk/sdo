//! Batch pipeline: **query → sample/replace → re-query (seeded) → observe → predict → age**.
//!
//! - Phase 1: kNN with `x` neighbors into `nearest`.
//! - Phase 2: optional complementarity weights `w(p)` from `nearest`, then parallel
//!   [`sample_mask`] (`l` ~ Binomial, keep lowest `s/w`); worst-first replace queue.
//! - Phase 3: after replaces, patch `nearest` via replace events (Layer C); full re-query
//!   only for rows that cannot be patched.
//! - Phase 4: observe uses fresh `nearest` (re-queries with seed if short).
//! - Phase 5: after fit, score from fresh `nearest` when it has `m` actives, else seeded
//!   `knn_active(m)`.
//! - Phase 6: `update_age` updates theoretical `age` for all observers.

use std::collections::{HashMap, VecDeque};

use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;
use sdo::ObserverIndex;
#[cfg(feature = "profile")]
use sdo::{maybe_profile_scope, SectionGuard, ProfileReport, ProfileSection};

use crate::complementarity::{
    observer_complementarity_weights, point_complementarity_weights_from_nearest,
};
use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;
use crate::sampler::{batch_time, sample_mask};
use crate::search::{query_point, requery_point_with_replaces, score, ReplaceEvent};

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
) -> Option<ReplaceEvent> {
    let worst = loop {
        let cand = worst_q.pop_front()?;
        if model.has_observer(cand) {
            break cand;
        }
    };
    let handle = model
        .replace(worst, point, now)
        .expect("replace with new coords");
    Some(ReplaceEvent {
        removed: worst,
        inserted: handle.observer_index,
    })
}

/// Query kNN for each point.
#[doc(hidden)]
pub fn query(
    model: &SdoStreamModel,
    points: &[&[f64]],
    fit_only: bool,
    #[cfg(feature = "profile")] report: &mut Option<&mut ProfileReport>,
) -> Vec<Vec<(ObserverIndex, f64)>> {
    let run = || {
        if points.len() <= 1 {
            points
                .iter()
                .map(|&point| {
                    #[cfg(feature = "profile")]
                    let _guard = SectionGuard::new(ProfileSection::Query);
                    query_point(model, point, fit_only, None)
                })
                .collect()
        } else {
            points
                .par_iter()
                .map(|&point| {
                    #[cfg(feature = "profile")]
                    let _guard = SectionGuard::new(ProfileSection::Query);
                    query_point(model, point, fit_only, None)
                })
                .collect()
        }
    };
    #[cfg(feature = "profile")]
    {
        maybe_profile_scope(ProfileSection::Query, report, run)
    }
    #[cfg(not(feature = "profile"))]
    {
        run()
    }
}

/// Sample/replace mask: `true` if row should be sampled/replaced.
#[doc(hidden)]
pub fn mask(
    config: &SdoStreamConfig,
    timestamps: &[f64],
    last_batch_end_time: f64,
    weights: Option<&[f64]>,
    rng: &mut ChaCha8Rng,
    #[cfg(feature = "profile")] report: &mut Option<&mut ProfileReport>,
) -> Vec<bool> {
    let n = timestamps.len();
    #[cfg(feature = "profile")]
    {
        maybe_profile_scope(ProfileSection::Sample, report, || {
            let dt = batch_time(last_batch_end_time, timestamps[n - 1]);
            sample_mask(n, config.target_sampling_rate, dt, weights, rng)
        })
    }
    #[cfg(not(feature = "profile"))]
    {
        let dt = batch_time(last_batch_end_time, timestamps[n - 1]);
        sample_mask(n, config.target_sampling_rate, dt, weights, rng)
    }
}

/// Up to `limit` live observers, worst-first (normalized by `obs_count/age`) at `now` (batch replace queue).
#[doc(hidden)]
pub fn queue(
    model: &SdoStreamModel,
    chunk_end_time: f64,
    limit: usize,
    #[cfg(feature = "profile")] report: &mut Option<&mut ProfileReport>,
) -> VecDeque<ObserverIndex> {
    let run = || model.observers_worst_first(chunk_end_time, limit).into();
    #[cfg(feature = "profile")]
    {
        maybe_profile_scope(ProfileSection::Sort, report, run)
    }
    #[cfg(not(feature = "profile"))]
    {
        run()
    }
}

/// sample/replace each row with the next worst observer from `queue`.
#[doc(hidden)]
pub fn sample_replace(
    model: &mut SdoStreamModel,
    points: &[&[f64]],
    timestamps: &[f64],
    sampled_flags: &mut [bool],
    worst_q: &mut VecDeque<ObserverIndex>,
) -> Vec<ReplaceEvent> {
    let mut sampled = Vec::new();
    for (i, (&point, &now)) in points.iter().zip(timestamps.iter()).enumerate() {
        if !sampled_flags[i] {
            continue;
        }
        match replace(model, point, now, worst_q) {
            Some(ev) => sampled.push(ev),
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

/// Phase 2: parallel sample/replace via [`mask`] / [`sample_mask`].
///
/// When [`SdoStreamConfig::importance_weighted_sampling`] is on (fit and predict):
/// 1. refresh density cutoffs,
/// 2. compute complementarity weights `w(p)` from query `nearest`,
/// 3. draw `l` and keep the `l` lowest keys `s_i / w_i`,
/// 4. replace worst observers for those rows,
/// 5. refresh density again (see TODO below on weight-change checks).
///
/// When the flag is off, step 2 is skipped (`weights = None` → unit IPW).
pub fn sample(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    nearest: &[Vec<(ObserverIndex, f64)>],
    points: &[&[f64]],
    timestamps: &[f64],
    _fit_only: bool,
    last_batch_end_time: f64,
    rng: &mut ChaCha8Rng,
    #[cfg(feature = "profile")] report: &mut Option<&mut ProfileReport>,
) -> (Vec<bool>, Vec<ReplaceEvent>) {
    // Optional IPW: density → w(p) from nearest (same path for fit and predict).
    let weights: Option<Vec<f64>> = if config.importance_weighted_sampling {
        #[cfg(feature = "profile")]
        {
            maybe_profile_scope(ProfileSection::Density, report, || {
                model.refresh_density();
            });
        }
        #[cfg(not(feature = "profile"))]
        {
            model.refresh_density();
        }
        #[cfg(feature = "profile")]
        let w = maybe_profile_scope(ProfileSection::Sample, report, || {
            point_complementarity_weights_from_nearest(
                model,
                nearest,
                config.neutral_ratio,
                config.max_weight,
                config.complementarity_ratio_agg,
            )
        });
        #[cfg(not(feature = "profile"))]
        let w = point_complementarity_weights_from_nearest(
            model,
            nearest,
            config.neutral_ratio,
            config.max_weight,
            config.complementarity_ratio_agg,
        );
        Some(w)
    } else {
        None
    };

    let mut sampled_flags = mask(
        config,
        timestamps,
        last_batch_end_time,
        weights.as_deref(),
        rng,
        #[cfg(feature = "profile")]
        report,
    );
    let n_sample = sampled_flags.iter().filter(|&&b| b).count();
    let sampled = if n_sample == 0 {
        Vec::new()
    } else {
        let mut worst_q = queue(
            model,
            timestamps[timestamps.len() - 1],
            n_sample,
            #[cfg(feature = "profile")]
            report,
        );
        #[cfg(feature = "profile")]
        {
            maybe_profile_scope(ProfileSection::Sample, report, || {
                sample_replace(model, points, timestamps, &mut sampled_flags, &mut worst_q)
            })
        }
        #[cfg(not(feature = "profile"))]
        {
            sample_replace(model, points, timestamps, &mut sampled_flags, &mut worst_q)
        }
    };

    if !sampled.is_empty() {
        // Keep density cache coherent after live-set changes from replace.
        #[cfg(feature = "profile")]
        {
            maybe_profile_scope(ProfileSection::Density, report, || {
                model.refresh_density();
            });
        }
        #[cfg(not(feature = "profile"))]
        {
            model.refresh_density();
        }
        // TODO: check whether w(p) for newly sampled points changed strongly after this
        // density refresh (and whether budget / selection should be revised). For now only
        // recompute all observer densities.
    }

    (sampled_flags, sampled)
}

/// Re-query each row's `nearest` after replaces: patch via [`ReplaceEvent`]s, full only on miss.
pub fn requery(
    nearest: &mut [Vec<(ObserverIndex, f64)>],
    model: &SdoStreamModel,
    points: &[&[f64]],
    fit_only: bool,
    replaces: &[ReplaceEvent],
    #[cfg(feature = "profile")] report: &mut Option<&mut ProfileReport>,
) {
    let run_row = |nearest_row: &mut Vec<(ObserverIndex, f64)>, point: &[f64]| {
        *nearest_row =
            requery_point_with_replaces(model, point, fit_only, nearest_row, replaces);
    };
    #[cfg(feature = "profile")]
    {
        maybe_profile_scope(ProfileSection::Requery, report, || {
            if points.len() <= 1 {
                for (nearest_row, &point) in nearest.iter_mut().zip(points.iter()) {
                    let _guard = SectionGuard::new(ProfileSection::Requery);
                    run_row(nearest_row, point);
                }
            } else {
                nearest
                    .par_iter_mut()
                    .zip(points.par_iter())
                    .for_each(|(nearest_row, &point)| {
                        let _guard = SectionGuard::new(ProfileSection::Requery);
                        run_row(nearest_row, point);
                    });
            }
        });
    }
    #[cfg(not(feature = "profile"))]
    {
        if points.len() <= 1 {
            for (nearest_row, &point) in nearest.iter_mut().zip(points.iter()) {
                run_row(nearest_row, point);
            }
        } else {
            nearest
                .par_iter_mut()
                .zip(points.par_iter())
                .for_each(|(nearest_row, &point)| {
                    run_row(nearest_row, point);
                });
        }
    }
}

/// Observe each row; optional complementarity-IPW hit weights (`w(o)`).
pub fn observe(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    nearest: &[Vec<(ObserverIndex, f64)>],
    points: &[&[f64]],
    timestamps: &[f64],
    fit_only: bool,
    #[cfg(feature = "profile")] report: &mut Option<&mut ProfileReport>,
) {
    let weighted = config.importance_weighted_observe && !fit_only;
    if weighted {
        #[cfg(feature = "profile")]
        {
            maybe_profile_scope(ProfileSection::Density, report, || {
                model.refresh_density();
            });
        }
        #[cfg(not(feature = "profile"))]
        {
            model.refresh_density();
        }
    }
    let observer_weights: Option<HashMap<ObserverIndex, f64>> = if weighted {
        let run = || {
            observer_complementarity_weights(
                model,
                config.neutral_ratio,
                config.max_weight,
                config.complementarity_ratio_agg,
            )
        };
        #[cfg(feature = "profile")]
        {
            Some(maybe_profile_scope(ProfileSection::Observe, report, run))
        }
        #[cfg(not(feature = "profile"))]
        {
            Some(run())
        }
    } else {
        None
    };

    #[cfg(feature = "profile")]
    {
        maybe_profile_scope(ProfileSection::Observe, report, || {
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
    #[cfg(not(feature = "profile"))]
    {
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
    }
}

/// Predict each row's score.
pub fn predict(
    model: &mut SdoStreamModel,
    points: &[&[f64]],
    nearest: &[Vec<(ObserverIndex, f64)>],
    sampled_flags: Vec<bool>,
    fit_only: bool,
    chunk_end_time: f64,
    #[cfg(feature = "profile")] report: &mut Option<&mut ProfileReport>,
) -> Vec<(f64, bool)> {
    if fit_only {
        return sampled_flags
            .into_iter()
            .map(|sampled| (0.0, sampled))
            .collect();
    }

    let run = || {
        model.fit(chunk_end_time);
        if points.len() <= 1 {
            points
                .iter()
                .zip(nearest.iter())
                .zip(sampled_flags.into_iter())
                .map(|((&point, nearest_row), sampled)| {
                    #[cfg(feature = "profile")]
                    let _guard = SectionGuard::new(ProfileSection::Predict);
                    (score(nearest_row, model, point), sampled)
                })
                .collect()
        } else {
            points
                .par_iter()
                .zip(nearest.par_iter())
                .zip(sampled_flags.into_par_iter())
                .map(|((&point, nearest_row), sampled)| {
                    #[cfg(feature = "profile")]
                    let _guard = SectionGuard::new(ProfileSection::Predict);
                    (score(nearest_row, model, point), sampled)
                })
                .collect()
        }
    };
    #[cfg(feature = "profile")]
    {
        maybe_profile_scope(ProfileSection::Predict, report, run)
    }
    #[cfg(not(feature = "profile"))]
    {
        run()
    }
}

/// Intermediate batch state after query → sample → requery → observe (before predict/age).
pub struct ProcessCore {
    pub nearest: Vec<Vec<(ObserverIndex, f64)>>,
    pub sampled_flags: Vec<bool>,
    /// Newly inserted observers (one per successful replace), in replace order.
    pub sampled: Vec<ObserverIndex>,
    /// Full replace events used for Layer-C nearest patching.
    pub replaces: Vec<ReplaceEvent>,
}

/// Query → sample/replace → seeded re-query → observe (optional IPW). No predict/age.
pub fn process_core(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    points: &[&[f64]],
    timestamps: &[f64],
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_batch_end_time: f64,
    #[cfg(feature = "profile")] mut report: Option<&mut ProfileReport>,
) -> ProcessCore {
    assert_eq!(points.len(), timestamps.len());
    let n = points.len();
    if n == 0 {
        return ProcessCore {
            nearest: Vec::new(),
            sampled_flags: Vec::new(),
            sampled: Vec::new(),
            replaces: Vec::new(),
        };
    }

    model.fit(last_batch_end_time);
    let mut nearest = query(
        model,
        points,
        fit_only,
        #[cfg(feature = "profile")]
        &mut report,
    );

    let (sampled_flags, replaces) = sample(
        model,
        config,
        &nearest,
        points,
        timestamps,
        fit_only,
        last_batch_end_time,
        rng,
        #[cfg(feature = "profile")]
        &mut report,
    );
    let sampled: Vec<ObserverIndex> = replaces.iter().map(|e| e.inserted).collect();

    // After any replace: warm active cutoff and patch/re-query nearest for observe/predict.
    if !replaces.is_empty() {
        model.fit(timestamps[n - 1]);
        requery(
            &mut nearest,
            model,
            points,
            fit_only,
            &replaces,
            #[cfg(feature = "profile")]
            &mut report,
        );
    }

    observe(
        model,
        config,
        &nearest,
        points,
        timestamps,
        fit_only,
        #[cfg(feature = "profile")]
        &mut report,
    );

    ProcessCore {
        nearest,
        sampled_flags,
        sampled,
        replaces,
    }
}

/// One batch of rows: query → sample/replace → requery → observe → fit → predict → age.
pub fn process(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    points: &[&[f64]],
    timestamps: &[f64],
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_batch_end_time: f64,
    #[cfg(feature = "profile")] mut report: Option<&mut ProfileReport>,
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
        #[cfg(feature = "profile")]
        report.as_deref_mut(),
    );
    let outcomes = predict(
        model,
        points,
        &core.nearest,
        core.sampled_flags,
        fit_only,
        timestamps[n - 1],
        #[cfg(feature = "profile")]
        &mut report,
    );
    #[cfg(feature = "profile")]
    {
        maybe_profile_scope(ProfileSection::Age, &mut report, || {
            model.age(timestamps);
        });
    }
    #[cfg(not(feature = "profile"))]
    {
        model.age(timestamps);
    }
    outcomes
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
        #[cfg(feature = "profile")]
        None,
    );
    outcomes.pop().unwrap_or((0.0, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SdoStreamConfig;
    use crate::search::{query_point, requery_point_with_replaces, try_patch_nearest};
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
        model.replace(obs0, &[5.0, 5.0], 1.0).unwrap();
        model.observe(&nearest, &[0.0, 0.0], 1.0, false, 1.0);
        assert!(!model.has_observer(obs0));
    }

    #[test]
    fn requery_drops_stale_observer() {
        let mut model = full_model(3, 2);
        let point = [0.0, 0.0];
        model.fit(0.0);
        let nearest = query_point(&model, &point, false, None);
        let stale = nearest[0].0;
        let handle = model.replace(stale, &[5.0, 5.0], 1.0).unwrap();
        model.fit(1.0);
        let ev = ReplaceEvent {
            removed: stale,
            inserted: handle.observer_index,
        };
        let refreshed = requery_point_with_replaces(&model, &point, false, &nearest, &[ev]);
        assert!(refreshed.iter().all(|&(o, _)| model.has_observer(o)));
        assert!(!refreshed.iter().any(|&(o, _)| o == stale));
    }

    #[test]
    fn requery_can_surface_new_observer() {
        let mut model = full_model(5, 2);
        let config = SdoStreamConfig::new(5, 3, 0.0, 0, 1000.0, 2);
        let p0 = [0.0, 0.0];
        let p1 = [0.01, 0.01];
        model.fit(0.0);
        let nearest1 = query_point(&model, &p1, false, None);

        let worst = model.worst_index(1.0).unwrap();
        let handle = model.replace(worst, &p0, 1.0).unwrap();
        let new_obs = handle.observer_index;
        model.fit(1.0);
        let ev = ReplaceEvent {
            removed: worst,
            inserted: new_obs,
        };
        let refreshed = requery_point_with_replaces(&model, &p1, false, &nearest1, &[ev]);

        assert!(
            refreshed.iter().any(|&(o, _)| o == new_obs),
            "seeded re-query should be able to surface the new observer"
        );
        let nx: Vec<_> = refreshed.iter().take(config.x()).copied().collect();
        assert!(nx.iter().any(|&(o, _)| o == new_obs) || refreshed[0].0 == new_obs);
    }

    #[test]
    fn patch_leaves_unaffected_row_intact() {
        let mut model = full_model(5, 2);
        model.fit(0.0);
        let far = [100.0, 100.0];
        let near = [0.0, 0.0];
        let nearest_far = query_point(&model, &far, true, None);
        let nearest_near = query_point(&model, &near, true, None);
        let worst = model.worst_index(1.0).unwrap();
        // Replace with a point near `near`, far from `far`.
        let handle = model.replace(worst, &[0.02, 0.02], 1.0).unwrap();
        model.fit(1.0);
        let ev = ReplaceEvent {
            removed: worst,
            inserted: handle.observer_index,
        };

        let mut patched_far = nearest_far.clone();
        let far_ok = try_patch_nearest(&mut patched_far, &model, &far, true, &[ev]);
        if far_ok && !nearest_far.iter().any(|&(o, _)| o == worst) {
            assert_eq!(patched_far, nearest_far);
        }

        let refreshed_near =
            requery_point_with_replaces(&model, &near, true, &nearest_near, &[ev]);
        assert!(refreshed_near.iter().all(|&(o, _)| model.has_observer(o)));
        assert!(!refreshed_near.iter().any(|&(o, _)| o == worst));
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

        assert!(!original.contains(&new0.inserted));
        assert!(!original.contains(&new1.inserted));
        assert_ne!(new0.inserted, new1.inserted);
        assert!(model.has_observer(new0.inserted));
        assert!(model.has_observer(new1.inserted));
        assert!(!model.has_observer(expected_first));
        assert_eq!(new0.removed, expected_first);
        assert!(!worst_q
            .iter()
            .any(|&o| o == new0.inserted || o == new1.inserted));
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
            #[cfg(feature = "profile")]
            None,
        );
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].0.is_finite());
    }
}
