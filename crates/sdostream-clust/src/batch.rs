// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

/// Sentinel cluster label before real graph/DFS assignment is wired.
pub const UNASSIGNED_LABEL: i64 = -2;

/// Label written when the relative outlier score exceeds 0.5.
pub const OUTLIER_LABEL: i64 = -1;

/// Public per-step result: outlier scores, whether an observer was replaced, and cluster label.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClustStepOutcome {
    pub scores: sdostream::OutlierScores,
    pub sampled: bool,
    pub label: i64,
}
