//! SDOstream-clust — streaming clustering helpers on Sparse Data Observers.
//!
//! This crate currently provides **lazy distance cutoffs** (`chi` / `zeta`) used later for
//! observer-graph edges. Full graph/DFS clustering is out of scope here.
//!
//! Reference: dSalmon `SDOcluststream.h` (`updateH_single` / `updateH_all` / `hasEdge`).

mod config;
mod cutoff;
mod error;
mod model;
mod stream;

pub use config::SdoStreamClustConfig;
pub use error::{Result, SdoStreamClustError};
pub use model::SdoStreamClustModel;
pub use sdo::{ActiveTreeStrategy, ObserverIndex};
pub use sdostream::{
    InitialCounts, InitialModelSpec, InitialPoints, SdoStreamConfig, StepOutcome, StreamBatchMode,
};
pub use stream::SdoStreamClust;
