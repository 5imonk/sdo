// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Phase 2.5: re-query each row's `nearest` after replaces.

use rayon::prelude::*;
use sdo::ObserverIndex;
#[cfg(feature = "profile")]
use sdo::{maybe_profile_scope, ProfileReport, ProfileSection, SectionGuard};

use crate::model::SdoStreamModel;
use crate::search::{requery_point_with_replaces, ReplaceEvent};

/// Re-query each row's `nearest` after replaces: patch via [`ReplaceEvent`]s, full only on miss.
///
/// Observe lists are live `x`-NN. [`crate::process_core`] always passes `fit_only = true`
/// so Candidate/Frozen match the start query and Full patches.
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
