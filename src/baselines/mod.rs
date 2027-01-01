// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Stream-clustering baselines used to compare against SDOstream-clust.
//! Each procedure lives in its own folder. They share the trait and the Euclidean distance.

mod clustream;
mod dbstream;
mod denstream;
mod distance;
mod eval;
pub mod search;

pub use clustream::CluStream;
pub use dbstream::DbStream;
pub use denstream::DenStream;
pub use eval::prequential;

/// Online clusterer over a dense row. `predict_one` does not change the model.
/// The label is `0` while the offline step has not formed a cluster yet.
pub trait StreamCluster {
    fn learn_one(&mut self, x: &[f64]);
    /// Learn at a stream-clock value. The default ignores the clock.
    fn learn_at(&mut self, x: &[f64], _time: f64) {
        self.learn_one(x);
    }
    fn predict_one(&self, x: &[f64]) -> i64;
}

/// Unassigned prediction, matching SDOstream.
pub const BASELINE_UNASSIGNED: i64 = -2;

#[cfg(test)]
pub fn fixture(rel: &str) -> serde_json::Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/baselines")
        .join(rel);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("parse {}: {err}", path.display()))
}

#[cfg(test)]
pub fn assert_close(left: f64, right: f64) {
    let delta = (left - right).abs();
    assert!(delta <= 1e-6, "{left} vs {right} (delta {delta})");
}

#[cfg(test)]
pub fn json_f64(value: &serde_json::Value) -> f64 {
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|n| n as f64))
        .unwrap_or_else(|| panic!("expected a number, got {value}"))
}

#[cfg(test)]
pub fn json_points(value: &serde_json::Value) -> Vec<Vec<f64>> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row.as_array().unwrap().iter().map(json_f64).collect())
        .collect()
}
