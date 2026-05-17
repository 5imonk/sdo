//! SDOstream — streaming outlier detection based on Sparse Data Observers.
//!
//! Algorithm reference: [dSalmon `SDOstream.h`](https://github.com/CN-TU/dSalmon/blob/master/cpp/SDOstream.h).

mod config;
mod error;
mod fit_predict;
mod observer;
mod store;
mod stream;

pub use config::SdoStreamConfig;
pub use error::{Result, SdoStreamError};
pub use observer::StreamObserver;
pub use stream::SdoStream;
pub use store::ObserverStore;
