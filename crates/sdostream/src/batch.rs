// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use sdo::ObserverIndex;

use crate::search::OutlierScores;

/// Phase 1 output: kNN neighbors (`x`), no score.
#[derive(Debug, Clone)]
pub struct RowQuery {
    pub nearest: Vec<(ObserverIndex, f64)>,
}

/// Per-row result after the full pipeline (internal; may keep neighbor lists).
#[derive(Debug, Clone)]
pub struct RowOutcome {
    pub scores: OutlierScores,
    pub nearest: Vec<(ObserverIndex, f64)>,
    pub sampled: bool,
}

/// Public per-step result: outlier score and whether an observer was replaced.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepOutcome {
    pub scores: OutlierScores,
    pub sampled: bool,
}

/// Phase 4 input: fresh neighbors plus row time.
#[derive(Debug, Clone)]
pub struct RowFit {
    pub time: f64,
    pub nearest: Vec<(ObserverIndex, f64)>,
}
