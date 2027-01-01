// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Sparse Data Observers (SDO) outlier detection — batch training and scoring.

mod config;
mod error;
mod model;
mod observer;
mod ord_f64;
#[cfg(feature = "profile")]
pub mod profile;
mod score;
pub mod search;
mod train;
mod tree_index;

pub use config::SdoConfig;
pub use error::{Result, SdoError};
pub use model::{ActiveCutoff, ObserverHandle, SdoModel};
pub use mtree::{DuplicateKey, EntryId, UpdateKeyError};
pub use observer::{observer_ge, observer_gt};
pub use ord_f64::cmp_f64;
#[cfg(feature = "profile")]
pub use profile::{
    maybe_profile_scope, profile_scope, record_query, ProfileReport, ProfileSection, SectionGuard,
    SectionStats,
};
pub use score::{median_distances, score_samples};
pub use search::{active_fraction, median_active_count};
pub use train::fit;
pub use tree_index::ObserverIndex;
