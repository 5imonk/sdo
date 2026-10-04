use thiserror::Error;

pub type Result<T> = std::result::Result<T, SdoStreamClustError>;

#[derive(Debug, Error)]
pub enum SdoStreamClustError {
    #[error(transparent)]
    Stream(#[from] sdostream::SdoStreamError),
    #[error("chi must be a positive integer, got {chi}")]
    InvalidChi { chi: usize },
    #[error("zeta must be finite and in [0, 1], got {zeta}")]
    InvalidZeta { zeta: f64 },
    #[error("nearest radius safeguard must be finite and ≥ 0, got {epsilon}")]
    InvalidNearestRadiusSafeguard { epsilon: f64 },
    #[error("neutral_ratio must be finite and > 0, got {neutral_ratio}")]
    InvalidNeutralRatio { neutral_ratio: f64 },
    #[error("max_weight must be finite and > 1, got {max_weight}")]
    InvalidMaxWeight { max_weight: f64 },
}
