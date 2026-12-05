//! Batch pipeline: **query → sample/replace → observe → predict → age**.
//!
//! - Phase 1: live kNN with `x` neighbors into `nearest`.
//! - Phase 2: sequential sample/replace — draw keys `s_i` once, budget `l ~ Binomial`.
//!   [`SampleRepair::Full`] patches live `nearest` for every row, lazily refreshes dirty `w(p)`,
//!   and redraws `l`. [`SampleRepair::Candidate`] refreshes `w` only for the current winner when
//!   a new observer would enter its start nearest. [`SampleRepair::Frozen`] keeps the initial `w`.
//! - Phase 3: observe uses live `nearest` ([`SampleRepair::Full`] from `sample`, otherwise one `requery`).
//! - Phase 4: after fit, score filters actives from `nearest` when ≥ `m`, else seeded
//!   `knn_active(m)`.
//! - Phase 5: `update_age` updates theoretical `age` for all observers.

use std::collections::{HashMap, VecDeque};

use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;
use sdo::ObserverIndex;
#[cfg(feature = "profile")]
use sdo::{maybe_profile_scope, ProfileReport, ProfileSection, SectionGuard};

use crate::complementarity::{
    complementarity_weight, observer_complementarity_weights, ComplementarityParams,
};
use crate::config::{SampleRepair, SdoStreamConfig};
use crate::model::SdoStreamModel;
use crate::sampler::{batch_time, sample_count, sample_keys, sample_mask, sample_rank_key};
use crate::search::{
    query_point, requery_point, requery_point_with_replaces, score, try_patch_nearest,
    OutlierScores, ReplaceEvent,
};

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
    let (handle, affected) = model
        .replace(worst, point, now)
        .expect("replace with new coords");
    Some(ReplaceEvent {
        removed: worst,
        inserted: handle.observer_index,
        affected,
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

/// Whether `inserted` should enter a live `nearest` list (len < x or d ≤ k-th).
fn inserted_should_enter_nearest(
    model: &SdoStreamModel,
    point: &[f64],
    nearest: &[(ObserverIndex, f64)],
    inserted: ObserverIndex,
) -> bool {
    let x = model.x();
    if nearest.len() < x {
        return true;
    }
    let Some(d) = model.distance_point_to_observer(point, inserted) else {
        return true; // treat as structural update / force patch path
    };
    nearest
        .get(x.saturating_sub(1))
        .map(|(_, kd)| d <= *kd)
        .unwrap_or(true)
}

fn nearest_contains(nearest: &[(ObserverIndex, f64)], obs: ObserverIndex) -> bool {
    nearest.iter().any(|&(o, _)| o == obs)
}

fn nearest_intersects_affected(
    nearest: &[(ObserverIndex, f64)],
    affected: &[ObserverIndex],
) -> bool {
    nearest
        .iter()
        .any(|&(o, _)| affected.iter().any(|&a| a == o))
}

/// Apply one replace to a live working `nearest` for `w(p)`.
///
/// - **Removed in list:** patch (drop + maybe insert); full seeded requery only if patch fails
///   (e.g. list shorter than `x`).
/// - **Inserted closer than k-th:** local sorted insert / drop farthest — no full requery.
/// - **Otherwise:** leave `nearest` unchanged (density-only dirty for `w`).
///
/// Returns `true` if the neighbor list was structurally updated.
fn apply_event_to_nearest_w(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    model: &SdoStreamModel,
    point: &[f64],
    ev: &ReplaceEvent,
) -> bool {
    let had_removed = nearest_contains(nearest, ev.removed);
    let should_enter = inserted_should_enter_nearest(model, point, nearest, ev.inserted);
    if !had_removed && !should_enter {
        return false;
    }
    if had_removed {
        let prev = nearest.clone();
        if !try_patch_nearest(nearest, model, point, true, std::slice::from_ref(ev)) {
            *nearest = requery_point(model, point, true, &prev);
        }
        return true;
    }
    // Insert-only: local Layer-C patch (live include).
    let _ = try_patch_nearest(nearest, model, point, true, std::slice::from_ref(ev));
    true
}

fn complementarity_w_mut(
    model: &mut SdoStreamModel,
    neighbors: &[(ObserverIndex, f64)],
    params: ComplementarityParams,
) -> f64 {
    complementarity_weight(neighbors, |obs| model.ensure_model_density(obs), params)
}

/// Whether `inserted` would enter the chunk-start nearest list (len < x or d ≤ k-th).
fn inserted_would_enter_start(
    model: &SdoStreamModel,
    point: &[f64],
    start: &[(ObserverIndex, f64)],
    inserted: ObserverIndex,
) -> bool {
    let x = model.x();
    if start.len() < x {
        return true;
    }
    let Some(d) = model.distance_point_to_observer(point, inserted) else {
        return true;
    };
    start
        .get(x.saturating_sub(1))
        .map(|(_, kd)| d <= *kd)
        .unwrap_or(true)
}

/// `w(p)` for one row after applying every replace so far to its start nearest.
fn w_after_replaces(
    model: &mut SdoStreamModel,
    point: &[f64],
    start: &[(ObserverIndex, f64)],
    replaces: &[ReplaceEvent],
    params: ComplementarityParams,
) -> f64 {
    let mut row = start.to_vec();
    if !try_patch_nearest(&mut row, model, point, true, replaces) {
        row = requery_point(model, point, true, start);
    }
    complementarity_w_mut(model, &row, params)
}

/// Phase 2: sequential sample/replace with optional lazy IPW `w(p)` refresh.
///
/// 1. Draw per-row keys `s_i` once; optionally warm density and compute initial `w(p)`.
/// 2. Snapshot the RNG for the budget; `l ~ Binomial(n, p(mean(w)))`.
/// 3. While `l - sampled > 0`: pick lowest `s/w` and replace.
///    [`SampleRepair::Full`] refreshes dirty weights, patches every live `nearest`, and
///    redraws `l` (usually `l' = l`).
///    [`SampleRepair::Candidate`] recomputes `w` only for the current winner when an observer
///    inserted earlier in this chunk would enter that row's start nearest, then re-ranks.
///    [`SampleRepair::Frozen`] never updates `w` or `l`.
///
/// Returns `(sampled_flags, replaces, nearest_w)`. For [`SampleRepair::Full`] the lists are
/// live and ready for observe. Otherwise they are the chunk-start query; [`process_core`]
/// runs one `requery` before observe.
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
) -> (Vec<bool>, Vec<ReplaceEvent>, Vec<Vec<(ObserverIndex, f64)>>) {
    let n = points.len();
    if n == 0 {
        return (Vec::new(), Vec::new(), Vec::new());
    }
    let dt = batch_time(last_batch_end_time, timestamps[n - 1]);
    let ipw = config.importance_weighted_sampling;
    let params = ComplementarityParams::new(
        config.neutral_ratio,
        config.max_weight,
        config.complementarity_ratio_agg,
    );

    let repair = config.sample_repair;
    // Full patches this copy after every replace. Candidate/Frozen leave the start query;
    // process_core requeries once before observe.
    let mut nearest_w = nearest.to_vec();
    let mut dirty = vec![false; n];
    let mut w = vec![1.0; n];

    if ipw {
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
        for i in 0..n {
            w[i] = complementarity_w_mut(model, &nearest_w[i], params);
        }
    }

    let s = sample_keys(n, rng);
    let budget_template = rng.clone();
    let mut budget_rng = budget_template.clone();
    let mut l = sample_count(
        n,
        config.target_sampling_rate,
        dt,
        if ipw { Some(&w) } else { None },
        &mut budget_rng,
    );

    let mut sampled_flags = vec![false; n];
    let mut replaces = Vec::new();
    let mut sampled_count = 0usize;

    if l == 0 {
        return (sampled_flags, replaces, nearest_w);
    }

    let mut worst_q = queue(
        model,
        timestamps[n - 1],
        model.k(),
        #[cfg(feature = "profile")]
        report,
    );

    let run_loop = |model: &mut SdoStreamModel,
                    nearest_w: &mut [Vec<(ObserverIndex, f64)>],
                    dirty: &mut [bool],
                    w: &mut [f64],
                    sampled_flags: &mut [bool],
                    replaces: &mut Vec<ReplaceEvent>,
                    sampled_count: &mut usize,
                    l: &mut usize,
                    worst_q: &mut VecDeque<ObserverIndex>| {
        let pick_best = |sampled_flags: &[bool], w: &[f64]| -> Option<usize> {
            let mut best_i: Option<usize> = None;
            let mut best_key = f64::INFINITY;
            for i in 0..n {
                if sampled_flags[i] {
                    continue;
                }
                let key = sample_rank_key(s[i], if ipw { Some(w[i]) } else { None });
                if key < best_key || (key == best_key && best_i.map(|j| i < j).unwrap_or(true)) {
                    best_key = key;
                    best_i = Some(i);
                }
            }
            best_i
        };

        while *sampled_count < *l {
            let i_star = if repair == SampleRepair::Candidate && ipw {
                // w stays at the start value unless this winner's start nearest would
                // admit an observer inserted earlier in the chunk. Then recompute once
                // and re-rank. No density-only dirty, no l redraw.
                let mut settled = vec![false; n];
                loop {
                    let Some(i) = pick_best(sampled_flags, w) else {
                        break None;
                    };
                    if replaces.is_empty() || settled[i] {
                        break Some(i);
                    }
                    let near = replaces.iter().any(|ev| {
                        inserted_would_enter_start(model, points[i], &nearest[i], ev.inserted)
                    });
                    if !near {
                        break Some(i);
                    }
                    w[i] = w_after_replaces(model, points[i], &nearest[i], replaces, params);
                    settled[i] = true;
                }
            } else {
                if repair == SampleRepair::Full && ipw {
                    for i in 0..n {
                        if sampled_flags[i] || !dirty[i] {
                            continue;
                        }
                        w[i] = complementarity_w_mut(model, &nearest_w[i], params);
                        dirty[i] = false;
                    }
                }
                pick_best(sampled_flags, w)
            };
            let Some(i_star) = i_star else {
                break;
            };

            let Some(ev) = replace(model, points[i_star], timestamps[i_star], worst_q) else {
                break;
            };

            sampled_flags[i_star] = true;
            *sampled_count += 1;
            dirty[i_star] = false;

            if repair == SampleRepair::Full {
                for i in 0..n {
                    let nearest_changed =
                        apply_event_to_nearest_w(&mut nearest_w[i], model, points[i], &ev);
                    if ipw && !sampled_flags[i] {
                        let density_dirty =
                            nearest_intersects_affected(&nearest_w[i], &ev.affected);
                        if nearest_changed || density_dirty {
                            dirty[i] = true;
                        }
                    }
                }

                let mut br = budget_template.clone();
                *l = sample_count(
                    n,
                    config.target_sampling_rate,
                    dt,
                    if ipw { Some(&*w) } else { None },
                    &mut br,
                );
            }

            replaces.push(ev);
        }
    };

    #[cfg(feature = "profile")]
    {
        maybe_profile_scope(ProfileSection::Sample, report, || {
            run_loop(
                model,
                &mut nearest_w,
                &mut dirty,
                &mut w,
                &mut sampled_flags,
                &mut replaces,
                &mut sampled_count,
                &mut l,
                &mut worst_q,
            );
        });
    }
    #[cfg(not(feature = "profile"))]
    {
        run_loop(
            model,
            &mut nearest_w,
            &mut dirty,
            &mut w,
            &mut sampled_flags,
            &mut replaces,
            &mut sampled_count,
            &mut l,
            &mut worst_q,
        );
    }

    (sampled_flags, replaces, nearest_w)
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
        *nearest_row = requery_point_with_replaces(model, point, fit_only, nearest_row, replaces);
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
) -> Vec<(OutlierScores, bool)> {
    if fit_only {
        return sampled_flags
            .into_iter()
            .map(|sampled| (OutlierScores::EMPTY, sampled))
            .collect();
    }

    let run = || {
        model.fit(chunk_end_time);
        if model.outlier_settings().mode != crate::config::OutlierScoreMode::Absolute {
            model.ensure_active_outlier_cutoffs();
        }
        let mode = model.outlier_settings().mode;
        if points.len() <= 1 {
            points
                .iter()
                .zip(nearest.iter())
                .zip(sampled_flags.into_iter())
                .map(|((&point, nearest_row), sampled)| {
                    #[cfg(feature = "profile")]
                    let _guard = SectionGuard::new(ProfileSection::Predict);
                    (score(nearest_row, model, point).masked(mode), sampled)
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
                    (score(nearest_row, model, point).masked(mode), sampled)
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

/// Query → sample/replace → observe (optional IPW). No predict/age.
///
/// [`SampleRepair::Candidate`] and [`SampleRepair::Frozen`] run one seeded `requery`
/// after sampling so observe sees live neighbors. [`SampleRepair::Full`] already
/// maintained those lists inside `sample`.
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
    // Live x-NN for sampling IPW and observe; predict filters actives from this list.
    let nearest_q = query(
        model,
        points,
        true,
        #[cfg(feature = "profile")]
        &mut report,
    );

    let (sampled_flags, replaces, mut nearest) = sample(
        model,
        config,
        &nearest_q,
        points,
        timestamps,
        fit_only,
        last_batch_end_time,
        rng,
        #[cfg(feature = "profile")]
        &mut report,
    );
    if config.sample_repair != SampleRepair::Full {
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
    let sampled: Vec<ObserverIndex> = replaces.iter().map(|e| e.inserted).collect();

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

/// One batch of rows: query → sample/replace → observe → fit → predict → age.
pub fn process(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    points: &[&[f64]],
    timestamps: &[f64],
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_batch_end_time: f64,
    #[cfg(feature = "profile")] mut report: Option<&mut ProfileReport>,
) -> Vec<(OutlierScores, bool)> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    model.set_outlier_settings(crate::model::OutlierSettings::from_config(config));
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
) -> (OutlierScores, bool) {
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
    outcomes.pop().unwrap_or((OutlierScores::EMPTY, false))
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
        let _ = model.replace(obs0, &[5.0, 5.0], 1.0).unwrap();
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
        let (handle, affected) = model.replace(stale, &[5.0, 5.0], 1.0).unwrap();
        model.fit(1.0);
        let ev = ReplaceEvent {
            removed: stale,
            inserted: handle.observer_index,
            affected,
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
        let (handle, affected) = model.replace(worst, &p0, 1.0).unwrap();
        let new_obs = handle.observer_index;
        model.fit(1.0);
        let ev = ReplaceEvent {
            removed: worst,
            inserted: new_obs,
            affected,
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
        let (handle, affected) = model.replace(worst, &[0.02, 0.02], 1.0).unwrap();
        model.fit(1.0);
        let ev = ReplaceEvent {
            removed: worst,
            inserted: handle.observer_index,
            affected,
        };

        let mut patched_far = nearest_far.clone();
        let far_ok = try_patch_nearest(&mut patched_far, &model, &far, true, &[ev.clone()]);
        if far_ok && !nearest_far.iter().any(|&(o, _)| o == worst) {
            assert_eq!(patched_far, nearest_far);
        }

        let refreshed_near = requery_point_with_replaces(&model, &near, true, &nearest_near, &[ev]);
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
            (expected.absolute.unwrap() - via_cached.absolute.unwrap()).abs() < 1e-12,
            "cached score must fall back to filtered knn: {expected:?} vs {via_cached:?}"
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
        assert!(outcomes[0].0.absolute.unwrap().is_finite());
    }

    #[test]
    fn replace_returns_rknn_affected() {
        let mut model = full_model(4, 1);
        let worst = model.worst_index(1.0).unwrap();
        let (handle, affected) = model.replace(worst, &[0.5], 1.0).unwrap();
        assert!(affected.contains(&handle.observer_index));
        assert!(!affected.is_empty());
    }

    #[test]
    fn sample_budget_never_exceeds_l_or_k() {
        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};

        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamConfig::new(4, 1, 0.0, 0, 100.0, 1)
            .with_initial(initial)
            .with_importance_weighted_sampling(true)
            .with_target_sampling_rate(100.0);
        let mut rng = ChaCha8Rng::seed_from_u64(7);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.fit(0.0);

        let p0 = [5.0f64];
        let p1 = [5.05];
        let p2 = [6.0];
        let points: &[&[f64]] = &[&p0, &p1, &p2];
        let nearest: Vec<_> = points
            .iter()
            .map(|p| query_point(&model, p, true, None))
            .collect();
        let ts = [1.0, 1.0, 1.0];
        let (flags, replaces, nearest_w) = sample(
            &mut model,
            &config,
            &nearest,
            points,
            &ts,
            true,
            0.0,
            &mut rng,
            #[cfg(feature = "profile")]
            &mut None,
        );
        let n_flag = flags.iter().filter(|&&b| b).count();
        assert_eq!(n_flag, replaces.len());
        assert!(replaces.len() <= config.k());
        assert!(replaces.len() <= points.len());
        for row in &nearest_w {
            for &(obs, _) in row {
                assert!(
                    model.has_observer(obs),
                    "nearest_w must not keep removed obs"
                );
            }
        }
        for ev in &replaces {
            for row in &nearest_w {
                assert!(!row.iter().any(|&(o, _)| o == ev.removed));
            }
        }
    }

    #[test]
    fn lazy_w_refresh_path_drops_nearby_gap_after_replace() {
        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};

        // Same geometry as clust gap test: after replace at p0, p1's complementarity falls
        // when nearest is live-patched and densities are ensured lazily.
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamConfig::new(4, 1, 0.0, 0, 10.0, 1)
            .with_initial(initial)
            .with_importance_weighted_sampling(true);
        let params = ComplementarityParams::new(
            config.neutral_ratio,
            config.max_weight,
            config.complementarity_ratio_agg,
        );
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.fit(0.0);
        model.refresh_density();

        let p0 = [5.0f64];
        let p1 = [5.05];
        let mut nearest1 = query_point(&model, &p1, true, None);
        let w_before = complementarity_w_mut(&mut model, &nearest1, params);

        let mut worst_q: VecDeque<_> = model.observers_worst_first(0.0, 1).into();
        let ev = replace(&mut model, &p0, 0.0, &mut worst_q).expect("replace");
        assert!(apply_event_to_nearest_w(&mut nearest1, &model, &p1, &ev));

        let w_after = complementarity_w_mut(&mut model, &nearest1, params);
        assert!(
            w_after < w_before,
            "nearby gap must demote after lazy refresh: before={w_before} after={w_after}"
        );
    }

    #[test]
    fn density_only_dirty_leaves_nearest_list_intact() {
        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};

        // Far point whose nearest does not contain the replaced observer and is not
        // close enough for the insert — only possible dirty is density via affected.
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 30.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamConfig::new(4, 1, 0.0, 0, 10.0, 1)
            .with_initial(initial)
            .with_importance_weighted_sampling(true);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.fit(0.0);

        let far = [100.0f64];
        let mut nearest_far = query_point(&model, &far, true, None);
        let before = nearest_far.clone();
        let near_obs = model
            .observer_indices()
            .into_iter()
            .find(|&o| model.coords(o).map(|c| c[0].abs() < 1e-9).unwrap_or(false))
            .unwrap();
        // Replace a blob observer far from `far`.
        let (handle, affected) = model.replace(near_obs, &[0.05], 1.0).unwrap();
        let ev = ReplaceEvent {
            removed: near_obs,
            inserted: handle.observer_index,
            affected,
        };
        assert!(
            !nearest_contains(&nearest_far, ev.removed),
            "far nearest should not contain replaced blob obs"
        );
        let changed = apply_event_to_nearest_w(&mut nearest_far, &model, &far, &ev);
        assert!(
            !changed,
            "density-only / unrelated row must not rewrite nearest_w"
        );
        assert_eq!(nearest_far, before);
    }

    #[test]
    fn sequential_sample_does_not_resample_frozen_row() {
        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};

        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        // Saturate budget so every row is a candidate; each row still at most once.
        let config = SdoStreamConfig::new(4, 1, 0.0, 0, 100.0, 1)
            .with_initial(initial)
            .with_importance_weighted_sampling(true)
            .with_target_sampling_rate(100.0);
        let mut rng = ChaCha8Rng::seed_from_u64(3);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.fit(0.0);
        let pts = [[5.0], [5.05], [5.1], [5.15]];
        let points: Vec<&[f64]> = pts.iter().map(|p| p.as_slice()).collect();
        let nearest: Vec<_> = points
            .iter()
            .map(|p| query_point(&model, p, true, None))
            .collect();
        let ts = [1.0, 1.0, 1.0, 1.0];
        let (flags, replaces, _nearest_w) = sample(
            &mut model,
            &config,
            &nearest,
            &points,
            &ts,
            true,
            0.0,
            &mut rng,
            #[cfg(feature = "profile")]
            &mut None,
        );
        let n_sampled = flags.iter().filter(|&&b| b).count();
        assert_eq!(n_sampled, replaces.len());
        assert!(n_sampled <= config.k());
        // Each row at most once (flags are per-index booleans).
        assert_eq!(flags.len(), pts.len());
    }

    fn gap_config(repair: SampleRepair) -> SdoStreamConfig {
        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        SdoStreamConfig::new(4, 1, 0.0, 0, 100.0, 1)
            .with_initial(initial)
            .with_importance_weighted_sampling(true)
            .with_target_sampling_rate(100.0)
            .with_sample_repair(repair)
    }

    fn replace_order(
        model: &SdoStreamModel,
        replaces: &[ReplaceEvent],
        points: &[&[f64]],
    ) -> Vec<usize> {
        replaces
            .iter()
            .map(|ev| {
                let coord = model.coords(ev.inserted).unwrap()[0];
                points
                    .iter()
                    .position(|p| (p[0] - coord).abs() < 1e-9)
                    .expect("inserted coord matches a batch point")
            })
            .collect()
    }

    #[test]
    fn candidate_skips_nearby_winner_when_refreshed_w_loses() {
        use crate::sampler::{sample_keys, sample_rank_key};

        let pts = [[5.0f64], [5.05], [-10.0]];
        let points: Vec<&[f64]> = pts.iter().map(|p| p.as_slice()).collect();
        let ts = [1.0, 1.0, 1.0];

        let mut demoted = false;
        for seed in 0..48u64 {
            let config = gap_config(SampleRepair::Candidate);
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
            model.fit(0.0);
            let nearest: Vec<_> = points
                .iter()
                .map(|p| query_point(&model, p, true, None))
                .collect();
            let params = ComplementarityParams::new(
                config.neutral_ratio,
                config.max_weight,
                config.complementarity_ratio_agg,
            );
            model.refresh_density();
            let w0: Vec<f64> = nearest
                .iter()
                .map(|row| complementarity_w_mut(&mut model, row, params))
                .collect();
            let mut probe = rng.clone();
            let s = sample_keys(points.len(), &mut probe);
            let mut order: Vec<usize> = (0..points.len()).collect();
            order.sort_by(|&a, &b| {
                sample_rank_key(s[a], Some(w0[a]))
                    .partial_cmp(&sample_rank_key(s[b], Some(w0[b])))
                    .unwrap()
                    .then(a.cmp(&b))
            });

            let mut sample_rng = rng.clone();
            let (_flags, replaces, nearest_out) = sample(
                &mut model,
                &config,
                &nearest,
                &points,
                &ts,
                true,
                0.0,
                &mut sample_rng,
                #[cfg(feature = "profile")]
                &mut None,
            );
            assert_eq!(
                nearest_out, nearest,
                "candidate must not eager-patch nearest"
            );
            if replaces.len() < 2 {
                continue;
            }
            let got = replace_order(&model, &replaces, &points);
            assert_eq!(got[0], order[0], "first pick uses the start weights");
            if got[1] != order[1] {
                let skipped = order[1];
                assert!(
                    inserted_would_enter_start(
                        &model,
                        points[skipped],
                        &nearest[skipped],
                        replaces[0].inserted,
                    ),
                    "a demoted row must have been near the previous insert"
                );
                let w_new = w_after_replaces(
                    &mut model,
                    points[skipped],
                    &nearest[skipped],
                    &replaces[..1],
                    params,
                );
                let chosen = got[1];
                assert!(
                    sample_rank_key(s[chosen], Some(w0[chosen]))
                        <= sample_rank_key(s[skipped], Some(w_new)),
                    "chosen row must rank at least as well as the refreshed skipped row"
                );
                demoted = true;
                break;
            }
        }
        assert!(
            demoted,
            "expected at least one seed where candidate re-ranks"
        );
    }

    #[test]
    fn frozen_keeps_initial_rank_and_start_nearest() {
        use crate::sampler::{sample_keys, sample_rank_key};

        let config = gap_config(SampleRepair::Frozen);
        let pts = [[5.0f64], [5.05], [-10.0]];
        let points: Vec<&[f64]> = pts.iter().map(|p| p.as_slice()).collect();
        let ts = [1.0, 1.0, 1.0];
        let mut rng = ChaCha8Rng::seed_from_u64(4);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.fit(0.0);
        let nearest: Vec<_> = points
            .iter()
            .map(|p| query_point(&model, p, true, None))
            .collect();
        let params = ComplementarityParams::new(
            config.neutral_ratio,
            config.max_weight,
            config.complementarity_ratio_agg,
        );
        model.refresh_density();
        let w0: Vec<f64> = nearest
            .iter()
            .map(|row| complementarity_w_mut(&mut model, row, params))
            .collect();
        let mut probe = rng.clone();
        let s = sample_keys(points.len(), &mut probe);
        let mut expect: Vec<usize> = (0..points.len()).collect();
        expect.sort_by(|&a, &b| {
            sample_rank_key(s[a], Some(w0[a]))
                .partial_cmp(&sample_rank_key(s[b], Some(w0[b])))
                .unwrap()
                .then(a.cmp(&b))
        });

        let (_flags, replaces, nearest_out) = sample(
            &mut model,
            &config,
            &nearest,
            &points,
            &ts,
            true,
            0.0,
            &mut rng,
            #[cfg(feature = "profile")]
            &mut None,
        );
        assert_eq!(nearest_out, nearest);
        assert!(
            replaces.len() >= 2,
            "high rate should replace more than once"
        );
        assert_eq!(replace_order(&model, &replaces, &points), expect);
    }

    #[test]
    fn deferred_requery_includes_new_observer_for_unsampled_neighbor() {
        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};

        for repair in [SampleRepair::Candidate, SampleRepair::Frozen] {
            let initial = InitialModelSpec {
                points: InitialPoints::Given(vec![0.0]),
                t0: 0.0,
                counts: InitialCounts::Given(vec![1.0]),
            };
            let config = SdoStreamConfig::new(1, 1, 0.0, 0, 100.0, 1)
                .with_initial(initial)
                .with_importance_weighted_sampling(true)
                .with_target_sampling_rate(100.0)
                .with_sample_repair(repair);
            let mut rng = ChaCha8Rng::seed_from_u64(2);
            let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
            let a = [5.0f64];
            let b = [5.05];
            let points: &[&[f64]] = &[&a, &b];
            let ts = [1.0, 1.0];
            let core = process_core(
                &mut model,
                &config,
                points,
                &ts,
                true,
                &mut rng,
                0.0,
                #[cfg(feature = "profile")]
                None,
            );
            assert_eq!(core.replaces.len(), 1, "k = 1 allows a single replace");
            let inserted = core.replaces[0].inserted;
            let other = core
                .sampled_flags
                .iter()
                .position(|f| !f)
                .expect("the second row stays unsampled");
            assert!(
                core.nearest[other].iter().any(|&(o, _)| o == inserted),
                "requery must surface the new observer on the nearby unsampled row ({repair:?})"
            );
        }
    }

    fn assert_nearest_eq(
        got: &[(ObserverIndex, f64)],
        expected: &[(ObserverIndex, f64)],
        tol: f64,
    ) {
        assert_eq!(
            got.len(),
            expected.len(),
            "nearest len: got={got:?} expected={expected:?}"
        );
        for (i, (&(go, gd), &(eo, ed))) in got.iter().zip(expected.iter()).enumerate() {
            assert_eq!(
                go, eo,
                "obs mismatch at {i}: got={got:?} expected={expected:?}"
            );
            assert!(
                (gd - ed).abs() < tol,
                "dist mismatch at {i}: {gd} vs {ed} (tol={tol})"
            );
        }
    }

    #[test]
    fn incremental_nearest_w_matches_full_live_knn_after_sample() {
        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};

        // Blob observers + gap batch points so replaces remove-from-list and/or insert-closer.
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.05, 0.1, 0.15, 0.2, 0.25]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamConfig::new(6, 2, 0.0, 0, 100.0, 1)
            .with_initial(initial)
            .with_importance_weighted_sampling(true)
            .with_target_sampling_rate(100.0);
        let mut rng = ChaCha8Rng::seed_from_u64(11);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.fit(0.0);

        let a = [10.0f64];
        let b = [10.02];
        let c = [0.12]; // near blob — likely remove/insert against blob neighbors
        let points: &[&[f64]] = &[&a, &b, &c];
        let nearest0: Vec<_> = points
            .iter()
            .map(|p| query_point(&model, p, true, None))
            .collect();
        let ts = [1.0, 1.0, 1.0];
        let (flags, replaces, nearest_inc) = sample(
            &mut model,
            &config,
            &nearest0,
            points,
            &ts,
            true,
            0.0,
            &mut rng,
            #[cfg(feature = "profile")]
            &mut None,
        );
        assert!(
            !replaces.is_empty(),
            "need at least one replace for parity check; flags={flags:?}"
        );

        // ε-aware reference: fresh live knn after the same mutations.
        for (i, &point) in points.iter().enumerate() {
            let full = query_point(&model, point, true, None);
            assert_nearest_eq(&nearest_inc[i], &full, 1e-12);
            for &(obs, d_inc) in &nearest_inc[i] {
                let d_tree = model
                    .distance_point_to_observer(point, obs)
                    .expect("live observer distance");
                assert!(
                    (d_inc - d_tree).abs() < 1e-12,
                    "incremental dist must match distance_point_to_observer (ε): {d_inc} vs {d_tree}"
                );
            }
        }
    }

    #[test]
    fn ensure_model_density_warms_after_selective_invalidate() {
        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};

        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 30.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![3.0, 2.0, 1.0]),
        };
        let config = SdoStreamConfig::new(3, 1, 0.0, 0, 10.0, 1)
            .with_initial(initial)
            .with_importance_weighted_sampling(true);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.refresh_density();
        let far = model
            .observer_indices()
            .into_iter()
            .find(|&o| {
                model
                    .coords(o)
                    .map(|c| (c[0] - 30.0).abs() < 1e-9)
                    .unwrap_or(false)
            })
            .unwrap();
        let near = model
            .observer_indices()
            .into_iter()
            .find(|&o| model.coords(o).map(|c| c[0].abs() < 1e-9).unwrap_or(false))
            .unwrap();
        let before = model.density_cache().unwrap().cached_density(far).unwrap();
        let (_h, affected) = model.replace(near, &[0.5], 1.0).unwrap();
        assert!(
            model.density_cache().unwrap().cached_density(far) == Some(before),
            "unrelated far density stays warm"
        );
        // Affected observers are cold until ensure.
        for &o in &affected {
            if model.has_observer(o) {
                let cached = model.density_cache().unwrap().cached_density(o);
                assert!(
                    cached.is_none(),
                    "affected {o} should be cold, got {cached:?}"
                );
                let warmed = model.ensure_model_density(o);
                assert!(warmed.is_some());
                assert!(model.density_cache().unwrap().cached_density(o).is_some());
            }
        }
    }
}
