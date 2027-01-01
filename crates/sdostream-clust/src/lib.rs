// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! SDOstream-clust — streaming clustering helpers on Sparse Data Observers.
//!
//! Graph cutoffs (χ-th active) and DFS components live here. Model density and
//! complementarity IPW (`w(p)` / `w(o)`) live on [`sdostream`].
//!
//! Reference: dSalmon `SDOcluststream.h` (`hasEdge` / `DFS` / `DetermineColor` / `predict_impl`).

mod batch;
mod config;
mod cutoff;
mod error;
mod label;
pub mod learn;
mod model;
pub mod pipeline;
mod stream;

pub use batch::{ClustStepOutcome, OUTLIER_LABEL, UNASSIGNED_LABEL};
pub use config::SdoStreamClustConfig;
pub use error::{Result, SdoStreamClustError};
pub use learn::{learn, learn_point};
pub use model::{ObserverScatterPoint, SdoStreamClustModel};
pub use pipeline::{process, process_point, StreamSession};
pub use sdo::ObserverIndex;
#[cfg(feature = "profile")]
pub use sdo::{ProfileReport, ProfileSection, SectionStats};
pub use sdostream::{
    ComplementarityRatioAgg, InitialCounts, InitialModelSpec, InitialPoints, SampleRepair,
    SdoStreamConfig, StreamBatchMode,
};
pub use stream::ObserverScatterTrace;
pub use stream::SdoStreamClust;
