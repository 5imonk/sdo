//! Experiment arms: fixed setups that share one hyperparameter sequence.

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
pub struct ArmSpec {
    pub name: String,
    #[serde(default = "sdo_name")]
    pub algorithm: String,
    pub weighted_sampling: Option<bool>,
    pub weighted_observe: Option<bool>,
    pub sample_repair: Option<String>,
    pub batch_mode: Option<String>,
    pub chunk_size: Option<usize>,
    pub ratio_agg: Option<String>,
    pub outlier_score: Option<String>,
    pub absolute_outlier_agg: Option<String>,
    pub relative_outlier_agg: Option<String>,
    pub outlier_ref_prob: Option<f64>,
    pub label_outliers: Option<bool>,
    pub weight_labels_by_fit: Option<bool>,
    pub repeat_agg: Option<String>,
    pub repeat_agg_param: Option<f64>,
    pub test_repeat_agg: Option<String>,
    pub test_repeat_agg_param: Option<f64>,
    pub test_continue: Option<bool>,
    pub test_score_offset: Option<usize>,
    pub test_window: Option<usize>,
    pub test_seed: Option<u64>,
    pub test_batch_mode: Option<String>,
    pub test_chunk_size: Option<usize>,
    pub test_ts_window: Option<usize>,
    pub compute_ts: Option<bool>,
    pub test_compute_ts: Option<bool>,
}

fn sdo_name() -> String {
    "sdo".to_string()
}

#[derive(Debug, Deserialize)]
struct SpecFile {
    arms: Vec<ArmSpec>,
}

pub fn load_spec(path: &Path) -> Result<Vec<ArmSpec>> {
    let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let spec: SpecFile = serde_json::from_str(&text).context("experiment spec")?;
    if spec.arms.is_empty() {
        bail!("{}: arms is empty", path.display());
    }
    for arm in &spec.arms {
        if arm.name.trim().is_empty() {
            bail!("an arm needs a name");
        }
        if crate::baselines::search::Algorithm::parse(&arm.algorithm).is_err() {
            bail!(
                "arm {}: algorithm `{}` is not implemented (sdo, dbstream, denstream, clustream)",
                arm.name, arm.algorithm
            );
        }
    }
    let mut names = Vec::new();
    for arm in &spec.arms {
        if names.iter().any(|n| n == &arm.name) {
            bail!("duplicate arm name `{}`", arm.name);
        }
        names.push(arm.name.clone());
    }
    Ok(spec.arms)
}

pub fn arm_slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if ch.is_whitespace() {
            out.push('-');
        }
    }
    if out.is_empty() {
        "arm".into()
    } else {
        out
    }
}

pub fn next_experiment_dir(report_root: &Path) -> Result<PathBuf> {
    let parent = report_root.join("experiments");
    fs::create_dir_all(&parent)?;
    let mut n = 1u32;
    if let Ok(entries) = fs::read_dir(&parent) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(text) = name.to_str() else { continue };
            if let Some(rest) = text.strip_prefix("exp-") {
                if let Ok(k) = rest.parse::<u32>() {
                    n = n.max(k.saturating_add(1));
                }
            }
        }
    }
    Ok(parent.join(format!("exp-{n}")))
}

pub struct CompareRow {
    pub arm: String,
    pub algorithm: String,
    pub weighted_sampling: bool,
    pub weighted_observe: bool,
    pub sample_repair: String,
    pub batch_mode: String,
    pub chunk_size: usize,
    pub ratio_agg: String,
    pub test_continue: bool,
    pub test_metric: String,
    pub test_kpi: f64,
    pub median_ari: f64,
    pub median_nmi: f64,
    pub median_purity: f64,
    pub median_ts: f64,
    pub median_roc: f64,
    pub median_ap: f64,
    pub best_trial: usize,
}

pub fn write_compare(dir: &Path, fraction: f64, rows: &[CompareRow]) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut csv = String::from(
        "arm,algorithm,weighted_sampling,weighted_observe,sample_repair,batch_mode,chunk_size,ratio_agg,test_continue,test_metric,test_kpi,median_ari,median_nmi,median_purity,median_ts,median_outlier_roc_auc,median_outlier_ap,best_trial\n",
    );
    for row in rows {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            row.arm,
            row.algorithm,
            row.weighted_sampling,
            row.weighted_observe,
            row.sample_repair,
            row.batch_mode,
            row.chunk_size,
            row.ratio_agg,
            row.test_continue,
            row.test_metric,
            fmt(row.test_kpi),
            fmt(row.median_ari),
            fmt(row.median_nmi),
            fmt(row.median_purity),
            fmt(row.median_ts),
            fmt(row.median_roc),
            fmt(row.median_ap),
            row.best_trial,
        ));
    }
    fs::write(dir.join("compare.csv"), csv)?;
    let mut md = format!("# Experiment\n\nValidation fraction `{fraction}`.\n\n");
    md.push_str("| Arm | Test-KPI | Wert | Fortsetzen |\n");
    md.push_str("| --- | --- | --- | --- |\n");
    for row in rows {
        md.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            row.arm,
            row.test_metric,
            fmt(row.test_kpi),
            row.test_continue,
        ));
    }
    fs::write(dir.join("compare.md"), md)?;
    Ok(())
}

fn fmt(v: f64) -> String {
    if v.is_finite() {
        format!("{v:.4}")
    } else {
        "n/a".into()
    }
}

pub fn write_test_csv(
    dir: &Path,
    continue_model: bool,
    score_offset: usize,
    best_trial: usize,
    test_metric: &str,
    test_kpi: f64,
    ari: f64,
    nmi: f64,
    purity: f64,
    ts: f64,
    roc: f64,
    ap: f64,
) -> Result<()> {
    let csv = format!(
        "continue,score_offset,best_trial,test_metric,test_kpi,median_ari,median_nmi,median_purity,median_ts,median_outlier_roc_auc,median_outlier_ap\n{},{},{},{},{},{},{},{},{},{},{}\n",
        continue_model,
        score_offset,
        best_trial,
        test_metric,
        fmt(test_kpi),
        fmt(ari),
        fmt(nmi),
        fmt(purity),
        fmt(ts),
        fmt(roc),
        fmt(ap),
    );
    fs::write(dir.join("test.csv"), csv)?;
    let md = format!(
        "# Test\n\nKPI `{test_metric}` = {kpi}. Continue: `{continue_model}`. Score offset: `{score_offset}`. Best validation trial: `{best_trial}`.\n\nARI {ari:.4} · NMI {nmi:.4} · purity {purity:.4} · TS {ts:.4}\n",
        kpi = fmt(test_kpi),
        ari = if ari.is_finite() { ari } else { f64::NAN },
        nmi = if nmi.is_finite() { nmi } else { f64::NAN },
        purity = if purity.is_finite() { purity } else { f64::NAN },
        ts = if ts.is_finite() { ts } else { f64::NAN },
    );
    fs::write(dir.join("test.md"), md)?;
    Ok(())
}
