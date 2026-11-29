mod arff;
mod grid;
mod metrics;
mod report;
mod scatter;
mod slots;
mod tpe_search;

use anyhow::{bail, Context, Result};
use clap::{Parser, ValueEnum};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use sdostream_clust::{
    ComplementarityRatioAgg, ObserverScatterPoint, SdoStreamClust, SdoStreamClustConfig,
    StreamBatchMode, UNASSIGNED_LABEL,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use arff::{load_arff, scale_features_unit_box};
use grid::{
    expand_grid, mean_std, pick_metric, sample_random, FloatSpec, HParams, RankMetric, SearchMode,
    SearchSpace, UsizeSpec,
};
use metrics::{scores_after, unique_pred_over_time, window_scores};
use report::{
    plot_clusters_over_time, plot_label_hist, plot_scores_over_time, write_predictions,
    write_search_reports, write_summaries, FileResult, PointEval, SearchDetailRow, SearchMeta,
    SearchTrialRow,
};
use scatter::write_scatter_html;
use slots::{
    next_einzel_id, prepare_slot, prepare_trial_folder, trial_dir, write_active_trial, Slot, TrialId,
};

const DEFAULT_FILE: &str = "synthetic/sequential_clean/sequentialdata_clean_1.arff";

/// Aggregation of neighbor ratios `d / cutoff_x` into complementarity `r`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum RatioAgg {
    Max,
    Min,
    Mean,
    Median,
    GeometricMean,
}

impl RatioAgg {
    fn as_str(self) -> &'static str {
        match self {
            Self::Max => "max",
            Self::Min => "min",
            Self::Mean => "mean",
            Self::Median => "median",
            Self::GeometricMean => "geometric-mean",
        }
    }

    fn to_lib(self) -> ComplementarityRatioAgg {
        match self {
            Self::Max => ComplementarityRatioAgg::Max,
            Self::Min => ComplementarityRatioAgg::Min,
            Self::Mean => ComplementarityRatioAgg::Mean,
            Self::Median => ComplementarityRatioAgg::Median,
            Self::GeometricMean => ComplementarityRatioAgg::GeometricMean,
        }
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "sdostream-clust-eval",
    about = "Evaluate SDOstream-clust on ARFF stream datasets"
)]
struct Args {
    /// Root directory of ARFF datasets (not copied into the repo).
    #[arg(long, default_value = "../data")]
    data_dir: PathBuf,

    /// Output directory for CSV / Markdown / HTML / SVG.
    #[arg(long, default_value = "out")]
    out_dir: PathBuf,

    /// Single ARFF path relative to --data-dir (or absolute).
    #[arg(long)]
    file: Option<PathBuf>,

    /// Glob relative to --data-dir, e.g. `synthetic/sequential_clean/*.arff`.
    #[arg(long)]
    glob: Option<String>,

    /// Hyperparameter search: `grid` (comma lists), `random`, or `tpe` (ranges / lists).
    #[arg(long)]
    search: Option<SearchMode>,

    /// Number of search trials (required with `--search random` or `--search tpe`).
    #[arg(long)]
    n_trials: Option<usize>,

    /// RNG seed for search draws / TPE sampler (not the model seed).
    #[arg(long, default_value_t = 0)]
    search_seed: u64,

    /// Float ranges drawn uniformly in log space. Names: `t`, `chi`, `zeta`, `rho`,
    /// `target-sampling-rate`, `neutral-ratio`, `max-weight`. Each must be a `lo:hi` range with `lo > 0`.
    #[arg(long, value_delimiter = ',')]
    log_scale: Vec<String>,

    /// Ranking metric for search tables.
    #[arg(long, default_value = "ari")]
    metric: RankMetric,

    #[arg(long, default_value = "100")]
    k: UsizeSpec,
    #[arg(long, default_value = "5")]
    x: UsizeSpec,
    #[arg(long, default_value = "250.0")]
    t: FloatSpec,
    /// Graph-cutoff χ: proportion of `k` in `(0, 1]`, or absolute integer rank `≥ 3`.
    #[arg(long, default_value = "0.15")]
    chi: FloatSpec,
    #[arg(long, default_value = "0.5")]
    zeta: FloatSpec,
    #[arg(long, default_value = "0.1")]
    rho: FloatSpec,
    /// Minimum DFS component size for a cluster (`e ≥ 1`).
    #[arg(long, default_value = "3")]
    e: UsizeSpec,
    #[arg(long, default_value_t = 0)]
    seed: u64,
    #[arg(long, default_value = "0.2")]
    target_sampling_rate: FloatSpec,
    /// Density ratio `r` at which complementarity weight is neutral (`w = 1`).
    #[arg(long, default_value = "1.0")]
    neutral_ratio: FloatSpec,
    /// Asymptotic maximum complementarity weight (`w → max_weight` for large `r`).
    #[arg(long, default_value = "2.0")]
    max_weight: FloatSpec,
    /// `parallel` (default) or `incremental`. Used for evaluation and `--search`.
    #[arg(long, default_value = "parallel")]
    batch_mode: String,
    /// Chunk size for `--batch-mode parallel`.
    #[arg(long, default_value_t = 16)]
    chunk_size: usize,
    /// Last-N window for extra ARI/NMI/purity (0 disables).
    #[arg(long, default_value_t = 1000)]
    window: usize,
    /// Leading points excluded from ARI / NMI / purity. The model still sees them.
    #[arg(long, default_value_t = 0)]
    score_offset: usize,
    /// Write per-point predictions.csv (large). Ignored with `--search`.
    #[arg(long, default_value_t = false)]
    write_predictions: bool,
    /// Feature index for scatter x-axis (0-based). Ignored with `--search`.
    #[arg(long, default_value_t = 0)]
    viz_x: usize,
    /// Feature index for scatter y-axis (0-based). With one feature, y is the stream index.
    #[arg(long, default_value_t = 1)]
    viz_y: usize,
    /// Skip the HTML scatter player. Ignored with `--search`.
    #[arg(long, default_value_t = false)]
    no_viz: bool,
    /// Force the HTML scatter player when multiple input files would default to `--no-viz`.
    #[arg(long, default_value_t = false)]
    viz: bool,
    /// Replace the active eval or search slot without keeping the previous files.
    #[arg(long, default_value_t = false)]
    overwrite: bool,
    /// Move the active eval or search slot under `out/archive/…` before writing.
    #[arg(long, default_value_t = false)]
    archive: bool,
    /// Write eval artifacts under `trials/trial-<id>/` (`12` or `e3`). Default: next `eN`.
    #[arg(long)]
    trial_out: Option<String>,
    /// Mark this trial as `.active-trial` after a successful eval.
    /// Einzellläufe (`eN`) always become active; search materializations need this flag.
    #[arg(long, default_value_t = false)]
    activate: bool,
    /// Disable complementarity-weighted sampling (default: sampling on).
    #[arg(
        long = "no-weighted-sampling",
        visible_alias = "no-ipw-sampling",
        default_value_t = false
    )]
    no_weighted_sampling: bool,
    /// Enable complementarity-weighted observe hits (default: observe off).
    #[arg(
        long = "weighted-observe",
        visible_alias = "ipw-observe",
        default_value_t = false
    )]
    weighted_observe: bool,
    /// Shorthand: disable both weighted sampling and observe (`w = 1`). Overrides the flags above.
    #[arg(
        long = "no-importance-weighted",
        visible_alias = "no-ipw",
        default_value_t = false
    )]
    no_importance_weighted: bool,
    /// How neighbor ratios `d / cutoff_x` are reduced to complementarity `r`.
    #[arg(long, value_enum, default_value = "geometric-mean")]
    ratio_agg: RatioAgg,
    /// Reverse-stream warmup on the same model, then forward eval.
    /// Metrics / SVGs / predictions use the forward pass only; scatter keeps both
    /// (warmup hidden by default, toggle in the player).
    #[arg(long, default_value_t = false)]
    reverse_warmup: bool,
}

impl Args {
    /// Effective IPW switches after applying `--no-ipw`.
    fn ipw_flags(&self) -> (bool, bool) {
        if self.no_importance_weighted {
            (false, false)
        } else {
            (!self.no_weighted_sampling, self.weighted_observe)
        }
    }
}

fn search_space(args: &Args) -> Result<SearchSpace> {
    let mut space = SearchSpace {
        k: args.k.clone(),
        x: args.x.clone(),
        t: args.t.clone(),
        chi: args.chi.clone(),
        zeta: args.zeta.clone(),
        rho: args.rho.clone(),
        target_sampling_rate: args.target_sampling_rate.clone(),
        neutral_ratio: args.neutral_ratio.clone(),
        max_weight: args.max_weight.clone(),
        e: args.e.clone(),
    };
    if !args.log_scale.is_empty() {
        if args.search.is_none() {
            bail!("--log-scale requires --search random or --search tpe");
        }
        space.apply_log_scale(&args.log_scale)?;
    }
    Ok(space)
}

fn collect_files(args: &Args) -> Result<Vec<PathBuf>> {
    if args.file.is_some() && args.glob.is_some() {
        bail!("pass either --file or --glob, not both");
    }
    if let Some(rel) = &args.file {
        let p = if rel.is_absolute() {
            rel.clone()
        } else {
            args.data_dir.join(rel)
        };
        return Ok(vec![p]);
    }
    if let Some(pattern) = &args.glob {
        let joined = args.data_dir.join(pattern);
        let pattern_str = joined.to_str().context("glob path is not valid UTF-8")?;
        let mut files: Vec<PathBuf> = glob::glob(pattern_str)
            .with_context(|| format!("glob {pattern_str}"))?
            .filter_map(|e| e.ok())
            .filter(|p| p.is_file())
            .collect();
        files.sort();
        if files.is_empty() {
            bail!("no files matched {pattern_str}");
        }
        return Ok(files);
    }
    Ok(vec![args.data_dir.join(DEFAULT_FILE)])
}

fn rel_path(data_dir: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(data_dir)
        .map(Path::to_path_buf)
        .unwrap_or_else(|_| path.to_path_buf())
}

fn rel_display(data_dir: &Path, path: &Path) -> String {
    rel_path(data_dir, path).display().to_string()
}

/// Directory under `--out-dir` matching the glob prefix, e.g.
/// `synthetic/sequential_clean/*.arff` → `synthetic/sequential_clean`.
fn glob_literal_dir(pattern: &str) -> PathBuf {
    let mut buf = PathBuf::new();
    for component in Path::new(pattern).components() {
        let s = component.as_os_str().to_string_lossy();
        if s.contains('*') || s.contains('?') || s.contains('[') {
            break;
        }
        buf.push(component);
    }
    buf
}

fn report_root(args: &Args, files: &[PathBuf]) -> PathBuf {
    if let Some(pattern) = &args.glob {
        return args.out_dir.join(glob_literal_dir(pattern));
    }
    file_report_dir(&args.out_dir, &args.data_dir, &files[0])
}

/// `--file a/b/name.arff` → `out_dir/a/b/name` (no extension).
fn file_report_dir(out_dir: &Path, data_dir: &Path, arff: &Path) -> PathBuf {
    out_dir.join(rel_path(data_dir, arff).with_extension(""))
}

fn resolve_trial_id(args: &Args, report_root: &Path) -> Result<TrialId> {
    if let Some(raw) = &args.trial_out {
        TrialId::parse(raw)
    } else {
        next_einzel_id(report_root)
    }
}

fn resolve_no_viz(args: &Args, n_files: usize) -> Result<bool> {
    if args.viz && args.no_viz {
        bail!("--viz and --no-viz cannot be combined");
    }
    if args.viz {
        return Ok(false);
    }
    if args.no_viz {
        return Ok(true);
    }
    Ok(n_files > 1)
}

fn batch_mode(args: &Args) -> Result<Option<StreamBatchMode>> {
    match args.batch_mode.as_str() {
        "incremental" => Ok(None),
        "parallel" => Ok(Some(StreamBatchMode::Parallel {
            chunk_size: args.chunk_size,
        })),
        other => bail!("batch_mode must be incremental or parallel, got {other}"),
    }
}

fn reverse_row_major(features: &[f64], n_rows: usize, n_features: usize) -> Vec<f64> {
    let mut out = Vec::with_capacity(features.len());
    for i in (0..n_rows).rev() {
        let start = i * n_features;
        out.extend_from_slice(&features[start..start + n_features]);
    }
    out
}

struct FileEval {
    eval: PointEval,
    /// Forward-pass only (metrics / SVGs / predictions).
    y_true: Vec<i64>,
    y_pred: Vec<i64>,
    scores_vec: Vec<f64>,
    /// Scatter stream: reverse+forward when `--reverse-warmup`, else forward.
    viz_features: Vec<f64>,
    viz_y_true: Vec<i64>,
    viz_y_pred: Vec<i64>,
    viz_frames: Option<Vec<Vec<ObserverScatterPoint>>>,
    warmup_n: usize,
}

fn eval_file(args: &Args, hp: &HParams, path: &Path) -> Result<PointEval> {
    Ok(eval_file_with_preds(args, hp, path, false)?.eval)
}

fn eval_file_with_preds(
    args: &Args,
    hp: &HParams,
    path: &Path,
    snapshot_observers: bool,
) -> Result<FileEval> {
    let mut table = load_arff(path)?;
    scale_features_unit_box(&mut table);
    let n_features = table.n_features;
    let n_rows = table.n_rows;
    let mut config = SdoStreamClustConfig::new(
        hp.k, hp.x, hp.rho, args.seed, hp.t, n_features, hp.chi, hp.zeta,
    )
    .with_e(hp.e)
    .with_target_sampling_rate(hp.target_sampling_rate)
    .with_neutral_ratio(hp.neutral_ratio)
    .with_max_weight(hp.max_weight);
    let (weighted_sampling, weighted_observe) = args.ipw_flags();
    config = config
        .with_importance_weighted_sampling(weighted_sampling)
        .with_importance_weighted_observe(weighted_observe)
        .with_complementarity_ratio_agg(args.ratio_agg.to_lib());
    if let Some(mode) = batch_mode(args)? {
        config = config.with_batch_mode(mode);
    }

    let mut model = SdoStreamClust::new(config).context("construct SdoStreamClust")?;
    let t0 = Instant::now();
    let y_idx = if n_features == 1 {
        None
    } else {
        Some(args.viz_y)
    };

    let mut warmup_y_pred: Option<Vec<i64>> = None;
    let mut warmup_frames: Option<Vec<Vec<ObserverScatterPoint>>> = None;
    if args.reverse_warmup {
        let rev_features = reverse_row_major(&table.features, n_rows, n_features);
        let times_rev: Vec<f64> = (1..=n_rows).map(|i| i as f64).collect();
        if snapshot_observers {
            let (outcomes, frames) = model
                .learn_with_observer_scatter(
                    &rev_features,
                    n_rows,
                    Some(&times_rev),
                    args.viz_x,
                    y_idx,
                )
                .context("reverse warmup learn")?;
            warmup_y_pred = Some(outcomes.iter().map(|o| o.label).collect());
            warmup_frames = Some(frames);
        } else {
            let _ = model
                .learn(&rev_features, n_rows, Some(&times_rev))
                .context("reverse warmup learn")?;
        }
    }

    let times_fwd: Vec<f64> = if args.reverse_warmup {
        ((n_rows + 1)..=(2 * n_rows)).map(|i| i as f64).collect()
    } else {
        (1..=n_rows).map(|i| i as f64).collect()
    };
    let times_fwd_ref = Some(times_fwd.as_slice());

    let (outcomes, forward_frames) = if snapshot_observers {
        let (outcomes, frames) = model
            .learn_with_observer_scatter(
                &table.features,
                n_rows,
                times_fwd_ref,
                args.viz_x,
                y_idx,
            )
            .context("learn")?;
        (outcomes, Some(frames))
    } else {
        let outcomes = model
            .learn(&table.features, n_rows, times_fwd_ref)
            .context("learn")?;
        (outcomes, None)
    };
    let elapsed = t0.elapsed();

    let y_pred: Vec<i64> = outcomes.iter().map(|o| o.label).collect();
    let scores_vec: Vec<f64> = outcomes.iter().map(|o| o.score).collect();
    let n_unassigned = y_pred.iter().filter(|&&l| l == UNASSIGNED_LABEL).count();
    let n_noise_true = table.labels.iter().filter(|&&l| l == -1).count();
    let sc = scores_after(&table.labels, &y_pred, args.score_offset);
    let win = if args.window > 0 {
        window_scores(&table.labels, &y_pred, args.window)
    } else {
        None
    };

    let (viz_features, viz_y_true, viz_y_pred, viz_frames, warmup_n) =
        if args.reverse_warmup && snapshot_observers {
            let warm_pred = warmup_y_pred.expect("warmup preds");
            let warm_frames = warmup_frames.expect("warmup frames");
            let mut vf = reverse_row_major(&table.features, n_rows, n_features);
            vf.extend_from_slice(&table.features);
            let mut vt: Vec<i64> = table.labels.iter().rev().copied().collect();
            vt.extend_from_slice(&table.labels);
            let mut vp = warm_pred;
            vp.extend_from_slice(&y_pred);
            let mut frames = warm_frames;
            frames.extend(forward_frames.expect("forward frames"));
            (vf, vt, vp, Some(frames), n_rows)
        } else {
            (
                table.features.clone(),
                table.labels.clone(),
                y_pred.clone(),
                forward_frames,
                0,
            )
        };

    Ok(FileEval {
        eval: PointEval {
            rel_path: rel_display(&args.data_dir, path),
            n_rows,
            n_features,
            n_noise_true,
            n_unassigned,
            scores: sc,
            window: win,
            elapsed_s: elapsed.as_secs_f64(),
        },
        y_true: table.labels,
        y_pred,
        scores_vec,
        viz_features,
        viz_y_true,
        viz_y_pred,
        viz_frames,
        warmup_n,
    })
}

fn run_one(
    args: &Args,
    hp: &HParams,
    path: &Path,
    write_root: &Path,
    no_viz: bool,
) -> Result<FileResult> {
    let fe = eval_file_with_preds(args, hp, path, !no_viz)?;
    let eval = &fe.eval;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("dataset");
    let plots_dir = write_root;
    fs::create_dir_all(plots_dir).with_context(|| format!("mkdir {}", plots_dir.display()))?;
    let hist_svg = plots_dir.join(format!("{stem}_hist.svg"));
    let clusters_svg = plots_dir.join(format!("{stem}_clusters.svg"));
    let scores_svg = plots_dir.join(format!("{stem}_scores.svg"));

    plot_label_hist(&hist_svg, &fe.y_pred)?;
    plot_clusters_over_time(&clusters_svg, &unique_pred_over_time(&fe.y_pred, 400))?;
    plot_scores_over_time(&scores_svg, &fe.scores_vec, 400)?;

    let scatter_html = if no_viz {
        None
    } else {
        let scatter_path = plots_dir.join(format!("{stem}_scatter.html"));
        let viz_step = if args.batch_mode == "incremental" {
            1
        } else {
            args.chunk_size.max(1)
        };
        write_scatter_html(
            &scatter_path,
            &eval.rel_path,
            &fe.viz_features,
            eval.n_features,
            &fe.viz_y_true,
            &fe.viz_y_pred,
            args.viz_x,
            args.viz_y,
            args.window,
            viz_step,
            fe.warmup_n,
            fe.viz_frames.as_deref(),
        )?;
        Some(scatter_path)
    };

    if args.write_predictions {
        write_predictions(
            &plots_dir.join(format!("{stem}_predictions.csv")),
            &fe.y_true,
            &fe.y_pred,
            &fe.scores_vec,
        )?;
    }

    eprintln!(
        "{}: n={} d={} ARI={} NMI={} purity={} unassigned={} ({:.2}s)",
        eval.rel_path,
        eval.n_rows,
        eval.n_features,
        fmt_f(eval.scores.ari),
        fmt_f(eval.scores.nmi),
        fmt_f(eval.scores.purity),
        eval.n_unassigned,
        eval.elapsed_s,
    );

    Ok(FileResult {
        eval: fe.eval,
        hist_svg,
        clusters_svg,
        scores_svg,
        scatter_html,
    })
}

fn fmt_f(v: f64) -> String {
    if v.is_finite() {
        format!("{v:.4}")
    } else {
        "n/a".into()
    }
}

fn better_metric(a: f64, b: f64) -> std::cmp::Ordering {
    match (a.is_finite(), b.is_finite()) {
        (true, true) => b.partial_cmp(&a).unwrap_or(std::cmp::Ordering::Equal),
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        (false, false) => std::cmp::Ordering::Equal,
    }
}

fn eval_trial_across_files(
    args: &Args,
    files: &[PathBuf],
    trial_no: usize,
    n_hp: usize,
    hp: &HParams,
    details: &mut Vec<SearchDetailRow>,
) -> Option<SearchTrialRow> {
    let mut evals = Vec::new();
    for path in files {
        eprintln!(
            "trial {trial_no}/{n_hp} {} {}",
            hp,
            rel_display(&args.data_dir, path)
        );
        match eval_file(args, hp, path) {
            Ok(ev) => {
                eprintln!(
                    "  ARI={} NMI={} purity={} ({:.2}s)",
                    fmt_f(ev.scores.ari),
                    fmt_f(ev.scores.nmi),
                    fmt_f(ev.scores.purity),
                    ev.elapsed_s,
                );
                details.push(SearchDetailRow {
                    trial: trial_no,
                    hparams: *hp,
                    eval: ev.clone(),
                });
                evals.push(ev);
            }
            Err(e) => {
                eprintln!("  skip {}: {e:#}", rel_display(&args.data_dir, path));
            }
        }
    }
    if evals.is_empty() {
        eprintln!("skip trial {trial_no}: no successful dataset runs");
        return None;
    }
    let ari: Vec<f64> = evals.iter().map(|e| e.scores.ari).collect();
    let nmi: Vec<f64> = evals.iter().map(|e| e.scores.nmi).collect();
    let purity: Vec<f64> = evals.iter().map(|e| e.scores.purity).collect();
    let (mean_ari, std_ari) = mean_std(&ari);
    let (mean_nmi, std_nmi) = mean_std(&nmi);
    let (mean_purity, std_purity) = mean_std(&purity);
    let mean_n_unassigned =
        evals.iter().map(|e| e.n_unassigned as f64).sum::<f64>() / evals.len() as f64;
    let elapsed_s = evals.iter().map(|e| e.elapsed_s).sum::<f64>();
    Some(SearchTrialRow {
        trial: trial_no,
        hparams: *hp,
        n_files: evals.len(),
        mean_ari,
        std_ari,
        mean_nmi,
        std_nmi,
        mean_purity,
        std_purity,
        mean_n_unassigned,
        elapsed_s,
    })
}

fn run_search(args: &Args, files: &[PathBuf], report_root: &Path) -> Result<()> {
    if args.trial_out.is_some() {
        bail!("--trial-out cannot be combined with --search");
    }
    prepare_slot(
        report_root,
        &args.out_dir,
        Slot::Search,
        args.archive,
        args.overwrite,
    )?;
    let space = search_space(args)?;
    let mode = args.search.expect("search mode");
    match mode {
        SearchMode::Grid => {
            if args.n_trials.is_some() {
                bail!("--n-trials is only valid with --search random or --search tpe");
            }
            if space.has_range() {
                bail!(
                    "ranges (lo:hi) require --search random or --search tpe; use comma lists for --search grid"
                );
            }
        }
        SearchMode::Random => {
            if args.n_trials.is_none() {
                bail!("--search random requires --n-trials");
            }
        }
        SearchMode::Tpe => {
            if args.n_trials.is_none() {
                bail!("--search tpe requires --n-trials");
            }
        }
    }
    if args.write_predictions {
        eprintln!("note: --write-predictions is ignored with --search");
    }
    if args.no_viz {
        eprintln!("note: --no-viz is unused with --search (no scatter player)");
    }

    let mut trial_rows = Vec::new();
    let mut details = Vec::new();
    let n_hp;

    match mode {
        SearchMode::Grid | SearchMode::Random => {
            let trials_hp = match mode {
                SearchMode::Grid => expand_grid(&space)?,
                SearchMode::Random => {
                    let n = args.n_trials.unwrap();
                    let mut rng = ChaCha8Rng::seed_from_u64(args.search_seed);
                    sample_random(&space, n, &mut rng)?
                }
                SearchMode::Tpe => unreachable!(),
            };
            n_hp = trials_hp.len();
            trial_rows.reserve(n_hp);
            for (i, hp) in trials_hp.iter().enumerate() {
                let trial_no = i + 1;
                if let Some(row) =
                    eval_trial_across_files(args, files, trial_no, n_hp, hp, &mut details)
                {
                    trial_rows.push(row);
                }
            }
        }
        SearchMode::Tpe => {
            let n = args.n_trials.unwrap();
            n_hp = n;
            trial_rows.reserve(n);
            tpe_search::run_tpe_search(&space, n, args.search_seed, |trial_no, n_trials, hp| {
                match eval_trial_across_files(
                    args,
                    files,
                    trial_no,
                    n_trials,
                    hp,
                    &mut details,
                ) {
                    Some(row) => {
                        let score =
                            pick_metric(args.metric, row.mean_ari, row.mean_nmi, row.mean_purity);
                        trial_rows.push(row);
                        Ok(Some(score))
                    }
                    None => Ok(None),
                }
            })?;
        }
    }

    if trial_rows.is_empty() {
        bail!("search produced no completed trials");
    }

    trial_rows.sort_by(|a, b| {
        let va = pick_metric(args.metric, a.mean_ari, a.mean_nmi, a.mean_purity);
        let vb = pick_metric(args.metric, b.mean_ari, b.mean_nmi, b.mean_purity);
        better_metric(va, vb)
    });

    let (weighted_sampling, weighted_observe) = args.ipw_flags();
    write_search_reports(
        report_root,
        &trial_rows,
        &details,
        &SearchMeta {
            mode,
            metric: args.metric,
            n_trials: n_hp,
            search_seed: args.search_seed,
            log_scale: space.log_scale_names().join(","),
            window: args.window,
            score_offset: args.score_offset,
            seed: args.seed,
            batch_mode: args.batch_mode.clone(),
            chunk_size: args.chunk_size,
            weighted_sampling,
            weighted_observe,
            ratio_agg: args.ratio_agg.as_str().to_string(),
            reverse_warmup: args.reverse_warmup,
            data_dir: args.data_dir.display().to_string(),
            out_dir: args.out_dir.display().to_string(),
            file: args
                .file
                .as_ref()
                .map(|p| p.display().to_string())
                .or_else(|| {
                    if args.glob.is_none() {
                        Some(DEFAULT_FILE.to_string())
                    } else {
                        None
                    }
                }),
            glob: args.glob.clone(),
        },
    )?;

    let best = &trial_rows[0];
    eprintln!(
        "best trial {}: {} mean_{}={}",
        best.trial,
        hp_brief(&best.hparams),
        args.metric.as_str(),
        fmt_f(pick_metric(
            args.metric,
            best.mean_ari,
            best.mean_nmi,
            best.mean_purity
        )),
    );
    eprintln!(
        "wrote {} (search.csv, search_detail.csv, search.md, search.html)",
        report_root.display()
    );
    Ok(())
}

fn hp_brief(h: &HParams) -> String {
    format!(
        "k={} x={} t={} chi={} zeta={} rho={} rate={} neutral={} max_w={} e={}",
        h.k,
        h.x,
        h.t,
        h.chi,
        h.zeta,
        h.rho,
        h.target_sampling_rate,
        h.neutral_ratio,
        h.max_weight,
        h.e
    )
}

fn main() -> Result<()> {
    let args = Args::parse();
    if args.archive && args.overwrite {
        bail!("--archive and --overwrite cannot be combined");
    }
    let files = collect_files(&args)?;
    if files.is_empty() {
        bail!("no input files");
    }
    for path in &files {
        if !path.exists() {
            bail!("file not found: {}", path.display());
        }
    }
    let no_viz = resolve_no_viz(&args, files.len())?;
    let report_root = report_root(&args, &files);
    fs::create_dir_all(&report_root).with_context(|| format!("mkdir {}", report_root.display()))?;

    if args.search.is_some() {
        return run_search(&args, &files, &report_root);
    }

    if args.archive {
        bail!("--archive is only valid with --search (eval runs use trials/trial-eN)");
    }

    let trial = resolve_trial_id(&args, &report_root)?;
    let write_root = trial_dir(&report_root, &trial);
    // Replace only this trial folder (never the report-root eval slot).
    prepare_trial_folder(&write_root, true)?;
    fs::create_dir_all(&write_root).with_context(|| format!("mkdir {}", write_root.display()))?;

    let space = search_space(&args)?;
    if space.has_list_or_range() {
        bail!("comma lists and ranges require --search grid, --search random, or --search tpe");
    }
    let hp = space.as_fixed()?;
    let mut results = Vec::with_capacity(files.len());
    for path in &files {
        results.push(run_one(&args, &hp, path, &write_root, no_viz)?);
    }
    let (weighted_sampling, weighted_observe) = args.ipw_flags();
    write_summaries(
        &write_root,
        &results,
        args.window,
        args.score_offset,
        &hp,
        &args.batch_mode,
        args.chunk_size,
        weighted_sampling,
        weighted_observe,
        args.ratio_agg.as_str(),
        args.reverse_warmup,
    )?;
    let become_active = trial.is_einzel() || args.activate;
    if become_active {
        write_active_trial(&report_root, &trial)?;
    }
    eprintln!(
        "wrote {} (summary.csv, summary.md, index.html){}",
        write_root.display(),
        if become_active {
            format!("; active={}", trial.as_str())
        } else {
            String::new()
        }
    );
    Ok(())
}
