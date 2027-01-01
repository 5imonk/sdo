// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Batch pipeline: **query → sample/replace → observe → predict → age**.
//!
//! The pipeline is split into phase-specific modules:
//! - [`query`] — Phase 1: live kNN
//! - [`sample`] — Phase 2: sequential sample/replace with optional IPW
//! - [`requery`] — Phase 2.5: re-query after replaces
//! - [`observe`] — Phase 3: observe hits
//! - [`predict`] — Phase 4: score each row
//! - [`core`] — `ProcessCore` + `process_core` (query → sample → observe)
//! - [`batch`] — `process`, `process_point`, `StreamSession` (entry points)

mod batch;
mod core;
mod observe;
mod predict;
mod query;
mod requery;
mod sample;

pub use batch::{process, process_point, StreamSession};
pub use core::{process_core, ProcessCore};
pub use observe::observe;
pub use predict::predict;
pub use requery::requery;
pub use sample::sample;

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::query::nearest_contains;
    use super::sample::{
        apply_event_to_nearest_w, complementarity_w_mut, inserted_would_enter_start, replace,
        w_after_replaces,
    };
    use super::*;
    use crate::config::{SampleRepair, SdoStreamConfig};
    use crate::model::SdoStreamModel;
    use crate::search::{
        query_point, requery_point_with_replaces, score, try_patch_nearest, ReplaceEvent,
    };
    use rand_chacha::rand_core::SeedableRng;
    use rand_chacha::ChaCha8Rng;
    use sdo::ObserverIndex;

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
        let params = config.sample_complementarity_params();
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
            let params = config.sample_complementarity_params();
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
        let params = config.sample_complementarity_params();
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

    /// Learn (`fit_only = false`) must requery Candidate/Frozen live after sample,
    /// including the Rayon path (`n > 1`) with a cold Active-Cutoff after replace.
    #[test]
    fn learn_requery_is_live_after_candidate_or_frozen_replace() {
        use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};

        for repair in [SampleRepair::Candidate, SampleRepair::Frozen] {
            // Panic + new observer: same geometry as the deferred fit_only test.
            {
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
                    false,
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
                    "learn requery must surface the new observer on the nearby unsampled row ({repair:?})"
                );
            }

            // Live vs Active: rho > 0 leaves idle observers in live x-NN.
            {
                let initial = InitialModelSpec {
                    points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3]),
                    t0: 0.0,
                    counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
                };
                let config = SdoStreamConfig::new(4, 3, 0.5, 0, 100.0, 1)
                    .with_initial(initial)
                    .with_importance_weighted_sampling(true)
                    .with_target_sampling_rate(100.0)
                    .with_sample_repair(repair);
                let mut rng = ChaCha8Rng::seed_from_u64(7);
                let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
                let a = [0.15f64];
                let b = [5.0];
                let c = [5.05];
                let points: &[&[f64]] = &[&a, &b, &c];
                let ts = [1.0, 1.0, 1.0];
                let core = process_core(
                    &mut model,
                    &config,
                    points,
                    &ts,
                    false,
                    &mut rng,
                    0.0,
                    #[cfg(feature = "profile")]
                    None,
                );
                assert!(
                    !core.replaces.is_empty(),
                    "high rate must replace at least once ({repair:?})"
                );
                model.fit(1.0);
                let mut saw_idle = false;
                let mut differs_from_active = false;
                for (i, &point) in points.iter().enumerate() {
                    let live = model.knn(point, config.x(), None);
                    assert_nearest_eq(&core.nearest[i], &live, 1e-12);
                    if core.nearest[i]
                        .iter()
                        .any(|&(obs, _)| !model.is_active(obs))
                    {
                        saw_idle = true;
                    }
                    let active = model.knn_active(point, config.x(), None);
                    if core.nearest[i] != active {
                        differs_from_active = true;
                    }
                }
                assert!(
                    saw_idle,
                    "live observe lists must be able to contain idle observers ({repair:?})"
                );
                assert!(
                    differs_from_active,
                    "learn requery must not Active-filter nearest ({repair:?})"
                );
            }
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
}
