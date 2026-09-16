//! SDOstream-clust — streaming clustering helpers on Sparse Data Observers.
//!
//! Distance cutoffs (`chi` / `zeta`), DFS connected components, semantic cluster labels from
//! observer history (Algorithm 3.5), and L_ω updates with batch age. The stream `process` mirrors
//! sdostream phases with importance-weighted sampling/scoring (`w = 1/(y·p)` from a-priori labels)
//! and assigns final point labels from nearest observers' L_ω.
//!
//! Reference: dSalmon `SDOcluststream.h` (`hasEdge` / `DFS` / `DetermineColor` / `predict_impl`).

mod batch;
mod config;
mod cutoff;
mod error;
mod ipw;
mod label;
pub mod learn;
mod model;
pub mod pipeline;
mod stream;

pub use batch::{ClustStepOutcome, UNASSIGNED_LABEL};
pub use config::SdoStreamClustConfig;
pub use error::{Result, SdoStreamClustError};
pub use learn::{learn, learn_point};
pub use model::SdoStreamClustModel;
pub use pipeline::{process, process_point, PhaseTimings, StreamSession};
pub use sdo::ObserverIndex;
pub use sdostream::{
    InitialCounts, InitialModelSpec, InitialPoints, SdoStreamConfig, StreamBatchMode,
};
pub use stream::SdoStreamClust;
