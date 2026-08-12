//! SDOstream-clust — streaming clustering helpers on Sparse Data Observers.
//!
//! Distance cutoffs (`chi` / `zeta`), chi-nearest among active observers, and DFS connected
//! components over the observer graph. Point→cluster labels in the stream pipeline are still stub.
//!
//! Reference: dSalmon `SDOcluststream.h` (`updateH_single` / `updateH_all` / `hasEdge` / `DFS`).

mod batch;
mod config;
mod cutoff;
mod error;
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
