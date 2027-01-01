// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use crate::tree_index::ObserverIndex;

/// Sort order: higher count first; tie-break by smaller `observer_index`.
pub fn observer_ge(count_a: f64, idx_a: ObserverIndex, count_b: f64, idx_b: ObserverIndex) -> bool {
    count_a > count_b || (count_a == count_b && idx_a <= idx_b)
}

/// Strictly before `b` in sort order (active vs. first idle threshold).
pub fn observer_gt(count_a: f64, idx_a: ObserverIndex, count_b: f64, idx_b: ObserverIndex) -> bool {
    count_a > count_b || (count_a == count_b && idx_a < idx_b)
}
