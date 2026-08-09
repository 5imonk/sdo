//! SDOstream — streaming outlier detection based on Sparse Data Observers.
//!
//! Algorithm reference: [dSalmon `SDOstream.h`](https://github.com/CN-TU/dSalmon/blob/master/cpp/SDOstream.h).
//!
//! Batch learning: **query** → **sample/replace** (worst via `obs_count/age`) → **repair** →
//! **fit** (`obs_count`) → **predict** → **batch age** update for all observers.

mod batch;
mod config;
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
pub use config::{SdoStreamConfig, StreamBatchMode};
pub use error::{Result, SdoStreamError};
pub use init::{InitialCounts, InitialModelSpec, InitialPoints};
pub use learn::{learn_chunk, learn_point};
pub use model::SdoStreamModel;
pub use pipeline::{process_point, PhaseTimings, StreamSession};
pub use sdo::{
    observer_ge, observer_gt, ActiveTreeStrategy, EntryId, ObserverHandle, ObserverIndex,
    SdoConfig, SdoError,
};
pub use search::{
    active_fraction, candidate_k, candidate_k_from, median_active_count, predict_score_chunk,
    score_point,
};
pub use stream::SdoStream;
