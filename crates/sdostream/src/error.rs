use thiserror::Error;

pub type Result<T> = std::result::Result<T, SdoStreamError>;

#[derive(Debug, Error)]
pub enum SdoStreamError {
    #[error(transparent)]
    Sdo(#[from] sdo::SdoError),
    #[error("T must be positive and finite, got {t}")]
    InvalidT { t: f64 },
    #[error("n_features not set yet; pass data via fit_predict or learn first")]
    DimensionUnset,
    #[error("point dimension {got} != n_features {expected}")]
    DimensionMismatch { got: usize, expected: usize },
    #[error("data length {len} != n_rows * n_cols ({rows} * {cols})")]
    InvalidShape {
        len: usize,
        rows: usize,
        cols: usize,
    },
    #[error("times length {got} != n_rows {rows}")]
    TimesLengthMismatch { got: usize, rows: usize },
    #[error("parallel batch chunk_size must be > 0")]
    InvalidChunkSize,
}
