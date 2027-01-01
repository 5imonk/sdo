// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Active search slot and trial folders under a report root.

use anyhow::{bail, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    #[allow(dead_code)]
    Eval,
    Search,
}

impl Slot {
    pub fn as_str(self) -> &'static str {
        match self {
            Slot::Eval => "eval",
            Slot::Search => "search",
        }
    }
}

/// Trial folder id: search materialization (`59`) or einzel run (`e3`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrialId(String);

impl TrialId {
    pub fn parse(raw: &str) -> Result<Self> {
        let text = raw.trim();
        if text.is_empty() {
            bail!("empty trial id");
        }
        if let Some(rest) = text.strip_prefix('e') {
            if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
                bail!("invalid einzel trial id `{text}` (expected e<n>)");
            }
            if rest.parse::<u32>().ok().filter(|&n| n >= 1).is_none() {
                bail!("invalid einzel trial id `{text}` (n must be ≥ 1)");
            }
            return Ok(Self(format!("e{rest}")));
        }
        if text.chars().all(|c| c.is_ascii_digit()) && !text.is_empty() {
            if text.parse::<u32>().ok().filter(|&n| n >= 1).is_none() {
                bail!("invalid trial id `{text}` (n must be ≥ 1)");
            }
            return Ok(Self(text.to_string()));
        }
        bail!("invalid trial id `{text}` (expected <n> or e<n>)");
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_einzel(&self) -> bool {
        self.0.starts_with('e')
    }

    #[allow(dead_code)]
    pub fn is_search(&self) -> bool {
        !self.is_einzel()
    }

    pub fn folder_name(&self) -> String {
        format!("trial-{}", self.0)
    }
}

#[allow(dead_code)]
pub fn eval_occupied(dir: &Path) -> bool {
    !eval_paths(dir).is_empty()
}

#[allow(dead_code)]
pub fn search_occupied(dir: &Path) -> bool {
    !search_paths(dir).is_empty()
}

pub fn eval_paths(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for name in [
        "summary.csv",
        "summary.md",
        "index.html",
        "kpi.csv",
        "run.json",
        "scores.csv",
        "repeats.csv",
        "horizon.csv",
    ] {
        let path = dir.join(name);
        if path.exists() {
            out.push(path);
        }
    }
    push_matching_files(dir, &mut out, is_eval_artifact);
    out
}

pub fn search_paths(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for name in [
        "search.csv",
        "search.md",
        "search.html",
        "search_detail.csv",
        "search_run.log",
        "search_argv.txt",
        "search_appends.txt",
    ] {
        let path = dir.join(name);
        if path.exists() {
            out.push(path);
        }
    }
    // Only numeric search materializations; keep trial-e* einzellläufe.
    let trials = dir.join("trials");
    if trials.is_dir() {
        if let Ok(entries) = fs::read_dir(&trials) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(text) = name.to_str() else {
                    continue;
                };
                if is_search_trial_folder(text) {
                    out.push(entry.path());
                }
            }
        }
    }
    out
}

fn is_search_trial_folder(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("trial-") else {
        return false;
    };
    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
}

fn is_einzel_trial_folder(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("trial-e") else {
        return false;
    };
    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
}

fn is_eval_artifact(name: &str) -> bool {
    name.ends_with("_hist.svg")
        || name.ends_with("_clusters.svg")
        || name.ends_with("_scores.svg")
        || name.ends_with("_scatter.html")
        || name.ends_with("_predictions.csv")
}

fn push_matching_files(dir: &Path, out: &mut Vec<PathBuf>, pred: fn(&str) -> bool) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(text) = name.to_str() else {
            continue;
        };
        if pred(text) {
            out.push(entry.path());
        }
    }
}

/// Resolve conflict for an active slot. No-op when the slot is empty.
pub fn prepare_slot(
    report_root: &Path,
    out_dir: &Path,
    slot: Slot,
    archive: bool,
    overwrite: bool,
) -> Result<()> {
    if archive && overwrite {
        bail!("--archive and --overwrite cannot be combined");
    }
    let paths = match slot {
        Slot::Eval => eval_paths(report_root),
        Slot::Search => search_paths(report_root),
    };
    if paths.is_empty() {
        if slot == Slot::Search {
            clear_numeric_active_trial(report_root)?;
        }
        return Ok(());
    }
    if !archive && !overwrite {
        bail!(
            "{} slot under {} is occupied; pass --overwrite or --archive",
            slot.as_str(),
            report_root.display()
        );
    }
    if archive {
        archive_paths(report_root, out_dir, slot, &paths)?;
    } else {
        remove_paths(&paths)?;
    }
    if slot == Slot::Search {
        clear_numeric_active_trial(report_root)?;
    }
    Ok(())
}

/// Clear or overwrite artifacts inside one trial folder.
pub fn prepare_trial_folder(trial_folder: &Path, overwrite: bool) -> Result<()> {
    let paths = eval_paths(trial_folder);
    if paths.is_empty() {
        return Ok(());
    }
    if !overwrite {
        bail!(
            "trial folder {} is occupied; pass --overwrite",
            trial_folder.display()
        );
    }
    remove_paths(&paths)?;
    Ok(())
}

pub fn write_active_trial(report_root: &Path, id: &TrialId) -> Result<()> {
    fs::write(
        report_root.join(".active-trial"),
        format!("{}\n", id.as_str()),
    )
    .with_context(|| format!("write active trial under {}", report_root.display()))?;
    Ok(())
}

pub fn read_active_trial(report_root: &Path) -> Option<String> {
    let path = report_root.join(".active-trial");
    let text = fs::read_to_string(path).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Drop `.active-trial` when it points at a search (numeric) id.
pub fn clear_numeric_active_trial(report_root: &Path) -> Result<()> {
    let Some(active) = read_active_trial(report_root) else {
        return Ok(());
    };
    if active.starts_with('e') {
        return Ok(());
    }
    if active.chars().all(|c| c.is_ascii_digit()) {
        let path = report_root.join(".active-trial");
        if path.exists() {
            fs::remove_file(&path).with_context(|| format!("remove {}", path.display()))?;
        }
    }
    Ok(())
}

#[allow(dead_code)]
pub fn clear_active_trial(report_root: &Path) -> Result<()> {
    let path = report_root.join(".active-trial");
    if path.exists() {
        fs::remove_file(&path).with_context(|| format!("remove {}", path.display()))?;
    }
    Ok(())
}

/// Next unused einzel id (`e1`, `e2`, …).
pub fn next_einzel_id(report_root: &Path) -> Result<TrialId> {
    let mut max_n = 0u32;
    let trials = report_root.join("trials");
    if trials.is_dir() {
        for entry in fs::read_dir(&trials)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(text) = name.to_str() else {
                continue;
            };
            if !is_einzel_trial_folder(text) {
                continue;
            }
            if let Some(rest) = text.strip_prefix("trial-e") {
                if let Ok(n) = rest.parse::<u32>() {
                    max_n = max_n.max(n);
                }
            }
        }
    }
    TrialId::parse(&format!("e{}", max_n + 1))
}

fn archive_stamp() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".into())
}

fn archive_paths(report_root: &Path, out_dir: &Path, slot: Slot, paths: &[PathBuf]) -> Result<()> {
    let rel = report_root
        .strip_prefix(out_dir)
        .unwrap_or(report_root)
        .to_path_buf();
    let dest_root = out_dir
        .join("archive")
        .join(&rel)
        .join(slot.as_str())
        .join(archive_stamp());
    fs::create_dir_all(&dest_root).with_context(|| format!("mkdir {}", dest_root.display()))?;
    for path in paths {
        let name = path
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("archive path has no name: {}", path.display()))?;
        let dest = dest_root.join(name);
        if path.is_dir() {
            move_dir(path, &dest)?;
        } else {
            fs::rename(path, &dest)
                .with_context(|| format!("archive {} → {}", path.display(), dest.display()))?;
        }
    }
    eprintln!("archived {} slot → {}", slot.as_str(), dest_root.display());
    Ok(())
}

fn remove_paths(paths: &[PathBuf]) -> Result<()> {
    for path in paths {
        if path.is_dir() {
            fs::remove_dir_all(path).with_context(|| format!("remove {}", path.display()))?;
        } else if path.exists() {
            fs::remove_file(path).with_context(|| format!("remove {}", path.display()))?;
        }
    }
    Ok(())
}

fn move_dir(src: &Path, dest: &Path) -> Result<()> {
    if let Err(err) = fs::rename(src, dest) {
        copy_dir_recursive(src, dest).with_context(|| {
            format!(
                "move {} → {} (rename failed: {err})",
                src.display(),
                dest.display()
            )
        })?;
        fs::remove_dir_all(src).with_context(|| format!("remove {}", src.display()))?;
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let to = dest.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

pub fn trial_dir(report_root: &Path, id: &TrialId) -> PathBuf {
    report_root.join("trials").join(id.folder_name())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn prepare_requires_flag_when_occupied() {
        let dir = env::temp_dir().join(format!("sdo-slot-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("summary.csv"), "x\n").unwrap();
        let err = prepare_slot(&dir, &dir, Slot::Eval, false, false).unwrap_err();
        assert!(err.to_string().contains("--overwrite"));
        prepare_slot(&dir, &dir, Slot::Eval, false, true).unwrap();
        assert!(!eval_occupied(&dir));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_paths_keeps_einzel_trials() {
        let dir = env::temp_dir().join(format!("sdo-search-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("trials/trial-e1")).unwrap();
        fs::create_dir_all(dir.join("trials/trial-3")).unwrap();
        fs::write(dir.join("search.csv"), "x\n").unwrap();
        let paths = search_paths(&dir);
        let names: Vec<_> = paths
            .iter()
            .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_string))
            .collect();
        assert!(names.iter().any(|n| n == "search.csv"));
        assert!(names.iter().any(|n| n == "trial-3"));
        assert!(!names.iter().any(|n| n == "trial-e1"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn next_einzel_increments() {
        let dir = env::temp_dir().join(format!("sdo-next-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("trials/trial-e2")).unwrap();
        assert_eq!(next_einzel_id(&dir).unwrap().as_str(), "e3");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trial_id_parse() {
        assert!(TrialId::parse("e1").unwrap().is_einzel());
        assert!(TrialId::parse("12").unwrap().is_search());
        assert!(TrialId::parse("e0").is_err());
        assert!(TrialId::parse("0").is_err());
        assert!(TrialId::parse("ex").is_err());
    }
}
