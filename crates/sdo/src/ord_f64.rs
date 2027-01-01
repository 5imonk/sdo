// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use std::cmp::Ordering;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

static NAN_ORDER_WARNED: AtomicBool = AtomicBool::new(false);

/// Totale Ordnung auf `f64`. Endliche Werte und `±∞` wie `partial_cmp`.
/// Ein `NaN` wird einmal gemeldet und danach über `total_cmp` eingeordnet.
pub fn cmp_f64(a: f64, b: f64) -> Ordering {
    if (a.is_nan() || b.is_nan()) && !NAN_ORDER_WARNED.swap(true, AtomicOrdering::Relaxed) {
        eprintln!(
            "sdo: NaN in an f64 ordering; using total_cmp. This indicates a logic error upstream"
        );
    }
    a.total_cmp(&b)
}
