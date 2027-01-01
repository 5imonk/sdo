// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! SDOstream — streaming outlier detection based on Sparse Data Observers.
//!
//! Algorithm reference: [dSalmon `SDOstream.h`](https://github.com/CN-TU/dSalmon/blob/master/cpp/SDOstream.h).
//!
//! Batch learning: **query** → **sample/replace** (worst via `obs_count/age`, optional
//! complementarity IPW) → **seeded re-query** → **fit** (`obs_count`) → **predict** → **batch age**.

mod batch;
mod complementarity;
mod config;
mod cutoff;
mod error;
mod init;
pub mod learn;
mod model;
mod observer;
pub mod pipeline;
mod rank_cache;
mod sampler;
mod search;
mod stream;

pub use batch::{RowFit, RowOutcome, RowQuery, StepOutcome};
pub use complementarity::{
    complementarity_ratio_and_weight, complementarity_weight, observer_complementarity_weight,
    observer_complementarity_weights, point_complementarity_weight, point_complementarity_weights,
    point_complementarity_weights_from_nearest, ComplementarityParams, ComplementarityRatioAgg,
    NEUTRAL_WEIGHT,
};
pub use config::{
    ComplementarityCurve, OutlierScoreMode, SampleRepair, SdoStreamConfig, StreamBatchMode,
    DEFAULT_MAX_WEIGHT, DEFAULT_NEUTRAL_RATIO,
};
pub use cutoff::{median_f64, CutoffCache, CutoffConfig, ObserverCutoff};
pub use error::{Result, SdoStreamError};
pub use init::{InitialCounts, InitialModelSpec, InitialPoints};
pub use learn::{learn, learn_point};
pub use model::seed_from_nearest;
pub use model::{OutlierSettings, SdoStreamModel};
pub use observer::batch_age;
pub use pipeline::{
    observe, predict, process, process_core, process_point, requery, sample, ProcessCore,
    StreamSession,
};
pub use sampler::{batch_time, sample_count, sample_keys, sample_probability, sample_rank_key};
#[cfg(feature = "profile")]
pub use sdo::{
    maybe_profile_scope, profile_scope, ProfileReport, ProfileSection, SectionGuard, SectionStats,
};
pub use sdo::{
    observer_ge, observer_gt, EntryId, ObserverHandle, ObserverIndex, SdoConfig, SdoError,
};
pub use search::{
    active_fraction, median_active_count, observer_fits, query_and_score, score, score_chunk,
    score_for, OutlierScores, ReplaceEvent,
};
pub use stream::SdoStream;
