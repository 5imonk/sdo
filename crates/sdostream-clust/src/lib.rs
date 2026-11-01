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

pub use batch::{ClustStepOutcome, UNASSIGNED_LABEL};
pub use config::SdoStreamClustConfig;
pub use error::{Result, SdoStreamClustError};
pub use learn::{learn, learn_point};
pub use model::{ObserverScatterPoint, SdoStreamClustModel};
pub use pipeline::{process, process_point, PhaseTimings, StreamSession};
pub use sdo::ObserverIndex;
pub use sdostream::{
    ComplementarityRatioAgg, InitialCounts, InitialModelSpec, InitialPoints, SdoStreamConfig,
    StreamBatchMode,
};
pub use stream::SdoStreamClust;
