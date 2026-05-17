use thiserror::Error;

pub type Result<T> = std::result::Result<T, SdoStreamError>;

#[derive(Debug, Error)]
pub enum SdoStreamError {
    #[error("k must be positive")]
    InvalidK,
    #[error("x must be in 1..=k, got x={x}, k={k}")]
    InvalidX { x: usize, k: usize },
    #[error("T must be positive and finite, got {t}")]
    InvalidT { t: f64 },
    #[error("rho_idle must be in [0, 1), got {rho}")]
    InvalidRhoIdle { rho: f64 },
    #[error("n_features must be positive")]
    InvalidDimension,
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
}
