//! SDOstream-clust — streaming clustering helpers on Sparse Data Observers.
//!
//! Distance cutoffs (`chi` / `zeta`), DFS connected components, semantic cluster labels from
//! observer history (Algorithm 3.5), and L_ω updates with batch age. Point→cluster labels in the
//! stream pipeline are still stub.
//!
//! Reference: dSalmon `SDOcluststream.h` (`hasEdge` / `DFS` / `DetermineColor`).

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
pub use model::SdoStreamClustModel;
pub use pipeline::{process, process_point, PhaseTimings, StreamSession};
pub use sdo::ObserverIndex;
pub use sdostream::{
    InitialCounts, InitialModelSpec, InitialPoints, SdoStreamConfig, StreamBatchMode,
};
pub use stream::SdoStreamClust;
