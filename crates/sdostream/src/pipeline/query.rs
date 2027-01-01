// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Phase 1: live kNN query for each point.

use rayon::prelude::*;
use sdo::ObserverIndex;
#[cfg(feature = "profile")]
use sdo::{maybe_profile_scope, ProfileReport, ProfileSection, SectionGuard};

use crate::model::SdoStreamModel;
use crate::search::query_point;

/// Query kNN for each point.
pub(crate) fn query(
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

/// Whether `nearest` contains `obs`.
pub(crate) fn nearest_contains(nearest: &[(ObserverIndex, f64)], obs: ObserverIndex) -> bool {
    nearest.iter().any(|&(o, _)| o == obs)
}

/// Whether `nearest` intersects `affected`.
pub(crate) fn nearest_intersects_affected(
    nearest: &[(ObserverIndex, f64)],
    affected: &[ObserverIndex],
) -> bool {
    nearest
        .iter()
        .any(|&(o, _)| affected.iter().any(|&a| a == o))
}
