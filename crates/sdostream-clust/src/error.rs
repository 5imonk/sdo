// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use thiserror::Error;

pub type Result<T> = std::result::Result<T, SdoStreamClustError>;

#[derive(Debug, Error)]
pub enum SdoStreamClustError {
    #[error(transparent)]
    Stream(#[from] sdostream::SdoStreamError),
    #[error("chi must be in (0, 1] (proportion) or an integer ≥ 3, got {chi}")]
    InvalidChi { chi: f64 },
    #[error("zeta must be finite and in [0, 1], got {zeta}")]
    InvalidZeta { zeta: f64 },
    #[error("e must be a positive integer, got {e}")]
    InvalidE { e: usize },
    #[error("chi buffer must be in (0, 1) or a non-negative integer, got {buffer}")]
    InvalidChiBuffer { buffer: f64 },
}
