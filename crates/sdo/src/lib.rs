//! Sparse Data Observers (SDO) outlier detection.

mod error;
mod model;
mod observer;
mod quantile;
mod score;
mod search;
mod train;

pub use error::{Result, SdoError};
pub use model::SdoModel;
pub use observer::{observer_ge, observer_gt, Observer};
pub use score::{median_distances, score_samples};
pub use search::{active_fraction, candidate_k, candidate_k_from, median_active_count};
pub use train::{fit, FitConfig};
