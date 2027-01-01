// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Run, search, and experiment manifests. The catalog reads these files.

use anyhow::{Context, Result};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize)]
pub struct RunManifest {
    pub id: String,
    pub kind: &'static str,
    pub task: String,
    pub algorithm: String,
    pub dataset: String,
    pub place: String,
    pub protocol: String,
    pub metric: String,
    pub status: String,
    pub parameters: serde_json::Value,
    pub n_repeats: usize,
    pub seed: u64,
    pub window: usize,
    pub score_offset: usize,
    pub repeat_agg: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchManifest {
    pub id: String,
    pub kind: &'static str,
    pub task: String,
    pub algorithm: String,
    pub dataset: String,
    pub place: String,
    pub method: String,
    pub metric: String,
    pub status: String,
    pub trials: Vec<TrialRef>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrialRef {
    pub trial: String,
    pub run_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExperimentArmRef {
    pub name: String,
    pub search_run_id: String,
    pub test_run_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExperimentManifest {
    pub id: String,
    pub kind: &'static str,
    pub task: String,
    pub dataset: String,
    pub place: String,
    pub metric: String,
    pub status: String,
    pub arms: Vec<ExperimentArmRef>,
}

pub fn next_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{prefix}-{nanos}")
}

pub fn runs_dir(out_dir: &Path) -> PathBuf {
    out_dir.join("runs")
}

pub fn searches_dir(out_dir: &Path) -> PathBuf {
    out_dir.join("searches")
}

pub fn experiments_dir(out_dir: &Path) -> PathBuf {
    out_dir.join("experiments")
}

pub fn run_dir(out_dir: &Path, id: &str) -> PathBuf {
    runs_dir(out_dir).join(id)
}

pub fn search_dir(out_dir: &Path, id: &str) -> PathBuf {
    searches_dir(out_dir).join(id)
}

pub fn experiment_dir(out_dir: &Path, id: &str) -> PathBuf {
    experiments_dir(out_dir).join(id)
}

pub fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("mkdir {}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(value).context("serialize manifest")?;
    fs::write(path, text + "\n").with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

/// Copy the score table into the catalog names. `summary.csv` stays the one-shot file.
pub fn publish_run_tables(dir: &Path) -> Result<()> {
    let summary = dir.join("summary.csv");
    if summary.is_file() {
        fs::copy(&summary, dir.join("scores.csv"))
            .with_context(|| format!("copy scores in {}", dir.display()))?;
    }
    let kpi = dir.join("kpi.csv");
    if kpi.is_file() {
        fs::copy(&kpi, dir.join("repeats.csv"))
            .with_context(|| format!("copy repeats in {}", dir.display()))?;
    }
    Ok(())
}

pub fn write_run(dir: &Path, manifest: &RunManifest) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("mkdir {}", dir.display()))?;
    write_json(&dir.join("run.json"), manifest)?;
    publish_run_tables(dir)?;
    Ok(())
}

pub fn write_search(dir: &Path, manifest: &SearchManifest) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("mkdir {}", dir.display()))?;
    write_json(&dir.join("search.json"), manifest)?;
    let search = dir.join("search.csv");
    if search.is_file() {
        fs::copy(&search, dir.join("trials.csv"))
            .with_context(|| format!("copy trials in {}", dir.display()))?;
    }
    Ok(())
}

pub fn write_experiment(dir: &Path, manifest: &ExperimentManifest) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("mkdir {}", dir.display()))?;
    write_json(&dir.join("experiment.json"), manifest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_keep_their_prefix() {
        assert!(next_id("run").starts_with("run-"));
        assert!(next_id("search").starts_with("search-"));
    }
}
