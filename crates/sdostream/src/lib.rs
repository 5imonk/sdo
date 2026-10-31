//! SDOstream — streaming outlier detection based on Sparse Data Observers.
//!
//! Algorithm reference: [dSalmon `SDOstream.h`](https://github.com/CN-TU/dSalmon/blob/master/cpp/SDOstream.h).
//!
//! Batch learning: **query** → **sample/replace** (worst via `obs_count/age`, optional
//! complementarity IPW) → **repair** → **fit** (`obs_count`) → **predict** → **batch age**.

mod batch;
mod complementarity;
mod config;
mod cutoff;
#[cfg(feature = "cutoff_debug")]
pub mod cutoff_debug;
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
    observer_complementarity_weights, point_complementarity_weight,
    point_complementarity_weights, point_complementarity_weights_from_nearest, ComplementarityParams,
    NEUTRAL_WEIGHT,
};
pub use config::{SdoStreamConfig, StreamBatchMode};
pub use cutoff::{CutoffCache, CutoffConfig, NearestNeighbor, ObserverCutoff};
pub use error::{Result, SdoStreamError};
pub use init::{InitialCounts, InitialModelSpec, InitialPoints};
pub use learn::{learn, learn_point};
pub use model::SdoStreamModel;
pub use observer::batch_age;
pub use pipeline::{
    mask, observe, predict, process, process_core, process_point, query, queue, replace, sample,
    sample_replace, update, with_timing, PhaseTimings, ProcessCore, StreamSession,
};
pub use sampler::{batch_time, sample_count, sample_keys, sample_probability, sample_rank_key};
pub use sdo::{
    observer_ge, observer_gt, EntryId, ObserverHandle, ObserverIndex, SdoConfig, SdoError,
};
pub use search::{
    active_fraction, median_active_count, oversampling_x, query_and_score, score, score_chunk,
};
pub use stream::SdoStream;
