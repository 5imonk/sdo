// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Phase 2: sequential sample/replace with optional lazy IPW `w(p)` refresh.
//!
//! 1. Draw per-row keys `s_i` once; optionally warm density and compute initial `w(p)`.
//! 2. Snapshot the RNG for the budget; `l ~ Binomial(n, p(mean(w)))`.
//! 3. While `l - sampled > 0`: pick lowest `s/w` and replace.
//!    [`SampleRepair::Full`] refreshes dirty weights, patches every live `nearest`, and
//!    redraws `l` (usually `l' = l`).
//!    [`SampleRepair::Candidate`] recomputes `w` only for the current winner when an observer
//!    inserted earlier in the chunk would enter that row's start nearest, then re-ranks.
//!    [`SampleRepair::Frozen`] never updates `w` or `l`.

use std::collections::VecDeque;

use rand_chacha::ChaCha8Rng;
use sdo::ObserverIndex;
#[cfg(feature = "profile")]
use sdo::{maybe_profile_scope, ProfileReport, ProfileSection};

use crate::complementarity::{complementarity_weight, ComplementarityParams};
use crate::config::{SampleRepair, SdoStreamConfig};
use crate::model::SdoStreamModel;
use crate::pipeline::query::{nearest_contains, nearest_intersects_affected};
use crate::sampler::{batch_time, sample_count, sample_keys, sample_rank_key};
use crate::search::{requery_point, try_patch_nearest, ReplaceEvent};

/// Phase 2: replace next queued worst observer with `point` (caller already decided to sample).
///
/// New observers are not pushed back onto `worst_q`, so they cannot be re-replaced in this chunk.
/// Returns `None` when no replaceable observer remains in the queue (at most `k` replacements
/// per chunk; large `chunk_size` × `target_sampling_rate` can request more).
pub(crate) fn replace(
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

/// Up to `limit` live observers, worst-first (normalized by `obs_count/age`) at `now` (batch replace queue).
pub(crate) fn queue(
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

/// Whether `inserted` would enter the chunk-start nearest list (len < x or d ≤ k-th).
pub(crate) fn inserted_would_enter_start(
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

/// Apply one replace to a live working `nearest` for `w(p)`.
///
/// - **Removed in list:** list shorter than `x` → patch fails → full seeded live requery.
/// - **Inserted closer than k-th:** local sorted insert / drop farthest — no full requery.
/// - **Otherwise:** leave `nearest` unchanged (density-only dirty for `w`).
///
/// Returns `true` if the neighbor list was structurally updated.
pub(crate) fn apply_event_to_nearest_w(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    model: &SdoStreamModel,
    point: &[f64],
    ev: &ReplaceEvent,
) -> bool {
    let had_removed = nearest_contains(nearest, ev.removed);
    let should_enter = inserted_would_enter_start(model, point, nearest, ev.inserted);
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

/// Sampling weight `w(p)` via the stream density cache.
pub(crate) fn complementarity_w_mut(
    model: &mut SdoStreamModel,
    neighbors: &[(ObserverIndex, f64)],
    params: ComplementarityParams,
) -> f64 {
    complementarity_weight(neighbors, |obs| model.ensure_model_density(obs), params)
}

/// `w(p)` for one row after applying every replace so far to its start nearest.
pub(crate) fn w_after_replaces(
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
/// Returns `(sampled_flags, replaces, nearest_w)`. For [`SampleRepair::Full`] the lists are
/// live and ready for observe. Otherwise they are the chunk-start query; [`process_core`]
/// runs one `requery` before observe.
#[allow(clippy::type_complexity)]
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
    let params = config.sample_complementarity_params();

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
