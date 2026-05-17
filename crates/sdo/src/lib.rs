//! Sparse Data Observers (SDO) outlier detection.

mod config;
mod error;
mod model;
mod observer;
mod score;
pub mod search;
mod train;

pub use config::SdoConfig;
pub use error::{Result, SdoError};
pub use model::SdoModel;
pub use observer::{observer_ge, observer_gt, observer_is_worse, FadedSortKey, Observer};
pub use score::{median_distances, score_samples};
pub use search::{active_fraction, candidate_k, candidate_k_from, median_active_count};
pub use train::fit;
