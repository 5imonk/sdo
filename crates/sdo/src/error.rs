// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use thiserror::Error;

#[derive(Debug, Error)]
pub enum SdoError {
    #[error("empty dataset")]
    EmptyData,
    #[error("k must be > 0")]
    InvalidKZero,
    #[error("k ({k}) must be <= number of samples ({m})")]
    InvalidK { k: usize, m: usize },
    #[error("x ({x}) must be <= k ({k})")]
    InvalidX { x: usize, k: usize },
    #[error("rho ({rho}) must be in [0, 1)")]
    InvalidRho { rho: f64 },
    #[error("active observers ({kact}) must be >= x ({x})")]
    TooFewActiveObservers { kact: usize, x: usize },
    #[error("found {found} active neighbors, need {needed} for median")]
    InsufficientActiveNeighbors { needed: usize, found: usize },
    #[error("invalid data shape: rows={rows}, cols={cols}, len={len}")]
    InvalidShape {
        rows: usize,
        cols: usize,
        len: usize,
    },
    #[error("n_features ({expected}) does not match data columns ({got})")]
    FeatureMismatch { expected: usize, got: usize },
    #[error("duplicate observer key and identity in M-Tree")]
    DuplicateKey,
}

pub type Result<T> = std::result::Result<T, SdoError>;
