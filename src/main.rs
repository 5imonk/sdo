// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use anyhow::{bail, Context, Result};
use clap::{ArgAction, Parser, ValueEnum};
use rand::Rng;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use sdostream::{OutlierScoreMode, SdoStream, SdoStreamConfig};
use sdostream_clust::{
    ComplementarityRatioAgg, InitialCounts, InitialModelSpec, InitialPoints, ObserverScatterTrace,
    SampleRepair, SdoStreamClust, SdoStreamClustConfig, StreamBatchMode, UNASSIGNED_LABEL,
};
use sdostream_clust_eval::{
    artifacts, arff, baselines, experiment, grid, metrics, report, scatter, schema, slots, stop,
    tpe_search,
};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use arff::{
    apply_unit_box, feature_span, feature_span_prefix, load_arff, load_initial_arff,
    reverse_warmup_times, scale_features_unit_box, stream_times,
};
use grid::{
    expand_grid, mean_std, median_min_max, pad_repeats, repeat_optimistic_bound, repeat_reduce,
    sample_random, FloatSpec, HParams, RankMetric, RepeatAgg, SampleKind, SearchMode, SearchSpace,
    TpeInit, UsizeSpec,
};
use metrics::{
    horizon_blocks, outlier_detection, point_cmm, scores_after, temporal_silhouette,
    unique_pred_over_time, window_bounds, window_outlier, window_scores, ClusterScores, HorizonBlock,
    HorizonMeans, OutlierDetection, TsParams,
};
use report::{
    extra_scores, load_prior_trials, plot_clusters_over_time, plot_label_hist,
    plot_scores_over_time, point_rank_score, prior_detail_lines, record_einzel_search,
    split_csv_line, write_predictions, write_search_reports, write_summaries, FileResult,
    PointEval, ScoreSpan, SearchDetailRow, SearchMeta, SearchTrialRow, SummaryFile, TrialKpi,
};
use scatter::write_scatter_html;
use slots::{
    next_einzel_id, prepare_slot, prepare_trial_folder, trial_dir, write_active_trial, Slot,
    TrialId,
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

/// CLI form of [`RepeatAgg`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum RepeatAggArg {
    PenalizedMedian,
    MeanStd,
    Cvar,
    LowerBound,
}

impl RepeatAggArg {
    fn to_grid(self) -> RepeatAgg {
        match self {
            Self::PenalizedMedian => RepeatAgg::PenalizedMedian,
            Self::MeanStd => RepeatAgg::MeanStd,
            Self::Cvar => RepeatAgg::Cvar,
            Self::LowerBound => RepeatAgg::LowerBound,
        }
    }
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

/// Clustering or outlier detection. Outlier runs SDOstream and ranks ROC-AUC by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum TaskArg {
    Cluster,
    Outlier,
}

impl TaskArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::Cluster => "cluster",
            Self::Outlier => "outlier",
        }
    }
}

/// Which outlier scores the stream writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum OutlierScoreArg {
    Both,
    Absolute,
    Relative,
}

impl OutlierScoreArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Absolute => "absolute",
            Self::Relative => "relative",
        }
    }

    fn to_lib(self) -> OutlierScoreMode {
        match self {
            Self::Both => OutlierScoreMode::Both,
            Self::Absolute => OutlierScoreMode::Absolute,
            Self::Relative => OutlierScoreMode::Relative,
        }
    }
}

/// Mid-batch `w(p)` repair. Default `full` matches the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum SampleRepairArg {
    Full,
    Candidate,
    Frozen,
}

impl SampleRepairArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Candidate => "candidate",
            Self::Frozen => "frozen",
        }
    }

    fn to_lib(self) -> SampleRepair {
        match self {
            Self::Full => SampleRepair::Full,
            Self::Candidate => SampleRepair::Candidate,
            Self::Frozen => SampleRepair::Frozen,
        }
    }
}

/// Baseline compared with SDOstream-clust. The SDO path does not use this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum BaselineKind {
    Dbstream,
    Denstream,
    Clustream,
}

impl BaselineKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Dbstream => "dbstream",
            Self::Denstream => "denstream",
            Self::Clustream => "clustream",
        }
    }
}

#[derive(Parser, Debug, Clone)]
#[command(
    name = "sdostream-clust-eval",
    about = "Evaluate SDOstream-clust on ARFF stream datasets. LGPL-3.0-only."
)]
struct Args {
    /// Root directory of ARFF datasets (not copied into the repo).
    #[arg(long, default_value = "../data")]
    data_dir: PathBuf,

    /// Output directory for CSV / Markdown / HTML / SVG.
    #[arg(long, default_value = "out")]
    out_dir: PathBuf,

    /// Single ARFF path relative to --data-dir (or absolute).
    /// A column named `time` or `timestamp` is the clock, not a feature.
    #[arg(long)]
    file: Option<PathBuf>,

    /// Score DBSTREAM, DenStream, or CluStream instead of SDOstream-clust.
    /// A trial writes the usual report. Search and experiment use the thesis space
    /// for every baseline flag that is left unset.
    #[arg(long, value_enum)]
    baseline: Option<BaselineKind>,
    /// DBSTREAM radius. Unset searches `[0.1, 3]`.
    #[arg(long)]
    clustering_threshold: Option<FloatSpec>,
    /// DBSTREAM fade `2^(-λ Δt)`. Unset searches `[0.01, 0.5]`.
    #[arg(long)]
    fading_factor: Option<FloatSpec>,
    /// DBSTREAM cleanup period, in points. Unset is 10.
    #[arg(long)]
    cleanup_interval: Option<UsizeSpec>,
    /// DBSTREAM shared-density edge threshold. Unset searches `[0.1, 0.9]`.
    #[arg(long)]
    intersection_factor: Option<FloatSpec>,
    /// DBSTREAM minimum stored weight of a strong leader. Unset searches `[0.1, 0.9]`.
    #[arg(long)]
    minimum_weight: Option<FloatSpec>,
    /// DenStream decay λ. Unset searches `[0.1, 0.9]`.
    #[arg(long)]
    decaying_factor: Option<FloatSpec>,
    /// DenStream outlier-to-potential ratio. `beta * mu` must exceed 1. Unset searches `[0.1, 0.9]`.
    #[arg(long)]
    beta: Option<FloatSpec>,
    /// DenStream dense-neighborhood weight. Unset is 20.
    #[arg(long)]
    mu: Option<FloatSpec>,
    /// DenStream neighborhood radius. Unset searches `[0.01, 0.3]`.
    #[arg(long)]
    epsilon: Option<FloatSpec>,
    /// DenStream points kept before the initial density pass. Unset is 40.
    #[arg(long)]
    n_samples_init: Option<UsizeSpec>,
    /// DenStream points per time step. Unset is 10.
    #[arg(long)]
    stream_speed: Option<UsizeSpec>,
    /// CluStream macro clusters. Unset follows κ, the non-noise ground-truth cluster count.
    #[arg(long)]
    n_macro_clusters: Option<UsizeSpec>,
    /// CluStream micro-cluster capacity. Unset is a quantile of `[5κ, 20κ]`.
    #[arg(long)]
    max_micro_clusters: Option<UsizeSpec>,
    /// CluStream radius multiplier. Unset searches `[1.5, 4]`.
    #[arg(long)]
    micro_cluster_r_factor: Option<FloatSpec>,
    /// CluStream relevance horizon. Unset is a quantile of `[10, 0.1 · n]`.
    #[arg(long)]
    time_window: Option<UsizeSpec>,
    /// CluStream steps between macro refits. Unset is 10.
    #[arg(long)]
    time_gap: Option<UsizeSpec>,
    /// CluStream macro-cluster half-life. Unset searches `[0.1, 0.9]`.
    #[arg(long)]
    halflife: Option<FloatSpec>,
    /// CluStream initial-center spread. Unset searches `[0.1, 5]`.
    #[arg(long)]
    sigma: Option<FloatSpec>,
    /// CluStream initial-center mean. Unset searches `[0, 1]`.
    #[arg(long)]
    clu_mu: Option<FloatSpec>,
    /// `cluster` scores SDOstream-clust or a cluster baseline. `outlier` scores SDOstream only.
    #[arg(long, value_enum, default_value = "cluster")]
    task: TaskArg,
    /// Set by an experiment arm: `sdo`, `sdostream`, `dbstream`, `denstream`, or `clustream`.
    #[arg(skip)]
    algorithm: String,

    /// Glob relative to --data-dir, e.g. `synthetic/sequential_clean/*.arff`.
    /// An I/O error on a match stops the run.
    #[arg(long)]
    glob: Option<String>,

    /// Hyperparameter search: `grid` (comma lists), `random`, `tpe`, or `de`.
    #[arg(long)]
    search: Option<SearchMode>,

    /// Number of search trials (required with `--search random`, `tpe`, or `de`). Must lie in 1..=10000.
    #[arg(long)]
    n_trials: Option<usize>,

    /// RNG seed for search draws / TPE / DE (not the model seed).
    #[arg(long, default_value_t = 0)]
    search_seed: u64,

    /// 1-based trial shard. Keeps trials where `(trial-1) % trial-shards == trial-shard-1`.
    /// TPE and DE require `--trial-shards 1` because the next draw depends on the previous score.
    #[arg(long, default_value_t = 1)]
    trial_shard: usize,

    /// Number of trial shards. The full sequence is still drawn from `--search-seed`.
    #[arg(long, default_value_t = 1)]
    trial_shards: usize,

    /// 1-based file shard over the sorted `--glob` / `--file` list.
    #[arg(long, default_value_t = 1)]
    file_shard: usize,

    /// Number of file shards.
    #[arg(long, default_value_t = 1)]
    file_shards: usize,

    /// 1-based shard of model repeats (`--seed`, `--seed+1`, …).
    #[arg(long, default_value_t = 1)]
    repeat_shard: usize,

    /// Number of repeat shards.
    #[arg(long, default_value_t = 1)]
    repeat_shards: usize,

    /// 1-based experiment-arm shard.
    #[arg(long, default_value_t = 1)]
    arm_shard: usize,

    /// Number of experiment-arm shards.
    #[arg(long, default_value_t = 1)]
    arm_shards: usize,

    /// 1-based shard of experiment repetitions (`--n-experiments`).
    #[arg(long, default_value_t = 1)]
    experiment_shard: usize,

    /// Number of experiment-repetition shards.
    #[arg(long, default_value_t = 1)]
    experiment_shards: usize,

    /// Random-search sequence: `uniform` (ChaCha8) or `sobol`.
    #[arg(long, default_value = "uniform")]
    sample: SampleKind,

    /// Completed trials before the TPE model takes over.
    #[arg(long, default_value_t = 10)]
    tpe_startup: usize,

    /// Fraction of completed trials TPE treats as good. Larger keeps the search wider.
    #[arg(long, default_value_t = 0.4)]
    tpe_gamma: f64,

    /// Startup sequence for TPE: `random` or `sobol` (same sequence as `--sample sobol`).
    #[arg(long, default_value = "random")]
    tpe_init: TpeInit,

    /// After TPE startup, probability of a uniform draw instead of a model proposal.
    #[arg(long, default_value_t = 0.25)]
    tpe_random: f64,

    /// DE population size. One generation costs this many completed trials.
    #[arg(long, default_value_t = 20)]
    de_population: usize,

    /// Stop TPE or DE after this many completed trials without a new best.
    /// `--n-trials` stays the maximum.
    #[arg(long)]
    stop_patience: Option<usize>,

    /// Minimum KPI gain that resets `--stop-patience`.
    #[arg(long, default_value_t = 0.0)]
    stop_min_delta: f64,

    /// Lookback of the running best for the relative plateau rule.
    #[arg(long)]
    stop_plateau_window: Option<usize>,

    /// Stop when the relative gain of the best over `--stop-plateau-window` is below this.
    #[arg(long)]
    stop_plateau_rel: Option<f64>,

    /// Ranges drawn uniformly in log space. Names include integers `k`, `x`, `e`
    /// and baseline ranges. Each must be a `lo:hi` range. Floats need `lo > 0`;
    /// integers need `lo >= 1`.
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
    /// Repeated evaluations of the same parameters. Seeds are `seed`, `seed+1`, …
    /// The trial KPI reduces those runs with `--repeat-agg`.
    #[arg(long, default_value_t = 1)]
    n_repeats: usize,
    /// How the per-seed scores collapse into the trial KPI.
    /// `penalized-median` at `0` is the median. `mean-std` at `0` is the mean.
    #[arg(long, value_enum, default_value = "penalized-median")]
    repeat_agg: RepeatAggArg,
    /// Scalar of `--repeat-agg`. Omitted values use the operator default:
    /// `0` penalized-median, `0.5` mean-std, `0.25` cvar, `1` lower-bound.
    #[arg(long)]
    repeat_agg_param: Option<f64>,
    /// TPE/DE: skip remaining KPI repeats once the optimistic bound cannot beat the current best.
    /// `--repeat-prune false` turns the rule off. Ignored unless `--n-repeats` is above `--repeat-prune-after`.
    #[arg(long, default_value_t = true, action = ArgAction::Set)]
    repeat_prune: bool,
    /// Completed repeats before `--repeat-prune` may skip the rest. Default 2.
    #[arg(long, default_value_t = 2)]
    repeat_prune_after: usize,
    /// Model seed for the extra scatter run. Drawn at random when omitted.
    /// Not included in the KPI median.
    #[arg(long)]
    viz_seed: Option<u64>,
    #[arg(long, default_value = "0.2")]
    target_sampling_rate: FloatSpec,
    /// Sampling density ratio `r` at which complementarity weight is neutral (`w(p) = 1`).
    #[arg(long, default_value = "1.0")]
    neutral_ratio: FloatSpec,
    /// Sampling asymptotic maximum complementarity weight (`w(p) → max_weight` for large `r`).
    #[arg(long, default_value = "2.0")]
    max_weight: FloatSpec,
    /// Observe density ratio `r` at which complementarity weight is neutral (`w(o) = 1`).
    #[arg(long, default_value = "1.0")]
    observe_neutral_ratio: FloatSpec,
    /// Observe asymptotic maximum complementarity weight (`w(o) → max_weight` for large `r`).
    #[arg(long, default_value = "2.0")]
    observe_max_weight: FloatSpec,
    /// Relative outlier score: `both`, `absolute`, or `relative`.
    #[arg(long, value_enum, default_value = "both")]
    outlier_score: OutlierScoreArg,
    /// Aggregator for the absolute outlier score.
    #[arg(long, value_enum, default_value = "median")]
    absolute_outlier_agg: RatioAgg,
    /// Aggregator for relative-score ratios `d / cutoff`.
    #[arg(long, value_enum, default_value = "geometric-mean")]
    relative_outlier_agg: RatioAgg,
    /// Relative score at `r = outlier_ref_ratio`. Fixed during search. In `(0, 1)`.
    #[arg(long, default_value_t = 0.5)]
    outlier_ref_prob: f64,
    /// Multiple of the active-`x` cutoff at which the relative score equals `--outlier-ref-prob`.
    #[arg(long, default_value = "5.0")]
    outlier_ref_ratio: FloatSpec,
    /// Extra ranks past χ. `(0, 1)` is a fraction; a non-negative integer is a count.
    /// Search ranges must stay in `(0, 1)`.
    #[arg(long, default_value = "1.0")]
    chi_buffer: FloatSpec,
    /// Replace a cluster label when the relative score exceeds 0.5.
    #[arg(long, default_value_t = true, action = ArgAction::Set)]
    label_outliers: bool,
    /// Weight each observer's label mass by its relative-score fit.
    #[arg(long, default_value_t = true, action = ArgAction::Set)]
    weight_labels_by_fit: bool,
    /// `parallel` (default) or `incremental`. Used for evaluation and `--search`.
    #[arg(long, default_value = "parallel")]
    batch_mode: String,
    /// Chunk size for `--batch-mode parallel`.
    #[arg(long, default_value_t = 16)]
    chunk_size: usize,
    /// Last-N window for extra ARI/NMI/purity (0 disables).
    #[arg(long, default_value_t = 1000)]
    window: usize,
    /// Tumbling block length for horizon means (`h_*`). 0 uses one block over the evaluated slice.
    #[arg(long, default_value_t = 1000)]
    horizon: usize,
    /// Half-life, in points, of the point-level CMM. 0 gives every point equal weight.
    #[arg(long, default_value_t = 1000)]
    cmm_horizon: usize,
    /// False-positive rate at which outlier TPR is read.
    #[arg(long, default_value_t = 0.01)]
    outlier_fpr: f64,
    /// Leading points left out of the scores and the temporal silhouette. The model still sees them.
    #[arg(long, default_value_t = 0)]
    score_offset: usize,
    /// Temporal-centroid window of the Temporal Silhouette.
    #[arg(long, default_value_t = 100)]
    ts_window: usize,
    /// Other-cluster neighbors of the Temporal Silhouette.
    #[arg(long, default_value_t = 1000)]
    ts_neighbors: usize,
    /// Weight of the inter-arrival penalty in the Temporal Silhouette.
    #[arg(long, default_value_t = 1.0)]
    ts_sigma: f64,
    /// Compute the Temporal Silhouette after each run. Off skips the expensive metric.
    #[arg(long, default_value_t = true, action = ArgAction::Set)]
    compute_ts: bool,
    /// Write per-point predictions.csv (large). Ignored with `--search`.
    #[arg(long, default_value_t = false)]
    write_predictions: bool,
    /// Opening scatter x-axis feature index (0-based). The player can switch axes. Ignored with `--search`.
    #[arg(long, default_value_t = 0)]
    viz_x: usize,
    /// Opening scatter y-axis feature index (0-based). With one feature, y is the stream index.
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
    /// Add this many trials to an existing `--search random` slot. Needs a new `--search-seed`. Must lie in 1..=10000.
    #[arg(long)]
    append_trials: Option<usize>,
    /// Write eval artifacts under `trials/trial-<id>/` (`12` or `e3`). Default: next `eN`.
    #[arg(long)]
    trial_out: Option<String>,
    /// Catalog id of this run, search, or experiment. Shards of one CI cell share it.
    #[arg(long)]
    report_id: Option<String>,
    /// Mark this trial as `.active-trial` after a successful eval.
    /// Einzellläufe (`eN`) always become active; search materializations need this flag.
    #[arg(long, default_value_t = false)]
    activate: bool,
    /// One scatter run only. Skips KPI repeats; the run is not a KPI sample.
    /// Used when a search trial is materialized from the report view.
    #[arg(long, default_value_t = false)]
    viz_only: bool,
    /// Also copy the aggregated `summary.csv` to `--out-dir/summary.csv`.
    /// Single evaluation of one `--file` only. Nested reports stay in place.
    #[arg(long, default_value_t = false)]
    flat_summary: bool,
    /// Complementarity weight `w(p)` on sample keys.
    #[arg(long, default_value_t = true, action = ArgAction::Set)]
    weighted_sampling: bool,
    /// Complementarity weight `w(o)` on observe hits.
    #[arg(long, default_value_t = false, action = ArgAction::Set)]
    weighted_observe: bool,
    /// Mid-batch repair of `w(p)`: `full`, `candidate`, or `frozen`.
    #[arg(long, value_enum, default_value = "full")]
    sample_repair: SampleRepairArg,
    /// ARFF whose first `k` rows become the initial observers. Counts stay random.
    #[arg(long)]
    initial_points: Option<PathBuf>,
    /// How neighbor ratios `d / cutoff_x` are reduced to sampling complementarity `r`.
    #[arg(long, value_enum, default_value = "geometric-mean")]
    ratio_agg: RatioAgg,
    /// How neighbor ratios `d / cutoff_x` are reduced to observe complementarity `r`.
    #[arg(long, value_enum, default_value = "geometric-mean")]
    observe_ratio_agg: RatioAgg,
    /// Reverse-stream warmup on the same model, then forward eval.
    /// Metrics / SVGs / predictions use the forward pass only; scatter keeps both
    /// (warmup hidden by default, toggle in the player).
    /// Without a `time`/`timestamp` column the reverse pass uses `1 … n` and the
    /// forward pass continues at `n+1 … 2n`. With that column the same gaps are
    /// mirrored, then the original clock continues after the warmup.
    #[arg(long, default_value_t = false)]
    reverse_warmup: bool,
    /// Validation search, then one test evaluation of the winning hyperparameters.
    #[arg(long, default_value_t = false)]
    experiment: bool,
    /// How often the validation search and the test step are repeated.
    /// Repetition `r` uses `--search-seed + r` and model seeds from
    /// `--seed + r * --n-repeats`. The validation split stays the leading fraction.
    #[arg(long, default_value_t = 1)]
    n_experiments: usize,
    /// Reuse this directory (`experiments/exp-<n>`) instead of allocating a new one.
    /// Relative paths are joined onto `--out-dir`. Each dataset is a subdirectory.
    #[arg(long)]
    experiment_dir: Option<PathBuf>,
    /// Leading fraction of each stream used as the validation split. In `(0, 1)`.
    #[arg(long)]
    val_fraction: Option<f64>,
    /// Test step keeps the model that just learned the validation prefix.
    #[arg(long, default_value_t = false)]
    test_continue: bool,
    /// Score offset of the test step, relative to the first test row.
    #[arg(long)]
    test_score_offset: Option<usize>,
    /// Last-N window of the test step. Omitted values reuse the validation flags.
    #[arg(long)]
    test_window: Option<usize>,
    /// Model seed of the test step.
    #[arg(long)]
    test_seed: Option<u64>,
    /// `parallel` or `incremental` for the test step only.
    #[arg(long)]
    test_batch_mode: Option<String>,
    #[arg(long)]
    test_chunk_size: Option<usize>,
    #[arg(long)]
    test_ts_window: Option<usize>,
    /// JSON list of arms. Each arm overrides fixed setup flags; the search sequence stays shared.
    #[arg(long)]
    experiment_spec: Option<PathBuf>,
    /// Print the parameter schema as JSON and exit.
    #[arg(long, default_value_t = false)]
    print_schema: bool,
}

/// Which rows a run learns, and which prefix of the original file sets the unit-box scale.
#[derive(Clone, Copy, Debug)]
struct StreamCut {
    start: usize,
    end: usize,
    score_offset: usize,
    /// Exclusive end row of the unscaled file used for min/max.
    scale_end: usize,
}

/// Holdout phase. `None` is a normal full-stream run.
#[derive(Clone, Copy, Debug)]
enum Holdout {
    Validation {
        fraction: f64,
        score_offset: usize,
    },
    Test {
        fraction: f64,
        continue_model: bool,
        score_offset: usize,
    },
}

fn holdout_cut(n_rows: usize, holdout: Holdout) -> Result<StreamCut> {
    let fraction = match holdout {
        Holdout::Validation { fraction, .. } | Holdout::Test { fraction, .. } => fraction,
    };
    if !(fraction > 0.0 && fraction < 1.0) {
        bail!("--val-fraction must lie in (0, 1)");
    }
    if n_rows < 2 {
        bail!("a stream needs at least 2 rows to split into validation and test");
    }
    let mut val_n = (n_rows as f64 * fraction).floor() as usize;
    val_n = val_n.clamp(1, n_rows - 1);
    Ok(match holdout {
        Holdout::Validation { score_offset, .. } => StreamCut {
            start: 0,
            end: val_n,
            score_offset,
            scale_end: val_n,
        },
        Holdout::Test {
            continue_model,
            score_offset,
            ..
        } => {
            if continue_model {
                StreamCut {
                    start: 0,
                    end: n_rows,
                    score_offset: val_n.saturating_add(score_offset),
                    scale_end: val_n,
                }
            } else {
                StreamCut {
                    start: val_n,
                    end: n_rows,
                    score_offset,
                    scale_end: val_n,
                }
            }
        }
    })
}

impl Args {
    fn ipw_flags(&self) -> (bool, bool) {
        (self.weighted_sampling, self.weighted_observe)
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
        observe_neutral_ratio: args.observe_neutral_ratio.clone(),
        observe_max_weight: args.observe_max_weight.clone(),
        outlier_ref_ratio: args.outlier_ref_ratio.clone(),
        chi_buffer: args.chi_buffer.clone(),
        e: args.e.clone(),
    };
    if args.task == TaskArg::Outlier {
        space.chi = FloatSpec::Fixed(0.15);
        space.zeta = FloatSpec::Fixed(0.5);
        space.chi_buffer = FloatSpec::Fixed(1.0);
        space.e = UsizeSpec::Fixed(3);
    } else if args.search.is_some() {
        space.ensure_relative_chi_buffer()?;
    }
    if !args.log_scale.is_empty() {
        if !matches!(
            args.search,
            Some(SearchMode::Random | SearchMode::Tpe | SearchMode::De)
        ) {
            bail!("--log-scale requires --search random, tpe, or de");
        }
        space.apply_log_scale(&args.log_scale)?;
    }
    Ok(space)
}

fn stop_policy(args: &Args) -> Result<stop::StopPolicy> {
    let optimizer = matches!(args.search, Some(SearchMode::Tpe | SearchMode::De));
    let asked = args.stop_patience.is_some()
        || args.stop_plateau_window.is_some()
        || args.stop_plateau_rel.is_some()
        || args.stop_min_delta != 0.0;
    if asked && !optimizer {
        bail!(
            "--stop-patience and --stop-plateau-* are only valid with --search tpe or --search de"
        );
    }
    if let Some(n) = args.stop_patience {
        if n < 1 {
            bail!("--stop-patience must be >= 1");
        }
    }
    if args.stop_min_delta < 0.0 {
        bail!("--stop-min-delta must be >= 0");
    }
    if args.stop_min_delta > 0.0 && args.stop_patience.is_none() {
        bail!("--stop-min-delta requires --stop-patience");
    }
    match (args.stop_plateau_window, args.stop_plateau_rel) {
        (None, None) => {}
        (Some(w), Some(rel)) => {
            if w < 1 {
                bail!("--stop-plateau-window must be >= 1");
            }
            if !(rel > 0.0) {
                bail!("--stop-plateau-rel must be > 0");
            }
        }
        _ => bail!("--stop-plateau-window and --stop-plateau-rel must be set together"),
    }
    let burn_in = match args.search {
        Some(SearchMode::Tpe) => args.tpe_startup,
        Some(SearchMode::De) => args.de_population,
        _ => 0,
    };
    let ceiling = match args.search {
        Some(SearchMode::Tpe | SearchMode::De) => args.metric.ceiling(),
        _ => f64::INFINITY,
    };
    Ok(stop::StopPolicy {
        patience: args.stop_patience,
        min_delta: args.stop_min_delta,
        plateau_window: args.stop_plateau_window,
        plateau_rel: args.stop_plateau_rel.unwrap_or(0.0),
        burn_in,
        ceiling,
    })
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
        let mut files: Vec<PathBuf> = Vec::new();
        for entry in glob::glob(pattern_str).with_context(|| format!("glob {pattern_str}"))? {
            let path = entry.with_context(|| format!("glob {pattern_str}"))?;
            if path.is_file() {
                files.push(path);
            }
        }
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

fn catalog_id(args: &Args, files: &[PathBuf], prefix: &str) -> String {
    if let Some(id) = args.report_id.as_deref().map(str::trim).filter(|id| !id.is_empty()) {
        return id.to_string();
    }
    let sharded = args.trial_shards > 1
        || args.file_shards > 1
        || args.repeat_shards > 1
        || args.arm_shards > 1
        || args.experiment_shards > 1;
    if sharded {
        let dataset = dataset_label(args, files)
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
            .collect::<String>();
        let method = args
            .search
            .map(|mode| mode.as_str())
            .unwrap_or("run");
        return format!("{prefix}-{}-{}-{}", args.algorithm, method, dataset);
    }
    artifacts::next_id(prefix)
}

fn report_root(args: &Args, files: &[PathBuf]) -> PathBuf {
    if args.out_dir.join("search.json").is_file()
        || args.out_dir.join("search.csv").is_file()
        || args.out_dir.join("run.json").is_file()
        || args.out_dir.join("experiment.json").is_file()
    {
        return args.out_dir.clone();
    }
    if args.experiment {
        if let Some(dir) = &args.experiment_dir {
            return if dir.is_absolute() {
                dir.clone()
            } else {
                args.out_dir.join(dir)
            };
        }
        return artifacts::experiment_dir(&args.out_dir, &catalog_id(args, files, "experiment"));
    }
    if args.search.is_some() {
        return artifacts::search_dir(&args.out_dir, &catalog_id(args, files, "search"));
    }
    artifacts::run_dir(&args.out_dir, &catalog_id(args, files, "run"))
}

fn dataset_label(args: &Args, files: &[PathBuf]) -> String {
    if let Some(pattern) = &args.glob {
        return pattern.clone();
    }
    files
        .first()
        .map(|path| rel_display(&args.data_dir, path))
        .unwrap_or_default()
}

fn publish_run(args: &Args, files: &[PathBuf], dir: &Path, status: &str) -> Result<()> {
    let id = dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("run")
        .to_string();
    let manifest = artifacts::RunManifest {
        id,
        kind: "run",
        task: args.task.as_str().to_string(),
        algorithm: args.algorithm.clone(),
        dataset: dataset_label(args, files),
        place: "local".into(),
        protocol: schema::RunProtocol::named_protocol(&args.algorithm).into(),
        metric: args.metric.as_str().to_string(),
        status: status.into(),
        parameters: run_parameters(args),
        n_repeats: args.n_repeats,
        seed: args.seed,
        window: args.window,
        score_offset: args.score_offset,
        repeat_agg: args.repeat_agg.to_grid().as_str().to_string(),
    };
    artifacts::write_run(dir, &manifest)
}

fn run_parameters(args: &Args) -> serde_json::Value {
    serde_json::json!({
        "algorithm": args.algorithm,
        "k": args.k.to_string(),
        "x": args.x.to_string(),
        "t": args.t.to_string(),
        "chi": args.chi.to_string(),
        "zeta": args.zeta.to_string(),
        "rho": args.rho.to_string(),
        "target_sampling_rate": args.target_sampling_rate.to_string(),
        "neutral_ratio": args.neutral_ratio.to_string(),
        "max_weight": args.max_weight.to_string(),
        "observe_neutral_ratio": args.observe_neutral_ratio.to_string(),
        "observe_max_weight": args.observe_max_weight.to_string(),
        "chi_buffer": args.chi_buffer.to_string(),
        "e": args.e.to_string(),
        "window": args.window,
        "horizon": args.horizon,
        "cmm_horizon": args.cmm_horizon,
        "score_offset": args.score_offset,
        "outlier_fpr": args.outlier_fpr,
        "repeat_agg": args.repeat_agg.to_grid().as_str(),
        "weighted_sampling": args.weighted_sampling,
        "weighted_observe": args.weighted_observe,
        "label_outliers": args.label_outliers,
        "batch_mode": args.batch_mode,
        "chunk_size": args.chunk_size,
        "n_repeats": args.n_repeats,
        "seed": args.seed,
    })
}

fn publish_search(args: &Args, files: &[PathBuf], dir: &Path) -> Result<()> {
    let id = dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("search")
        .to_string();
    let trials = materialize_search_trials(args, files, dir, &id)?;
    let manifest = artifacts::SearchManifest {
        id,
        kind: "search",
        task: args.task.as_str().to_string(),
        algorithm: args.algorithm.clone(),
        dataset: dataset_label(args, files),
        place: "local".into(),
        method: args
            .search
            .map(|mode| mode.as_str().to_string())
            .unwrap_or_else(|| "random".into()),
        metric: args.metric.as_str().to_string(),
        status: "ok".into(),
        trials,
    };
    artifacts::write_search(dir, &manifest)
}

fn materialize_search_trials(
    args: &Args,
    files: &[PathBuf],
    dir: &Path,
    search_id: &str,
) -> Result<Vec<artifacts::TrialRef>> {
    let mut trials = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let csv_path = dir.join("search.csv");
    let text = fs::read_to_string(&csv_path).unwrap_or_default();
    let mut lines = text.lines();
    let header_line = lines.next().unwrap_or("");
    let header = report::split_csv_line(header_line);
    let trial_at = header.iter().position(|name| name == "trial");
    if let Some(at) = trial_at {
        for line in lines {
            let cells = report::split_csv_line(line);
            let Some(trial) = cells.get(at) else { continue };
            if !seen.insert(trial.clone()) {
                continue;
            }
            let run_id = format!("{search_id}-{trial}");
            let run_path = artifacts::run_dir(&catalog_root(dir, &args.out_dir), &run_id);
            fs::create_dir_all(&run_path)?;
            let trial_folder = dir.join("trials").join(format!("trial-{trial}"));
            if trial_folder.is_dir() {
                let _ = copy_dir_files(&trial_folder, &run_path);
            }
            if !header_line.is_empty() {
                let mut scores = String::from(header_line);
                scores.push('\n');
                scores.push_str(line);
                scores.push('\n');
                fs::write(run_path.join("scores.csv"), &scores)?;
                fs::write(run_path.join("summary.csv"), &scores)?;
            }
            let mut parameters = run_parameters(args);
            if let Some(map) = parameters.as_object_mut() {
                for (index, name) in header.iter().enumerate() {
                    if let Some(value) = cells.get(index) {
                        map.insert(name.clone(), serde_json::Value::String(value.clone()));
                    }
                }
            }
            let manifest = artifacts::RunManifest {
                id: run_id.clone(),
                kind: "run",
                task: args.task.as_str().to_string(),
                algorithm: args.algorithm.clone(),
                dataset: dataset_label(args, files),
                place: "local".into(),
                protocol: schema::RunProtocol::named_protocol(&args.algorithm).into(),
                metric: args.metric.as_str().to_string(),
                status: "ok".into(),
                parameters,
                n_repeats: args.n_repeats,
                seed: args.seed,
                window: args.window,
                score_offset: args.score_offset,
                repeat_agg: args.repeat_agg.to_grid().as_str().to_string(),
            };
            artifacts::write_run(&run_path, &manifest)?;
            trials.push(artifacts::TrialRef {
                trial: trial.clone(),
                run_id,
            });
        }
    }
    if trials.is_empty() {
        let trials_dir = dir.join("trials");
        if trials_dir.is_dir() {
            for entry in fs::read_dir(&trials_dir)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().to_string();
                if let Some(trial) = name.strip_prefix("trial-") {
                    let run_id = format!("{search_id}-{trial}");
                    let run_path = artifacts::run_dir(&catalog_root(dir, &args.out_dir), &run_id);
                    fs::create_dir_all(&run_path)?;
                    let _ = copy_dir_files(&entry.path(), &run_path);
                    publish_run(args, files, &run_path, "ok")?;
                    trials.push(artifacts::TrialRef {
                        trial: trial.to_string(),
                        run_id,
                    });
                }
            }
        }
    }
    Ok(trials)
}

fn copy_dir_files(src: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() {
            fs::copy(&path, dest.join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn catalog_root(search_dir: &Path, fallback: &Path) -> PathBuf {
    if search_dir
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
        == Some("searches")
    {
        if let Some(root) = search_dir.parent().and_then(|parent| parent.parent()) {
            return root.to_path_buf();
        }
    }
    fallback.to_path_buf()
}

fn copy_viz_artifacts(src: &Path, dest: &Path) -> Result<()> {
    if !src.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let text = name.to_string_lossy();
        let keep = text == "horizon.csv"
            || text.ends_with("_scatter.html")
            || text.ends_with("_hist.svg")
            || text.ends_with("_clusters.svg")
            || text.ends_with("_scores.svg")
            || text.ends_with("_predictions.csv");
        if keep {
            fs::copy(&path, dest.join(&name))?;
        }
    }
    Ok(())
}

fn publish_search_trial_viz(args: &Args, report_root: &Path, trial: &TrialId, write_root: &Path) -> Result<()> {
    if trial.is_einzel() {
        return Ok(());
    }
    let search_id = report_root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("search");
    let run_path = artifacts::run_dir(
        &catalog_root(report_root, &args.out_dir),
        &format!("{search_id}-{}", trial.as_str()),
    );
    copy_viz_artifacts(write_root, &run_path)
}

fn check_schema(args: &Args) -> Result<()> {
    let protocol = schema::RunProtocol {
        task: args.task.as_str().to_string(),
        algorithm: args.algorithm.clone(),
        batch_mode: args.batch_mode.clone(),
        chunk_size: args.chunk_size,
        window: args.window,
        horizon: args.horizon,
        cmm_horizon: args.cmm_horizon,
        score_offset: args.score_offset,
        outlier_fpr: args.outlier_fpr,
        compute_ts: args.compute_ts,
        ts_window: args.ts_window,
        ts_neighbors: args.ts_neighbors,
        ts_sigma: args.ts_sigma,
        seed: args.seed,
        n_repeats: args.n_repeats,
        repeat_agg: args.repeat_agg.to_grid().as_str().to_string(),
        repeat_agg_param: args.repeat_agg_param,
        protocol: schema::RunProtocol::named_protocol(&args.algorithm).to_string(),
    };
    protocol.validate().map_err(|err| anyhow::anyhow!(err))?;
    let optimizer = schema::OptimizerParams {
        search: args.search.map(|mode| mode.as_str().to_string()),
        n_trials: args.n_trials,
        search_seed: args.search_seed,
        metric: format!("{:?}", args.metric),
        sample: args.sample.as_str().to_string(),
        tpe_startup: args.tpe_startup,
        tpe_gamma: args.tpe_gamma,
        tpe_init: match args.tpe_init {
            grid::TpeInit::Random => "random".into(),
            grid::TpeInit::Sobol => "sobol".into(),
        },
        tpe_random: args.tpe_random,
        de_population: args.de_population,
        stop_patience: args.stop_patience,
        stop_min_delta: args.stop_min_delta,
        stop_plateau_window: args.stop_plateau_window,
        stop_plateau_rel: args.stop_plateau_rel,
        repeat_prune: args.repeat_prune,
        repeat_prune_after: args.repeat_prune_after,
    };
    optimizer.validate().map_err(|err| anyhow::anyhow!(err))?;
    if args.search.is_none() && args.k.is_fixed() {
        if let Ok(params) = sdo_params_from_args(args) {
            params.validate().map_err(|err| anyhow::anyhow!(err))?;
        }
    }
    if args.algorithm == "clustream" && args.search.is_some() && args.n_macro_clusters.is_none() {
        bail!("CluStream search requires --n-macro-clusters");
    }
    if args.search.is_none() {
        match args.algorithm.as_str() {
            "dbstream" => {
                if let (Some(clustering_threshold), Some(fading_factor), Some(intersection_factor), Some(minimum_weight), Some(cleanup_interval)) = (
                    fixed_float(&args.clustering_threshold, 1.0),
                    fixed_float(&args.fading_factor, 0.1),
                    fixed_float(&args.intersection_factor, 0.5),
                    fixed_float(&args.minimum_weight, 0.5),
                    fixed_usize(&args.cleanup_interval, 10),
                ) {
                    schema::DbstreamParams {
                        clustering_threshold,
                        fading_factor,
                        intersection_factor,
                        minimum_weight,
                        cleanup_interval,
                    }
                    .validate()
                    .map_err(|err| anyhow::anyhow!(err))?;
                }
            }
            "denstream" => {
                if let (Some(decaying_factor), Some(beta), Some(epsilon), Some(mu), Some(stream_speed), Some(n_samples_init)) = (
                    fixed_float(&args.decaying_factor, 0.5),
                    fixed_float(&args.beta, 0.5),
                    fixed_float(&args.epsilon, 0.1),
                    fixed_float(&args.mu, 20.0),
                    fixed_usize(&args.stream_speed, 10),
                    fixed_usize(&args.n_samples_init, 40),
                ) {
                    schema::DenstreamParams {
                        decaying_factor,
                        beta,
                        epsilon,
                        mu,
                        stream_speed,
                        n_samples_init,
                    }
                    .validate()
                    .map_err(|err| anyhow::anyhow!(err))?;
                }
            }
            "clustream" => {
                if let (Some(micro_cluster_r_factor), Some(halflife), Some(sigma), Some(clu_mu), Some(time_gap)) = (
                    fixed_float(&args.micro_cluster_r_factor, 2.0),
                    fixed_float(&args.halflife, 0.5),
                    fixed_float(&args.sigma, 1.0),
                    fixed_float(&args.clu_mu, 0.0),
                    fixed_usize(&args.time_gap, 10),
                ) {
                    schema::ClustreamParams {
                        micro_cluster_r_factor,
                        halflife,
                        sigma,
                        clu_mu,
                        time_gap,
                        time_window: args.time_window.as_ref().and_then(|spec| spec.as_fixed().ok()),
                        max_micro_clusters: args
                            .max_micro_clusters
                            .as_ref()
                            .and_then(|spec| spec.as_fixed().ok()),
                        n_macro_clusters: args
                            .n_macro_clusters
                            .as_ref()
                            .and_then(|spec| spec.as_fixed().ok()),
                    }
                    .validate(false)
                    .map_err(|err| anyhow::anyhow!(err))?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn fixed_float(spec: &Option<grid::FloatSpec>, default: f64) -> Option<f64> {
    match spec {
        None => Some(default),
        Some(value) if value.is_fixed() => value.as_fixed().ok(),
        _ => None,
    }
}

fn fixed_usize(spec: &Option<grid::UsizeSpec>, default: usize) -> Option<usize> {
    match spec {
        None => Some(default),
        Some(value) if value.is_fixed() => value.as_fixed().ok(),
        _ => None,
    }
}

fn sdo_params_from_args(args: &Args) -> Result<schema::SdoClustParams> {
    Ok(schema::SdoClustParams {
        k: args.k.as_fixed()?,
        x: args.x.as_fixed()?,
        t: args.t.as_fixed()?,
        chi: args.chi.as_fixed()?,
        zeta: args.zeta.as_fixed()?,
        chi_buffer: args.chi_buffer.as_fixed()?,
        e: args.e.as_fixed()?,
        rho: args.rho.as_fixed()?,
        target_sampling_rate: args.target_sampling_rate.as_fixed()?,
        weighted_sampling: args.weighted_sampling,
        neutral_ratio: args.neutral_ratio.as_fixed()?,
        max_weight: args.max_weight.as_fixed()?,
        ratio_agg: schema::RatioAggName::parse(args.ratio_agg.as_str()).unwrap(),
        sample_repair: schema::SampleRepairName::parse(match args.sample_repair {
            SampleRepairArg::Full => "full",
            SampleRepairArg::Candidate => "candidate",
            SampleRepairArg::Frozen => "frozen",
        })
        .unwrap(),
        weighted_observe: args.weighted_observe,
        observe_neutral_ratio: args.observe_neutral_ratio.as_fixed()?,
        observe_max_weight: args.observe_max_weight.as_fixed()?,
        observe_ratio_agg: schema::RatioAggName::parse(args.observe_ratio_agg.as_str()).unwrap(),
        outlier_score: schema::OutlierScoreName::parse(match args.outlier_score {
            OutlierScoreArg::Both => "both",
            OutlierScoreArg::Absolute => "absolute",
            OutlierScoreArg::Relative => "relative",
        })
        .unwrap(),
        outlier_ref_ratio: args.outlier_ref_ratio.as_fixed()?,
        outlier_ref_prob: args.outlier_ref_prob,
        absolute_outlier_agg: schema::RatioAggName::parse(args.absolute_outlier_agg.as_str())
            .unwrap(),
        relative_outlier_agg: schema::RatioAggName::parse(args.relative_outlier_agg.as_str())
            .unwrap(),
        label_outliers: args.label_outliers,
        weight_labels_by_fit: args.weight_labels_by_fit,
    })
}

fn check_flat_summary(args: &Args) -> Result<()> {
    if !args.flat_summary {
        return Ok(());
    }
    if args.search.is_some() {
        bail!("--flat-summary is only valid for a single evaluation (no --search)");
    }
    if args.experiment {
        bail!("--flat-summary is only valid for a single evaluation (no --experiment)");
    }
    if args.glob.is_some() {
        bail!("--flat-summary needs one --file, not --glob");
    }
    if args.viz_only {
        bail!("--flat-summary cannot be combined with --viz-only");
    }
    Ok(())
}

fn copy_flat_summary(args: &Args, write_root: &Path) -> Result<()> {
    if !args.flat_summary {
        return Ok(());
    }
    fs::create_dir_all(&args.out_dir)
        .with_context(|| format!("mkdir {}", args.out_dir.display()))?;
    let src = write_root.join("summary.csv");
    let dest = args.out_dir.join("summary.csv");
    fs::copy(&src, &dest)
        .with_context(|| format!("copy {} -> {}", src.display(), dest.display()))?;
    for name in ["run.json", "scores.csv", "repeats.csv", "horizon.csv"] {
        let from = write_root.join(name);
        if from.is_file() {
            let to = args.out_dir.join(name);
            if from != to {
                fs::copy(&from, &to).with_context(|| format!("copy {}", from.display()))?;
            }
        }
    }
    eprintln!("wrote {}", dest.display());
    Ok(())
}

fn resolve_trial_id(args: &Args, report_root: &Path) -> Result<TrialId> {
    if let Some(raw) = &args.trial_out {
        TrialId::parse(raw)
    } else {
        next_einzel_id(report_root)
    }
}

fn search_csv_has_trial(dir: &Path, trial: &str) -> bool {
    let Ok(text) = fs::read_to_string(dir.join("search.csv")) else {
        return false;
    };
    let mut lines = text.lines();
    let header = split_csv_line(lines.next().unwrap_or(""));
    let trial_at = header.iter().position(|name| name == "trial").unwrap_or(0);
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let cells = split_csv_line(line);
        if cells.get(trial_at).map(|value| value.trim()) == Some(trial) {
            return true;
        }
    }
    false
}

/// Search materializations (`--trial-out 12`) belong in the search folder, not the glob root.
fn search_slot_for_trial(
    args: &Args,
    files: &[PathBuf],
    base: &Path,
    trial: &str,
) -> Option<PathBuf> {
    let algo = if args.algorithm.is_empty() {
        "sdostream-c"
    } else {
        args.algorithm.as_str()
    };
    let mut roots = vec![base.to_path_buf()];
    if args.glob.is_none() {
        if let Some(parent) = base.parent() {
            roots.push(parent.to_path_buf());
        }
        if let Some(path) = files.first() {
            let glob_dir = args.out_dir.join(
                rel_path(&args.data_dir, path)
                    .parent()
                    .unwrap_or_else(|| Path::new("")),
            );
            if !roots.iter().any(|root| root == &glob_dir) {
                roots.push(glob_dir);
            }
        }
    }
    for root in roots {
        if search_csv_has_trial(&root, trial) {
            return Some(root);
        }
        for mode in ["random", "tpe", "de", "grid"] {
            let nested = root.join(algo).join(mode);
            if search_csv_has_trial(&nested, trial) {
                return Some(nested);
            }
        }
    }
    None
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

fn initial_spec(
    path: &Path,
    k: usize,
    n_features: usize,
    col_min: &[f64],
    col_max: &[f64],
) -> Result<InitialModelSpec> {
    let table = load_initial_arff(path)?;
    if table.n_features != n_features {
        bail!(
            "{}: expected {n_features} features, got {}",
            path.display(),
            table.n_features
        );
    }
    if table.n_rows < k {
        bail!(
            "{}: need at least {k} rows for the initial observers, got {}",
            path.display(),
            table.n_rows
        );
    }
    let mut points = table.features[..k * n_features].to_vec();
    apply_unit_box(&mut points, n_features, col_min, col_max);
    let t0 = table.times.as_ref().map(|t| t[0]).unwrap_or(0.0);
    Ok(InitialModelSpec {
        points: InitialPoints::Given(points),
        t0,
        counts: InitialCounts::Random,
    })
}

fn is_cluster_stream(algorithm: &str) -> bool {
    algorithm == "sdo" || algorithm == "sdostream-c"
}

struct PendingScore {
    trial: usize,
    seed: u64,
    rel_path: String,
    y_true: Vec<i64>,
    y_pred: Vec<i64>,
    ranking: Vec<f64>,
    features: Vec<f64>,
    times: Vec<f64>,
    n_features: usize,
    cluster: bool,
    outlier: bool,
}

thread_local! {
    static EAGER_METRIC: Cell<Option<RankMetric>> = const { Cell::new(None) };
    static PENDING_KEY: Cell<(usize, u64)> = const { Cell::new((0, 0)) };
    static PENDING: RefCell<Vec<PendingScore>> = RefCell::new(Vec::new());
}

fn eager_metric() -> Option<RankMetric> {
    EAGER_METRIC.with(|cell| cell.get())
}

fn want_now(pred: impl Fn(RankMetric) -> bool) -> bool {
    match eager_metric() {
        None => true,
        Some(metric) => pred(metric),
    }
}

fn ranking_series(args: &Args, relative: &[f64], absolute: &[f64]) -> Vec<f64> {
    match args.outlier_score {
        OutlierScoreArg::Absolute => absolute.to_vec(),
        OutlierScoreArg::Both | OutlierScoreArg::Relative => relative.to_vec(),
    }
}

fn begin_search_metrics(metric: RankMetric) {
    EAGER_METRIC.with(|cell| cell.set(Some(metric)));
    PENDING.with(|pending| pending.borrow_mut().clear());
}

fn note_pending(item: PendingScore) {
    if eager_metric().is_none() {
        return;
    }
    PENDING.with(|pending| pending.borrow_mut().push(item));
}

fn fill_pending_eval(args: &Args, eval: &mut PointEval, item: &PendingScore) {
    let start = args
        .score_offset
        .min(item.y_true.len().min(item.y_pred.len()));
    if item.cluster && eval.scores.ari.is_nan() {
        eval.scores = scores_after(&item.y_true, &item.y_pred, args.score_offset);
    }
    if item.cluster && args.compute_ts && eval.scores.ts.is_nan() && !item.features.is_empty() {
        let ts_times = item.times[start.min(item.times.len())..].to_vec();
        eval.scores.ts = temporal_silhouette(
            &item.features[start * item.n_features..],
            item.n_features,
            &ts_times,
            &item.y_pred[start..],
            UNASSIGNED_LABEL,
            TsParams {
                window: args.ts_window,
                neighbors: args.ts_neighbors,
                sigma: args.ts_sigma,
            },
        );
    }
    if item.cluster && eval.scores.cmm.is_nan() {
        let n = item.y_true.len().min(item.y_pred.len());
        eval.scores.cmm = point_cmm(
            &item.y_true[start..n],
            &item.y_pred[start..n],
            args.cmm_horizon,
            UNASSIGNED_LABEL,
        );
    }
    if item.outlier && eval.outlier_roc_auc.is_nan() {
        let n = item.y_true.len().min(item.ranking.len());
        let start = args.score_offset.min(n);
        let detected = outlier_detection(
            &item.y_true[start..n],
            &item.ranking[start..n],
            args.outlier_fpr,
        );
        eval.outlier_roc_auc = detected.roc_auc;
        eval.outlier_ap = detected.average_precision;
        eval.outlier_p_at_k = detected.precision_at_k;
        eval.outlier_tpr_at_fpr = detected.tpr_at_fpr;
    }
    if eval.horizon.ari.is_nan() || (item.outlier && eval.horizon.roc_auc.is_nan()) {
        let n = item.y_true.len().min(item.y_pred.len());
        let start = args.score_offset.min(n);
        let blocks = horizon_blocks(
            &item.y_true[start..n],
            &item.y_pred[start..n],
            &item.ranking[start..n.min(item.ranking.len())],
            args.horizon,
            args.cmm_horizon,
            UNASSIGNED_LABEL,
            args.outlier_fpr,
        );
        eval.horizon = HorizonMeans::from_blocks(&blocks);
        if !item.cluster {
            eval.horizon.ari = f64::NAN;
            eval.horizon.nmi = f64::NAN;
            eval.horizon.purity = f64::NAN;
            eval.horizon.homogeneity = f64::NAN;
            eval.horizon.completeness = f64::NAN;
            eval.horizon.v_measure = f64::NAN;
            eval.horizon.macro_f1 = f64::NAN;
            eval.horizon.ami = f64::NAN;
            eval.horizon.cmm = f64::NAN;
        }
        if !item.outlier {
            eval.horizon.roc_auc = f64::NAN;
            eval.horizon.average_precision = f64::NAN;
            eval.horizon.precision_at_k = f64::NAN;
            eval.horizon.tpr_at_fpr = f64::NAN;
        }
    }
    if eval.window.is_none() && args.window > 0 && item.cluster {
        eval.window = window_cluster(
            args,
            &item.y_true,
            &item.y_pred,
            &item.features,
            &item.times,
            item.n_features,
            UNASSIGNED_LABEL,
        );
    }
    if eval.window_outlier.is_none() && args.window > 0 && item.outlier && !item.ranking.is_empty() {
        eval.window_outlier = window_outlier(
            &item.y_true,
            &item.ranking,
            args.window,
            args.score_offset,
            args.outlier_fpr,
        );
    }
}

fn window_cluster(
    args: &Args,
    y_true: &[i64],
    y_pred: &[i64],
    features: &[f64],
    times: &[f64],
    n_features: usize,
    unassigned: i64,
) -> Option<ClusterScores> {
    let mut scores = window_scores(y_true, y_pred, args.window, args.score_offset)?;
    let n = y_true.len().min(y_pred.len());
    let (start, end) = window_bounds(n, args.score_offset, args.window)?;
    scores.cmm = point_cmm(
        &y_true[start..end],
        &y_pred[start..end],
        args.cmm_horizon,
        unassigned,
    );
    if args.compute_ts
        && n_features > 0
        && features.len() >= end * n_features
        && times.len() >= end
    {
        scores.ts = temporal_silhouette(
            &features[start * n_features..end * n_features],
            n_features,
            &times[start..end],
            &y_pred[start..end],
            unassigned,
            TsParams {
                window: args.ts_window,
                neighbors: args.ts_neighbors,
                sigma: args.ts_sigma,
            },
        );
    }
    Some(scores)
}

fn finish_deferred_scores(
    args: &Args,
    details: &mut [SearchDetailRow],
    rows: &mut [SearchTrialRow],
) {
    let pending = PENDING.with(|pending| std::mem::take(&mut *pending.borrow_mut()));
    EAGER_METRIC.with(|cell| cell.set(None));
    if pending.is_empty() {
        return;
    }
    for item in &pending {
        if let Some(detail) = details.iter_mut().find(|detail| {
            detail.trial == item.trial
                && detail.seed == item.seed
                && detail.eval.rel_path == item.rel_path
        }) {
            fill_pending_eval(args, &mut detail.eval, item);
        }
    }
    let (agg, param) = validation_repeat(args);
    for row in rows.iter_mut() {
        let mut seeds: Vec<u64> = Vec::new();
        for detail in details.iter().filter(|detail| detail.trial == row.trial) {
            if !seeds.contains(&detail.seed) {
                seeds.push(detail.seed);
            }
        }
        if seeds.is_empty() {
            continue;
        }
        let per_seed: Vec<Vec<PointEval>> = seeds
            .iter()
            .map(|seed| {
                details
                    .iter()
                    .filter(|detail| detail.trial == row.trial && detail.seed == *seed)
                    .map(|detail| detail.eval.clone())
                    .collect()
            })
            .collect();
        let pad_to = prune_pad(row.repeat_pruned, args.n_repeats);
        let (ari, nmi, purity, ts, roc, ap, elapsed_s, elapsed_min, elapsed_max) =
            trial_spans(&per_seed, agg, param, pad_to);
        row.median_ari = ari.median;
        row.min_ari = ari.min;
        row.max_ari = ari.max;
        row.median_nmi = nmi.median;
        row.min_nmi = nmi.min;
        row.max_nmi = nmi.max;
        row.median_purity = purity.median;
        row.min_purity = purity.min;
        row.max_purity = purity.max;
        row.median_ts = ts.median;
        row.min_ts = ts.min;
        row.max_ts = ts.max;
        row.median_outlier_roc_auc = roc.median;
        row.median_outlier_ap = ap.median;
        row.kpi_ari = ari.kpi;
        row.kpi_nmi = nmi.kpi;
        row.kpi_purity = purity.kpi;
        row.kpi_ts = ts.kpi;
        row.kpi_outlier_roc_auc = roc.kpi;
        row.kpi_outlier_ap = ap.kpi;
        row.extra = extra_scores(&per_seed, agg, param, pad_to);
        row.repeats_done = per_seed.len();
        row.elapsed_s = elapsed_s;
        row.elapsed_min = elapsed_min;
        row.elapsed_max = elapsed_max;
    }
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

fn concat_scatter_trace(
    warm: ObserverScatterTrace,
    forward: ObserverScatterTrace,
) -> ObserverScatterTrace {
    let offset = warm.frames.len();
    let mut frames = warm.frames;
    frames.extend(forward.frames);
    let mut frame_of_row = warm.frame_of_row;
    frame_of_row.extend(forward.frame_of_row.into_iter().map(|i| i + offset));
    ObserverScatterTrace {
        frames,
        frame_of_row,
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

struct StreamMetrics {
    outlier: OutlierDetection,
    horizon: HorizonMeans,
    blocks: Vec<HorizonBlock>,
}

fn stream_metrics(
    args: &Args,
    y_true: &[i64],
    y_pred: &[i64],
    relative: Option<&[f64]>,
    score_offset: usize,
    unassigned: i64,
    cluster: bool,
    sc: &mut ClusterScores,
) -> StreamMetrics {
    let n = y_true.len().min(y_pred.len());
    let start = score_offset.min(n);
    let y_true = &y_true[start..n];
    let y_pred = &y_pred[start..n];
    let owned;
    let relative: &[f64] = match relative {
        Some(scores) => {
            let n = n.min(scores.len());
            let start = score_offset.min(n);
            &scores[start..n]
        }
        None => {
            owned = vec![f64::NAN; y_true.len()];
            owned.as_slice()
        }
    };
    if cluster {
        sc.cmm = point_cmm(y_true, y_pred, args.cmm_horizon, unassigned);
    }
    let outlier = if relative.iter().any(|v| v.is_finite()) {
        outlier_detection(y_true, relative, args.outlier_fpr)
    } else {
        OutlierDetection::nan()
    };
    let blocks = horizon_blocks(
        y_true,
        y_pred,
        relative,
        args.horizon,
        args.cmm_horizon,
        unassigned,
        args.outlier_fpr,
    );
    let mut horizon = HorizonMeans::from_blocks(&blocks);
    if !cluster {
        horizon.ari = f64::NAN;
        horizon.nmi = f64::NAN;
        horizon.purity = f64::NAN;
        horizon.homogeneity = f64::NAN;
        horizon.completeness = f64::NAN;
        horizon.v_measure = f64::NAN;
        horizon.macro_f1 = f64::NAN;
        horizon.ami = f64::NAN;
        horizon.cmm = f64::NAN;
    }
    if outlier.roc_auc.is_nan() {
        horizon.roc_auc = f64::NAN;
        horizon.average_precision = f64::NAN;
        horizon.precision_at_k = f64::NAN;
        horizon.tpr_at_fpr = f64::NAN;
    }
    StreamMetrics {
        outlier,
        horizon,
        blocks,
    }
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
    viz_frames: Option<ObserverScatterTrace>,
    warmup_n: usize,
    horizon_blocks: Vec<HorizonBlock>,
}

struct BaselineFile {
    eval: PointEval,
    detail: Vec<f64>,
    y_true: Vec<i64>,
    y_pred: Vec<i64>,
    horizon_blocks: Vec<HorizonBlock>,
}

enum TrialChoice<'a> {
    Sdo(&'a HParams),
    Baseline(&'a baselines::search::BaselineParams),
}

fn eval_file(
    args: &Args,
    choice: TrialChoice<'_>,
    path: &Path,
    seed: u64,
    holdout: Option<Holdout>,
) -> Result<PointEval> {
    match choice {
        TrialChoice::Sdo(hp) => {
            Ok(eval_file_with_preds(args, hp, path, seed, false, holdout)?.eval)
        }
        TrialChoice::Baseline(params) => {
            Ok(eval_baseline_file(args, params, path, seed, holdout)?.eval)
        }
    }
}

fn eval_baseline_file(
    args: &Args,
    params: &baselines::search::BaselineParams,
    path: &Path,
    seed: u64,
    holdout: Option<Holdout>,
) -> Result<BaselineFile> {
    let mut table = load_arff(path)?;
    let kappa = baselines::search::kappa_of(&table.labels);
    let score_offset = if let Some(holdout) = holdout {
        let cut = holdout_cut(table.n_rows, holdout)?;
        let (col_min, col_max) = feature_span_prefix(&table, cut.scale_end);
        let d = table.n_features;
        if cut.start != 0 || cut.end != table.n_rows {
            table.features = table.features[cut.start * d..cut.end * d].to_vec();
            table.labels = table.labels[cut.start..cut.end].to_vec();
            if let Some(times) = table.times.as_mut() {
                *times = times[cut.start..cut.end].to_vec();
            }
            table.n_rows = cut.end - cut.start;
        }
        apply_unit_box(&mut table.features, d, &col_min, &col_max);
        cut.score_offset
    } else {
        scale_features_unit_box(&mut table);
        args.score_offset
    };
    let n_features = table.n_features;
    let n_rows = table.n_rows;
    let times = stream_times(table.times.as_deref(), n_rows);
    let resolved = baselines::search::resolve(params, n_rows, kappa)?;
    let detail = baselines::search::detail_values(params.algorithm, &resolved);
    let t0 = Instant::now();
    let y_pred = match baselines::search::Algorithm::parse(&args.algorithm)? {
        baselines::search::Algorithm::Sdo | baselines::search::Algorithm::Sdostream => {
            bail!("baseline eval was called for {}", args.algorithm)
        }
        baselines::search::Algorithm::Dbstream => {
            let mut model = baselines::DbStream::new(
                resolved.clustering_threshold,
                resolved.fading_factor,
                resolved.cleanup_interval,
                resolved.intersection_factor,
                resolved.minimum_weight,
            );
            baselines::prequential(&mut model, &table.features, n_features, &times)
        }
        baselines::search::Algorithm::Denstream => {
            let mut model = baselines::DenStream::try_new(
                resolved.decaying_factor,
                resolved.beta,
                resolved.mu,
                resolved.epsilon,
                resolved.n_samples_init,
                resolved.stream_speed,
            )
            .map_err(anyhow::Error::msg)?;
            baselines::prequential(&mut model, &table.features, n_features, &times)
        }
        baselines::search::Algorithm::Clustream => {
            let mut model = baselines::CluStream::new(
                resolved.n_macro,
                resolved.max_micro,
                resolved.r_factor,
                resolved.time_window,
                resolved.time_gap,
                seed,
                resolved.halflife,
                resolved.clu_mu,
                resolved.sigma,
            );
            baselines::prequential(&mut model, &table.features, n_features, &times)
        }
    };
    let elapsed = t0.elapsed();
    let n_noise_true = table.labels.iter().filter(|&&label| label == -1).count();
    let mut sc = scores_after(&table.labels, &y_pred, score_offset);
    let start = score_offset.min(n_rows);
    if args.compute_ts {
        sc.ts = temporal_silhouette(
            &table.features[start * n_features..],
            n_features,
            &times[start..],
            &y_pred[start..],
            UNASSIGNED_LABEL,
            TsParams {
                window: args.ts_window,
                neighbors: args.ts_neighbors,
                sigma: args.ts_sigma,
            },
        );
    } else {
        sc.ts = f64::NAN;
    }
    let win = if args.window > 0 {
        window_cluster(
            args,
            &table.labels,
            &y_pred,
            &table.features,
            &times,
            n_features,
            UNASSIGNED_LABEL,
        )
    } else {
        None
    };
    let metrics = stream_metrics(
        args,
        &table.labels,
        &y_pred,
        None,
        score_offset,
        UNASSIGNED_LABEL,
        true,
        &mut sc,
    );
    let n_unassigned = y_pred
        .iter()
        .filter(|&&label| label == UNASSIGNED_LABEL || label == baselines::BASELINE_UNASSIGNED)
        .count();
    Ok(BaselineFile {
        eval: PointEval {
            rel_path: rel_display(&args.data_dir, path),
            n_rows,
            n_features,
            n_noise_true,
            n_unassigned,
            scores: sc,
            outlier_roc_auc: metrics.outlier.roc_auc,
            outlier_ap: metrics.outlier.average_precision,
            outlier_p_at_k: metrics.outlier.precision_at_k,
            outlier_tpr_at_fpr: metrics.outlier.tpr_at_fpr,
            horizon: metrics.horizon,
            window: win,
            window_outlier: None,
            elapsed_s: elapsed.as_secs_f64(),
        },
        horizon_blocks: metrics.blocks,
        detail,
        y_true: table.labels,
        y_pred,
    })
}

fn eval_file_with_preds(
    args: &Args,
    hp: &HParams,
    path: &Path,
    seed: u64,
    snapshot_observers: bool,
    holdout: Option<Holdout>,
) -> Result<FileEval> {
    let mut table = load_arff(path)?;
    let (col_min, col_max, score_offset) = if let Some(holdout) = holdout {
        let cut = holdout_cut(table.n_rows, holdout)?;
        let (col_min, col_max) = feature_span_prefix(&table, cut.scale_end);
        let d = table.n_features;
        if cut.start != 0 || cut.end != table.n_rows {
            table.features = table.features[cut.start * d..cut.end * d].to_vec();
            table.labels = table.labels[cut.start..cut.end].to_vec();
            if let Some(times) = table.times.as_mut() {
                *times = times[cut.start..cut.end].to_vec();
            }
            table.n_rows = cut.end - cut.start;
        }
        apply_unit_box(&mut table.features, d, &col_min, &col_max);
        (col_min, col_max, cut.score_offset)
    } else {
        let (col_min, col_max) = feature_span(&table);
        scale_features_unit_box(&mut table);
        (col_min, col_max, args.score_offset)
    };
    let n_features = table.n_features;
    let n_rows = table.n_rows;
    if args.algorithm == "sdostream" {
        return eval_outlier_loaded(
            args,
            hp,
            path,
            seed,
            table,
            &col_min,
            &col_max,
            score_offset,
        );
    }
    let mut config =
        SdoStreamClustConfig::new(hp.k, hp.x, hp.rho, seed, hp.t, n_features, hp.chi, hp.zeta)
            .with_e(hp.e)
            .with_chi_buffer(hp.chi_buffer)
            .with_label_outliers(args.label_outliers)
            .with_weight_labels_by_fit(args.weight_labels_by_fit);
    let (weighted_sampling, weighted_observe) = args.ipw_flags();
    config.stream = config
        .stream
        .with_target_sampling_rate(hp.target_sampling_rate)
        .with_sample_neutral_ratio(hp.neutral_ratio)
        .with_sample_max_weight(hp.max_weight)
        .with_observe_neutral_ratio(hp.observe_neutral_ratio)
        .with_observe_max_weight(hp.observe_max_weight)
        .with_outlier_score_mode(args.outlier_score.to_lib())
        .with_absolute_outlier_agg(args.absolute_outlier_agg.to_lib())
        .with_relative_outlier_agg(args.relative_outlier_agg.to_lib())
        .with_outlier_ref_prob(args.outlier_ref_prob)
        .with_outlier_ref_ratio(hp.outlier_ref_ratio)
        .with_importance_weighted_sampling(weighted_sampling)
        .with_importance_weighted_observe(weighted_observe)
        .with_sample_repair(args.sample_repair.to_lib())
        .with_sample_ratio_agg(args.ratio_agg.to_lib())
        .with_observe_ratio_agg(args.observe_ratio_agg.to_lib());
    if let Some(init_path) = &args.initial_points {
        config.stream = config.stream.with_initial(initial_spec(
            init_path, hp.k, n_features, &col_min, &col_max,
        )?);
    }
    if let Some(mode) = batch_mode(args)? {
        config.stream = config.stream.with_batch_mode(mode);
    }

    let mut model = SdoStreamClust::new(config).context("construct SdoStreamClust")?;
    let t0 = Instant::now();
    let mut warmup_y_pred: Option<Vec<i64>> = None;
    let mut warmup_frames: Option<ObserverScatterTrace> = None;
    let clock = stream_times(table.times.as_deref(), n_rows);
    let (times_rev, times_fwd) = if args.reverse_warmup {
        reverse_warmup_times(&clock)
    } else {
        (Vec::new(), clock)
    };
    if args.reverse_warmup {
        let rev_features = reverse_row_major(&table.features, n_rows, n_features);
        if snapshot_observers {
            let (outcomes, frames) = model
                .learn_with_observer_scatter(&rev_features, n_rows, Some(&times_rev))
                .context("reverse warmup learn")?;
            warmup_y_pred = Some(outcomes.iter().map(|o| o.label).collect());
            warmup_frames = Some(frames);
        } else {
            let _ = model
                .learn(&rev_features, n_rows, Some(&times_rev))
                .context("reverse warmup learn")?;
        }
    }

    let times_fwd_ref = Some(times_fwd.as_slice());

    let (outcomes, forward_frames) = if snapshot_observers {
        let (outcomes, frames) = model
            .learn_with_observer_scatter(&table.features, n_rows, times_fwd_ref)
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
    let relative_scores: Vec<f64> = outcomes
        .iter()
        .map(|o| o.scores.relative.unwrap_or(f64::NAN))
        .collect();
    let scores_vec: Vec<f64> = outcomes
        .iter()
        .map(|o| o.scores.absolute.or(o.scores.relative).unwrap_or(f64::NAN))
        .collect();
    let n_unassigned = y_pred.iter().filter(|&&l| l == UNASSIGNED_LABEL).count();
    let n_noise_true = table.labels.iter().filter(|&&l| l == -1).count();
    let ranking = ranking_series(args, &relative_scores, &scores_vec);
    let mut sc = if want_now(|metric| metric.needs_contingency()) {
        scores_after(&table.labels, &y_pred, score_offset)
    } else {
        let n_eval = table.labels.iter().filter(|&&label| label != -1).count();
        ClusterScores::empty(n_eval, 0, 0)
    };
    let start = score_offset.min(n_rows);
    if args.compute_ts && want_now(|metric| metric.needs_ts()) {
        sc.ts = temporal_silhouette(
            &table.features[start * n_features..],
            n_features,
            &times_fwd[start..],
            &y_pred[start..],
            UNASSIGNED_LABEL,
            TsParams {
                window: args.ts_window,
                neighbors: args.ts_neighbors,
                sigma: args.ts_sigma,
            },
        );
    } else {
        sc.ts = f64::NAN;
    }
    let metrics =
        if want_now(|metric| metric.needs_cmm() || metric.is_outlier() || metric.needs_horizon()) {
            stream_metrics(
                args,
                &table.labels,
                &y_pred,
                Some(ranking.as_slice()),
                score_offset,
                UNASSIGNED_LABEL,
                true,
                &mut sc,
            )
        } else {
            StreamMetrics {
                outlier: OutlierDetection::nan(),
                horizon: HorizonMeans::nan(),
                blocks: Vec::new(),
            }
        };
    if eager_metric().is_some() {
        let (trial, seed) = PENDING_KEY.with(|cell| cell.get());
        note_pending(PendingScore {
            trial,
            seed,
            rel_path: rel_display(&args.data_dir, path),
            y_true: table.labels.clone(),
            y_pred: y_pred.clone(),
            ranking: ranking.clone(),
            features: if args.compute_ts && (args.window > 0 || !want_now(|metric| metric.needs_ts())) {
                table.features.clone()
            } else {
                Vec::new()
            },
            times: if args.compute_ts && (args.window > 0 || !want_now(|metric| metric.needs_ts())) {
                times_fwd.clone()
            } else {
                Vec::new()
            },
            n_features,
            cluster: true,
            outlier: args.label_outliers,
        });
    }
    let win = if args.window > 0 && eager_metric().is_none() {
        window_cluster(
            args,
            &table.labels,
            &y_pred,
            &table.features,
            &times_fwd,
            n_features,
            UNASSIGNED_LABEL,
        )
    } else {
        None
    };
    let win_outlier = if args.window > 0 && args.label_outliers && eager_metric().is_none() {
        window_outlier(
            &table.labels,
            ranking.as_slice(),
            args.window,
            score_offset,
            args.outlier_fpr,
        )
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
            let frames = concat_scatter_trace(warm_frames, forward_frames.expect("forward frames"));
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
            outlier_roc_auc: metrics.outlier.roc_auc,
            outlier_ap: metrics.outlier.average_precision,
            outlier_p_at_k: metrics.outlier.precision_at_k,
            outlier_tpr_at_fpr: metrics.outlier.tpr_at_fpr,
            horizon: metrics.horizon,
            window: win,
            window_outlier: win_outlier,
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
        horizon_blocks: metrics.blocks,
    })
}

fn eval_outlier_loaded(
    args: &Args,
    hp: &HParams,
    path: &Path,
    seed: u64,
    table: arff::ArffTable,
    col_min: &[f64],
    col_max: &[f64],
    score_offset: usize,
) -> Result<FileEval> {
    let n_features = table.n_features;
    let n_rows = table.n_rows;
    let (weighted_sampling, weighted_observe) = args.ipw_flags();
    let mut config = SdoStreamConfig::new(hp.k, hp.x, hp.rho, seed, hp.t, n_features)
        .with_target_sampling_rate(hp.target_sampling_rate)
        .with_sample_neutral_ratio(hp.neutral_ratio)
        .with_sample_max_weight(hp.max_weight)
        .with_observe_neutral_ratio(hp.observe_neutral_ratio)
        .with_observe_max_weight(hp.observe_max_weight)
        .with_outlier_score_mode(args.outlier_score.to_lib())
        .with_absolute_outlier_agg(args.absolute_outlier_agg.to_lib())
        .with_relative_outlier_agg(args.relative_outlier_agg.to_lib())
        .with_outlier_ref_prob(args.outlier_ref_prob)
        .with_outlier_ref_ratio(hp.outlier_ref_ratio)
        .with_importance_weighted_sampling(weighted_sampling)
        .with_importance_weighted_observe(weighted_observe)
        .with_sample_repair(args.sample_repair.to_lib())
        .with_sample_ratio_agg(args.ratio_agg.to_lib())
        .with_observe_ratio_agg(args.observe_ratio_agg.to_lib());
    if let Some(init_path) = &args.initial_points {
        config = config.with_initial(initial_spec(init_path, hp.k, n_features, col_min, col_max)?);
    }
    if let Some(mode) = batch_mode(args)? {
        config = config.with_batch_mode(mode);
    }
    let mut model = SdoStream::new(config).context("construct SdoStream")?;
    let t0 = Instant::now();
    let clock = stream_times(table.times.as_deref(), n_rows);
    let (times_rev, times_fwd) = if args.reverse_warmup {
        reverse_warmup_times(&clock)
    } else {
        (Vec::new(), clock)
    };
    if args.reverse_warmup {
        let rev_features = reverse_row_major(&table.features, n_rows, n_features);
        model
            .learn(&rev_features, n_rows, Some(&times_rev))
            .context("reverse warmup learn")?;
    }
    let outcomes = model
        .learn(&table.features, n_rows, Some(&times_fwd))
        .context("learn")?;
    let elapsed = t0.elapsed();
    let relative_scores: Vec<f64> = outcomes
        .iter()
        .map(|o| o.scores.relative.unwrap_or(f64::NAN))
        .collect();
    let scores_vec: Vec<f64> = outcomes
        .iter()
        .map(|o| o.scores.absolute.or(o.scores.relative).unwrap_or(f64::NAN))
        .collect();
    let n_noise_true = table.labels.iter().filter(|&&l| l == -1).count();
    let n_eval = table.labels.iter().filter(|&&l| l != -1).count();
    let y_pred = vec![0_i64; n_rows];
    let mut sc = ClusterScores::empty(n_eval, 0, 0);
    let ranking = ranking_series(args, &relative_scores, &scores_vec);
    let metrics = if want_now(|metric| metric.is_outlier() || metric.needs_horizon()) {
        stream_metrics(
            args,
            &table.labels,
            &y_pred,
            Some(ranking.as_slice()),
            score_offset,
            UNASSIGNED_LABEL,
            false,
            &mut sc,
        )
    } else {
        StreamMetrics {
            outlier: OutlierDetection::nan(),
            horizon: HorizonMeans::nan(),
            blocks: Vec::new(),
        }
    };
    if eager_metric().is_some() {
        let (trial, seed) = PENDING_KEY.with(|cell| cell.get());
        note_pending(PendingScore {
            trial,
            seed,
            rel_path: rel_display(&args.data_dir, path),
            y_true: table.labels.clone(),
            y_pred: y_pred.clone(),
            ranking: ranking.clone(),
            features: Vec::new(),
            times: Vec::new(),
            n_features,
            cluster: false,
            outlier: true,
        });
    }
    Ok(FileEval {
        eval: PointEval {
            rel_path: rel_display(&args.data_dir, path),
            n_rows,
            n_features,
            n_noise_true,
            n_unassigned: y_pred
                .iter()
                .filter(|&&label| label == UNASSIGNED_LABEL)
                .count(),
            scores: sc,
            outlier_roc_auc: metrics.outlier.roc_auc,
            outlier_ap: metrics.outlier.average_precision,
            outlier_p_at_k: metrics.outlier.precision_at_k,
            outlier_tpr_at_fpr: metrics.outlier.tpr_at_fpr,
            horizon: metrics.horizon,
            window: if args.window > 0 && eager_metric().is_none() {
                window_cluster(
                    args,
                    &table.labels,
                    &y_pred,
                    &table.features,
                    &times_fwd,
                    n_features,
                    UNASSIGNED_LABEL,
                )
            } else {
                None
            },
            window_outlier: if args.window > 0 && eager_metric().is_none() {
                window_outlier(
                    &table.labels,
                    ranking.as_slice(),
                    args.window,
                    score_offset,
                    args.outlier_fpr,
                )
            } else {
                None
            },
            elapsed_s: elapsed.as_secs_f64(),
        },
        y_true: table.labels.clone(),
        y_pred,
        scores_vec,
        viz_features: table.features.clone(),
        viz_y_true: table.labels.clone(),
        viz_y_pred: vec![0; n_rows],
        viz_frames: None,
        warmup_n: 0,
        horizon_blocks: metrics.blocks,
    })
}

fn run_one(
    args: &Args,
    hp: &HParams,
    path: &Path,
    seed: u64,
    write_root: &Path,
    no_viz: bool,
) -> Result<FileResult> {
    let fe = eval_file_with_preds(args, hp, path, seed, !no_viz, None)?;
    write_file_artifacts(args, fe, path, seed, write_root, no_viz)
}

fn write_file_artifacts(
    args: &Args,
    fe: FileEval,
    path: &Path,
    seed: u64,
    write_root: &Path,
    no_viz: bool,
) -> Result<FileResult> {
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

    let outlier = args.algorithm == "sdostream";
    if outlier {
        report::plot_score_hist(&hist_svg, &fe.scores_vec)?;
    } else {
        plot_label_hist(&hist_svg, &fe.y_pred)?;
        plot_clusters_over_time(&clusters_svg, &unique_pred_over_time(&fe.y_pred, 400))?;
    }
    if outlier {
        plot_clusters_over_time(&clusters_svg, &[])?;
    }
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
        let title = format!("{} · seed {seed}", eval.rel_path);
        write_scatter_html(
            &scatter_path,
            &title,
            &fe.viz_features,
            eval.n_features,
            &fe.viz_y_true,
            &fe.viz_y_pred,
            args.viz_x,
            args.viz_y,
            args.window,
            viz_step,
            fe.warmup_n,
            fe.viz_frames.as_ref().map(|tr| tr.frames.as_slice()),
            fe.viz_frames.as_ref().map(|tr| tr.frame_of_row.as_slice()),
            outlier.then_some(fe.scores_vec.as_slice()),
        )?;
        Some(scatter_path)
    };

    if args.write_predictions || outlier {
        if outlier {
            report::write_score_predictions(
                &plots_dir.join(format!("{stem}_predictions.csv")),
                &fe.y_true,
                &fe.scores_vec,
            )?;
        } else {
            write_predictions(
                &plots_dir.join(format!("{stem}_predictions.csv")),
                &fe.y_true,
                &fe.y_pred,
                &fe.scores_vec,
            )?;
        }
    }

    if !no_viz {
        eprintln!(
            "{}: n={} d={} ARI={} NMI={} purity={} TS={} unassigned={} ({:.2}s)",
            eval.rel_path,
            eval.n_rows,
            eval.n_features,
            fmt_f(eval.scores.ari),
            fmt_f(eval.scores.nmi),
            fmt_f(eval.scores.purity),
            fmt_f(eval.scores.ts),
            eval.n_unassigned,
            eval.elapsed_s,
        );
    }

    Ok(FileResult {
        eval: fe.eval,
        hist_svg,
        clusters_svg,
        scores_svg,
        scatter_html,
        horizon_blocks: fe.horizon_blocks,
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

/// KPI seeds `base`, `base+1`, … (`n` values). Wrapping keeps the sequence defined.
fn kpi_seeds(base: u64, n: usize) -> Vec<u64> {
    (0..n).map(|i| base.wrapping_add(i as u64)).collect()
}

/// `shard` is 1-based. Index 0 is kept by shard 1 when `shards` is 1.
fn shard_keep(index0: usize, shard: usize, shards: usize) -> bool {
    shards <= 1 || index0 % shards == shard.saturating_sub(1)
}

fn sharded_seeds(base: u64, n: usize, shard: usize, shards: usize) -> Vec<u64> {
    kpi_seeds(base, n)
        .into_iter()
        .enumerate()
        .filter(|(index, _)| shard_keep(*index, shard, shards))
        .map(|(_, seed)| seed)
        .collect()
}

fn check_shards(args: &Args) -> Result<()> {
    for (name, shard, shards) in [
        ("trial", args.trial_shard, args.trial_shards),
        ("file", args.file_shard, args.file_shards),
        ("repeat", args.repeat_shard, args.repeat_shards),
        ("arm", args.arm_shard, args.arm_shards),
        ("experiment", args.experiment_shard, args.experiment_shards),
    ] {
        if shards == 0 || shard == 0 || shard > shards {
            bail!("--{name}-shard must lie in 1..=--{name}-shards ({shard} of {shards})");
        }
    }
    if args.trial_shards > 1 && matches!(args.search, Some(SearchMode::Tpe | SearchMode::De)) {
        bail!("--trial-shards must be 1 for --search tpe and de; the next draw depends on the previous score");
    }
    Ok(())
}

fn draw_viz_seed(explicit: Option<u64>) -> u64 {
    if let Some(seed) = explicit {
        return seed;
    }
    rand::rngs::OsRng.gen()
}

fn span_from(xs: &[f64]) -> ScoreSpan {
    let (median, min, max) = median_min_max(xs);
    ScoreSpan {
        median,
        min,
        max,
        kpi: median,
    }
}

fn span_reduced_pad(
    xs: &[f64],
    agg: RepeatAgg,
    param: f64,
    pad_to: Option<usize>,
    floor: f64,
) -> ScoreSpan {
    let mut span = span_from(xs);
    let kpi_xs = match pad_to {
        Some(n) if xs.len() < n => pad_repeats(xs, n, floor),
        _ => xs.to_vec(),
    };
    span.kpi = repeat_reduce(&kpi_xs, agg, param);
    span
}

fn prune_pad(pruned: bool, n_repeats: usize) -> Option<usize> {
    if pruned {
        Some(n_repeats)
    } else {
        None
    }
}

fn seed_rank_score(evals: &[PointEval], metric: RankMetric) -> f64 {
    let xs: Vec<f64> = evals
        .iter()
        .map(|ev| point_rank_score(ev, metric))
        .collect();
    mean_std(&xs).0
}

fn repeat_prune_active(args: &Args) -> bool {
    matches!(args.search, Some(SearchMode::Tpe | SearchMode::De))
        && args.repeat_prune
        && args.n_repeats > args.repeat_prune_after
        && args.repeat_prune_after >= 1
}

fn should_prune_repeats(
    args: &Args,
    observed: &[f64],
    remaining: usize,
    best: Option<f64>,
) -> bool {
    if !repeat_prune_active(args) || remaining == 0 {
        return false;
    }
    if observed.len() < args.repeat_prune_after {
        return false;
    }
    let Some(best) = best.filter(|v| v.is_finite()) else {
        return false;
    };
    if observed.iter().any(|v| !v.is_finite()) {
        return false;
    }
    let (agg, param) = validation_repeat(args);
    let n = observed.len() + remaining;
    let bound = repeat_optimistic_bound(
        observed,
        n,
        agg,
        param,
        args.metric.floor(),
        args.metric.ceiling(),
    );
    bound.is_finite() && bound <= best
}

fn resolved_repeat(agg: RepeatAggArg, param: Option<f64>) -> (RepeatAgg, f64) {
    let grid = agg.to_grid();
    (grid, param.unwrap_or_else(|| grid.default_param()))
}

fn validation_repeat(args: &Args) -> (RepeatAgg, f64) {
    resolved_repeat(args.repeat_agg, args.repeat_agg_param)
}

fn check_repeat(flag: &str, agg: RepeatAgg, param: f64) -> Result<()> {
    if !param.is_finite() || param < 0.0 {
        bail!("--{flag} must be finite and ≥ 0");
    }
    if agg == RepeatAgg::Cvar && (param <= 0.0 || param > 1.0) {
        bail!("--{flag} for cvar must lie in (0, 1]");
    }
    Ok(())
}

fn median_usize(vals: &[usize]) -> usize {
    let xs: Vec<f64> = vals.iter().map(|v| *v as f64).collect();
    let (median, _, _) = median_min_max(&xs);
    if median.is_finite() {
        median.round() as usize
    } else {
        vals.first().copied().unwrap_or(0)
    }
}

fn score_values(evals: &[&PointEval], pick: impl Fn(&PointEval) -> f64) -> Vec<f64> {
    evals.iter().map(|ev| pick(ev)).collect()
}

/// Per-file repeat aggregation, then that row's score spans.
fn aggregate_file(
    per_seed: &[Vec<PointEval>],
    file_index: usize,
    agg: RepeatAgg,
    param: f64,
) -> (PointEval, ScoreSpan, ScoreSpan, ScoreSpan, ScoreSpan) {
    let evals: Vec<&PointEval> = per_seed.iter().map(|files| &files[file_index]).collect();
    let mut base = evals[0].clone();
    let ari = span_reduced_pad(&score_values(&evals, |e| e.scores.ari), agg, param, None, -1.0);
    let nmi = span_reduced_pad(&score_values(&evals, |e| e.scores.nmi), agg, param, None, 0.0);
    let purity = span_reduced_pad(&score_values(&evals, |e| e.scores.purity), agg, param, None, 0.0);
    let ts = span_reduced_pad(&score_values(&evals, |e| e.scores.ts), agg, param, None, -1.0);
    base.scores.ari = ari.kpi;
    base.scores.nmi = nmi.kpi;
    base.scores.purity = purity.kpi;
    base.scores.ts = ts.kpi;
    let med = |pick: fn(&PointEval) -> f64| {
        span_reduced_pad(&score_values(&evals, pick), agg, param, None, 0.0).kpi
    };
    base.scores.homogeneity = med(|e| e.scores.homogeneity);
    base.scores.completeness = med(|e| e.scores.completeness);
    base.scores.v_measure = med(|e| e.scores.v_measure);
    base.scores.macro_f1 = med(|e| e.scores.macro_f1);
    base.scores.ami = med(|e| e.scores.ami);
    base.scores.cmm = med(|e| e.scores.cmm);
    base.outlier_roc_auc = med(|e| e.outlier_roc_auc);
    base.outlier_ap = med(|e| e.outlier_ap);
    base.outlier_p_at_k = med(|e| e.outlier_p_at_k);
    base.outlier_tpr_at_fpr = med(|e| e.outlier_tpr_at_fpr);
    base.horizon.ari = med(|e| e.horizon.ari);
    base.horizon.nmi = med(|e| e.horizon.nmi);
    base.horizon.purity = med(|e| e.horizon.purity);
    base.horizon.homogeneity = med(|e| e.horizon.homogeneity);
    base.horizon.completeness = med(|e| e.horizon.completeness);
    base.horizon.v_measure = med(|e| e.horizon.v_measure);
    base.horizon.macro_f1 = med(|e| e.horizon.macro_f1);
    base.horizon.ami = med(|e| e.horizon.ami);
    base.horizon.cmm = med(|e| e.horizon.cmm);
    base.horizon.roc_auc = med(|e| e.horizon.roc_auc);
    base.horizon.average_precision = med(|e| e.horizon.average_precision);
    base.horizon.precision_at_k = med(|e| e.horizon.precision_at_k);
    base.horizon.tpr_at_fpr = med(|e| e.horizon.tpr_at_fpr);
    base.n_unassigned = median_usize(&evals.iter().map(|e| e.n_unassigned).collect::<Vec<_>>());
    base.scores.n_pred_clusters = median_usize(
        &evals
            .iter()
            .map(|e| e.scores.n_pred_clusters)
            .collect::<Vec<_>>(),
    );
    let n = evals.len() as f64;
    base.elapsed_s = evals.iter().map(|e| e.elapsed_s).sum::<f64>() / n;
    let windows: Vec<&crate::metrics::ClusterScores> =
        evals.iter().filter_map(|e| e.window.as_ref()).collect();
    if !windows.is_empty() {
        let mut window = *windows[0];
        window.ari = span_reduced_pad(
            &windows.iter().map(|w| w.ari).collect::<Vec<_>>(),
            agg,
            param,
            None,
            -1.0,
        )
        .kpi;
        window.nmi = span_reduced_pad(
            &windows.iter().map(|w| w.nmi).collect::<Vec<_>>(),
            agg,
            param,
            None,
            0.0,
        )
        .kpi;
        window.purity = span_reduced_pad(
            &windows.iter().map(|w| w.purity).collect::<Vec<_>>(),
            agg,
            param,
            None,
            0.0,
        )
        .kpi;
        base.window = Some(window);
    }
    (base, ari, nmi, purity, ts)
}

/// Median / min / max across seeds of each seed's mean-across-files score.
/// Elapsed time is the mean of those per-seed mean file times (scatter excluded).
fn trial_spans(
    per_seed: &[Vec<PointEval>],
    agg: RepeatAgg,
    param: f64,
    pad_to: Option<usize>,
) -> (
    ScoreSpan,
    ScoreSpan,
    ScoreSpan,
    ScoreSpan,
    ScoreSpan,
    ScoreSpan,
    f64,
    f64,
    f64,
) {
    let mut ari = Vec::with_capacity(per_seed.len());
    let mut nmi = Vec::with_capacity(per_seed.len());
    let mut purity = Vec::with_capacity(per_seed.len());
    let mut ts = Vec::with_capacity(per_seed.len());
    let mut roc = Vec::with_capacity(per_seed.len());
    let mut ap = Vec::with_capacity(per_seed.len());
    let mut elapsed = Vec::with_capacity(per_seed.len());
    for files in per_seed {
        let (mean_ari, _) = mean_std(&files.iter().map(|e| e.scores.ari).collect::<Vec<_>>());
        let (mean_nmi, _) = mean_std(&files.iter().map(|e| e.scores.nmi).collect::<Vec<_>>());
        let (mean_purity, _) = mean_std(&files.iter().map(|e| e.scores.purity).collect::<Vec<_>>());
        let (mean_ts, _) = mean_std(&files.iter().map(|e| e.scores.ts).collect::<Vec<_>>());
        let (mean_roc, _) = mean_std(&files.iter().map(|e| e.outlier_roc_auc).collect::<Vec<_>>());
        let (mean_ap, _) = mean_std(&files.iter().map(|e| e.outlier_ap).collect::<Vec<_>>());
        let (mean_elapsed, _) = mean_std(&files.iter().map(|e| e.elapsed_s).collect::<Vec<_>>());
        ari.push(mean_ari);
        nmi.push(mean_nmi);
        purity.push(mean_purity);
        ts.push(mean_ts);
        roc.push(mean_roc);
        ap.push(mean_ap);
        elapsed.push(mean_elapsed);
    }
    let (elapsed_s, _) = mean_std(&elapsed);
    let elapsed_span = span_from(&elapsed);
    (
        span_reduced_pad(&ari, agg, param, pad_to, RankMetric::Ari.floor()),
        span_reduced_pad(&nmi, agg, param, pad_to, RankMetric::Nmi.floor()),
        span_reduced_pad(&purity, agg, param, pad_to, RankMetric::Purity.floor()),
        span_reduced_pad(&ts, agg, param, pad_to, RankMetric::Ts.floor()),
        span_reduced_pad(&roc, agg, param, pad_to, RankMetric::OutlierRocAuc.floor()),
        span_reduced_pad(&ap, agg, param, pad_to, RankMetric::OutlierAp.floor()),
        elapsed_s,
        elapsed_span.min,
        elapsed_span.max,
    )
}

fn eval_trial_across_files(
    args: &Args,
    files: &[PathBuf],
    trial_no: usize,
    n_hp: usize,
    hp: &HParams,
    details: &mut Vec<SearchDetailRow>,
    holdout: Option<Holdout>,
    best: Option<f64>,
) -> Option<SearchTrialRow> {
    let mut per_seed: Vec<Vec<PointEval>> = Vec::new();
    let mut rank_scores: Vec<f64> = Vec::new();
    let mut pruned = false;
    let planned = sharded_seeds(
        args.seed,
        args.n_repeats,
        args.repeat_shard,
        args.repeat_shards,
    );
    for (index, seed) in planned.iter().copied().enumerate() {
        let mut evals = Vec::new();
        for path in files {
            eprintln!(
                "trial {trial_no}/{n_hp} seed {seed} {} {}",
                hp,
                rel_display(&args.data_dir, path)
            );
            PENDING_KEY.with(|cell| cell.set((trial_no, seed)));
            match eval_file(args, TrialChoice::Sdo(hp), path, seed, holdout) {
                Ok(ev) => {
                    eprintln!(
                        "  ARI={} NMI={} purity={} TS={} ({:.2}s)",
                        fmt_f(ev.scores.ari),
                        fmt_f(ev.scores.nmi),
                        fmt_f(ev.scores.purity),
                        fmt_f(ev.scores.ts),
                        ev.elapsed_s,
                    );
                    details.push(SearchDetailRow {
                        trial: trial_no,
                        seed,
                        hparams: *hp,
                        detail_values: Vec::new(),
                        eval: ev.clone(),
                    });
                    evals.push(ev);
                }
                Err(e) => {
                    eprintln!("  skip {}: {e:#}", rel_display(&args.data_dir, path));
                    eprintln!("skip trial {trial_no}: a file failed");
                    return None;
                }
            }
        }
        if evals.len() != files.len() {
            eprintln!("skip trial {trial_no}: a file failed");
            return None;
        }
        rank_scores.push(seed_rank_score(&evals, args.metric));
        per_seed.push(evals);
        let remaining = planned.len().saturating_sub(index + 1);
        if should_prune_repeats(args, &rank_scores, remaining, best) {
            eprintln!(
                "  prune repeats after {}/{}: optimistic bound cannot beat best {}",
                rank_scores.len(),
                planned.len(),
                fmt_f(best.unwrap_or(f64::NAN)),
            );
            pruned = true;
            break;
        }
    }
    if per_seed.is_empty() {
        eprintln!("skip trial {trial_no}: no successful dataset runs");
        return None;
    }
    let (repeat_agg, repeat_param) = validation_repeat(args);
    let pad_to = prune_pad(pruned, args.n_repeats);
    let (ari, nmi, purity, ts, roc, ap, elapsed_s, elapsed_min, elapsed_max) =
        trial_spans(&per_seed, repeat_agg, repeat_param, pad_to);
    let mut file_order: Vec<String> = Vec::new();
    for files_one_seed in &per_seed {
        for ev in files_one_seed {
            if !file_order.iter().any(|path| path == &ev.rel_path) {
                file_order.push(ev.rel_path.clone());
            }
        }
    }
    let mut file_ari = Vec::new();
    let mut file_nmi = Vec::new();
    let mut file_purity = Vec::new();
    let mut file_ts = Vec::new();
    let mut file_unassigned = Vec::new();
    for path in &file_order {
        let evals: Vec<&PointEval> = per_seed
            .iter()
            .flat_map(|files_one_seed| files_one_seed.iter())
            .filter(|ev| ev.rel_path == *path)
            .collect();
        file_ari.push(span_from(&score_values(&evals, |e| e.scores.ari)).median);
        file_nmi.push(span_from(&score_values(&evals, |e| e.scores.nmi)).median);
        file_purity.push(span_from(&score_values(&evals, |e| e.scores.purity)).median);
        file_ts.push(span_from(&score_values(&evals, |e| e.scores.ts)).median);
        file_unassigned
            .push(median_usize(&evals.iter().map(|e| e.n_unassigned).collect::<Vec<_>>()) as f64);
    }
    let (mean_ari, std_ari) = mean_std(&file_ari);
    let (mean_nmi, std_nmi) = mean_std(&file_nmi);
    let (mean_purity, std_purity) = mean_std(&file_purity);
    let (mean_ts, std_ts) = mean_std(&file_ts);
    let mean_n_unassigned = file_unassigned.iter().sum::<f64>() / file_unassigned.len() as f64;
    Some(SearchTrialRow {
        trial: trial_no,
        file: String::new(),
        hparams: *hp,
        param_values: Vec::new(),
        n_files: file_order.len(),
        mean_ari,
        std_ari,
        mean_nmi,
        std_nmi,
        mean_purity,
        std_purity,
        mean_ts,
        std_ts,
        median_ari: ari.median,
        min_ari: ari.min,
        max_ari: ari.max,
        median_nmi: nmi.median,
        min_nmi: nmi.min,
        max_nmi: nmi.max,
        median_purity: purity.median,
        min_purity: purity.min,
        max_purity: purity.max,
        median_ts: ts.median,
        min_ts: ts.min,
        max_ts: ts.max,
        median_outlier_roc_auc: roc.median,
        median_outlier_ap: ap.median,
        kpi_ari: ari.kpi,
        kpi_nmi: nmi.kpi,
        kpi_purity: purity.kpi,
        kpi_ts: ts.kpi,
        kpi_outlier_roc_auc: roc.kpi,
        kpi_outlier_ap: ap.kpi,
        extra: extra_scores(&per_seed, repeat_agg, repeat_param, pad_to),
        mean_n_unassigned,
        elapsed_s,
        elapsed_min,
        elapsed_max,
        repeats_done: per_seed.len(),
        repeat_pruned: pruned,
    })
}

fn run_search(args: &Args, files: &[PathBuf], report_root: &Path) -> Result<()> {
    fs::create_dir_all(report_root).with_context(|| format!("mkdir {}", report_root.display()))?;
    if is_cluster_stream(&args.algorithm) || args.algorithm == "sdostream" {
        run_search_into(args, files, report_root, None, None)?;
    } else {
        run_baseline_search_into(args, files, report_root, None, None)?;
    }
    publish_search(args, files, report_root)
}

struct SearchResume {
    trial_offset: usize,
    draw_n: usize,
    meta_seed: u64,
    prior_rows: Vec<SearchTrialRow>,
    prior_detail: Vec<String>,
}

fn open_search(args: &Args, report_root: &Path) -> Result<SearchResume> {
    if let Some(extra) = args.append_trials {
        if extra == 0 {
            bail!("--append-trials must be > 0");
        }
        if args.search != Some(SearchMode::Random) {
            bail!("--append-trials requires --search random");
        }
        if args.archive || args.overwrite {
            bail!("--append-trials cannot be combined with --archive or --overwrite");
        }
        if args.experiment {
            bail!("--append-trials cannot be combined with --experiment");
        }
        let csv = report_root.join("search.csv");
        if !csv.is_file() {
            bail!("--append-trials requires an existing search.csv");
        }
        let stored = argv_flag(report_root, "--search-seed")
            .context("search_argv.txt fehlt; die Suche muss einmal neu geschrieben werden")?;
        let stored_seed: u64 = stored
            .parse()
            .with_context(|| format!("gespeicherter --search-seed ist keine Zahl: {stored}"))?;
        if args.search_seed == stored_seed {
            bail!(
                "--append-trials needs a new --search-seed (the stored seed would repeat the first draws)"
            );
        }
        let prior_rows = load_prior_trials(&csv)?;
        let trial_offset = prior_rows.iter().map(|row| row.trial).max().unwrap_or(0);
        return Ok(SearchResume {
            trial_offset,
            draw_n: extra,
            meta_seed: stored_seed,
            prior_rows,
            prior_detail: prior_detail_lines(&report_root.join("search_detail.csv")),
        });
    }
    prepare_slot(
        report_root,
        &args.out_dir,
        Slot::Search,
        args.archive,
        args.overwrite,
    )?;
    Ok(SearchResume {
        trial_offset: 0,
        draw_n: args.n_trials.unwrap_or(0),
        meta_seed: args.search_seed,
        prior_rows: Vec::new(),
        prior_detail: Vec::new(),
    })
}

fn argv_flag(report_root: &Path, flag: &str) -> Result<String> {
    let path = report_root.join("search_argv.txt");
    let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let args: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let pos = args
        .iter()
        .position(|arg| *arg == flag)
        .with_context(|| format!("{flag} fehlt in {}", path.display()))?;
    args.get(pos + 1)
        .map(|value| (*value).to_string())
        .with_context(|| format!("{flag} ohne Wert in {}", path.display()))
}

fn note_append(args: &Args, report_root: &Path, resume: &SearchResume) -> Result<()> {
    let Some(extra) = args.append_trials else {
        return Ok(());
    };
    let first = resume.trial_offset + 1;
    let last = resume.trial_offset + extra;
    let note = format!(
        "- +{extra} trials · search-seed `{}` · ids `{first}`–`{last}`\n",
        args.search_seed
    );
    let path = report_root.join("search_appends.txt");
    let mut previous = fs::read_to_string(&path).unwrap_or_default();
    previous.push_str(&note);
    fs::write(&path, previous).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

fn write_search_argv(report_root: &Path) -> Result<()> {
    let text = std::env::args().skip(1).collect::<Vec<_>>().join("\n");
    let path = report_root.join("search_argv.txt");
    fs::write(&path, text + "\n").with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

enum ExperimentBest {
    Sdo(Vec<(String, HParams)>),
    Baseline(baselines::search::BaselineParams),
}

struct BaselineSearch {
    sequence: Vec<baselines::search::BaselineParams>,
    best: baselines::search::BaselineParams,
    trials_done: usize,
    stop: stop::StopReason,
}

struct SdoSearch {
    sequence: Vec<HParams>,
    trials_done: usize,
    stop: stop::StopReason,
}

fn cli_baseline(args: &Args) -> baselines::search::CliBaseline {
    baselines::search::CliBaseline {
        clustering_threshold: args.clustering_threshold.clone(),
        fading_factor: args.fading_factor.clone(),
        cleanup_interval: args.cleanup_interval.clone(),
        intersection_factor: args.intersection_factor.clone(),
        minimum_weight: args.minimum_weight.clone(),
        decaying_factor: args.decaying_factor.clone(),
        beta: args.beta.clone(),
        mu: args.mu.clone(),
        epsilon: args.epsilon.clone(),
        n_samples_init: args.n_samples_init.clone(),
        stream_speed: args.stream_speed.clone(),
        n_macro_clusters: args.n_macro_clusters.clone(),
        max_micro_clusters: args.max_micro_clusters.clone(),
        micro_cluster_r_factor: args.micro_cluster_r_factor.clone(),
        time_window: args.time_window.clone(),
        time_gap: args.time_gap.clone(),
        halflife: args.halflife.clone(),
        sigma: args.sigma.clone(),
        clu_mu: args.clu_mu.clone(),
    }
}

fn placeholder_hparams() -> HParams {
    HParams {
        k: 1,
        x: 1,
        t: 1.0,
        chi: 1.0,
        zeta: 0.0,
        rho: 0.0,
        target_sampling_rate: 1.0,
        neutral_ratio: 1.0,
        max_weight: 2.0,
        observe_neutral_ratio: 1.0,
        observe_max_weight: 2.0,
        outlier_ref_ratio: 1.0,
        chi_buffer: 1.0,
        e: 1,
    }
}

fn run_baseline_search_into(
    args: &Args,
    files: &[PathBuf],
    report_root: &Path,
    holdout: Option<Holdout>,
    replay: Option<&[baselines::search::BaselineParams]>,
) -> Result<BaselineSearch> {
    if args.trial_out.is_some() {
        bail!("--trial-out cannot be combined with --search");
    }
    let algorithm = baselines::search::Algorithm::parse(&args.algorithm)?;
    let mut space = baselines::search::build_space(algorithm, &cli_baseline(args))?;
    if !args.log_scale.is_empty() {
        if !matches!(
            args.search,
            Some(SearchMode::Random | SearchMode::Tpe | SearchMode::De)
        ) {
            bail!("--log-scale requires --search random, tpe, or de");
        }
        space.apply_log_scale(&args.log_scale)?;
    }
    let resume = open_search(args, report_root)?;
    let mode = args.search.expect("search mode");
    if replay.is_none() {
        match mode {
            SearchMode::Grid => {
                if args.n_trials.is_some() {
                    bail!("--n-trials is only valid with --search random, tpe, or de");
                }
            }
            SearchMode::Random | SearchMode::Tpe | SearchMode::De => {
                if args.n_trials.is_none() && args.append_trials.is_none() {
                    bail!("--search {} requires --n-trials", mode.as_str());
                }
            }
        }
    }
    let policy = stop_policy(args)?;
    begin_search_metrics(args.metric);
    let only_file: std::cell::Cell<Option<usize>> = std::cell::Cell::new(None);
    let best_score: Cell<f64> = Cell::new(f64::NEG_INFINITY);
    let mut details = Vec::new();
    let mut scored: Vec<(baselines::search::BaselineParams, SearchTrialRow)> = Vec::new();
    let n_hp;
    let mut optimizer_done: Option<(usize, stop::StopReason)> = None;
    let evaluate = |trial_no: usize,
                    n_trials: usize,
                    params: &baselines::search::BaselineParams,
                    details: &mut Vec<SearchDetailRow>|
     -> Option<SearchTrialRow> {
        let mut per_seed: Vec<Vec<PointEval>> = Vec::new();
        let mut rank_scores: Vec<f64> = Vec::new();
        let mut pruned = false;
        let planned = sharded_seeds(
            args.seed,
            args.n_repeats,
            args.repeat_shard,
            args.repeat_shards,
        );
        for (index, seed) in planned.iter().copied().enumerate() {
            let mut evals = Vec::new();
            let scoped: Vec<&PathBuf> = match only_file.get() {
                Some(index) => vec![&files[index]],
                None => files.iter().collect(),
            };
            for path in &scoped {
                eprintln!(
                    "trial {trial_no}/{n_trials} seed {seed} {} {}",
                    params.brief(),
                    rel_display(&args.data_dir, path)
                );
                PENDING_KEY.with(|cell| cell.set((trial_no, seed)));
                match eval_baseline_file(args, params, path, seed, holdout) {
                    Ok(run) => {
                        let ev = run.eval;
                        let detail_values = run.detail;
                        eprintln!(
                            "  ARI={} NMI={} purity={} ({:.2}s)",
                            fmt_f(ev.scores.ari),
                            fmt_f(ev.scores.nmi),
                            fmt_f(ev.scores.purity),
                            ev.elapsed_s,
                        );
                        details.push(SearchDetailRow {
                            trial: trial_no,
                            seed,
                            hparams: placeholder_hparams(),
                            detail_values,
                            eval: ev.clone(),
                        });
                        evals.push(ev);
                    }
                    Err(err) => {
                        eprintln!("  skip {}: {err:#}", rel_display(&args.data_dir, path));
                        eprintln!("skip trial {trial_no}: a file failed");
                        return None;
                    }
                }
            }
            if evals.len() != scoped.len() {
                eprintln!("skip trial {trial_no}: a file failed");
                return None;
            }
            rank_scores.push(seed_rank_score(&evals, args.metric));
            per_seed.push(evals);
            let remaining = planned.len().saturating_sub(index + 1);
            let current = best_score.get();
            let best = current.is_finite().then_some(current);
            if should_prune_repeats(args, &rank_scores, remaining, best) {
                eprintln!(
                    "  prune repeats after {}/{}: optimistic bound cannot beat best {}",
                    rank_scores.len(),
                    planned.len(),
                    fmt_f(current),
                );
                pruned = true;
                break;
            }
        }
        if per_seed.is_empty() {
            return None;
        }
        let (repeat_agg, repeat_param) = validation_repeat(args);
        let pad_to = prune_pad(pruned, args.n_repeats);
        let (ari, nmi, purity, ts, roc, ap, elapsed_s, elapsed_min, elapsed_max) =
            trial_spans(&per_seed, repeat_agg, repeat_param, pad_to);
        let mut file_order: Vec<String> = Vec::new();
        for files_one_seed in &per_seed {
            for ev in files_one_seed {
                if !file_order.iter().any(|path| path == &ev.rel_path) {
                    file_order.push(ev.rel_path.clone());
                }
            }
        }
        let medians = |pick: fn(&PointEval) -> f64| -> Vec<f64> {
            file_order
                .iter()
                .map(|path| {
                    let evals: Vec<&PointEval> = per_seed
                        .iter()
                        .flat_map(|files_one_seed| files_one_seed.iter())
                        .filter(|ev| ev.rel_path == *path)
                        .collect();
                    span_from(&score_values(&evals, pick)).median
                })
                .collect()
        };
        let file_ari = medians(|ev| ev.scores.ari);
        let file_nmi = medians(|ev| ev.scores.nmi);
        let file_purity = medians(|ev| ev.scores.purity);
        let file_ts = medians(|ev| ev.scores.ts);
        let (mean_ari, std_ari) = mean_std(&file_ari);
        let (mean_nmi, std_nmi) = mean_std(&file_nmi);
        let (mean_purity, std_purity) = mean_std(&file_purity);
        let (mean_ts, std_ts) = mean_std(&file_ts);
        Some(SearchTrialRow {
            trial: trial_no,
            file: String::new(),
            hparams: placeholder_hparams(),
            param_values: params.columns().to_vec(),
            n_files: file_order.len(),
            mean_ari,
            std_ari,
            mean_nmi,
            std_nmi,
            mean_purity,
            std_purity,
            mean_ts,
            std_ts,
            median_ari: ari.median,
            min_ari: ari.min,
            max_ari: ari.max,
            median_nmi: nmi.median,
            min_nmi: nmi.min,
            max_nmi: nmi.max,
            median_purity: purity.median,
            min_purity: purity.min,
            max_purity: purity.max,
            median_ts: ts.median,
            min_ts: ts.min,
            max_ts: ts.max,
            median_outlier_roc_auc: roc.median,
            median_outlier_ap: ap.median,
            kpi_ari: ari.kpi,
            kpi_nmi: nmi.kpi,
            kpi_purity: purity.kpi,
            kpi_ts: ts.kpi,
            kpi_outlier_roc_auc: roc.kpi,
            kpi_outlier_ap: ap.kpi,
            extra: extra_scores(&per_seed, repeat_agg, repeat_param, pad_to),
            mean_n_unassigned: 0.0,
            elapsed_s,
            elapsed_min,
            elapsed_max,
            repeats_done: per_seed.len(),
            repeat_pruned: pruned,
        })
    };

    if let Some(fixed) = replay {
        n_hp = fixed.len();
        for (i, params) in fixed.iter().enumerate() {
            if !shard_keep(i, args.trial_shard, args.trial_shards) {
                continue;
            }
            if let Some(row) = evaluate(i + 1, n_hp, params, &mut details) {
                scored.push((params.clone(), row));
            }
        }
    } else {
        match mode {
            SearchMode::Grid => {
                let trials = baselines::search::expand_grid(&space)?;
                n_hp = trials.len();
                for (i, params) in trials.iter().enumerate() {
                    if !shard_keep(i, args.trial_shard, args.trial_shards) {
                        continue;
                    }
                    if let Some(row) = evaluate(i + 1, n_hp, params, &mut details) {
                        scored.push((params.clone(), row));
                    }
                }
            }
            SearchMode::Random => {
                let n = if args.append_trials.is_some() {
                    resume.draw_n
                } else {
                    args.n_trials.unwrap()
                };
                let trials = match args.sample {
                    SampleKind::Uniform => {
                        let mut rng = ChaCha8Rng::seed_from_u64(args.search_seed);
                        baselines::search::sample_random(&space, n, &mut rng)?
                    }
                    SampleKind::Sobol => {
                        baselines::search::sample_sobol(&space, n, args.search_seed)?
                    }
                };
                let offset = resume.trial_offset;
                n_hp = offset + trials.len();
                for (i, params) in trials.iter().enumerate() {
                    if !shard_keep(i, args.trial_shard, args.trial_shards) {
                        continue;
                    }
                    if let Some(row) = evaluate(offset + i + 1, n_hp, params, &mut details) {
                        scored.push((params.clone(), row));
                    }
                }
            }
            SearchMode::Tpe => {
                let n = args.n_trials.unwrap();
                n_hp = n;
                best_score.set(f64::NEG_INFINITY);
                let run = baselines::search::run_tpe(
                    &space,
                    n,
                    args.search_seed,
                    tpe_search::TpeOptions {
                        startup: args.tpe_startup,
                        gamma: args.tpe_gamma,
                        init_sobol: args.tpe_init == TpeInit::Sobol,
                        random_frac: args.tpe_random,
                    },
                    policy,
                    |trial_no, n_trials, params| match evaluate(
                        trial_no,
                        n_trials,
                        params,
                        &mut details,
                    ) {
                        Some(row) => {
                            let score = row.rank_kpi(args.metric);
                            if score.is_finite() && score > best_score.get() {
                                best_score.set(score);
                            }
                            scored.push((params.clone(), row));
                            Ok(Some(score))
                        }
                        None => Ok(None),
                    },
                )?;
                optimizer_done = Some((run.completed.len(), run.stop));
            }
            SearchMode::De => {
                let n = args.n_trials.unwrap();
                n_hp = n;
                best_score.set(f64::NEG_INFINITY);
                let run = baselines::search::run_de(
                    &space,
                    n,
                    args.search_seed,
                    Some(args.de_population),
                    policy,
                    |trial_no, n_trials, params| match evaluate(
                        trial_no,
                        n_trials,
                        params,
                        &mut details,
                    ) {
                        Some(row) => {
                            let score = row.rank_kpi(args.metric);
                            if score.is_finite() && score > best_score.get() {
                                best_score.set(score);
                            }
                            scored.push((params.clone(), row));
                            Ok(Some(score))
                        }
                        None => Ok(None),
                    },
                )?;
                optimizer_done = Some((run.completed.len(), run.stop));
            }
        }
    }
    let (trials_done, stop_reason) = optimizer_done.unwrap_or((n_hp, stop::StopReason::Budget));
    if scored.is_empty() {
        bail!("search produced no completed trials");
    }
    let sequence: Vec<_> = scored.iter().map(|(params, _)| params.clone()).collect();
    scored.sort_by(|(_, a), (_, b)| {
        let va = a.rank_kpi(args.metric);
        let vb = b.rank_kpi(args.metric);
        better_metric(va, vb)
    });
    let (weighted_sampling, weighted_observe) = args.ipw_flags();
    let (repeat_agg, repeat_param) = validation_repeat(args);
    note_append(args, report_root, &resume)?;
    let mut bare: Vec<SearchTrialRow> = scored.iter().map(|(_, row)| clone_trial(row)).collect();
    finish_deferred_scores(args, &mut details, &mut bare);
    for ((_, row), updated) in scored.iter_mut().zip(bare) {
        *row = updated;
    }
    let mut owned_rows: Vec<SearchTrialRow> = resume.prior_rows;
    owned_rows.extend(scored.iter().map(|(_, row)| clone_trial(row)));
    owned_rows.sort_by(|a, b| {
        let va = a.rank_kpi(args.metric);
        let vb = b.rank_kpi(args.metric);
        better_metric(va, vb)
    });
    write_search_reports(
        report_root,
        &owned_rows,
        &details,
        &SearchMeta {
            algorithm: algorithm.as_str().to_string(),
            param_columns: space.column_names(),
            detail_columns: baselines::search::detail_columns(algorithm),
            mode,
            metric: args.metric,
            n_trials: n_hp,
            search_seed: resume.meta_seed,
            sample: args.sample.as_str().to_string(),
            tpe_startup: args.tpe_startup,
            tpe_gamma: args.tpe_gamma,
            tpe_init: args.tpe_init.as_str().to_string(),
            tpe_random: args.tpe_random,
            de_population: args.de_population.to_string(),
            log_scale: space.log_scale_names().join(","),
            window: args.window,
            horizon: args.horizon,
            cmm_horizon: args.cmm_horizon,
            outlier_fpr: args.outlier_fpr,
            score_offset: args.score_offset,
            seed: args.seed,
            n_repeats: args.n_repeats,
            repeat_agg: repeat_agg.as_str().to_string(),
            repeat_agg_param: repeat_param,
            batch_mode: args.batch_mode.clone(),
            chunk_size: args.chunk_size,
            weighted_sampling,
            weighted_observe,
            sample_repair: args.sample_repair.as_str().to_string(),
            initial_points: args
                .initial_points
                .as_ref()
                .map(|p| p.display().to_string()),
            ratio_agg: args.ratio_agg.as_str().to_string(),
            observe_ratio_agg: args.observe_ratio_agg.as_str().to_string(),
            outlier_score: args.outlier_score.as_str().to_string(),
            absolute_outlier_agg: args.absolute_outlier_agg.as_str().to_string(),
            relative_outlier_agg: args.relative_outlier_agg.as_str().to_string(),
            label_outliers: args.label_outliers,
            weight_labels_by_fit: args.weight_labels_by_fit,
            outlier_ref_prob: args.outlier_ref_prob,
            reverse_warmup: args.reverse_warmup,
            compute_ts: args.compute_ts,
            ts_window: args.ts_window,
            ts_neighbors: args.ts_neighbors,
            ts_sigma: args.ts_sigma,
            data_dir: args.data_dir.display().to_string(),
            out_dir: args.out_dir.display().to_string(),
            file: args.file.as_ref().map(|p| p.display().to_string()),
            glob: args.glob.clone(),
            trials_done,
            stop_reason: optimizer_stop_label(mode, stop_reason),
            stop_patience: args.stop_patience,
            stop_min_delta: args.stop_patience.map(|_| args.stop_min_delta),
            stop_plateau_window: args.stop_plateau_window,
            stop_plateau_rel: args.stop_plateau_rel,
            repeat_prune: args.repeat_prune,
            repeat_prune_after: args.repeat_prune_after,
        },
        &resume.prior_detail,
    )?;
    if args.append_trials.is_none() {
        write_search_argv(report_root)?;
    }
    let best = scored[0].0.clone();
    write_active_trial(
        report_root,
        &TrialId::parse(&owned_rows[0].trial.to_string())?,
    )?;
    eprintln!("best trial {}: {}", owned_rows[0].trial, best.brief());
    if stop_reason != stop::StopReason::Budget {
        eprintln!(
            "stopped after {trials_done}/{n_hp} trials ({})",
            stop_reason.as_str()
        );
    }
    Ok(BaselineSearch {
        sequence,
        best,
        trials_done,
        stop: stop_reason,
    })
}

fn optimizer_stop_label(mode: SearchMode, reason: stop::StopReason) -> String {
    if matches!(mode, SearchMode::Tpe | SearchMode::De) {
        reason.as_str().to_string()
    } else {
        String::new()
    }
}

fn clone_trial(row: &SearchTrialRow) -> SearchTrialRow {
    SearchTrialRow {
        trial: row.trial,
        file: row.file.clone(),
        hparams: row.hparams,
        param_values: row.param_values.clone(),
        n_files: row.n_files,
        mean_ari: row.mean_ari,
        std_ari: row.std_ari,
        mean_nmi: row.mean_nmi,
        std_nmi: row.std_nmi,
        mean_purity: row.mean_purity,
        std_purity: row.std_purity,
        mean_ts: row.mean_ts,
        std_ts: row.std_ts,
        median_ari: row.median_ari,
        min_ari: row.min_ari,
        max_ari: row.max_ari,
        median_nmi: row.median_nmi,
        min_nmi: row.min_nmi,
        max_nmi: row.max_nmi,
        median_purity: row.median_purity,
        min_purity: row.min_purity,
        max_purity: row.max_purity,
        median_ts: row.median_ts,
        min_ts: row.min_ts,
        max_ts: row.max_ts,
        median_outlier_roc_auc: row.median_outlier_roc_auc,
        median_outlier_ap: row.median_outlier_ap,
        kpi_ari: row.kpi_ari,
        kpi_nmi: row.kpi_nmi,
        kpi_purity: row.kpi_purity,
        kpi_ts: row.kpi_ts,
        kpi_outlier_roc_auc: row.kpi_outlier_roc_auc,
        kpi_outlier_ap: row.kpi_outlier_ap,
        extra: row.extra,
        mean_n_unassigned: row.mean_n_unassigned,
        elapsed_s: row.elapsed_s,
        elapsed_min: row.elapsed_min,
        elapsed_max: row.elapsed_max,
        repeats_done: row.repeats_done,
        repeat_pruned: row.repeat_pruned,
    }
}

/// Search on `holdout` (or the full stream). When `replay` is set, those hyperparameters
/// are scored in order and the sampler does not draw a new sequence.
fn run_search_into(
    args: &Args,
    files: &[PathBuf],
    report_root: &Path,
    holdout: Option<Holdout>,
    replay: Option<&[HParams]>,
) -> Result<SdoSearch> {
    if args.trial_out.is_some() {
        bail!("--trial-out cannot be combined with --search");
    }
    let resume = open_search(args, report_root)?;
    let space = search_space(args)?;
    let mode = args.search.expect("search mode");
    match mode {
        SearchMode::Grid => {
            if args.n_trials.is_some() {
                bail!("--n-trials is only valid with --search random, tpe, or de");
            }
            if space.has_range() {
                bail!(
                    "ranges (lo:hi) require --search random, tpe, or de; use comma lists for --search grid"
                );
            }
        }
        SearchMode::Random => {
            if args.n_trials.is_none() && args.append_trials.is_none() {
                bail!("--search random requires --n-trials");
            }
        }
        SearchMode::Tpe => {
            if args.n_trials.is_none() && args.append_trials.is_none() {
                bail!("--search tpe requires --n-trials");
            }
        }
        SearchMode::De => {
            if args.n_trials.is_none() && args.append_trials.is_none() {
                bail!("--search de requires --n-trials");
            }
        }
    }
    if args.write_predictions {
        eprintln!("note: --write-predictions is ignored with --search");
    }
    if args.no_viz {
        eprintln!("note: --no-viz is unused with --search (no scatter player)");
    }
    if args.viz_seed.is_some() {
        eprintln!("note: --viz-seed is unused with --search (no scatter player)");
    }

    let policy = stop_policy(args)?;
    begin_search_metrics(args.metric);
    let mut trial_rows = Vec::new();
    let mut details = Vec::new();
    let n_hp;
    let mut optimizer_done: Option<(usize, stop::StopReason)> = None;

    if let Some(fixed) = replay {
        n_hp = fixed.len();
        trial_rows.reserve(n_hp);
        let mut best = f64::NEG_INFINITY;
        for (i, hp) in fixed.iter().enumerate() {
            if !shard_keep(i, args.trial_shard, args.trial_shards) {
                continue;
            }
            let trial_no = i + 1;
            if let Some(row) = eval_trial_across_files(
                args,
                files,
                trial_no,
                n_hp,
                hp,
                &mut details,
                holdout,
                best.is_finite().then_some(best),
            ) {
                let score = row.rank_kpi(args.metric);
                if score.is_finite() && score > best {
                    best = score;
                }
                trial_rows.push(row);
            }
        }
    } else {
        match mode {
            SearchMode::Grid | SearchMode::Random => {
                let trials_hp = match mode {
                    SearchMode::Grid => expand_grid(&space)?,
                    SearchMode::Random => {
                        let n = if args.append_trials.is_some() {
                            resume.draw_n
                        } else {
                            args.n_trials.unwrap()
                        };
                        match args.sample {
                            SampleKind::Uniform => {
                                let mut rng = ChaCha8Rng::seed_from_u64(args.search_seed);
                                sample_random(&space, n, &mut rng)?
                            }
                            SampleKind::Sobol => {
                                tpe_search::sample_sobol(&space, n, args.search_seed)?
                            }
                        }
                    }
                    SearchMode::Tpe | SearchMode::De => unreachable!(),
                };
                let offset = if mode == SearchMode::Random {
                    resume.trial_offset
                } else {
                    0
                };
                n_hp = offset + trials_hp.len();
                trial_rows.reserve(trials_hp.len());
                for (i, hp) in trials_hp.iter().enumerate() {
                    if !shard_keep(i, args.trial_shard, args.trial_shards) {
                        continue;
                    }
                    let trial_no = offset + i + 1;
                    if let Some(row) = eval_trial_across_files(
                        args,
                        files,
                        trial_no,
                        n_hp,
                        hp,
                        &mut details,
                        holdout,
                        None,
                    ) {
                        trial_rows.push(row);
                    }
                }
            }
            SearchMode::Tpe => {
                let n = args.n_trials.unwrap();
                n_hp = n;
                trial_rows.reserve(n);
                let best = Cell::new(f64::NEG_INFINITY);
                let run = tpe_search::run_tpe_search_with(
                    &space,
                    n,
                    args.search_seed,
                    tpe_search::TpeOptions {
                        startup: args.tpe_startup,
                        gamma: args.tpe_gamma,
                        init_sobol: args.tpe_init == TpeInit::Sobol,
                        random_frac: args.tpe_random,
                    },
                    policy,
                    |trial_no, n_trials, hp| match eval_trial_across_files(
                        args,
                        files,
                        trial_no,
                        n_trials,
                        hp,
                        &mut details,
                        holdout,
                        {
                            let current = best.get();
                            current.is_finite().then_some(current)
                        },
                    ) {
                        Some(row) => {
                            let score = row.rank_kpi(args.metric);
                            if score.is_finite() && score > best.get() {
                                best.set(score);
                            }
                            trial_rows.push(row);
                            Ok(Some(score))
                        }
                        None => Ok(None),
                    },
                )?;
                optimizer_done = Some((run.completed.len(), run.stop));
            }
            SearchMode::De => {
                let n = args.n_trials.unwrap();
                n_hp = n;
                trial_rows.reserve(n);
                let best = Cell::new(f64::NEG_INFINITY);
                let run = tpe_search::run_de_search(
                    &space,
                    n,
                    args.search_seed,
                    Some(args.de_population),
                    policy,
                    |trial_no, n_trials, hp| match eval_trial_across_files(
                        args,
                        files,
                        trial_no,
                        n_trials,
                        hp,
                        &mut details,
                        holdout,
                        {
                            let current = best.get();
                            current.is_finite().then_some(current)
                        },
                    ) {
                        Some(row) => {
                            let score = row.rank_kpi(args.metric);
                            if score.is_finite() && score > best.get() {
                                best.set(score);
                            }
                            trial_rows.push(row);
                            Ok(Some(score))
                        }
                        None => Ok(None),
                    },
                )?;
                optimizer_done = Some((run.completed.len(), run.stop));
            }
        }
    }

    let (trials_done, stop_reason) = optimizer_done.unwrap_or((n_hp, stop::StopReason::Budget));
    if trial_rows.is_empty() {
        bail!("search produced no completed trials");
    }

    let ordered: Vec<HParams> = trial_rows.iter().map(|row| row.hparams).collect();
    finish_deferred_scores(args, &mut details, &mut trial_rows);
    note_append(args, report_root, &resume)?;
    trial_rows.extend(resume.prior_rows);
    trial_rows.sort_by(|a, b| {
        let va = a.rank_kpi(args.metric);
        let vb = b.rank_kpi(args.metric);
        better_metric(va, vb)
    });

    let (weighted_sampling, weighted_observe) = args.ipw_flags();
    let (repeat_agg, repeat_param) = validation_repeat(args);
    write_search_reports(
        report_root,
        &trial_rows,
        &details,
        &SearchMeta {
            algorithm: args.algorithm.clone(),
            param_columns: Vec::new(),
            detail_columns: Vec::new(),
            mode,
            metric: args.metric,
            n_trials: n_hp,
            search_seed: resume.meta_seed,
            sample: args.sample.as_str().to_string(),
            tpe_startup: args.tpe_startup,
            tpe_gamma: args.tpe_gamma,
            tpe_init: args.tpe_init.as_str().to_string(),
            tpe_random: args.tpe_random,
            de_population: args.de_population.to_string(),
            log_scale: space.log_scale_names().join(","),
            window: args.window,
            horizon: args.horizon,
            cmm_horizon: args.cmm_horizon,
            outlier_fpr: args.outlier_fpr,
            score_offset: args.score_offset,
            seed: args.seed,
            n_repeats: args.n_repeats,
            repeat_agg: repeat_agg.as_str().to_string(),
            repeat_agg_param: repeat_param,
            batch_mode: args.batch_mode.clone(),
            chunk_size: args.chunk_size,
            weighted_sampling,
            weighted_observe,
            sample_repair: args.sample_repair.as_str().to_string(),
            initial_points: args
                .initial_points
                .as_ref()
                .map(|p| p.display().to_string()),
            ratio_agg: args.ratio_agg.as_str().to_string(),
            observe_ratio_agg: args.observe_ratio_agg.as_str().to_string(),
            outlier_score: args.outlier_score.as_str().to_string(),
            absolute_outlier_agg: args.absolute_outlier_agg.as_str().to_string(),
            relative_outlier_agg: args.relative_outlier_agg.as_str().to_string(),
            label_outliers: args.label_outliers,
            weight_labels_by_fit: args.weight_labels_by_fit,
            outlier_ref_prob: args.outlier_ref_prob,
            reverse_warmup: args.reverse_warmup,
            compute_ts: args.compute_ts,
            ts_window: args.ts_window,
            ts_neighbors: args.ts_neighbors,
            ts_sigma: args.ts_sigma,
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
            trials_done,
            stop_reason: optimizer_stop_label(mode, stop_reason),
            stop_patience: args.stop_patience,
            stop_min_delta: args.stop_patience.map(|_| args.stop_min_delta),
            stop_plateau_window: args.stop_plateau_window,
            stop_plateau_rel: args.stop_plateau_rel,
            repeat_prune: args.repeat_prune,
            repeat_prune_after: args.repeat_prune_after,
        },
        &resume.prior_detail,
    )?;
    if args.append_trials.is_none() {
        write_search_argv(report_root)?;
    }

    let best = &trial_rows[0];
    write_active_trial(report_root, &TrialId::parse(&best.trial.to_string())?)?;
    eprintln!(
        "best trial {}: {} {}_{}={}",
        best.trial,
        hp_brief(&best.hparams),
        repeat_agg.as_str(),
        args.metric.as_str(),
        fmt_f(best.rank_kpi(args.metric)),
    );
    eprintln!(
        "wrote {} (search.csv, search_detail.csv, search.md, search.html)",
        report_root.display()
    );
    if stop_reason != stop::StopReason::Budget {
        eprintln!(
            "stopped after {trials_done}/{n_hp} trials ({})",
            stop_reason.as_str()
        );
    }
    Ok(SdoSearch {
        sequence: ordered,
        trials_done,
        stop: stop_reason,
    })
}

#[cfg(test)]
mod holdout_tests {
    use super::*;

    #[test]
    fn validation_is_the_prefix_and_test_can_continue() {
        let val = holdout_cut(
            10,
            Holdout::Validation {
                fraction: 0.5,
                score_offset: 2,
            },
        )
        .unwrap();
        assert_eq!(val.start, 0);
        assert_eq!(val.end, 5);
        assert_eq!(val.score_offset, 2);
        assert_eq!(val.scale_end, 5);
        let fresh = holdout_cut(
            10,
            Holdout::Test {
                fraction: 0.5,
                continue_model: false,
                score_offset: 1,
            },
        )
        .unwrap();
        assert_eq!((fresh.start, fresh.end, fresh.score_offset), (5, 10, 1));
        let cont = holdout_cut(
            10,
            Holdout::Test {
                fraction: 0.5,
                continue_model: true,
                score_offset: 1,
            },
        )
        .unwrap();
        assert_eq!((cont.start, cont.end, cont.score_offset), (0, 10, 6));
    }
}

fn hp_brief(h: &HParams) -> String {
    format!(
        "k={} x={} t={} chi={} zeta={} rho={} rate={} neutral={} max_w={} neutral_o={} max_w_o={} ref_ratio={} chi_buffer={} e={}",
        h.k,
        h.x,
        h.t,
        h.chi,
        h.zeta,
        h.rho,
        h.target_sampling_rate,
        h.neutral_ratio,
        h.max_weight,
        h.observe_neutral_ratio,
        h.observe_max_weight,
        h.outlier_ref_ratio,
        h.chi_buffer,
        h.e
    )
}

fn apply_arm(args: &Args, arm: &experiment::ArmSpec) -> Result<Args> {
    baselines::search::Algorithm::parse(&arm.algorithm)?;
    if args.task == TaskArg::Outlier && arm.algorithm != "sdostream" {
        bail!("--task outlier arms must use algorithm sdostream");
    }
    if args.task == TaskArg::Cluster && arm.algorithm == "sdostream" {
        bail!("sdostream belongs to --task outlier");
    }
    let mut out = args.clone();
    out.algorithm = if is_cluster_stream(&arm.algorithm) {
        "sdostream-c".to_string()
    } else {
        arm.algorithm.clone()
    };
    if let Some(v) = arm.weighted_sampling {
        out.weighted_sampling = v;
    }
    if let Some(v) = arm.weighted_observe {
        out.weighted_observe = v;
    }
    if let Some(v) = &arm.sample_repair {
        out.sample_repair = parse_repair(v)?;
    }
    if let Some(v) = &arm.batch_mode {
        out.batch_mode = v.clone();
    }
    if let Some(v) = arm.chunk_size {
        out.chunk_size = v;
    }
    if let Some(v) = &arm.ratio_agg {
        out.ratio_agg = parse_ratio(v)?;
    }
    if let Some(v) = &arm.observe_ratio_agg {
        out.observe_ratio_agg = parse_ratio(v)?;
    }
    if let Some(v) = &arm.outlier_score {
        out.outlier_score = parse_outlier_score(v)?;
    }
    if let Some(v) = &arm.absolute_outlier_agg {
        out.absolute_outlier_agg = parse_ratio(v)?;
    }
    if let Some(v) = &arm.relative_outlier_agg {
        out.relative_outlier_agg = parse_ratio(v)?;
    }
    if let Some(v) = arm.outlier_ref_prob {
        out.outlier_ref_prob = v;
    }
    if let Some(v) = &arm.repeat_agg {
        out.repeat_agg = parse_repeat(v)?;
    }
    if let Some(v) = arm.repeat_agg_param {
        out.repeat_agg_param = Some(v);
    }
    if let Some(v) = arm.label_outliers {
        out.label_outliers = v;
    }
    if let Some(v) = arm.weight_labels_by_fit {
        out.weight_labels_by_fit = v;
    }
    if let Some(v) = arm.test_continue {
        out.test_continue = v;
    }
    if let Some(v) = arm.test_score_offset {
        out.test_score_offset = Some(v);
    }
    if let Some(v) = arm.test_window {
        out.test_window = Some(v);
    }
    if let Some(v) = arm.test_seed {
        out.test_seed = Some(v);
    }
    if let Some(v) = &arm.test_batch_mode {
        out.test_batch_mode = Some(v.clone());
    }
    if let Some(v) = arm.test_chunk_size {
        out.test_chunk_size = Some(v);
    }
    if let Some(v) = arm.test_ts_window {
        out.test_ts_window = Some(v);
    }
    if let Some(v) = arm.compute_ts {
        out.compute_ts = v;
    }
    clamp_deterministic_repeats(&mut out);
    Ok(out)
}

/// DBSTREAM and DenStream ignore the model seed, so extra repeats repeat the same scores.
fn clamp_deterministic_repeats(args: &mut Args) {
    if args.algorithm != "dbstream" && args.algorithm != "denstream" {
        return;
    }
    if args.n_repeats > 1 {
        eprintln!(
            "note: {} ignores the model seed; --n-repeats {} wird 1",
            args.algorithm, args.n_repeats
        );
        args.n_repeats = 1;
    }
}

fn parse_repeat(s: &str) -> Result<RepeatAggArg> {
    Ok(match s {
        "penalized-median" => RepeatAggArg::PenalizedMedian,
        "mean-std" => RepeatAggArg::MeanStd,
        "cvar" => RepeatAggArg::Cvar,
        "lower-bound" => RepeatAggArg::LowerBound,
        other => bail!("unknown repeat aggregator {other}"),
    })
}

fn parse_ratio(s: &str) -> Result<RatioAgg> {
    Ok(match s {
        "max" => RatioAgg::Max,
        "min" => RatioAgg::Min,
        "mean" => RatioAgg::Mean,
        "median" => RatioAgg::Median,
        "geometric-mean" => RatioAgg::GeometricMean,
        other => bail!("unknown aggregator {other}"),
    })
}

fn parse_repair(s: &str) -> Result<SampleRepairArg> {
    Ok(match s {
        "full" => SampleRepairArg::Full,
        "candidate" => SampleRepairArg::Candidate,
        "frozen" => SampleRepairArg::Frozen,
        other => bail!("unknown sample-repair {other}"),
    })
}

fn parse_outlier_score(s: &str) -> Result<OutlierScoreArg> {
    Ok(match s {
        "both" => OutlierScoreArg::Both,
        "absolute" => OutlierScoreArg::Absolute,
        "relative" => OutlierScoreArg::Relative,
        other => bail!("unknown outlier-score {other}"),
    })
}

fn test_args(args: &Args) -> Args {
    let mut out = args.clone();
    if let Some(v) = args.test_window {
        out.window = v;
    }
    if let Some(v) = args.test_seed {
        out.seed = v;
    }
    if let Some(v) = &args.test_batch_mode {
        out.batch_mode = v.clone();
    }
    if let Some(v) = args.test_chunk_size {
        out.chunk_size = v;
    }
    if let Some(v) = args.test_ts_window {
        out.ts_window = v;
    }
    out
}

fn run_experiment(args: &Args, files: &[PathBuf], report_root: &Path) -> Result<()> {
    if args.search.is_none() {
        bail!("--experiment requires --search");
    }
    let fraction = args
        .val_fraction
        .context("--experiment requires --val-fraction")?;
    if !(fraction > 0.0 && fraction < 1.0) {
        bail!("--val-fraction must lie in (0, 1)");
    }
    let arms = if let Some(path) = &args.experiment_spec {
        experiment::load_spec(path)?
    } else {
        vec![experiment::ArmSpec {
            name: args.algorithm.clone(),
            algorithm: args.algorithm.clone(),
            weighted_sampling: None,
            weighted_observe: None,
            sample_repair: None,
            batch_mode: None,
            chunk_size: None,
            ratio_agg: None,
            observe_ratio_agg: None,
            outlier_score: None,
            absolute_outlier_agg: None,
            relative_outlier_agg: None,
            outlier_ref_prob: None,
            label_outliers: None,
            weight_labels_by_fit: None,
            repeat_agg: None,
            repeat_agg_param: None,
            test_continue: None,
            test_score_offset: None,
            test_window: None,
            test_seed: None,
            test_batch_mode: None,
            test_chunk_size: None,
            test_ts_window: None,
            compute_ts: None,
        }]
    };
    let dataset_rel = report_root
        .strip_prefix(&args.out_dir)
        .unwrap_or(report_root);
    let exp_dir = if let Some(root) = &args.experiment_dir {
        let base = if root.is_absolute() {
            root.clone()
        } else {
            args.out_dir.join(root)
        };
        base.join(dataset_rel)
    } else {
        report_root.to_path_buf()
    };
    fs::create_dir_all(&exp_dir)?;
    if args.n_experiments == 0 {
        bail!("--n-experiments must be at least 1");
    }
    if args.experiment_shards > args.n_experiments {
        bail!(
            "--experiment-shards ({}) exceeds --n-experiments ({})",
            args.experiment_shards,
            args.n_experiments
        );
    }
    for rep in 0..args.n_experiments {
        if !shard_keep(rep, args.experiment_shard, args.experiment_shards) {
            continue;
        }
        let mut run_args = args.clone();
        let step = (rep as u64).wrapping_mul(args.n_repeats as u64);
        run_args.search_seed = args.search_seed.wrapping_add(rep as u64);
        run_args.seed = args.seed.wrapping_add(step);
        if let Some(test_seed) = args.test_seed {
            run_args.test_seed = Some(test_seed.wrapping_add(step));
        }
        let run_dir = if args.n_experiments == 1 {
            exp_dir.clone()
        } else {
            exp_dir.join(format!("run-{rep}"))
        };
        run_experiment_once(&run_args, files, &arms, &run_dir)?;
    }
    let manifest = artifacts::ExperimentManifest {
        id: report_root
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("experiment")
            .to_string(),
        kind: "experiment",
        task: args.task.as_str().to_string(),
        dataset: dataset_label(args, files),
        place: "local".into(),
        metric: args.metric.as_str().to_string(),
        status: "ok".into(),
        arms: publish_experiment_arms(args, files, &exp_dir, &arms)?,
    };
    artifacts::write_experiment(&exp_dir, &manifest)?;
    eprintln!("wrote {}", exp_dir.display());
    Ok(())
}

fn publish_experiment_arms(
    args: &Args,
    files: &[PathBuf],
    exp_dir: &Path,
    arms: &[experiment::ArmSpec],
) -> Result<Vec<artifacts::ExperimentArmRef>> {
    let exp_id = exp_dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("experiment");
    let root = if args.n_experiments > 1 {
        exp_dir.join("run-0")
    } else {
        exp_dir.to_path_buf()
    };
    let mut refs = Vec::new();
    for arm in arms {
        let slug = experiment::arm_slug(&arm.name);
        let dir = root.join(&slug);
        let search_id = format!("{exp_id}-{slug}-search");
        let mut arm_args = apply_arm(args, arm)?;
        if dir.join("search.csv").is_file() {
            let _ = materialize_search_trials(&arm_args, files, &dir, &search_id)?;
        }
        let test_run_id = format!("{exp_id}-{slug}-test");
        let test_path = artifacts::run_dir(&args.out_dir, &test_run_id);
        fs::create_dir_all(&test_path)?;
        let test_csv = dir.join("test.csv");
        if test_csv.is_file() {
            fs::copy(&test_csv, test_path.join("scores.csv"))?;
            fs::copy(&test_csv, test_path.join("summary.csv"))?;
        }
        arm_args = test_args(&arm_args);
        publish_run(&arm_args, files, &test_path, "ok")?;
        refs.push(artifacts::ExperimentArmRef {
            name: arm.name.clone(),
            search_run_id: search_id,
            test_run_id,
        });
    }
    Ok(refs)
}

fn run_experiment_once(
    args: &Args,
    files: &[PathBuf],
    arms: &[experiment::ArmSpec],
    run_dir: &Path,
) -> Result<()> {
    fs::create_dir_all(run_dir)?;
    let fraction = args.val_fraction.context("val fraction")?;
    let mut sdo_sequence: Option<Vec<HParams>> = None;
    let mut baseline_sequences: Vec<(String, Vec<baselines::search::BaselineParams>)> = Vec::new();
    let mut n_trials_budget = 0usize;
    let mut sampled: Option<(usize, stop::StopReason)> = None;
    let mut ran_arm = false;
    for (arm_index, arm) in arms.iter().enumerate() {
        if !shard_keep(arm_index, args.arm_shard, args.arm_shards) {
            continue;
        }
        let arm_args = apply_arm(args, arm)?;
        let mut val_args = arm_args.clone();
        val_args.compute_ts = val_args.metric == RankMetric::Ts;
        let dir = run_dir.join(experiment::arm_slug(&arm.name));
        fs::create_dir_all(&dir)?;
        ran_arm = true;
        let holdout = Holdout::Validation {
            fraction,
            score_offset: val_args.score_offset,
        };
        eprintln!("experiment arm {} validation", arm.name);
        let best_model = if is_cluster_stream(&val_args.algorithm) {
            let drawn = run_search_into(
                &val_args,
                files,
                &dir,
                Some(holdout),
                sdo_sequence.as_deref(),
            )?;
            if sdo_sequence.is_none()
                && !matches!(val_args.search, Some(SearchMode::Tpe | SearchMode::De))
            {
                sdo_sequence = Some(drawn.sequence);
            }
            if sampled.is_none() {
                sampled = Some((drawn.trials_done, drawn.stop));
            }
            ExperimentBest::Sdo(sdo_winners(&dir)?)
        } else {
            let replay = baseline_sequences
                .iter()
                .find(|(name, _)| name == &arm_args.algorithm)
                .map(|(_, sequence)| sequence.clone());
            let outcome =
                run_baseline_search_into(&val_args, files, &dir, Some(holdout), replay.as_deref())?;
            if replay.is_none() {
                if sampled.is_none() {
                    sampled = Some((outcome.trials_done, outcome.stop));
                }
                baseline_sequences.push((val_args.algorithm.clone(), outcome.sequence));
            }
            ExperimentBest::Baseline(outcome.best)
        };
        let (_best_trial, n_trials, val_seeds) = experiment::take_validation(&dir)?;
        if n_trials_budget == 0 {
            n_trials_budget = n_trials;
        }
        experiment::write_seeds(&dir, "validation.csv", &val_seeds)?;
        let tested = test_args(&arm_args);
        let rel_offset = tested.test_score_offset.unwrap_or(tested.score_offset);
        let phase = Holdout::Test {
            fraction,
            continue_model: tested.test_continue,
            score_offset: rel_offset,
        };
        eprintln!(
            "experiment arm {} test ({})",
            arm.name,
            if tested.test_continue {
                "continue"
            } else {
                "fresh"
            }
        );
        let mut seed_rows = Vec::new();
        for seed in sharded_seeds(
            tested.seed,
            tested.n_repeats,
            tested.repeat_shard,
            tested.repeat_shards,
        ) {
            for path in files {
                let ev = match &best_model {
                    ExperimentBest::Sdo(winners) => {
                        let rel = rel_display(&tested.data_dir, path);
                        let hp = winners
                            .iter()
                            .find(|(file, _)| file == &rel)
                            .or_else(|| winners.first())
                            .map(|(_, hp)| hp)
                            .context("no per-file winner")?;
                        eval_file(&tested, TrialChoice::Sdo(hp), path, seed, Some(phase))?
                    }
                    ExperimentBest::Baseline(params) => eval_file(
                        &tested,
                        TrialChoice::Baseline(params),
                        path,
                        seed,
                        Some(phase),
                    )?,
                };
                eprintln!(
                    "  {} ARI={} ({:.2}s)",
                    rel_display(&tested.data_dir, path),
                    fmt_f(ev.scores.ari),
                    ev.elapsed_s,
                );
                seed_rows.push(experiment::SeedRow {
                    file: ev.rel_path.clone(),
                    seed,
                    ari: ev.scores.ari,
                    nmi: ev.scores.nmi,
                    purity: ev.scores.purity,
                    ts: ev.scores.ts,
                    roc: ev.outlier_roc_auc,
                    ap: ev.outlier_ap,
                    homogeneity: ev.scores.homogeneity,
                    completeness: ev.scores.completeness,
                    v_measure: ev.scores.v_measure,
                    macro_f1: ev.scores.macro_f1,
                    ami: ev.scores.ami,
                    cmm: ev.scores.cmm,
                    outlier_p_at_k: ev.outlier_p_at_k,
                    outlier_tpr_at_fpr: ev.outlier_tpr_at_fpr,
                    h_ari: ev.horizon.ari,
                    h_nmi: ev.horizon.nmi,
                    h_purity: ev.horizon.purity,
                    h_homogeneity: ev.horizon.homogeneity,
                    h_completeness: ev.horizon.completeness,
                    h_v_measure: ev.horizon.v_measure,
                    h_macro_f1: ev.horizon.macro_f1,
                    h_ami: ev.horizon.ami,
                    h_cmm: ev.horizon.cmm,
                    h_outlier_roc_auc: ev.horizon.roc_auc,
                    h_outlier_ap: ev.horizon.average_precision,
                    h_outlier_p_at_k: ev.horizon.precision_at_k,
                    h_outlier_tpr_at_fpr: ev.horizon.tpr_at_fpr,
                    elapsed_s: ev.elapsed_s,
                    trials_to_best: None,
                });
            }
        }
        experiment::write_seeds(&dir, "test.csv", &seed_rows)?;
    }
    if !ran_arm {
        return Ok(());
    }
    let (val_agg, val_param) = validation_repeat(args);
    let (trials_done, stop_reason) = sampled.unwrap_or((n_trials_budget, stop::StopReason::Budget));
    let mode = args.search.expect("search mode");
    let budget = experiment::ExperimentBudget {
        n_trials: args.n_trials.unwrap_or(n_trials_budget),
        search: mode.as_str().to_string(),
        search_seed: args.search_seed,
        fraction,
        val_metric: args.metric.as_str().to_string(),
        val_repeat_agg: val_agg.as_str().to_string(),
        val_repeat_agg_param: val_param,
        n_repeats: args.n_repeats,
        trials_done,
        stop_reason: optimizer_stop_label(mode, stop_reason),
        stop_patience: args.stop_patience,
        stop_min_delta: args.stop_patience.map(|_| args.stop_min_delta),
        stop_plateau_window: args.stop_plateau_window,
        stop_plateau_rel: args.stop_plateau_rel,
    };
    experiment::write_budget(run_dir, &budget)?;
    Ok(())
}

fn sdo_winners(dir: &Path) -> Result<Vec<(String, HParams)>> {
    let text = fs::read_to_string(dir.join("winners.csv")).unwrap_or_default();
    let mut lines = text.lines();
    let header_line = lines.next().unwrap_or("");
    if header_line.is_empty() {
        return Ok(vec![("".to_string(), best_hparams(dir)?)]);
    }
    let header = split_csv_line(header_line);
    let file_at = header.iter().position(|h| h == "file");
    let mut out = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let cells = split_csv_line(line);
        let file = file_at
            .and_then(|i| cells.get(i))
            .cloned()
            .unwrap_or_default();
        let cell = |name: &str| -> Result<f64> {
            let idx = header
                .iter()
                .position(|h| h == name)
                .with_context(|| format!("column {name}"))?;
            cells
                .get(idx)
                .context("cell")?
                .parse()
                .with_context(|| format!("parse {name}"))
        };
        let cell_usize = |name: &str| -> Result<usize> { Ok(cell(name)?.round() as usize) };
        let cell_or = |name: &str, fallback: f64| -> Result<f64> {
            match header.iter().position(|h| h == name) {
                Some(idx) => cells
                    .get(idx)
                    .context("cell")?
                    .parse()
                    .with_context(|| format!("parse {name}")),
                None => Ok(fallback),
            }
        };
        if header.iter().any(|h| h == "k") {
            out.push((
                file,
                HParams {
                    k: cell_usize("k")?,
                    x: cell_usize("x")?,
                    t: cell("t")?,
                    chi: cell("chi")?,
                    zeta: cell("zeta")?,
                    rho: cell("rho")?,
                    target_sampling_rate: cell("target_sampling_rate")?,
                    neutral_ratio: cell("neutral_ratio")?,
                    max_weight: cell("max_weight")?,
                    observe_neutral_ratio: cell_or(
                        "observe_neutral_ratio",
                        cell("neutral_ratio")?,
                    )?,
                    observe_max_weight: cell_or("observe_max_weight", cell("max_weight")?)?,
                    outlier_ref_ratio: cell("outlier_ref_ratio")?,
                    chi_buffer: cell("chi_buffer")?,
                    e: cell_usize("e")?,
                },
            ));
        }
    }
    if out.is_empty() {
        out.push(("".to_string(), best_hparams(dir)?));
    }
    Ok(out)
}

fn best_hparams(dir: &Path) -> Result<HParams> {
    let text = fs::read_to_string(dir.join("search.csv")).context("search.csv")?;
    let mut lines = text.lines();
    let header = split_csv_line(lines.next().context("header")?);
    let first = split_csv_line(lines.next().context("row")?);
    let cell = |name: &str| -> Result<f64> {
        let idx = header
            .iter()
            .position(|h| h == name)
            .with_context(|| format!("column {name}"))?;
        first
            .get(idx)
            .context("cell")?
            .parse()
            .with_context(|| format!("parse {name}"))
    };
    let cell_usize = |name: &str| -> Result<usize> { Ok(cell(name)?.round() as usize) };
    let cell_or = |name: &str, fallback: f64| -> Result<f64> {
        match header.iter().position(|h| h == name) {
            Some(idx) => first
                .get(idx)
                .context("cell")?
                .parse()
                .with_context(|| format!("parse {name}")),
            None => Ok(fallback),
        }
    };
    Ok(HParams {
        k: cell_usize("k")?,
        x: cell_usize("x")?,
        t: cell("t")?,
        chi: cell("chi")?,
        zeta: cell("zeta")?,
        rho: cell("rho")?,
        target_sampling_rate: cell("target_sampling_rate")?,
        neutral_ratio: cell("neutral_ratio")?,
        max_weight: cell("max_weight")?,
        observe_neutral_ratio: cell_or("observe_neutral_ratio", cell("neutral_ratio")?)?,
        observe_max_weight: cell_or("observe_max_weight", cell("max_weight")?)?,
        outlier_ref_ratio: cell("outlier_ref_ratio")?,
        chi_buffer: cell("chi_buffer")?,
        e: cell_usize("e")?,
    })
}

fn run_baseline_einzel(
    args: &Args,
    files: &[PathBuf],
    report_root: &Path,
    trial: &TrialId,
    write_root: &Path,
) -> Result<()> {
    if args.viz_only {
        bail!("--viz-only needs the SDO scatter player");
    }
    let algorithm = baselines::search::Algorithm::parse(&args.algorithm)?;
    let space = baselines::search::build_space(algorithm, &cli_baseline(args))?;
    let params = baselines::search::fixed_point(&space)?;
    let seeds = sharded_seeds(
        args.seed,
        args.n_repeats,
        args.repeat_shard,
        args.repeat_shards,
    );
    let mut per_seed: Vec<Vec<PointEval>> = Vec::with_capacity(seeds.len());
    let mut first_preds: Vec<BaselineFile> = Vec::new();
    for (rep, seed) in seeds.iter().copied().enumerate() {
        let mut evals = Vec::with_capacity(files.len());
        for path in files {
            eprintln!(
                "repeat {}/{} seed {seed} {} {}",
                rep + 1,
                seeds.len(),
                params.brief(),
                rel_display(&args.data_dir, path)
            );
            let run = eval_baseline_file(args, &params, path, seed, None)?;
            eprintln!(
                "  ARI={} NMI={} purity={} ({:.2}s)",
                fmt_f(run.eval.scores.ari),
                fmt_f(run.eval.scores.nmi),
                fmt_f(run.eval.scores.purity),
                run.eval.elapsed_s,
            );
            if rep == 0 {
                first_preds.push(run);
            } else {
                evals.push(run.eval);
            }
        }
        if rep == 0 {
            evals = first_preds.iter().map(|run| run.eval.clone()).collect();
        }
        per_seed.push(evals);
    }
    let mut results = Vec::with_capacity(files.len());
    for (path, run) in files.iter().zip(first_preds) {
        let fe = FileEval {
            eval: run.eval,
            y_true: run.y_true,
            y_pred: run.y_pred,
            scores_vec: Vec::new(),
            viz_features: Vec::new(),
            viz_y_true: Vec::new(),
            viz_y_pred: Vec::new(),
            viz_frames: None,
            warmup_n: 0,
            horizon_blocks: run.horizon_blocks,
        };
        results.push(write_file_artifacts(
            args, fe, path, args.seed, write_root, true,
        )?);
    }
    let (repeat_agg, repeat_param) = validation_repeat(args);
    let (ari, nmi, purity, ts, _, _, elapsed_s, elapsed_min, elapsed_max) =
        trial_spans(&per_seed, repeat_agg, repeat_param, None);
    let mut summaries = Vec::with_capacity(results.len());
    for (i, mut result) in results.into_iter().enumerate() {
        let (eval, file_ari, file_nmi, file_purity, file_ts) =
            aggregate_file(&per_seed, i, repeat_agg, repeat_param);
        result.eval = eval;
        summaries.push(SummaryFile {
            result,
            ari: file_ari,
            nmi: file_nmi,
            purity: file_purity,
            ts: file_ts,
        });
    }
    let hp = placeholder_hparams();
    let (weighted_sampling, weighted_observe) = args.ipw_flags();
    write_summaries(
        write_root,
        &summaries,
        &TrialKpi {
            n_repeats: args.n_repeats,
            viz_seed: None,
            ari,
            nmi,
            purity,
            ts,
            elapsed_s,
            elapsed_min,
            elapsed_max,
        },
        args.window,
        args.score_offset,
        &hp,
        &args.batch_mode,
        args.chunk_size,
        weighted_sampling,
        weighted_observe,
        args.sample_repair.as_str(),
        args.ratio_agg.as_str(),
        args.observe_ratio_agg.as_str(),
        args.outlier_score.as_str(),
        args.absolute_outlier_agg.as_str(),
        args.relative_outlier_agg.as_str(),
        args.label_outliers,
        args.weight_labels_by_fit,
        args.outlier_ref_prob,
        args.reverse_warmup,
        args.task.as_str(),
        &args.algorithm,
    )?;
    fs::write(write_root.join("params.txt"), params.brief())?;
    publish_run(args, files, write_root, "ok")?;
    copy_flat_summary(args, write_root)?;
    let become_active = trial.is_einzel() || args.activate;
    if become_active {
        write_active_trial(report_root, trial)?;
    }
    eprintln!(
        "wrote {} ({}){}",
        write_root.display(),
        params.brief(),
        if become_active {
            format!("; active={}", trial.as_str())
        } else {
            String::new()
        }
    );
    Ok(())
}

fn main() -> Result<()> {
    let mut args = Args::parse();
    if args.print_schema {
        println!("{}", schema::dashboard_schema_json());
        return Ok(());
    }
    if args.algorithm.is_empty() {
        args.algorithm = if args.task == TaskArg::Outlier {
            "sdostream".to_string()
        } else {
            args.baseline
                .map(|kind| kind.as_str().to_string())
                .unwrap_or_else(|| "sdostream-c".to_string())
        };
    }
    if is_cluster_stream(&args.algorithm) {
        args.algorithm = "sdostream-c".to_string();
    }
    if args.task == TaskArg::Outlier {
        if args.baseline.is_some() || args.algorithm != "sdostream" {
            bail!("--task outlier only runs sdostream");
        }
        let metric_set =
            std::env::args().any(|arg| arg == "--metric" || arg.starts_with("--metric="));
        if !metric_set {
            args.metric = RankMetric::OutlierRocAuc;
        } else if !args.metric.is_outlier() {
            bail!("--task outlier ranks an outlier metric");
        }
        args.compute_ts = false;
    }
    if args.n_repeats == 0 {
        bail!("--n-repeats must be > 0");
    }
    if args.repeat_prune_after == 0 {
        bail!("--repeat-prune-after must be >= 1");
    }
    let prune_asked = std::env::args().any(|arg| {
        arg == "--repeat-prune"
            || arg.starts_with("--repeat-prune=")
            || arg == "--repeat-prune-after"
            || arg.starts_with("--repeat-prune-after=")
    });
    if prune_asked && !matches!(args.search, Some(SearchMode::Tpe | SearchMode::De)) {
        bail!("--repeat-prune and --repeat-prune-after are only valid with --search tpe or --search de");
    }
    if let Some(n) = args.n_trials {
        if n == 0 || n > 10_000 {
            bail!("--n-trials must lie in 1..=10000");
        }
    }
    if let Some(n) = args.append_trials {
        if n == 0 || n > 10_000 {
            bail!("--append-trials must lie in 1..=10000");
        }
    }
    clamp_deterministic_repeats(&mut args);
    if is_cluster_stream(&args.algorithm) && !args.label_outliers && args.metric.is_outlier() {
        bail!("outlier metrics need --label-outliers true");
    }
    if !args.experiment && args.metric == RankMetric::Ts && !args.compute_ts {
        bail!("--metric ts requires --compute-ts true");
    }
    let (repeat_agg, repeat_param) = validation_repeat(&args);
    check_repeat("repeat-agg-param", repeat_agg, repeat_param)?;
    if !args.outlier_ref_prob.is_finite()
        || args.outlier_ref_prob <= 0.0
        || args.outlier_ref_prob >= 1.0
    {
        bail!("--outlier-ref-prob must lie in (0, 1)");
    }
    if !args.outlier_fpr.is_finite() || args.outlier_fpr < 0.0 || args.outlier_fpr > 1.0 {
        bail!("--outlier-fpr must lie in [0, 1]");
    }
    if args.archive && args.overwrite {
        bail!("--archive and --overwrite cannot be combined");
    }
    check_flat_summary(&args)?;
    check_schema(&args)?;
    check_shards(&args)?;
    let all_files = collect_files(&args)?;
    let files: Vec<PathBuf> = all_files
        .into_iter()
        .enumerate()
        .filter(|(index, _)| shard_keep(*index, args.file_shard, args.file_shards))
        .map(|(_, path)| path)
        .collect();
    if files.is_empty() {
        bail!(
            "file shard {}/{} matched no input files",
            args.file_shard,
            args.file_shards
        );
    }
    for path in &files {
        if !path.exists() {
            bail!("file not found: {}", path.display());
        }
    }
    let no_viz = resolve_no_viz(&args, files.len())?;
    let report_root = report_root(&args, &files);
    fs::create_dir_all(&report_root).with_context(|| format!("mkdir {}", report_root.display()))?;

    if args.experiment {
        return run_experiment(&args, &files, &report_root);
    }

    if args.search.is_some() {
        return run_search(&args, &files, &report_root);
    }

    if args.archive {
        bail!("--archive is only valid with --search");
    }

    let trial = resolve_trial_id(&args, &report_root)?;
    let report_root = if trial.is_einzel() {
        report_root
    } else {
        search_slot_for_trial(&args, &files, &report_root, trial.as_str()).unwrap_or(report_root)
    };
    fs::create_dir_all(&report_root).with_context(|| format!("mkdir {}", report_root.display()))?;
    let write_root = if trial.is_einzel() && args.trial_out.is_none() {
        report_root.clone()
    } else {
        trial_dir(&report_root, &trial)
    };
    // Replace only this trial folder (never the report-root eval slot).
    prepare_trial_folder(&write_root, true)?;
    fs::create_dir_all(&write_root).with_context(|| format!("mkdir {}", write_root.display()))?;

    if !is_cluster_stream(&args.algorithm) && args.algorithm != "sdostream" {
        return run_baseline_einzel(&args, &files, &report_root, &trial, &write_root);
    }

    let space = search_space(&args)?;
    if space.has_list_or_range() {
        bail!("comma lists and ranges require --search grid, --search random, or --search tpe");
    }
    let hp = space.as_fixed()?;
    if args.viz_only {
        if no_viz {
            bail!("--viz-only requires a scatter player");
        }
        let viz_seed = draw_viz_seed(args.viz_seed);
        eprintln!("visualization seed {viz_seed} (excluded from the KPI)");
        let blank = ScoreSpan {
            median: f64::NAN,
            min: f64::NAN,
            max: f64::NAN,
            kpi: f64::NAN,
        };
        let mut summaries = Vec::with_capacity(files.len());
        let mut times = Vec::with_capacity(files.len());
        for path in &files {
            let result = run_one(&args, &hp, path, viz_seed, &write_root, false)?;
            let point = |v: f64| ScoreSpan {
                median: v,
                min: v,
                max: v,
                kpi: v,
            };
            times.push(result.eval.elapsed_s);
            summaries.push(SummaryFile {
                ari: point(result.eval.scores.ari),
                nmi: point(result.eval.scores.nmi),
                purity: point(result.eval.scores.purity),
                ts: point(result.eval.scores.ts),
                result,
            });
        }
        let elapsed_s = if times.is_empty() {
            f64::NAN
        } else {
            times.iter().sum::<f64>() / times.len() as f64
        };
        let (ari, nmi, purity, ts) = (blank, blank, blank, blank);
        let (weighted_sampling, weighted_observe) = args.ipw_flags();
        write_summaries(
            &write_root,
            &summaries,
            &TrialKpi {
                n_repeats: 0,
                viz_seed: Some(viz_seed),
                ari,
                nmi,
                purity,
                ts,
                elapsed_s,
                elapsed_min: elapsed_s,
                elapsed_max: elapsed_s,
            },
            args.window,
            args.score_offset,
            &hp,
            &args.batch_mode,
            args.chunk_size,
            weighted_sampling,
            weighted_observe,
            args.sample_repair.as_str(),
            args.ratio_agg.as_str(),
            args.observe_ratio_agg.as_str(),
            args.outlier_score.as_str(),
            args.absolute_outlier_agg.as_str(),
            args.relative_outlier_agg.as_str(),
            args.label_outliers,
            args.weight_labels_by_fit,
            args.outlier_ref_prob,
            args.reverse_warmup,
            args.task.as_str(),
            &args.algorithm,
        )?;
        publish_run(&args, &files, &write_root, "ok")?;
        publish_search_trial_viz(&args, &report_root, &trial, &write_root)?;
        let become_active = trial.is_einzel() || args.activate;
        if become_active {
            write_active_trial(&report_root, &trial)?;
        }
        eprintln!(
            "wrote {} (scatter only, not a KPI sample){}",
            write_root.display(),
            if become_active {
                format!("; active={}", trial.as_str())
            } else {
                String::new()
            }
        );
        return Ok(());
    }
    let seeds = sharded_seeds(
        args.seed,
        args.n_repeats,
        args.repeat_shard,
        args.repeat_shards,
    );
    let mut per_seed: Vec<Vec<PointEval>> = Vec::with_capacity(seeds.len());
    let mut first_preds: Vec<FileEval> = Vec::new();
    for (rep, seed) in seeds.iter().copied().enumerate() {
        let mut evals = Vec::with_capacity(files.len());
        for path in &files {
            eprintln!(
                "repeat {}/{} seed {seed} {} {}",
                rep + 1,
                seeds.len(),
                hp,
                rel_display(&args.data_dir, path)
            );
            if no_viz && rep == 0 {
                let fe = eval_file_with_preds(&args, &hp, path, seed, false, None)?;
                eprintln!(
                    "  ARI={} NMI={} purity={} TS={} ({:.2}s)",
                    fmt_f(fe.eval.scores.ari),
                    fmt_f(fe.eval.scores.nmi),
                    fmt_f(fe.eval.scores.purity),
                    fmt_f(fe.eval.scores.ts),
                    fe.eval.elapsed_s,
                );
                evals.push(fe.eval.clone());
                first_preds.push(fe);
            } else {
                let ev = eval_file(&args, TrialChoice::Sdo(&hp), path, seed, None)?;
                eprintln!(
                    "  ARI={} NMI={} purity={} TS={} ({:.2}s)",
                    fmt_f(ev.scores.ari),
                    fmt_f(ev.scores.nmi),
                    fmt_f(ev.scores.purity),
                    fmt_f(ev.scores.ts),
                    ev.elapsed_s,
                );
                evals.push(ev);
            }
        }
        per_seed.push(evals);
    }

    let viz_seed = if no_viz {
        if args.viz_seed.is_some() {
            eprintln!("note: --viz-seed is unused without a scatter player");
        }
        None
    } else {
        let seed = draw_viz_seed(args.viz_seed);
        eprintln!("visualization seed {seed} (excluded from the KPI)");
        Some(seed)
    };

    let mut results = Vec::with_capacity(files.len());
    if let Some(seed) = viz_seed {
        for path in &files {
            results.push(run_one(&args, &hp, path, seed, &write_root, false)?);
        }
    } else {
        for (path, fe) in files.iter().zip(first_preds) {
            results.push(write_file_artifacts(
                &args,
                fe,
                path,
                args.seed,
                &write_root,
                true,
            )?);
        }
    }

    let (repeat_agg, repeat_param) = validation_repeat(&args);
    let (ari, nmi, purity, ts, _, _, elapsed_s, elapsed_min, elapsed_max) =
        trial_spans(&per_seed, repeat_agg, repeat_param, None);
    let mut summaries = Vec::with_capacity(results.len());
    for (i, mut result) in results.into_iter().enumerate() {
        let (eval, file_ari, file_nmi, file_purity, file_ts) =
            aggregate_file(&per_seed, i, repeat_agg, repeat_param);
        result.eval = eval;
        summaries.push(SummaryFile {
            result,
            ari: file_ari,
            nmi: file_nmi,
            purity: file_purity,
            ts: file_ts,
        });
    }
    eprintln!(
        "KPI {} ARI={} median={} ({}–{}) NMI={} median={} ({}–{}) purity={} median={} ({}–{}) TS={} median={} ({}–{}) over {} repeats ({:.2}s)",
        repeat_agg.as_str(),
        fmt_f(ari.kpi),
        fmt_f(ari.median),
        fmt_f(ari.min),
        fmt_f(ari.max),
        fmt_f(nmi.kpi),
        fmt_f(nmi.median),
        fmt_f(nmi.min),
        fmt_f(nmi.max),
        fmt_f(purity.kpi),
        fmt_f(purity.median),
        fmt_f(purity.min),
        fmt_f(purity.max),
        fmt_f(ts.kpi),
        fmt_f(ts.median),
        fmt_f(ts.min),
        fmt_f(ts.max),
        args.n_repeats,
        elapsed_s,
    );
    let (weighted_sampling, weighted_observe) = args.ipw_flags();
    write_summaries(
        &write_root,
        &summaries,
        &TrialKpi {
            n_repeats: args.n_repeats,
            viz_seed,
            ari,
            nmi,
            purity,
            ts,
            elapsed_s,
            elapsed_min,
            elapsed_max,
        },
        args.window,
        args.score_offset,
        &hp,
        &args.batch_mode,
        args.chunk_size,
        weighted_sampling,
        weighted_observe,
        args.sample_repair.as_str(),
        args.ratio_agg.as_str(),
        args.observe_ratio_agg.as_str(),
        args.outlier_score.as_str(),
        args.absolute_outlier_agg.as_str(),
        args.relative_outlier_agg.as_str(),
        args.label_outliers,
        args.weight_labels_by_fit,
        args.outlier_ref_prob,
        args.reverse_warmup,
        args.task.as_str(),
        &args.algorithm,
    )?;
    if trial.is_einzel() {
        record_einzel_search(
            &report_root,
            trial.as_str(),
            &hp,
            &seeds,
            &per_seed,
            repeat_agg,
            repeat_param,
        )?;
    }
    publish_run(&args, &files, &write_root, "ok")?;
    publish_search_trial_viz(&args, &report_root, &trial, &write_root)?;
    copy_flat_summary(&args, &write_root)?;
    let become_active = trial.is_einzel() || args.activate;
    if become_active {
        write_active_trial(&report_root, &trial)?;
    }
    eprintln!(
        "wrote {} (summary.csv, kpi.csv, summary.md, index.html){}",
        write_root.display(),
        if become_active {
            format!("; active={}", trial.as_str())
        } else {
            String::new()
        }
    );
    Ok(())
}
