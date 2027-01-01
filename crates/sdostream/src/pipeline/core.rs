// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Intermediate batch state after query → sample → requery → observe (before predict/age).

use rand_chacha::ChaCha8Rng;
use sdo::ObserverIndex;
#[cfg(feature = "profile")]
use sdo::{maybe_profile_scope, ProfileReport, ProfileSection};

use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;
use crate::pipeline::observe::observe;
use crate::pipeline::query::query;
use crate::pipeline::requery::requery;
use crate::pipeline::sample::sample;
use crate::search::ReplaceEvent;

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
/// [`SampleRepair::Candidate`] and [`SampleRepair::Frozen`] run one seeded live `requery`
/// after sampling so observe sees live neighbors, including when Learn passes
/// `fit_only = false`. [`SampleRepair::Full`] already maintained those lists inside `sample`.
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
    if config.sample_repair != crate::config::SampleRepair::Full {
        // Live x-NN like the start query and Full patches; predict filters actives later.
        // Independent of caller `fit_only` (Learn passes false).
        requery(
            &mut nearest,
            model,
            points,
            true,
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
