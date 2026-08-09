//! Sparse Data Observers (SDO) outlier detection — batch training and scoring.

mod config;
mod error;
mod model;
mod observer;
mod score;
pub mod search;
mod train;
mod tree_index;

pub use config::SdoConfig;
pub use error::{Result, SdoError};
pub use model::{ObserverHandle, SdoModel};
pub use mtree::{DuplicateKey, EntryId, UpdateKeyError};
pub use observer::{observer_ge, observer_gt};
pub use score::{median_distances, score_samples};
pub use search::{active_fraction, candidate_k, candidate_k_from, median_active_count};
pub use train::fit;
pub use tree_index::{ObserverIndex, ActiveTreeStrategy};
