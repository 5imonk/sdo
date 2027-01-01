// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use thiserror::Error;

pub type Result<T> = std::result::Result<T, SdoStreamError>;

#[derive(Debug, Error)]
pub enum SdoStreamError {
    #[error(transparent)]
    Sdo(#[from] sdo::SdoError),
    #[error("T must be positive and finite, got {t}")]
    InvalidT { t: f64 },
    #[error("n_features must be set at construction")]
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
    #[error("target_sampling_rate must be positive and finite, got {rate}")]
    InvalidTargetSamplingRate { rate: f64 },
    #[error("initial time t0 must be finite, got {t0}")]
    InvalidInitialTime { t0: f64 },
    #[error("initial_points length {len} != k * n_features ({expected_rows} * {n_features})")]
    InitialPointsShape {
        len: usize,
        expected_rows: usize,
        n_features: usize,
    },
    #[error("initial_counts length {got} != k {expected}")]
    InitialCountsLength { got: usize, expected: usize },
    #[error("initial_counts[{index}] must be finite and non-negative, got {count}")]
    InvalidInitialCount { index: usize, count: f64 },
    #[error("neutral_ratio must be finite and > 0, got {neutral_ratio}")]
    InvalidNeutralRatio { neutral_ratio: f64 },
    #[error("max_weight must be finite and > 1, got {max_weight}")]
    InvalidMaxWeight { max_weight: f64 },
    #[error("outlier_ref_prob must be finite and in (0, 1), got {prob}")]
    InvalidOutlierRefProb { prob: f64 },
    #[error("outlier_ref_ratio must be finite and > 0, got {ratio}")]
    InvalidOutlierRefRatio { ratio: f64 },
}
