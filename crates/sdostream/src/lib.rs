//! SDOstream — streaming outlier detection based on Sparse Data Observers.
//!
//! Algorithm reference: [dSalmon `SDOstream.h`](https://github.com/CN-TU/dSalmon/blob/master/cpp/SDOstream.h).

mod config;
mod error;
mod score;
mod search;
mod stream;
mod train;

pub use config::SdoStreamConfig;
pub use error::{Result, SdoStreamError};
pub use search::{active_fraction, candidate_k, candidate_k_from, median_active_count};
pub use stream::SdoStream;
