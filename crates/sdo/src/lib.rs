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
pub use model::{ActiveCutoff, ObserverHandle, SdoModel};
pub use mtree::{DuplicateKey, EntryId, UpdateKeyError};
pub use observer::{observer_ge, observer_gt};
pub use score::{median_distances, score_samples};
pub use search::{active_fraction, median_active_count, oversampling_x};
pub use train::fit;
pub use tree_index::ObserverIndex;
