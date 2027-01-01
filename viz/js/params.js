// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

/** Eval flags shared by the run form and the command preview. */

export const DEFAULTS = {
  k: "100",
  x: "5",
  t: "250",
  chi: "0.15",
  zeta: "0.5",
  rho: "0.1",
  target_sampling_rate: "0.2",
  neutral_ratio: "1",
  max_weight: "2",
  observe_neutral_ratio: "1",
  observe_max_weight: "2",
  e: "3",
  seed: "0",
  n_repeats: "1",
  repeat_agg: "penalized-median",
  repeat_agg_param: "",
  window: "1000",
  horizon: "1000",
  cmm_horizon: "1000",
  outlier_fpr: "0.01",
  score_offset: "0",
  chunk_size: "16",
  batch_mode: "parallel",
  weighted_sampling: true,
  weighted_observe: false,
  sample_repair: "full",
  ratio_agg: "geometric-mean",
  observe_ratio_agg: "geometric-mean",
  outlier_score: "both",
  absolute_outlier_agg: "median",
  relative_outlier_agg: "geometric-mean",
  outlier_ref_prob: "0.5",
  outlier_ref_ratio: "5",
  chi_buffer: "1",
  label_outliers: true,
  weight_labels_by_fit: true,
  initial_points: "",
  reverse_warmup: false,
  compute_ts: true,
  ts_window: "100",
  ts_neighbors: "1000",
  ts_sigma: "1",
  no_viz: false,
  viz: false,
  overwrite: false,
  archive: false,
  activate: false,
  trial_out: null,
  search: "off",
  search_method: "random",
  n_trials: "20",
  search_seed: "0",
  metric: "ari",
  sample: "uniform",
  tpe_startup: "10",
  tpe_gamma: "0.4",
  tpe_init: "random",
  tpe_random: "0.25",
  de_population: "20",
  stop_patience: "",
  stop_min_delta: "0",
  stop_plateau_window: "",
  stop_plateau_rel: "",
  repeat_prune: true,
  repeat_prune_after: "2",
  experiment: false,
  n_experiments: "1",
  val_fraction: "0.5",
  test_continue: false,
  test_score_offset: "",
  arm_flags: {},
  algorithm: "sdostream-c",
  algorithms: ["sdostream-c"],
  task: "cluster",
};

function field(key, label, integer, flag, core) {
  return { key, label, integer, flag, core };
}

/** Searchable fields, grouped by topic. `core` fields start included in a search. */
export const SDO_FIELDS = [
  field("k", "k", true, "k", true),
  field("x", "x", true, "x", true),
  field("rho", "rho", false, "rho", true),
  field("neutral_ratio", "neutral-ratio", false, "neutral-ratio", false),
  field("max_weight", "max-weight", false, "max-weight", false),
  field("observe_neutral_ratio", "observe-neutral-ratio", false, "observe-neutral-ratio", false),
  field("observe_max_weight", "observe-max-weight", false, "observe-max-weight", false),
];

export const STREAM_FIELDS = [
  field("t", "t", false, "t", true),
  field("target_sampling_rate", "target-sampling-rate", false, "target-sampling-rate", true),
];

export const OUTLIER_FIELDS = [
  field("outlier_ref_ratio", "outlier-ref-ratio", false, "outlier-ref-ratio", false),
];

export const CLUSTER_FIELDS = [
  field("chi", "chi", false, "chi", true),
  field("zeta", "zeta", false, "zeta", true),
  field("e", "e", true, "e", false),
  field("chi_buffer", "chi-buffer", false, "chi-buffer", false),
];

export const SEARCH_FIELDS = [
  ...SDO_FIELDS,
  ...STREAM_FIELDS,
  ...OUTLIER_FIELDS,
  ...CLUSTER_FIELDS,
];

export const ALGORITHMS = [
  ["sdostream-c", "sdostream-c"],
  ["sdostream", "sdostream"],
  ["dbstream", "DBSTREAM"],
  ["denstream", "DenStream"],
  ["clustream", "CluStream"],
];

function baselineField(key, label, integer, flag, core, omit = false) {
  return { key, label, integer, flag, core, omit };
}

export const DBSTREAM_FIELDS = [
  baselineField("clustering_threshold", "clustering-threshold", false, "clustering-threshold", true),
  baselineField("fading_factor", "fading-factor", false, "fading-factor", true),
  baselineField("intersection_factor", "intersection-factor", false, "intersection-factor", true),
  baselineField("minimum_weight", "minimum-weight", false, "minimum-weight", true),
  baselineField("cleanup_interval", "cleanup-interval", true, "cleanup-interval", false),
];

export const DENSTREAM_FIELDS = [
  baselineField("decaying_factor", "decaying-factor", false, "decaying-factor", true),
  baselineField("beta", "beta", false, "beta", true),
  baselineField("epsilon", "epsilon", false, "epsilon", true),
  baselineField("mu", "mu", false, "mu", false),
  baselineField("stream_speed", "stream-speed", true, "stream-speed", false),
  baselineField("n_samples_init", "n-samples-init", true, "n-samples-init", false),
];

export const CLUSTREAM_FIELDS = [
  baselineField("micro_cluster_r_factor", "micro-cluster-r-factor", false, "micro-cluster-r-factor", true),
  baselineField("halflife", "halflife", false, "halflife", true),
  baselineField("sigma", "sigma", false, "sigma", true),
  baselineField("clu_mu", "clu-mu", false, "clu-mu", true),
  baselineField("time_gap", "time-gap", true, "time-gap", false),
  baselineField("time_window", "time-window", true, "time-window", false, true),
  baselineField("max_micro_clusters", "max-micro-clusters", true, "max-micro-clusters", false, true),
  baselineField("n_macro_clusters", "n-macro-clusters", true, "n-macro-clusters", false, true),
];

export const BASELINE_FIELDS = [...DBSTREAM_FIELDS, ...DENSTREAM_FIELDS, ...CLUSTREAM_FIELDS];

const BASELINE_DISPLAY = BASELINE_FIELDS.map((field) => [field.key, field.label]);

/** SDO-only keys. Hidden in a baseline detail line. */
const SDO_ONLY_DISPLAY = new Set([
  "k",
  "x",
  "t",
  "chi",
  "zeta",
  "rho",
  "target_sampling_rate",
  "neutral_ratio",
  "max_weight",
  "observe_neutral_ratio",
  "observe_max_weight",
  "e",
  "chi_buffer",
  "outlier_score",
  "outlier_ref_ratio",
  "outlier_ref_prob",
  "absolute_outlier_agg",
  "relative_outlier_agg",
  "label_outliers",
  "weight_labels_by_fit",
  "batch_mode",
  "chunk_size",
  "weighted_sampling",
  "weighted_observe",
  "sample_repair",
  "ratio_agg",
  "observe_ratio_agg",
]);

const BASELINE_PRESET = {
  clustering_threshold: { value: "1", lo: "0.1", hi: "3" },
  fading_factor: { value: "0.1", lo: "0.01", hi: "0.5" },
  intersection_factor: { value: "0.5", lo: "0.1", hi: "0.9" },
  minimum_weight: { value: "0.5", lo: "0.1", hi: "0.9" },
  cleanup_interval: { value: "10" },
  decaying_factor: { value: "0.5", lo: "0.1", hi: "0.9" },
  beta: { value: "0.5", lo: "0.1", hi: "0.9" },
  epsilon: { value: "0.1", lo: "0.01", hi: "0.3" },
  mu: { value: "20" },
  stream_speed: { value: "10" },
  n_samples_init: { value: "40" },
  micro_cluster_r_factor: { value: "2", lo: "1.5", hi: "4" },
  halflife: { value: "0.5", lo: "0.1", hi: "0.9" },
  sigma: { value: "1", lo: "0.1", hi: "5" },
  clu_mu: { value: "0", lo: "0", hi: "1" },
  time_gap: { value: "10" },
  time_window: { value: "" },
  max_micro_clusters: { value: "" },
  n_macro_clusters: { value: "" },
};

/** Default lo:hi when a search dimension is added. Ranges need lo < hi. */
export const SEARCH_RANGE = {
  k: ["20", "150"],
  x: ["2", "8"],
  rho: ["0.05", "0.3"],
  neutral_ratio: ["0.5", "2"],
  max_weight: ["1.2", "4"],
  observe_neutral_ratio: ["0.5", "2"],
  observe_max_weight: ["1.2", "4"],
  t: ["50", "2000"],
  target_sampling_rate: ["0.05", "0.5"],
  outlier_ref_ratio: ["2", "10"],
  chi: ["0.005", "0.4"],
  zeta: ["0.1", "0.9"],
  e: ["2", "8"],
  chi_buffer: ["0.1", "0.8"],
  cleanup_interval: ["5", "20"],
  mu: ["5", "40"],
  stream_speed: ["1", "20"],
  n_samples_init: ["10", "80"],
  time_gap: ["5", "20"],
};

export function canonicalAlgorithm(token) {
  return token === "sdo" ? "sdostream-c" : token;
}

export function selectedAlgorithms(params) {
  if (params.task === "outlier") return ["sdostream"];
  const known = new Set(ALGORITHMS.map(([token]) => token));
  if (params.experiment) {
    const picked = (Array.isArray(params.algorithms) ? params.algorithms : ["sdostream-c"])
      .map(canonicalAlgorithm)
      .filter((token) => known.has(token));
    return picked.length ? picked : ["sdostream-c"];
  }
  const one = canonicalAlgorithm(params.algorithm || "sdostream-c");
  return known.has(one) ? [one] : ["sdostream-c"];
}

export const CORE = SEARCH_FIELDS.filter((item) => item.core);
export const ADVANCED = SEARCH_FIELDS.filter((item) => !item.core);

/** Every run parameter shown in the report detail row and the visualization header. */
export const PARAM_DISPLAY = [
  ["k", "k"],
  ["x", "x"],
  ["t", "t"],
  ["chi", "chi"],
  ["zeta", "zeta"],
  ["rho", "rho"],
  ["target_sampling_rate", "rate"],
  ["neutral_ratio", "neutral"],
  ["max_weight", "max_w"],
  ["observe_neutral_ratio", "neutral_o"],
  ["observe_max_weight", "max_w_o"],
  ["e", "e"],
  ["chi_buffer", "chi-buffer"],
  ["outlier_score", "score"],
  ["outlier_ref_ratio", "ref_r"],
  ["outlier_ref_prob", "ref_p"],
  ["absolute_outlier_agg", "abs"],
  ["relative_outlier_agg", "rel"],
  ["label_outliers", "labels"],
  ["weight_labels_by_fit", "fit"],
  ["batch_mode", "batch"],
  ["chunk_size", "chunk"],
  ["weighted_sampling", "w_samp"],
  ["weighted_observe", "w_obs"],
  ["sample_repair", "repair"],
  ["ratio_agg", "ratio"],
  ["observe_ratio_agg", "ratio_o"],
  ["reverse_warmup", "rev_warm"],
  ["seed", "seed"],
  ["n_repeats", "repeats"],
  ["window", "window"],
  ["horizon", "horizon"],
  ["cmm_horizon", "cmm-horizon"],
  ["outlier_fpr", "outlier-fpr"],
  ["score_offset", "score_offset"],
  ["viz_seed", "viz_seed"],
  ["mode", "mode"],
  ["metric", "metric"],
  ["n_trials", "trials"],
  ["search_seed", "search_seed"],
  ["log_scale", "log_scale"],
  ["sample", "sample"],
  ["tpe_startup", "tpe_startup"],
  ["tpe_gamma", "tpe_gamma"],
  ["tpe_init", "tpe_init"],
  ["tpe_random", "tpe_random"],
  ["de_population", "de_population"],
];

function pathLikeParam(value) {
  const text = String(value ?? "");
  return text.includes("/") || text.endsWith(".csv");
}

/** Trial values override the shared replay metadata of the report. */
export function paramLine(trial, replay, sep = " · ") {
  const source = { ...(replay || {}) };
  for (const [key, val] of Object.entries(trial || {})) {
    if (val == null || val === "") continue;
    if ((key === "horizon" || key === "cmm_horizon") && pathLikeParam(val)) continue;
    source[key] = val;
  }
  for (const key of ["horizon", "cmm_horizon"]) {
    if (pathLikeParam(source[key])) delete source[key];
  }
  const baseline = BASELINE_DISPLAY.filter(([key]) => {
    const val = source[key];
    return val != null && val !== "";
  });
  const shown = new Set(baseline.map(([key]) => key));
  const dropSdo = source.algorithm && canonicalAlgorithm(source.algorithm) !== "sdostream-c";
  const bits = [];
  for (const [key, label] of baseline) bits.push(`${label}=${source[key]}`);
  for (const [key, label] of PARAM_DISPLAY) {
    if (shown.has(key)) continue;
    if (dropSdo && SDO_ONLY_DISPLAY.has(key)) continue;
    const val = source[key];
    if (val == null || val === "") continue;
    bits.push(`${label}=${val}`);
  }
  return bits.join(sep);
}

export const TRIAL_FIELDS = [
  ["seed", "seed"],
  ["n_repeats", "n-repeats"],
  ["window", "window"],
  ["horizon", "horizon"],
  ["cmm_horizon", "cmm-horizon"],
  ["outlier_fpr", "outlier-fpr"],
  ["score_offset", "score-offset"],
];

/** Short description shown when the technical name is hovered. */
export const HELP = {
  k: "Number of observers. floor(rho·k) stay idle; the rest are active. As a Pareo objective this is model size and is usually min; then k must also be a search parameter.",
  x: "Active neighbors for the density cutoff: distance to the x-th active neighbor. Must lie between 1 and the number of active observers.",
  rho: "Share of idle observers, in [0, 1). Active count is k − floor(rho·k).",
  "neutral-ratio": "Density ratio r of the sampling curve where w(p) = 1. Only with weighted-sampling.",
  "max-weight": "Upper bound of w(p). Sparse regions approach this value. Only with weighted-sampling.",
  "observe-neutral-ratio": "Density ratio r of the observe curve where w(o) = 1. Only with weighted-observe.",
  "observe-max-weight": "Upper bound of w(o). Sparse regions approach this value. Only with weighted-observe.",
  t: "Memory length in the stream clock. Observations fade with exp(−1/t). Without a time or timestamp column the clock is the row index. With that column the unit is the file clock, seconds on SKAB and GECCO.",
  "target-sampling-rate": "Expected new samples per time unit of the stream clock. When time is the row index, roughly the share that enters the sample. A time or timestamp column uses that clock instead. As a Pareo objective this is sampling cost and is usually min; then target-sampling-rate must also be a search parameter.",
  "outlier-ref-ratio": "Multiple of the active-x cutoff where the relative score reaches outlier-ref-prob. Must be > 0. Also used for absolute when label-outliers is on.",
  chi: "Rank of the cluster edge. A fraction in (0, 1] becomes max(3, floor(chi·k)); an integer ≥ 3 is the rank itself.",
  zeta: "Edge mix: zeta · own cutoff plus (1 − zeta) · median of neighbor cutoffs. At 1 the chi-buffer is unused.",
  e: "Minimum size of a connected component before it becomes a cluster.",
  "chi-buffer": "Extra ranks above chi, only as edge candidates. (0, 1) is a fraction of chi; an integer ≥ 0 is a count. Unused at zeta = 1. Search uses only the fraction.",
  seed: "Model seed of the first run. Further repeats use seed+1, seed+2, …",
  "n-repeats": "How often the same parameters run. The trial figure is --repeat-agg, default penalized-median. TPE and DE may skip the remaining repeats of a weak trial; see repeat-prune.",
  window: "Last this many scored points for the window scores of the task, including outlier window scores, and for the tail in the scatter. Default 1000. 0 turns that tail off. Not the horizon means (horizon) and not the temporal-silhouette window (ts-window).",
  "score-offset": "This many points at the start are left out of the scores and of the temporal silhouette. Default 0. The model still sees them. Not the last-window (window) and not the horizon block (horizon).",
  horizon: "Tumbling block length for every horizon mean (h-*). 0 scores the whole slice as one block. Default 1000. Not the last-window (window), not the CMM half-life (cmm-horizon), and not ts-window.",
  "cmm-horizon": "Half-life, in points, of the point-level CMM. 0 gives every point the same weight. Default 1000. The horizon mean h-cmm uses horizon, not this value.",
  "outlier-fpr": "False-positive rate at which TPR@FPR is read. Default 0.01. Does not change ROC-AUC, AP, or P@k.",
  "compute-ts": "Computes the temporal silhouette. Off leaves TS empty. A single run or search needs it on when the metric is ts. In an experiment this switch is the test step; validation computes TS only when the validation metric is ts.",
  "ts-window": "Window of the moving temporal center for the temporal silhouette. Default 100. Not the last-score window (window) and not the horizon block (horizon).",
  "ts-neighbors": "Temporally nearest points of other clusters for the temporal silhouette. Default 1000. Larger values get expensive quickly.",
  "ts-sigma": "Weight of the arrival penalty in the temporal silhouette. Default 1.",
  "chunk-size": "Points per step when batch-mode is parallel. The first query of a chunk sees the model at the start of the chunk.",
  "n-trials": "Number of finished search runs. Must lie in 1..=10000, same as the CLI. Grid does not use this field; it runs the product of the lists.",
  "search-seed": "Randomness of the draw for random, TPE, and DE. Not the model seed.",
  "weighted-sampling": "Draws samples with weight w(p): sparse regions more often, dense regions less often.",
  "weighted-observe": "Counts a hit as w(o) instead of 1. The sample stays unweighted.",
  "sample-repair": "How w(p) updates after a replacement in the batch: full every time, candidate only for the winner, frozen never. Only with weighted-sampling.",
  "ratio-agg": "Combines neighbor ratios d/cutoff into the sampling density ratio r. Only with weighted-sampling.",
  "observe-ratio-agg": "Combines neighbor ratios d/cutoff into the observe density ratio r. Only with weighted-observe.",
  "absolute-outlier-agg": "Combines neighbor distances into the absolute score. Median needs half the neighbors; the other aggregators need all x.",
  "relative-outlier-agg": "Combines d/cutoff for the relative score. Also used for absolute when label-outliers is on.",
  "outlier-ref-prob": "Relative score at the reference outlier-ref-ratio. Lies in (0, 1) and stays fixed during search.",
  "outlier-score": "both writes distance and relative score, absolute only the distance, relative only the scaled score.",
  "label-outliers": "Sets the label to outlier when the relative score is above 0.5. The relative score is then computed in absolute mode too.",
  "weight-labels-by-fit": "Weights an observer's label vote by 1 minus its relative score. Stays off in absolute mode.",
  "reverse-warmup": "Learns the stream once backwards, then forwards on the warm model. Figures come from the forward pass. Without a time column the reverse clock is 1…n and the forward clock continues at n+1. With time or timestamp the same gaps are mirrored, then the original clock continues after the warmup.",
  "batch-mode": "incremental processes one point; parallel processes a chunk of size chunk-size.",
  metric: "Score the search ranks by. Cluster scores include V-measure, macro-F1, AMI, point-level CMM, and horizon means. Outlier scores include P@k and TPR at a fixed FPR.",
  search: "Draw: random, tpe, or de. Whether a search runs is chosen by the mode.",
  "run-kind": "A single run uses the fixed values. Search opens ranges of the marked parameters. An experiment searches on the front of the stream and scores the best set on the rest.",
  algorithm: "Method of this run. An experiment can use several as arms at once.",
  "clustering-threshold": "DBSTREAM radius. Search preset 0.1 to 3.",
  "fading-factor": "DBSTREAM fade. Search preset 0.01 to 0.5.",
  "cleanup-interval": "DBSTREAM cleans up every this many points. Fixed at 10.",
  "intersection-factor": "DBSTREAM edge in the density graph. Search 0.1 to 0.9.",
  "minimum-weight": "DBSTREAM minimum weight of a strong leader. Search 0.1 to 0.9.",
  "decaying-factor": "DenStream decay. Search 0.1 to 0.9.",
  beta: "DenStream ratio of outliers to cores. beta · mu must be greater than 1. Search 0.1 to 0.9.",
  epsilon: "DenStream radius. Search 0.01 to 0.3.",
  mu: "DenStream weight of a dense neighborhood. Fixed at 20.",
  "stream-speed": "DenStream points per time step. Fixed at 10.",
  "n-samples-init": "DenStream points before the first density pass. Fixed at 40.",
  "micro-cluster-r-factor": "CluStream radius factor. Search 1.5 to 4.",
  halflife: "CluStream half-life of the macro clusters. Search 0.1 to 0.9.",
  sigma: "CluStream spread of the initial centers. Search 0.1 to 5.",
  "clu-mu": "CluStream mean of the initial centers. Search 0 to 1.",
  "time-gap": "CluStream steps between macro recomputations. Fixed at 10.",
  "time-window": "CluStream horizon. Empty is a per-file quantile from 10 to 0.1·n. A number or an interval is absolute.",
  "max-micro-clusters": "CluStream micro clusters. Empty is a per-file quantile from 5κ to 20κ. A number or an interval is absolute.",
  "n-macro-clusters": "CluStream macro clusters. Empty follows κ, the number of ground-truth clusters without noise.",
  "val-fraction": "Share of leading rows for the hyperparameter search. The rest is the test.",
  "test-continue": "The test model learns the validation first and then continues. Otherwise the test starts fresh, with only the chosen hyperparameters.",
  "repeat-agg": "How repeats become the KPI.",
  "repeat-agg-param": "Strength of the chosen operator. Empty keeps its default.",
  "test-score-offset": "Points at the start of the test slice that do not enter the test KPI. Empty keeps the validation offset.",
  sample: "uniform draws independently; sobol places points more evenly in the search space.",
  "tpe-startup": "Finished trials before TPE proposes from its model.",
  "tpe-gamma": "Share of the best trials that TPE treats as good. Larger searches more widely.",
  "tpe-init": "Startup is uniform, or uses the same Sobol sequence as sample sobol.",
  "tpe-random": "Probability of a uniform proposal after the startup phase.",
  "de-population": "DE population size. That many trials fill it; afterwards a better point replaces a worse one.",
  "stop-patience": "Stop when the best KPI has not risen by stop-min-delta for this many finished trials. n-trials stays the maximum. Empty turns the rule off.",
  "stop-min-delta": "Minimum KPI gain that resets patience. 0 counts every improvement.",
  "stop-plateau-window": "Window of finished trials for the relative plateau. Used with stop-plateau-rel. Empty turns the rule off.",
  "stop-plateau-rel": "Stop when the relative gain of the best so far over the window is below this. 0.01 is one percent.",
  "repeat-prune": "On by default for TPE and DE. After repeat-prune-after seeds, skip the remaining repeats when even the optimistic n-repeat KPI cannot beat the current best. Off runs every seed. Not used by grid or random.",
  "repeat-prune-after": "Completed repeats before repeat-prune may skip the rest. Default 2. Must be at least 1. The check stays off while n-repeats is not above this value.",
  "n-experiments": "Repeats the validation search and the test. Default 1. Repetition r uses search-seed + r and model seeds from seed + r · n-repeats. Not n-trials and not n-repeats.",
  scenario: "Remote scenario file name. Letters, digits, dot, underscore, hyphen. Not the preset name.",
  commands: "Shows the copy-paste git and gh commands. Does not write the scenario and does not dispatch.",
  "shard-trial": "Splits random or grid trials across GitHub shards. TPE and DE keep the trial loop on one runner.",
  "shard-file": "Splits selected files across GitHub shards.",
  "shard-repeat": "Splits seed repeats across GitHub shards. TPE and DE keep the repeats on one runner.",
  "shard-arm": "Splits experiment arms across GitHub shards.",
  "shard-experiment": "Splits n-experiments repetitions across GitHub shards.",
  task: "Clustering runs SDOstream-clust and the baselines. Outlier runs SDOstream without clustering.",
  "place-local": "Starts cargo run on this machine.",
  "place-remote": "Writes a GitHub scenario. Dispatch only when Settings store a token and turn dispatch on.",
  viz: "viz writes the scatter; no-viz leaves it out. A search never writes a scatter.",
  file: "Which evaluated ARFF the tables and charts score. all files keeps the mean across the glob. Every search method ranks that mean unless one file is selected. In Search space the same choice filters the score, importance, runtime, and correlation views.",
  place: "Keeps local reports, remote CI reports, or both. Default all. The Report or Search field still names local or remote for the chosen row.",
  preset: "Lists saved run configurations of this Evaluation mode and loads the chosen one: place, datasets, protocol, search space, and remote fields. Fixed algorithm values stay. A run configuration from another mode does not appear here. Loading may switch Local or Remote to the place where it was saved. Save writes the current page; if no name is loaded, a dialog asks for the name. Letters, digits, dot, underscore, hyphen. New clears the loaded name and leaves the form; the next Save asks for a new name. Not the Remote scenario name.",
  "algo-preset": "Lists saved fixed parameterizations of the current algorithm and loads the chosen one. The list is independent of the Evaluation mode. Loading sets the matching task and algorithm and writes only ParamEditor values and switches. Place, datasets, protocol, and search space stay. On Experiment the select beside it names which selected algorithm the bar edits. Save writes the current algorithm; if no name is loaded, a dialog asks for the name. New clears the loaded name. Not the run configuration and not the Remote scenario name.",
  "algo-preset-target": "Which selected algorithm the Algorithm bar saves and loads. Each selected algorithm keeps its own fixed values.",
  "pareo-file": "One ARFF for this study. A folder or glob is rejected. Default is the first listed file when none is stored.",
  "pareo-objective-0": "First Pareto objective and the tie-break preference when two points are otherwise equal. Default h_ami, sense max. Choices include quality columns, elapsed_s, ts, k, and rate (target_sampling_rate). Must differ from the second objective. A hyperparameter objective must also be searched.",
  "pareo-objective-1": "Second Pareto objective. Default elapsed_s, sense min. Choices include quality columns, elapsed_s, ts, k, and rate (target_sampling_rate). Must differ from the first objective. A hyperparameter objective must also be searched.",
  "pareo-sense": "max keeps the larger CSV value; min keeps the smaller. Quality columns are usually max. elapsed_s, k, and rate are usually min. Choosing k or rate sets min.",
  "scenario-slug": "Archive identity of this study. A changed slug starts a new archive. Switching from a legacy source=eval scenario to source=pareo also changes eval_identity, so use a new slug or a new out/. Default is the scenario file name.",
  "scenario-seed": "Seed of the Pareo proposals, not the eval model seed. Default 11.",
  "max-regions": "How many search regions a round may keep. Default 4.",
  "trials-per-shard": "Trials packed into one GitHub shard. Default 8. Also written into eval_timing.",
  "eval-profile": "Timing profile for shard packing: fast, slow, or custom. Default fast.",
  "runner-class": "hosted uses the GitHub-hosted wall cap; self-hosted lifts that cap. Default hosted.",
  "expected-trial-elapsed-s": "Expected wall time of one Pareo trial, including all seed subprocesses, in seconds. Default 2.",
  "trial-timeout-s": "Kill one trial after this many seconds. The budget covers all seed subprocesses. Default 60. Must not exceed shard-wall-budget-s.",
  "shard-wall-budget-s": "Wall budget of one shard job, in seconds. Default 1800.",
  "pareto-epsilon": "Two values closer than this on an objective count as equal. Default 0 and 0. Used until auto epsilon is active or when auto epsilon is off.",
  "pareo-epsilon-auto": "Calibrate the Pareto epsilon per merge from the archive standard deviation. Off by default, which keeps manual epsilon. When on, epsilon is active once min-trials ok values exist; manual epsilon is the fallback before that.",
  "pareo-epsilon-auto-factor": "Multiplier on the archive sample standard deviation for auto epsilon. Default 0.25. Must be greater than 0.",
  "pareo-epsilon-auto-min-trials": "Minimum finite ok archive trials before auto epsilon activates. Default 5. Must be at least 2.",
  "pareo-epsilon-auto-max": "Optional cap on auto epsilon in raw objective units for both objectives. Empty means uncapped. Values must be at least 0. Fill both or leave both empty.",
  "pareo-sampler": "Shard sampler. lhs is Latin Hypercube and the default. sobol is scrambled Sobol. nsga2 uses the local two-objective NSGA-II operator. auto uses Sobol up to and including sampler-threshold, then NSGA-II.",
  "pareo-sampler-threshold": "Trial count where sampler auto switches from Sobol to NSGA-II. Default 32. Written with every scenario, also for fixed samplers.",
  "hv-scale": "running rescales hypervolume every round. fixed_after_round freezes the scale after the named round. Production default fixed_after_round.",
  "hv-scale-fixed-after-round": "Round index after which the hypervolume scale stays fixed. Required when hv-scale is fixed_after_round. Production default 0.",
  "max-rounds": "Stop after this many rounds. Default 4. Empty leaves the stop unset.",
  "max-evals": "Stop after this many finished evals. Default 128. Empty leaves the stop unset.",
  "hv-eps": "Hypervolume gain below this counts as no progress. Default 0.01.",
  "hv-patience": "Stop after this many rounds without hypervolume progress. Default 2.",
  "compute-budget-s": "Stop when summed eval time reaches this many seconds. Empty leaves the stop unset. Pairing this with elapsed_s as an objective draws a validate-space warning.",
  "pareo-seed": "Start of the common eval seed block passed to Pareo as eval.seed_base. Pareo runs one eval subprocess per seed and substitutes it into --seed {seed}. Default 0. Not scenario-seed.",
  "pareo-n-repeats": "Number of eval seed subprocesses per Pareo trial. Default 5. Each subprocess runs --n-repeats 1; Pareo aggregates the per-seed rows per objective. Not the eval-internal repeat count anymore.",
  "pareo-compute-ts": "Off by default so ts stays empty. Turn on only when an objective needs ts.",
  "pareo-preset": "Lists saved Pareo run configurations and loads the chosen one: file, objectives, search space, study fields, and protocol switches. Fixed sdostream-c values stay. A run configuration from another Evaluation mode does not appear here. Save writes the current page; if no name is loaded, a dialog asks for the name. New clears the loaded name. Not the scenario file name.",
  "pareo-front-point": "One point of the exact Pareto front from the archive. A mark ε means that point is also on the study ε-front. Use selected front point as trial values copies only params_json into Trial as the sdostream-c algorithm configuration. Place, datasets, and seeds stay on Trial.",
  "settings-data": "Folder of ARFF datasets. Default is ../data beside this checkout.",
  "settings-reports": "Folder of run, search, and experiment reports. Default is out/.",
  "settings-pareo": "Pareo checkout. Play writes scenarios under ci/scenarios of that tree. Empty keeps ../pareo. A filled path must exist.",
  "settings-binary": "Eval binary used by the dashboard. Empty uses cargo run --release. A filled path must exist.",
  "settings-metric-cluster": "Default ranking metric when a clustering search starts. Default ari.",
  "settings-metric-outlier": "Default ranking metric when an outlier search starts. Default outlier-roc-auc.",
  "settings-remote-repos": "GitHub repositories offered for a remote start. Default 5imonk/sdo.",
  "settings-branch": "Default branch of a remote scenario. Default eval/standalone.",
  "settings-chart": "Opening chart on Reports. Default horizon.",
  "settings-seed": "Default model seed of a new form. Default 0.",
  "settings-repeats": "Default n-repeats of a new form. Default 1.",
  "settings-place": "Default Evaluation place: local or remote. Default local.",
  "settings-log-dock": "Keeps the log dock visible. On by default.",
  "settings-archive": "Shows archived reports without opening the eye. Off by default.",
  "settings-token": "GitHub token for dispatch. Stored locally. The field never redisplays the secret.",
  "settings-dispatch": "Starts a GitHub workflow when a token is set, after a confirmation dialog. Off keeps copy-paste commands.",
  "settings-search": "Offers this parameter as a search dimension. Settings can only narrow the schema.",
  "settings-arm": "Offers this switch as an experiment factor. Only discrete switches can be arms.",
  "settings-range": "Default range lo:hi or a comma list when this parameter is added to a search.",
};

function parseRangeText(text) {
  const raw = String(text || "").trim();
  if (!raw.includes(":")) return null;
  const [lo, hi] = raw.split(":").map((part) => part.trim());
  if (!lo || !hi) return null;
  const a = Number(lo);
  const b = Number(hi);
  if (!Number.isFinite(a) || !Number.isFinite(b) || !(a < b)) return null;
  return [lo, hi];
}

export function rangeIsOpen(spec) {
  const lo = Number(spec?.lo);
  const hi = Number(spec?.hi);
  return Number.isFinite(lo) && Number.isFinite(hi) && lo < hi;
}

export function fillRange(spec, key, catalogRange) {
  if (!spec || rangeIsOpen(spec)) return spec;
  const catalog = parseRangeText(catalogRange);
  const preset = BASELINE_PRESET[key];
  const fallback = catalog || (preset?.lo && preset?.hi ? [preset.lo, preset.hi] : SEARCH_RANGE[key]);
  if (!fallback) return spec;
  spec.lo = fallback[0];
  spec.hi = fallback[1];
  return spec;
}

export function fillIncludedRanges(params, catalog, algorithm) {
  if (!params?.specs || typeof params.specs !== "object") return params;
  for (const [key, spec] of Object.entries(params.specs)) {
    if (!spec || spec.include !== true || spec.mode === "list") continue;
    const flag = String(key).replaceAll("_", "-");
    const entry = catalog && algorithm ? catalog[`${algorithm}:${flag}`] : null;
    fillRange(spec, key, entry?.range);
  }
  return params;
}

export function rangeIssue(params, fields) {
  if (!params || params.search === "off" || params.search === "grid") return "";
  const list = fields || [...SEARCH_FIELDS, ...BASELINE_FIELDS];
  for (const field of list) {
    const spec = params.specs?.[field.key];
    if (!spec || spec.include !== true) continue;
    if (spec.mode === "list") continue;
    if (!rangeIsOpen(spec)) return `${field.label || field.flag || field.key}: ranges need lo < hi`;
  }
  return "";
}

export function specsFrom(values) {
  const specs = {};
  for (const field of [...SEARCH_FIELDS, ...BASELINE_FIELDS]) {
    const preset = BASELINE_PRESET[field.key];
    const range = SEARCH_RANGE[field.key];
    specs[field.key] = {
      include: field.core,
      mode: field.core ? "range" : "fixed",
      value: preset ? preset.value : String(values[field.key] ?? ""),
      lo: preset?.lo || range?.[0] || "",
      hi: preset?.hi || range?.[1] || "",
      list: "",
      log: false,
    };
  }
  return specs;
}

export const REPEAT_AGGS = [
  ["penalized-median", "penalized-median"],
  ["mean-std", "mean-std"],
  ["cvar", "cvar"],
  ["lower-bound", "lower-bound"],
];

/** Shown when the scalar is left empty. */
export const REPEAT_AGG_DEFAULTS = {
  "penalized-median": "0",
  "mean-std": "0.5",
  cvar: "0.25",
  "lower-bound": "1",
};

export const REPEAT_AGG_HELP = {
  "penalized-median": "Median minus λ times the gap to the worst seed. λ = 0 is the median; default 0.",
  "mean-std": "Mean minus λ times the sample standard deviation. λ = 0 is the mean; default 0.5.",
  cvar: "Mean of the worst ceil(α · n) seeds. Default α = 0.25.",
  "lower-bound": "Mean minus t · s / sqrt(n). t = 0 is the mean; default 1.",
};

export function cloneParams(values) {
  return {
    ...values,
    specs: specsFrom(values),
    arm_flags: structuredClone(values.arm_flags || {}),
  };
}

/** Discrete switches that can fan out into experiment arms. `short` names the arm. */
export const ARM_FIELDS = [
  { key: "weighted_sampling", short: "sampling", levels: [["true", "on"], ["false", "off"]], bool: true },
  { key: "weighted_observe", short: "observe", levels: [["true", "on"], ["false", "off"]], bool: true },
  { key: "sample_repair", short: "repair", levels: [["full", "full"], ["candidate", "candidate"], ["frozen", "frozen"]] },
  { key: "ratio_agg", short: "ratio", levels: [["geometric-mean", "geometric-mean"], ["mean", "mean"], ["median", "median"], ["min", "min"], ["max", "max"]] },
  { key: "observe_ratio_agg", short: "ratio_o", levels: [["geometric-mean", "geometric-mean"], ["mean", "mean"], ["median", "median"], ["min", "min"], ["max", "max"]] },
  { key: "absolute_outlier_agg", short: "abs", levels: [["geometric-mean", "geometric-mean"], ["mean", "mean"], ["median", "median"], ["min", "min"], ["max", "max"]] },
  { key: "relative_outlier_agg", short: "rel", levels: [["geometric-mean", "geometric-mean"], ["mean", "mean"], ["median", "median"], ["min", "min"], ["max", "max"]] },
  { key: "label_outliers", short: "labels", levels: [["true", "on"], ["false", "off"]], bool: true },
  { key: "weight_labels_by_fit", short: "fit", levels: [["true", "on"], ["false", "off"]], bool: true },
];

function armValue(field, token) {
  if (field.bool) return token === "true";
  return token;
}

function stampRepeat(params, arm) {
  const param = String(params.repeat_agg_param || "").trim();
  if (param) arm.repeat_agg_param = Number(param);
  return arm;
}

function sdoArms(params) {
  const flags = params.arm_flags || {};
  const factors = [];
  const fixed = {};
  for (const field of ARM_FIELDS) {
    const flag = flags[field.key];
    if (!flag || !flag.on) continue;
    const allowed = field.levels.map((level) => level[0]);
    const picked = Array.isArray(flag.values) ? flag.values : [];
    const tokens = allowed.filter((token) => picked.includes(token));
    if (tokens.length >= 2) factors.push({ field, tokens });
    else if (tokens.length === 1) fixed[field.key] = { field, token: tokens[0] };
  }
  if (!factors.length) {
    const only = { name: "sdostream-c", algorithm: "sdostream-c" };
    for (const key of Object.keys(fixed)) only[key] = armValue(fixed[key].field, fixed[key].token);
    return [only];
  }
  let combos = [{}];
  for (const factor of factors) {
    const next = [];
    for (const combo of combos) {
      for (const token of factor.tokens) {
        const label = factor.field.levels.find((level) => level[0] === token)?.[1] || token;
        next.push({
          ...combo,
          [factor.field.key]: armValue(factor.field, token),
          __name: combo.__name ? `${combo.__name}_${factor.field.short}-${label}` : `${factor.field.short}-${label}`,
        });
      }
    }
    combos = next;
  }
  return combos.map((combo) => {
    const name = combo.__name;
    delete combo.__name;
    const arm = { name, algorithm: "sdostream-c", ...combo };
    for (const key of Object.keys(fixed)) {
      if (!(key in arm)) arm[key] = armValue(fixed[key].field, fixed[key].token);
    }
    return arm;
  });
}

/** SDO forks, plus one arm per selected baseline. Forks do not multiply baselines. */
export function expandArms(params) {
  const chosen = selectedAlgorithms(params);
  const baselines = chosen.filter((token) => token !== "sdostream-c");
  let arms = chosen.includes("sdostream-c") ? sdoArms(params) : [];
  if (baselines.length) {
    arms = arms.map((arm) => (arm.name === "sdostream-c" ? arm : { ...arm, name: `sdostream-c_${arm.name}` }));
    for (const token of baselines) arms.push({ name: token, algorithm: token });
  }
  if (!arms.length) arms = [{ name: "sdostream-c", algorithm: "sdostream-c" }];
  return arms.map((arm) => stampRepeat(params, arm));
}

function specIsRanged(field, spec, searchOn, params) {
  if (!searchOn) return false;
  if (!fieldActive(params, field.key)) return false;
  return !!spec.include;
}

let SCHEMA = null;

export function setSchema(schema) {
  SCHEMA = schema;
}

/** Search ranges only apply while the field's prerequisite holds. The stored mode stays. */
export function fieldActive(params, key) {
  if (SCHEMA) {
    const algo = (SCHEMA.algorithms || []).find((item) => item.name === (params.algorithm || "sdostream-c"));
    const flag = String(key || "").replaceAll("_", "-");
    const field = (algo?.fields || []).find((item) => item.name === flag);
    if (field?.depends_on) {
      const sampling = params.weighted_sampling !== false;
      const observe = params.weighted_observe === true;
      const score = params.outlier_score || "both";
      const labels = params.label_outliers !== false;
      const zeta = Number(params.zeta);
      if (field.depends_on === "weighted-sampling") return sampling;
      if (field.depends_on === "weighted-observe") return observe;
      if (field.depends_on === "zeta < 1") return !(zeta >= 1);
      if (field.depends_on === "relative score, or absolute with label-outliers") {
        return score !== "absolute" || labels;
      }
      if (field.depends_on === "not absolute") return score !== "absolute";
      if (field.depends_on === "absolute or both") return score !== "relative";
    }
  }
  const sampling = params.weighted_sampling !== false;
  const observe = params.weighted_observe === true;
  const score = params.outlier_score || "both";
  if (key === "neutral_ratio" || key === "max_weight" || key === "ratio_agg") return sampling;
  if (key === "observe_neutral_ratio" || key === "observe_max_weight" || key === "observe_ratio_agg") return observe;
  if (key === "sample_repair") return sampling;
  const relative = score === "relative" || score === "both";
  if (key === "outlier_ref_ratio") return relative;
  return true;
}

function specToken(field, spec, searchOn, params) {
  if (specIsRanged(field, spec, searchOn, params)) {
    if (params.search === "grid" || spec.mode === "list") {
      return String(spec.list || spec.value || "")
        .split(",")
        .map((part) => part.trim())
        .filter(Boolean)
        .join(",");
    }
    return `${spec.lo}:${spec.hi}`;
  }
  return spec.value;
}

export function flagArgs(params) {
  const searchOn =
    params.search === "random" || params.search === "tpe" || params.search === "de" || params.search === "grid";
  const args = [];
  if (params.task === "outlier") args.push("--task", "outlier");
  if (params.experiment) {
    args.push("--experiment", "--val-fraction", params.val_fraction || "0.5");
    args.push("--n-experiments", String(params.n_experiments || "1"));
    if (params.test_continue) args.push("--test-continue");
    if (String(params.test_score_offset || "").trim()) {
      args.push("--test-score-offset", String(params.test_score_offset).trim());
    }
    const arms = expandArms(params);
    const custom = arms.length > 1 || arms.some((arm) => arm.algorithm !== "sdostream-c" || Object.keys(arm).length > 2);
    if (custom) args.push("--experiment-spec", "out/.experiment-spec.json");
  }
  const algorithms = selectedAlgorithms(params);
  if (!params.experiment && algorithms[0] !== "sdostream-c" && algorithms[0] !== "sdostream") {
    args.push("--baseline", algorithms[0]);
  }
  if (searchOn) {
    args.push("--search", params.search);
    if (params.search !== "grid") args.push("--n-trials", params.n_trials);
    args.push("--search-seed", params.search_seed, "--metric", params.metric);
    if (params.search === "random" && params.sample === "sobol") args.push("--sample", "sobol");
    if (params.search === "tpe") {
      args.push(
        "--tpe-startup",
        params.tpe_startup,
        "--tpe-gamma",
        params.tpe_gamma,
        "--tpe-init",
        params.tpe_init,
        "--tpe-random",
        params.tpe_random
      );
    }
    if (params.search === "de") {
      args.push("--de-population", String(params.de_population || "20").trim());
    }
    if (params.search === "tpe" || params.search === "de") {
      const patience = String(params.stop_patience || "").trim();
      if (patience) {
        args.push("--stop-patience", patience);
        const delta = String(params.stop_min_delta || "").trim();
        if (delta && delta !== "0") args.push("--stop-min-delta", delta);
      }
      const window = String(params.stop_plateau_window || "").trim();
      const rel = String(params.stop_plateau_rel || "").trim();
      if (window && rel) {
        args.push("--stop-plateau-window", window, "--stop-plateau-rel", rel);
      }
      args.push("--repeat-prune", params.repeat_prune === false ? "false" : "true");
      args.push("--repeat-prune-after", String(params.repeat_prune_after || "2").trim() || "2");
    }
  }
  const logNames = [];
  if (algorithms.includes("sdostream-c") || algorithms.includes("sdostream")) {
    const fields =
      params.task === "outlier"
        ? SEARCH_FIELDS.filter((field) => !CLUSTER_FIELDS.some((item) => item.key === field.key))
        : SEARCH_FIELDS;
    for (const field of fields) {
      const spec = params.specs[field.key];
      args.push(`--${field.flag}`, specToken(field, spec, searchOn, params));
      if (
        specIsRanged(field, spec, searchOn, params) &&
        params.search !== "grid" &&
        spec.mode !== "list" &&
        spec.log
      ) {
        logNames.push(field.flag);
      }
    }
  }
  const fieldOwner = {};
  for (const field of DBSTREAM_FIELDS) fieldOwner[field.key] = "dbstream";
  for (const field of DENSTREAM_FIELDS) fieldOwner[field.key] = "denstream";
  for (const field of CLUSTREAM_FIELDS) fieldOwner[field.key] = "clustream";
  for (const field of BASELINE_FIELDS) {
    const owner = fieldOwner[field.key];
    if (!algorithms.includes(owner)) continue;
    const spec = params.specs[field.key];
    if (!spec) continue;
    const ranged = specIsRanged(field, spec, searchOn, params);
    if (field.omit && !ranged && !String(spec.value || "").trim()) continue;
    args.push(`--${field.flag}`, specToken(field, spec, searchOn, params));
    if (ranged && params.search !== "grid" && spec.mode !== "list" && spec.log) {
      logNames.push(field.flag);
    }
  }
  if (logNames.length) args.push("--log-scale", logNames.join(","));
  args.push(
    "--seed",
    params.seed,
    "--n-repeats",
    params.n_repeats,
    "--repeat-agg",
    params.repeat_agg || "penalized-median",
    "--window",
    params.window,
    "--horizon",
    params.horizon || "1000",
    "--cmm-horizon",
    params.cmm_horizon || "1000",
    "--outlier-fpr",
    params.outlier_fpr || "0.01",
    "--score-offset",
    params.score_offset,
    "--batch-mode",
    params.batch_mode,
    "--chunk-size",
    params.chunk_size
  );
  if (String(params.repeat_agg_param || "").trim()) {
    args.push("--repeat-agg-param", String(params.repeat_agg_param).trim());
  }
  const computeTs = params.compute_ts !== false;
  args.push("--compute-ts", computeTs ? "true" : "false");
  if (computeTs || (params.experiment && params.metric === "ts")) {
    if (String(params.ts_window || "").trim()) args.push("--ts-window", String(params.ts_window).trim());
    if (String(params.ts_neighbors || "").trim()) {
      args.push("--ts-neighbors", String(params.ts_neighbors).trim());
    }
    if (String(params.ts_sigma || "").trim()) args.push("--ts-sigma", String(params.ts_sigma).trim());
  }
  args.push("--weighted-sampling", params.weighted_sampling ? "true" : "false");
  args.push("--weighted-observe", params.weighted_observe ? "true" : "false");
  if (params.weighted_sampling !== false && params.sample_repair && params.sample_repair !== "full") {
    args.push("--sample-repair", params.sample_repair);
  }
  if (params.ratio_agg && params.ratio_agg !== "geometric-mean") {
    args.push("--ratio-agg", params.ratio_agg);
  }
  if (params.observe_ratio_agg && params.observe_ratio_agg !== "geometric-mean") {
    args.push("--observe-ratio-agg", params.observe_ratio_agg);
  }
  args.push("--outlier-ref-prob", params.outlier_ref_prob || "0.5");
  args.push("--absolute-outlier-agg", params.absolute_outlier_agg || "median");
  args.push("--relative-outlier-agg", params.relative_outlier_agg || "geometric-mean");
  args.push("--label-outliers", params.label_outliers === false ? "false" : "true");
  const fitWeights = params.weight_labels_by_fit !== false && (params.outlier_score || "both") !== "absolute";
  args.push("--weight-labels-by-fit", fitWeights ? "true" : "false");
  if (params.initial_points) args.push("--initial-points", params.initial_points);
  if (params.reverse_warmup) args.push("--reverse-warmup");
  if (params.viz) args.push("--viz");
  else if (params.no_viz) args.push("--no-viz");
  if (params.overwrite) args.push("--overwrite");
  if (params.archive) args.push("--archive");
  if (params.activate) args.push("--activate");
  if (params.trial_out != null && params.trial_out !== "") {
    args.push("--trial-out", String(params.trial_out));
  }
  return args;
}

export function commandsFor(targets, params, dataDir) {
  const head = ["cargo", "run", "--release", "--", "--data-dir", dataDir, "--out-dir", "out"];
  const flags = flagArgs(params);
  return targets.map((target) => {
    const cmd = head.concat(flags);
    if (target.kind === "glob") cmd.push("--glob", target.glob);
    else cmd.push("--file", target.file);
    return cmd;
  });
}

export function quoteArg(arg) {
  if (/^[A-Za-z0-9_./:=@+-]+$/.test(arg)) return arg;
  return `'${String(arg).replaceAll("'", "'\\''")}'`;
}

export function formatCommand(argv) {
  return argv.map(quoteArg).join(" ");
}

const AGG_OPTIONS = [
  ["geometric-mean", "geometric-mean"],
  ["mean", "mean"],
  ["median", "median"],
  ["min", "min"],
  ["max", "max"],
];

function textField(field) {
  return { ...field, kind: "text" };
}

function boolField(key, flag, depends_on = null) {
  return { key, label: flag, flag, kind: "bool", depends_on, integer: false, core: false };
}

function choiceField(key, flag, options, depends_on = null) {
  return { key, label: flag, flag, kind: "choice", options, depends_on, integer: false, core: false };
}

/** Fixed algorithm parameters for ParamEditor, grouped by topic. */
export function editorSections(algorithm) {
  if (algorithm === "dbstream") {
    return [{ title: "DBSTREAM", fields: DBSTREAM_FIELDS.map(textField) }];
  }
  if (algorithm === "denstream") {
    return [{ title: "DenStream", fields: DENSTREAM_FIELDS.map(textField) }];
  }
  if (algorithm === "clustream") {
    return [{ title: "CluStream", fields: CLUSTREAM_FIELDS.map(textField) }];
  }
  const cluster = algorithm !== "sdostream";
  const sections = [
    {
      title: "Observers",
      fields: [SDO_FIELDS[0], SDO_FIELDS[1], SDO_FIELDS[2]].map(textField),
    },
    { title: "Stream", fields: STREAM_FIELDS.map(textField) },
    {
      title: "Complementarity",
      fields: [
        boolField("weighted_sampling", "weighted-sampling"),
        textField(SDO_FIELDS[3]),
        textField(SDO_FIELDS[4]),
        choiceField("ratio_agg", "ratio-agg", AGG_OPTIONS, "weighted-sampling"),
        choiceField(
          "sample_repair",
          "sample-repair",
          [
            ["full", "full"],
            ["candidate", "candidate"],
            ["frozen", "frozen"],
          ],
          "weighted-sampling"
        ),
        boolField("weighted_observe", "weighted-observe"),
        textField(SDO_FIELDS[5]),
        textField(SDO_FIELDS[6]),
        choiceField("observe_ratio_agg", "observe-ratio-agg", AGG_OPTIONS, "weighted-observe"),
      ],
    },
    {
      title: "Outlier score",
      fields: [
        choiceField("outlier_score", "outlier-score", [
          ["both", "both"],
          ["absolute", "absolute"],
          ["relative", "relative"],
        ]),
        textField(OUTLIER_FIELDS[0]),
        { key: "outlier_ref_prob", label: "outlier-ref-prob", flag: "outlier-ref-prob", kind: "text", integer: false, core: false, depends_on: "outlier-ref-ratio" },
        choiceField("absolute_outlier_agg", "absolute-outlier-agg", AGG_OPTIONS, "absolute or both"),
        choiceField(
          "relative_outlier_agg",
          "relative-outlier-agg",
          AGG_OPTIONS,
          "relative score, or absolute with label-outliers"
        ),
        boolField("label_outliers", "label-outliers"),
        boolField("weight_labels_by_fit", "weight-labels-by-fit", "not absolute"),
      ],
    },
  ];
  if (cluster) {
    sections.push({ title: "Clustering", fields: CLUSTER_FIELDS.map(textField) });
  }
  return sections;
}

export function editorFields(algorithm) {
  return editorSections(algorithm).flatMap((section) => section.fields);
}

export function algorithmTask(algorithm) {
  return canonicalAlgorithm(algorithm) === "sdostream" ? "outlier" : "cluster";
}

function algorithmValueKeys(algorithm) {
  return editorFields(algorithm)
    .filter((field) => field.kind !== "bool" && field.kind !== "choice")
    .map((field) => field.key);
}

function algorithmSwitchKeys(algorithm) {
  return editorFields(algorithm)
    .filter((field) => field.kind === "bool" || field.kind === "choice")
    .map((field) => field.key);
}

function allAlgorithmKeys() {
  const keys = new Set();
  for (const [token] of ALGORITHMS) {
    for (const field of editorFields(token)) keys.add(field.key);
  }
  return keys;
}

const RUN_SPEC_KEYS = ["include", "mode", "lo", "hi", "list", "log"];

export function extractAlgorithmConfig(params, algorithm) {
  const token = canonicalAlgorithm(algorithm || params?.algorithm || "sdostream-c");
  const values = {};
  const switches = {};
  for (const key of algorithmValueKeys(token)) {
    values[key] = String(params?.specs?.[key]?.value ?? params?.[key] ?? "");
  }
  for (const field of editorFields(token)) {
    if (field.kind === "bool") {
      switches[field.key] = params?.[field.key] === true || params?.[field.key] === "true";
    } else if (field.kind === "choice") {
      switches[field.key] = params?.[field.key];
    }
  }
  return { algorithm: token, values, switches };
}

export function applyAlgorithmConfig(params, config) {
  const token = canonicalAlgorithm(config?.algorithm || "sdostream-c");
  const next = params;
  next.task = algorithmTask(token);
  if (next.experiment) {
    const picked = new Set(selectedAlgorithms({ ...next, task: next.task }));
    picked.add(token);
    next.algorithms = ALGORITHMS.map(([value]) => value).filter((value) => picked.has(value));
    if (!next.algorithms.length) next.algorithms = [token];
    next.algorithm = next.algorithms[0];
  } else {
    next.algorithm = token;
    next.algorithms = [token];
  }
  if (!next.specs || typeof next.specs !== "object") next.specs = specsFrom(next);
  for (const [key, value] of Object.entries(config?.values || {})) {
    if (!algorithmValueKeys(token).includes(key)) continue;
    if (next.specs[key]) next.specs[key].value = String(value);
    next[key] = String(value);
  }
  for (const [key, value] of Object.entries(config?.switches || {})) {
    if (!algorithmSwitchKeys(token).includes(key)) continue;
    next[key] = value;
  }
  return next;
}

export function stripSpecValues(specs) {
  const out = {};
  if (!specs || typeof specs !== "object") return out;
  for (const [key, spec] of Object.entries(specs)) {
    if (!spec || typeof spec !== "object") continue;
    const cleaned = {};
    for (const field of RUN_SPEC_KEYS) {
      if (spec[field] !== undefined) cleaned[field] = spec[field];
    }
    out[key] = cleaned;
  }
  return out;
}

export function extractRunParams(params) {
  const next = JSON.parse(JSON.stringify(params || {}));
  for (const key of allAlgorithmKeys()) delete next[key];
  if (next.specs) next.specs = stripSpecValues(next.specs);
  return next;
}

export function applyRunParams(current, runParams) {
  const next = JSON.parse(JSON.stringify(current || {}));
  const kept = {};
  for (const key of allAlgorithmKeys()) {
    if (current && key in current) kept[key] = current[key];
  }
  const keptSpecs = {};
  if (current?.specs && typeof current.specs === "object") {
    for (const [key, spec] of Object.entries(current.specs)) {
      if (spec && typeof spec === "object" && spec.value !== undefined) keptSpecs[key] = spec.value;
    }
  }
  const incoming = JSON.parse(JSON.stringify(runParams || {}));
  Object.assign(next, incoming);
  Object.assign(next, kept);
  if (!next.specs || typeof next.specs !== "object") next.specs = specsFrom(next);
  const runSpecs = incoming.specs && typeof incoming.specs === "object" ? incoming.specs : {};
  for (const key of Object.keys(next.specs)) {
    const dest = next.specs[key];
    const src = runSpecs[key];
    if (src && typeof src === "object") {
      for (const field of RUN_SPEC_KEYS) {
        if (src[field] !== undefined) dest[field] = src[field];
      }
    }
    if (keptSpecs[key] !== undefined) dest.value = keptSpecs[key];
  }
  return next;
}

export function splitLegacyParams(params) {
  return {
    run: extractRunParams(params),
    algorithms: ALGORITHMS.map(([token]) => extractAlgorithmConfig(params, token)),
  };
}

export function extractPareoRun(state) {
  return {
    file: state.file,
    scenario: state.scenario,
    objectives: JSON.parse(JSON.stringify(state.objectives || [])),
    study: JSON.parse(JSON.stringify(state.study || {})),
    specs: stripSpecValues(state.specs),
    form: extractRunParams(state.form || {}),
  };
}

export function applyPareoRun(state, run) {
  if (typeof run?.file === "string") state.file = run.file;
  if (typeof run?.scenario === "string") state.scenario = run.scenario;
  if (Array.isArray(run?.objectives) && run.objectives.length === 2) {
    state.objectives = JSON.parse(JSON.stringify(run.objectives));
  }
  if (run?.study && typeof run.study === "object") {
    state.study = { ...state.study, ...JSON.parse(JSON.stringify(run.study)) };
  }
  if (run?.specs && typeof run.specs === "object") {
    for (const [key, spec] of Object.entries(run.specs)) {
      if (!state.specs[key] || !spec || typeof spec !== "object") continue;
      for (const field of RUN_SPEC_KEYS) {
        if (spec[field] !== undefined) state.specs[key][field] = spec[field];
      }
    }
  }
  if (run?.form && typeof run.form === "object") {
    const kept = extractAlgorithmConfig({ ...state.form, specs: state.specs }, "sdostream-c");
    const packed = applyRunParams({ ...state.form, specs: state.specs }, { ...run.form, specs: undefined });
    applyAlgorithmConfig(packed, kept);
    packed.specs = state.specs;
    state.form = packed;
  }
  return state;
}

export function applyPareoAlgorithm(state, config) {
  const packed = { ...(state.form || {}), specs: state.specs };
  applyAlgorithmConfig(packed, { ...config, algorithm: "sdostream-c" });
  state.form = packed;
  state.specs = packed.specs;
  return state;
}

export function algorithmConfigFromParamsJson(raw) {
  let packed = {};
  if (raw && typeof raw === "object" && !Array.isArray(raw)) packed = raw;
  else if (typeof raw === "string" && raw.trim()) {
    try {
      const parsed = JSON.parse(raw);
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) packed = parsed;
    } catch {
      packed = {};
    }
  }
  const values = {};
  const switches = {};
  const allowedValues = new Set(algorithmValueKeys("sdostream-c"));
  const allowedSwitches = new Set(algorithmSwitchKeys("sdostream-c"));
  for (const [key, value] of Object.entries(packed)) {
    const field = key.replaceAll("-", "_");
    if (value == null || typeof value === "object") continue;
    if (allowedValues.has(field)) values[field] = String(value);
    else if (allowedSwitches.has(field)) switches[field] = value;
  }
  return { algorithm: "sdostream-c", values, switches };
}
