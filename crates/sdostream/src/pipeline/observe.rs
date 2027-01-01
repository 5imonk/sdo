// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Phase 3: observe each row; optional complementarity-IPW hit weights (`w(o)`).

use std::collections::HashMap;

use sdo::ObserverIndex;
#[cfg(feature = "profile")]
use sdo::{maybe_profile_scope, ProfileReport, ProfileSection};

use crate::complementarity::observer_complementarity_weights;
use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;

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
            let (neutral_ratio, max_weight, agg) = config.resolved_observe_curve();
            observer_complementarity_weights(model, neutral_ratio, max_weight, agg)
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
