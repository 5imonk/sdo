//! SDOstream — streaming outlier detection based on Sparse Data Observers.
//!
//! Algorithm reference: [dSalmon `SDOstream.h`](https://github.com/CN-TU/dSalmon/blob/master/cpp/SDOstream.h).

mod config;
mod error;
mod model;
mod observer;
mod score;
mod search;
mod stream;
mod train;

pub use config::SdoStreamConfig;
pub use error::{Result, SdoStreamError};
pub use model::SdoStreamModel;
pub use observer::SDOstreamObserver;
pub use score::{score_at_time, stream_score_tree};
pub use sdo::{observer_ge, observer_gt, SdoConfig, SdoError, SdoObserver};
pub use search::{active_fraction, candidate_k, candidate_k_from, median_active_count};
pub use stream::SdoStream;
pub use train::fit_predict_impl;
