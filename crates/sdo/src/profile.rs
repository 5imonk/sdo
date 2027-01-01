// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Compile-time profiling: wall-clock sections, M-Tree query call counts, visit stats.
//!
//! Enabled only with the `profile` Cargo feature (default off — zero hot-path overhead).

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mtree::{reset_knn_visit_stats, take_knn_visit_stats};

/// Named code regions for attribution of time and M-Tree queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum ProfileSection {
    Query = 0,
    Density = 1,
    Sample = 2,
    Sort = 3,
    Requery = 4,
    Observe = 5,
    Predict = 6,
    Age = 7,
    ClustFit = 8,
}

impl ProfileSection {
    pub const ALL: [ProfileSection; 9] = [
        ProfileSection::Query,
        ProfileSection::Density,
        ProfileSection::Sample,
        ProfileSection::Sort,
        ProfileSection::Requery,
        ProfileSection::Observe,
        ProfileSection::Predict,
        ProfileSection::Age,
        ProfileSection::ClustFit,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            ProfileSection::Query => "query",
            ProfileSection::Density => "density",
            ProfileSection::Sample => "sample",
            ProfileSection::Sort => "sort",
            ProfileSection::Requery => "requery",
            ProfileSection::Observe => "observe",
            ProfileSection::Predict => "predict",
            ProfileSection::Age => "age",
            ProfileSection::ClustFit => "clust_fit",
        }
    }

    const fn idx(self) -> usize {
        self as usize
    }
}

/// Per-section accumulators.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SectionStats {
    pub duration: Duration,
    pub query_calls: u64,
    pub routing_nodes: u64,
    pub leaves: u64,
}

/// Aggregated profile across all [`ProfileSection`]s.
#[derive(Debug, Default, Clone)]
pub struct ProfileReport {
    pub sections: [SectionStats; 9],
}

impl ProfileReport {
    pub fn section(&self, s: ProfileSection) -> &SectionStats {
        &self.sections[s.idx()]
    }

    pub fn section_mut(&mut self, s: ProfileSection) -> &mut SectionStats {
        &mut self.sections[s.idx()]
    }

    pub fn total_duration(&self) -> Duration {
        self.sections.iter().map(|s| s.duration).sum()
    }

    pub fn total_query_calls(&self) -> u64 {
        self.sections.iter().map(|s| s.query_calls).sum()
    }

    pub fn merge(&mut self, other: &ProfileReport) {
        for (dst, src) in self.sections.iter_mut().zip(other.sections.iter()) {
            dst.duration += src.duration;
            dst.query_calls += src.query_calls;
            dst.routing_nodes += src.routing_nodes;
            dst.leaves += src.leaves;
        }
    }

    /// Human-readable multi-line summary (seconds + call/visit counts).
    pub fn format_report(&self) -> String {
        let total = self.total_duration();
        let mut lines = Vec::new();
        let mut ranked: Vec<_> = ProfileSection::ALL
            .iter()
            .map(|&s| (s, self.sections[s.idx()]))
            .collect();
        ranked.sort_by(|a, b| b.1.duration.cmp(&a.1.duration));

        for &(s, st) in &ranked {
            if st.duration.is_zero() && st.query_calls == 0 {
                continue;
            }
            let pct = if total.as_secs_f64() > 0.0 {
                100.0 * st.duration.as_secs_f64() / total.as_secs_f64()
            } else {
                0.0
            };
            lines.push(format!(
                "{:<10} {:>7.3}s ({:>5.1}%)  calls={:<8} routing={:<8} leaves={}",
                s.name(),
                st.duration.as_secs_f64(),
                pct,
                st.query_calls,
                st.routing_nodes,
                st.leaves,
            ));
        }
        let dominant = ranked.first().map(|(s, _)| s.name()).unwrap_or("none");
        format!(
            "{}\ntotal: {:.3}s  queries: {}  dominant: {}\n",
            lines.join("\n"),
            total.as_secs_f64(),
            self.total_query_calls(),
            dominant,
        )
    }
}

// --- TLS section + atomic counters (rayon-safe call/visit aggregation) ---

thread_local! {
    static CURRENT_SECTION: Cell<Option<ProfileSection>> = const { Cell::new(None) };
}

static CALLS: [AtomicU64; 9] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];
static ROUTING: [AtomicU64; 9] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];
static LEAVES: [AtomicU64; 9] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];

fn current_section() -> Option<ProfileSection> {
    CURRENT_SECTION.with(|c| c.get())
}

fn set_section(section: Option<ProfileSection>) -> Option<ProfileSection> {
    CURRENT_SECTION.with(|c| c.replace(section))
}

/// Record one M-Tree query against the current thread's section (no-op if unset).
#[inline]
pub fn record_query() {
    if let Some(s) = current_section() {
        CALLS[s.idx()].fetch_add(1, Ordering::Relaxed);
    }
}

/// Flush this thread's `knn_stats` visit counters into the current section's atomics.
#[inline]
pub fn accumulate_thread_visits() {
    if let Some(s) = current_section() {
        let v = take_knn_visit_stats();
        if v.routing_nodes != 0 {
            ROUTING[s.idx()].fetch_add(v.routing_nodes, Ordering::Relaxed);
        }
        if v.leaves != 0 {
            LEAVES[s.idx()].fetch_add(v.leaves, Ordering::Relaxed);
        }
    } else {
        let _ = take_knn_visit_stats();
    }
}

/// RAII guard: sets the TLS section for this thread and accumulates visits on drop.
///
/// Use inside Rayon map closures so each worker attributes queries/visits correctly.
pub struct SectionGuard {
    prev: Option<ProfileSection>,
}

impl SectionGuard {
    pub fn new(section: ProfileSection) -> Self {
        reset_knn_visit_stats();
        let prev = set_section(Some(section));
        Self { prev }
    }
}

impl Drop for SectionGuard {
    fn drop(&mut self) {
        accumulate_thread_visits();
        set_section(self.prev);
    }
}

fn snapshot_atomics(section: ProfileSection) -> (u64, u64, u64) {
    let i = section.idx();
    (
        CALLS[i].swap(0, Ordering::Relaxed),
        ROUTING[i].swap(0, Ordering::Relaxed),
        LEAVES[i].swap(0, Ordering::Relaxed),
    )
}

/// Run `f` attributed to `section`: wall-clock into `report`, queries/visits via TLS + atomics.
///
/// Nested scopes temporarily override the section (inner queries go to the inner section).
/// For Rayon work inside the closure, wrap each task with [`SectionGuard::new`]`(section)`.
pub fn profile_scope<T>(
    section: ProfileSection,
    report: &mut ProfileReport,
    f: impl FnOnce() -> T,
) -> T {
    // Drain any stale atomics for this section so the delta is clean.
    let _ = snapshot_atomics(section);

    let prev = set_section(Some(section));
    reset_knn_visit_stats();
    let start = Instant::now();
    let out = f();
    let elapsed = start.elapsed();

    // Main-thread visits (sequential work, or leftover after parallel guards).
    accumulate_thread_visits();
    let (calls, routing, leaves) = snapshot_atomics(section);

    let st = report.section_mut(section);
    st.duration += elapsed;
    st.query_calls += calls;
    st.routing_nodes += routing;
    st.leaves += leaves;

    set_section(prev);
    out
}

/// Convenience: run `f` only when a report is being collected.
pub fn maybe_profile_scope<T>(
    section: ProfileSection,
    report: &mut Option<&mut ProfileReport>,
    f: impl FnOnce() -> T,
) -> T {
    match report.as_deref_mut() {
        Some(r) => profile_scope(section, r, f),
        None => f(),
    }
}
