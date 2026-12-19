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
    pub observe_ratio_agg: Option<String>,
    pub outlier_score: Option<String>,
    pub absolute_outlier_agg: Option<String>,
    pub relative_outlier_agg: Option<String>,
    pub outlier_ref_prob: Option<f64>,
    pub label_outliers: Option<bool>,
    pub weight_labels_by_fit: Option<bool>,
    pub repeat_agg: Option<String>,
    pub repeat_agg_param: Option<f64>,
    pub test_continue: Option<bool>,
    pub test_score_offset: Option<usize>,
    pub test_window: Option<usize>,
    pub test_seed: Option<u64>,
    pub test_batch_mode: Option<String>,
    pub test_chunk_size: Option<usize>,
    pub test_ts_window: Option<usize>,
    pub compute_ts: Option<bool>,
}

fn sdo_name() -> String {
    "sdostream-c".to_string()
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
                "arm {}: algorithm `{}` is not implemented (sdo, sdostream, dbstream, denstream, clustream)",
                arm.name,
                arm.algorithm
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

/// `out/experiments/exp-<n>/<dataset-rel>`. Numbering is global under `experiments/`.
pub fn next_experiment_dir(out_dir: &Path, dataset_rel: &Path) -> Result<PathBuf> {
    let parent = out_dir.join("experiments");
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
    Ok(parent.join(format!("exp-{n}")).join(dataset_rel))
}

pub struct ExperimentBudget {
    pub n_trials: usize,
    pub search: String,
    pub search_seed: u64,
    pub fraction: f64,
    pub val_metric: String,
    pub val_repeat_agg: String,
    pub val_repeat_agg_param: f64,
    pub n_repeats: usize,
    /// Completed validation trials. At most `n_trials`.
    pub trials_done: usize,
    /// `budget`, `patience`, `plateau`, `ceiling`, or empty when the search is not TPE or DE.
    pub stop_reason: String,
    pub stop_patience: Option<usize>,
    pub stop_min_delta: Option<f64>,
    pub stop_plateau_window: Option<usize>,
    pub stop_plateau_rel: Option<f64>,
}

pub fn write_budget(dir: &Path, budget: &ExperimentBudget) -> Result<()> {
    fs::create_dir_all(dir)?;
    let opt_usize = |value: Option<usize>| value.map(|n| n.to_string()).unwrap_or_default();
    let opt_f64 = |value: Option<f64>| value.map(fmt).unwrap_or_default();
    let csv = format!(
        "n_trials,search,search_seed,val_fraction,val_metric,val_repeat_agg,val_repeat_agg_param,n_repeats,trials_done,stop_reason,stop_patience,stop_min_delta,stop_plateau_window,stop_plateau_rel\n{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
        budget.n_trials,
        budget.search,
        budget.search_seed,
        fmt(budget.fraction),
        budget.val_metric,
        budget.val_repeat_agg,
        fmt(budget.val_repeat_agg_param),
        budget.n_repeats,
        budget.trials_done,
        budget.stop_reason,
        opt_usize(budget.stop_patience),
        opt_f64(budget.stop_min_delta),
        opt_usize(budget.stop_plateau_window),
        opt_f64(budget.stop_plateau_rel),
    );
    fs::write(dir.join("budget.csv"), csv)?;
    Ok(())
}

pub struct SeedRow {
    pub file: String,
    pub seed: u64,
    pub ari: f64,
    pub nmi: f64,
    pub purity: f64,
    pub ts: f64,
    pub roc: f64,
    pub ap: f64,
    pub homogeneity: f64,
    pub completeness: f64,
    pub v_measure: f64,
    pub macro_f1: f64,
    pub ami: f64,
    pub cmm: f64,
    pub outlier_p_at_k: f64,
    pub outlier_tpr_at_fpr: f64,
    pub h_ari: f64,
    pub h_nmi: f64,
    pub h_purity: f64,
    pub h_homogeneity: f64,
    pub h_completeness: f64,
    pub h_v_measure: f64,
    pub h_macro_f1: f64,
    pub h_ami: f64,
    pub h_cmm: f64,
    pub h_outlier_roc_auc: f64,
    pub h_outlier_ap: f64,
    pub h_outlier_p_at_k: f64,
    pub h_outlier_tpr_at_fpr: f64,
    pub elapsed_s: f64,
    /// Trial index at which this file's winning hyperparameters were found.
    /// Set on validation rows. `None` on the test step.
    pub trials_to_best: Option<usize>,
}

const SEED_KPI_TAIL: &str = "homogeneity,completeness,v_measure,macro_f1,ami,cmm,outlier_p_at_k,outlier_tpr_at_fpr,h_ari,h_nmi,h_purity,h_homogeneity,h_completeness,h_v_measure,h_macro_f1,h_ami,h_cmm,h_outlier_roc_auc,h_outlier_ap,h_outlier_p_at_k,h_outlier_tpr_at_fpr";

impl SeedRow {
    fn kpi_tail(&self) -> String {
        [
            self.homogeneity,
            self.completeness,
            self.v_measure,
            self.macro_f1,
            self.ami,
            self.cmm,
            self.outlier_p_at_k,
            self.outlier_tpr_at_fpr,
            self.h_ari,
            self.h_nmi,
            self.h_purity,
            self.h_homogeneity,
            self.h_completeness,
            self.h_v_measure,
            self.h_macro_f1,
            self.h_ami,
            self.h_cmm,
            self.h_outlier_roc_auc,
            self.h_outlier_ap,
            self.h_outlier_p_at_k,
            self.h_outlier_tpr_at_fpr,
        ]
        .into_iter()
        .map(fmt)
        .collect::<Vec<_>>()
        .join(",")
    }
}

pub fn write_seeds(dir: &Path, name: &str, rows: &[SeedRow]) -> Result<()> {
    fs::create_dir_all(dir)?;
    let validation = name == "validation.csv";
    let mut csv = if validation {
        format!(
            "file,seed,ari,nmi,purity,ts,outlier_roc_auc,outlier_ap,{SEED_KPI_TAIL},elapsed_s,trials_to_best\n"
        )
    } else {
        format!("file,seed,ari,nmi,purity,ts,outlier_roc_auc,outlier_ap,{SEED_KPI_TAIL},elapsed_s\n")
    };
    for row in rows {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}",
            csv_cell(&row.file),
            row.seed,
            fmt(row.ari),
            fmt(row.nmi),
            fmt(row.purity),
            fmt(row.ts),
            fmt(row.roc),
            fmt(row.ap),
            row.kpi_tail(),
            fmt(row.elapsed_s),
        ));
        if validation {
            csv.push(',');
            if let Some(trial) = row.trials_to_best {
                csv.push_str(&trial.to_string());
            }
        }
        csv.push('\n');
    }
    fs::write(dir.join(name), csv)?;
    Ok(())
}

/// Read the winning trial from `search.csv` / `search_detail.csv`, then drop the search artifacts.
pub fn take_validation(dir: &Path) -> Result<(usize, usize, Vec<SeedRow>)> {
    let search = fs::read_to_string(dir.join("search.csv")).context("search.csv")?;
    let mut lines = search.lines();
    let header: Vec<&str> = lines
        .next()
        .context("search.csv header")?
        .split(',')
        .collect();
    let first: Vec<&str> = lines
        .next()
        .context("search.csv has no trials")?
        .split(',')
        .collect();
    let col = |name: &str| -> Result<usize> {
        header
            .iter()
            .position(|h| *h == name)
            .with_context(|| format!("column {name}"))
    };
    let trial_at = col("trial")?;
    let mut trial_ids = std::collections::BTreeSet::new();
    if let Ok(trial) = first
        .get(trial_at)
        .copied()
        .unwrap_or("")
        .parse::<usize>()
    {
        trial_ids.insert(trial);
    }
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let cells: Vec<&str> = line.split(',').collect();
        if let Ok(trial) = cells
            .get(trial_at)
            .copied()
            .unwrap_or("")
            .parse::<usize>()
        {
            trial_ids.insert(trial);
        }
    }
    let n_trials = trial_ids.len();
    let mut winning: Vec<(String, usize)> = Vec::new();
    if let Ok(text) = fs::read_to_string(dir.join("winners.csv")) {
        let mut win_lines = text.lines();
        let win_header: Vec<&str> = win_lines.next().unwrap_or("").split(',').collect();
        let file_at = win_header.iter().position(|h| *h == "file");
        let trial_at = win_header.iter().position(|h| *h == "trial");
        if let (Some(file_at), Some(trial_at)) = (file_at, trial_at) {
            for line in win_lines {
                if line.is_empty() {
                    continue;
                }
                let cells: Vec<&str> = line.split(',').collect();
                if let (Some(file), Some(trial)) = (
                    cells.get(file_at),
                    cells.get(trial_at).and_then(|v| v.parse().ok()),
                ) {
                    winning.push(((*file).to_string(), trial));
                }
            }
        }
    }
    if winning.is_empty() {
        let trial: usize = first
            .get(col("trial")?)
            .context("trial cell")?
            .parse()
            .context("trial number")?;
        winning.push((String::new(), trial));
    }

    let detail = fs::read_to_string(dir.join("search_detail.csv")).context("search_detail.csv")?;
    let mut dlines = detail.lines();
    let dheader: Vec<&str> = dlines.next().context("detail header")?.split(',').collect();
    let dcol = |name: &str| -> Result<usize> {
        dheader
            .iter()
            .position(|h| *h == name)
            .with_context(|| format!("detail column {name}"))
    };
    let trial_i = dcol("trial")?;
    let seed_i = dcol("seed")?;
    let file_i = dcol("file")?;
    let ari_i = dcol("ari")?;
    let nmi_i = dcol("nmi")?;
    let purity_i = dcol("purity")?;
    let ts_i = dcol("ts")?;
    let roc_i = dcol("outlier_roc_auc")?;
    let ap_i = dcol("outlier_ap")?;
    let elapsed_i = dheader.iter().position(|h| *h == "elapsed_s");
    let opt = |name: &str| dheader.iter().position(|h| *h == name);
    let cell = |cells: &[&str], idx: usize| -> f64 {
        cells
            .get(idx)
            .map(|v| {
                let text = v.trim();
                if text.is_empty() || text.eq_ignore_ascii_case("n/a") {
                    f64::NAN
                } else {
                    text.parse().unwrap_or(f64::NAN)
                }
            })
            .unwrap_or(f64::NAN)
    };
    let cell_opt = |cells: &[&str], idx: Option<usize>| -> f64 {
        idx.map(|i| cell(cells, i)).unwrap_or(f64::NAN)
    };
    let mut seeds = Vec::new();
    for line in dlines {
        if line.is_empty() {
            continue;
        }
        let cells: Vec<&str> = line.split(',').collect();
        let row_trial: usize = cells.get(trial_i).context("detail trial")?.parse()?;
        let row_file = cells.get(file_i).context("detail file")?.to_string();
        let keep = winning
            .iter()
            .any(|(file, trial)| *trial == row_trial && (file.is_empty() || file == &row_file));
        if !keep {
            continue;
        }
        let trials_to_best = winning
            .iter()
            .find(|(file, _)| file.is_empty() || file == &row_file)
            .map(|(_, trial)| *trial);
        seeds.push(SeedRow {
            file: row_file,
            seed: cells.get(seed_i).context("detail seed")?.parse()?,
            ari: cell(&cells, ari_i),
            nmi: cell(&cells, nmi_i),
            purity: cell(&cells, purity_i),
            ts: cell(&cells, ts_i),
            roc: cell(&cells, roc_i),
            ap: cell(&cells, ap_i),
            homogeneity: cell_opt(&cells, opt("homogeneity")),
            completeness: cell_opt(&cells, opt("completeness")),
            v_measure: cell_opt(&cells, opt("v_measure")),
            macro_f1: cell_opt(&cells, opt("macro_f1")),
            ami: cell_opt(&cells, opt("ami")),
            cmm: cell_opt(&cells, opt("cmm")),
            outlier_p_at_k: cell_opt(&cells, opt("outlier_p_at_k")),
            outlier_tpr_at_fpr: cell_opt(&cells, opt("outlier_tpr_at_fpr")),
            h_ari: cell_opt(&cells, opt("h_ari")),
            h_nmi: cell_opt(&cells, opt("h_nmi")),
            h_purity: cell_opt(&cells, opt("h_purity")),
            h_homogeneity: cell_opt(&cells, opt("h_homogeneity")),
            h_completeness: cell_opt(&cells, opt("h_completeness")),
            h_v_measure: cell_opt(&cells, opt("h_v_measure")),
            h_macro_f1: cell_opt(&cells, opt("h_macro_f1")),
            h_ami: cell_opt(&cells, opt("h_ami")),
            h_cmm: cell_opt(&cells, opt("h_cmm")),
            h_outlier_roc_auc: cell_opt(&cells, opt("h_outlier_roc_auc")),
            h_outlier_ap: cell_opt(&cells, opt("h_outlier_ap")),
            h_outlier_p_at_k: cell_opt(&cells, opt("h_outlier_p_at_k")),
            h_outlier_tpr_at_fpr: cell_opt(&cells, opt("h_outlier_tpr_at_fpr")),
            elapsed_s: cell_opt(&cells, elapsed_i),
            trials_to_best,
        });
    }

    for name in [
        "search.csv",
        "search_detail.csv",
        "search.md",
        "search.html",
        "search_run.log",
        ".active-trial",
    ] {
        let path = dir.join(name);
        if path.exists() {
            fs::remove_file(path)?;
        }
    }
    let trial = winning.first().map(|(_, trial)| *trial).unwrap_or(0);
    Ok((trial, n_trials, seeds))
}

fn csv_cell(value: &str) -> String {
    if value.contains([',', '"', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn fmt(v: f64) -> String {
    if v.is_finite() {
        format!("{v:.4}")
    } else {
        "n/a".into()
    }
}
