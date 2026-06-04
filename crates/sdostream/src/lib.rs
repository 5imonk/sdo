//! SDOstream — streaming outlier detection based on Sparse Data Observers.
//!
//! Algorithm reference: [dSalmon `SDOstream.h`](https://github.com/CN-TU/dSalmon/blob/master/cpp/SDOstream.h).
//!
//! Batch learning: **query** (`nearest`, y candidates) → **sample/replace** (whole batch) →
//! **repair** `nearest` → **fit** (`nearest_x`) → **predict** (`nearest_active_x`, smart requery).

mod batch;
mod config;
mod error;
mod init;
mod learn;
mod model;
mod observer;
mod pipeline;
mod rank_cache;
mod sampler;
mod score;
mod search;
mod stream;

pub use batch::{RowFit, RowOutcome, RowQuery};
pub use config::{SdoStreamConfig, StreamBatchMode};
pub use error::{Result, SdoStreamError};
pub use init::{InitialCounts, InitialModelSpec, InitialPoints};
pub use model::SdoStreamModel;
pub use sdo::{
    observer_ge, observer_gt, EntryId, ObserverHandle, ObserverIndex, SdoConfig, SdoError,
};
pub use search::{active_fraction, candidate_k, candidate_k_from, median_active_count};
pub use stream::SdoStream;
