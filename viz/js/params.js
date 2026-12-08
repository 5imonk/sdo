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
  experiment: false,
  n_experiments: "1",
  val_fraction: "0.5",
  test_continue: false,
  test_score_offset: "",
  test_compute_ts: true,
  arm_flags: {},
  algorithm: "sdo",
  algorithms: ["sdo"],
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
  ["sdo", "SDO"],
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

export function selectedAlgorithms(params) {
  const known = new Set(ALGORITHMS.map(([token]) => token));
  if (params.experiment) {
    const picked = (Array.isArray(params.algorithms) ? params.algorithms : ["sdo"]).filter((token) => known.has(token));
    return picked.length ? picked : ["sdo"];
  }
  const one = params.algorithm || "sdo";
  return known.has(one) ? [one] : ["sdo"];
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
  ["chi_buffer", "buffer"],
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

/** Trial values override the shared replay metadata of the report. */
export function paramLine(trial, replay, sep = " · ") {
  const source = { ...(replay || {}), ...(trial || {}) };
  const baseline = BASELINE_DISPLAY.filter(([key]) => {
    const val = source[key];
    return val != null && val !== "";
  });
  const shown = new Set(baseline.map(([key]) => key));
  const dropSdo = source.algorithm && source.algorithm !== "sdo";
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
  ["score_offset", "score-offset"],
];

/** Short description shown when the technical name is hovered. */
export const HELP = {
  k: "Anzahl der Observer. floor(rho·k) davon bleiben idle, der Rest ist aktiv.",
  x: "Aktive Nachbarn für den Dichte-Cutoff: Distanz zum x-ten aktiven Nachbarn. Muss zwischen 1 und der Zahl aktiver Observer liegen.",
  rho: "Anteil idle Observer, in [0, 1). Aktiv sind k − floor(rho·k).",
  "neutral-ratio": "Dichteverhältnis r der Sampling-Kurve, bei dem w(p) = 1 ist. Nur bei weighted-sampling.",
  "max-weight": "Obergrenze von w(p). Dünne Regionen nähern sich diesem Wert. Nur bei weighted-sampling.",
  "observe-neutral-ratio": "Dichteverhältnis r der Observe-Kurve, bei dem w(o) = 1 ist. Nur bei weighted-observe.",
  "observe-max-weight": "Obergrenze von w(o). Dünne Regionen nähern sich diesem Wert. Nur bei weighted-observe.",
  t: "Gedächtnislänge. Beobachtungen verblassen mit exp(−1/t).",
  "target-sampling-rate": "Erwartete neue Samples je Zeiteinheit. Bei Zeit gleich Zeilenindex ungefähr der Anteil, der in die Stichprobe kommt.",
  "outlier-ref-ratio": "Vielfaches des Active-x-Cutoffs, an dem der relative Score outlier-ref-prob erreicht. Muss > 0 sein. Auch bei absolute, wenn label-outliers an ist.",
  chi: "Rang der Clusterkante. Ein Anteil in (0, 1] wird max(3, floor(chi·k)), eine ganze Zahl ≥ 3 ist der Rang selbst.",
  zeta: "Mischung der Kante: zeta · eigener Cutoff plus (1 − zeta) · Median der Nachbar-Cutoffs. Bei 1 entfällt der chi-buffer.",
  e: "Mindestgröße einer Zusammenhangskomponente, damit sie ein Cluster wird.",
  "chi-buffer": "Extra-Ränge über chi, nur als Kandidaten für Kanten. (0, 1) ist ein Anteil von chi, eine ganze Zahl ≥ 0 eine Anzahl. Bei zeta = 1 wirkungslos. Die Suche nutzt nur den Anteil.",
  seed: "Modell-Seed des ersten Laufs. Weitere Wiederholungen nehmen seed+1, seed+2, …",
  "n-repeats": "Wie oft dieselben Parameter laufen. Die Kennzahl des Trials ist der Median.",
  window: "Letzte so viele bewertete Punkte für die zusätzlichen ARI, NMI und Purity und für den Schwanz im Scatter. 0 schaltet das Fenster aus.",
  "score-offset": "So viele Punkte am Anfang zählen nicht in ARI, NMI, Purity und TS. Das Modell sieht sie.",
  "compute-ts": "Berechnet den Temporal Silhouette nach jedem Lauf. Aus spart oft viel Zeit; TS bleibt dann leer. Mit Metrik ts muss das an sein.",
  "test-compute-ts": "Temporal Silhouette im Testschritt. Aus lässt die TS-Spalte leer.",
  "ts-window": "Fenster des gleitenden zeitlichen Schwerpunkts für den Temporal Silhouette. Default 100.",
  "ts-neighbors": "Zeitlich nächste Punkte anderer Cluster für den Temporal Silhouette. Default 1000. Größere Werte werden schnell teuer.",
  "ts-sigma": "Gewicht der Ankunftsstrafe im Temporal Silhouette. Default 1.",
  "chunk-size": "Punkte je Schritt bei batch-mode parallel. Die erste Abfrage eines Chunks sieht den Modellstand am Chunk-Anfang.",
  "n-trials": "Anzahl abgeschlossener Suchläufe.",
  "search-seed": "Zufall der Ziehung bei random, TPE und DE. Nicht der Modell-Seed.",
  "weighted-sampling": "Zieht Samples mit Gewicht w(p): dünne Regionen eher, dichte seltener.",
  "weighted-observe": "Zählt einen Treffer mit w(o) statt mit 1. Die Stichprobe bleibt ungewichtet.",
  "sample-repair": "Aktualisierung von w(p) nach einem Ersatz im Batch: full jedes Mal, candidate nur beim Sieger, frozen nie. Nur bei weighted-sampling.",
  "ratio-agg": "Fasst die Nachbarverhältnisse d/cutoff zum Sampling-Dichteverhältnis r zusammen. Nur bei weighted-sampling.",
  "observe-ratio-agg": "Fasst die Nachbarverhältnisse d/cutoff zum Observe-Dichteverhältnis r zusammen. Nur bei weighted-observe.",
  "absolute-outlier-agg": "Fasst die Nachbardistanzen zum absoluten Score. Median braucht die Hälfte der Nachbarn, die übrigen Aggregatoren alle x.",
  "relative-outlier-agg": "Fasst d/cutoff für den relativen Score. Auch bei absolute, wenn label-outliers an ist.",
  "outlier-ref-prob": "Relativer Score am Bezugspunkt outlier-ref-ratio. Liegt in (0, 1) und bleibt in der Suche fest.",
  "outlier-score": "both schreibt Distanz und relativen Score, absolute nur die Distanz, relative nur den skalierten Score.",
  "label-outliers": "Setzt das Label auf Ausreißer, wenn der relative Score über 0,5 liegt. Dafür wird er auch im Modus absolute berechnet.",
  "weight-labels-by-fit": "Gewichtet die Label-Stimme eines Observers mit 1 minus seinem relativen Score. Im Modus absolute bleibt das aus.",
  "reverse-warmup": "Lernt den Strom einmal rückwärts, dann vorwärts auf dem warmen Modell. Die Kennzahlen kommen vom Vorwärtslauf.",
  "batch-mode": "incremental verarbeitet einen Punkt, parallel einen Chunk der Größe chunk-size.",
  metric: "ARI, NMI, Purity, TS, ROC oder AP, nach der die Suche sortiert. Bei Wiederholungen der Median über die Dateien eines Seeds.",
  search: "Ziehung: random, tpe oder de. Ob gesucht wird, steht unter Lauf.",
  "run-kind": "Einzellauf nutzt die festen Werte. Suche öffnet die Bereiche der markierten Parameter. Ein Experiment sucht auf dem vorderen Stromstück und bewertet das beste Set auf dem Rest.",
  algorithm: "Verfahren dieses Laufs. Im Experiment können mehrere gleichzeitig Arme sein.",
  "clustering-threshold": "DBSTREAM-Radius. Suche vorbelegt mit 0.1 bis 3.",
  "fading-factor": "DBSTREAM-Verblassen. Suche vorbelegt mit 0.01 bis 0.5.",
  "cleanup-interval": "DBSTREAM räumt alle so viele Punkte auf. Fest 10.",
  "intersection-factor": "DBSTREAM-Kante im Dichtegraphen. Suche 0.1 bis 0.9.",
  "minimum-weight": "DBSTREAM-Mindestgewicht eines starken Leaders. Suche 0.1 bis 0.9.",
  "decaying-factor": "DenStream-Zerfall. Suche 0.1 bis 0.9.",
  beta: "DenStream-Verhältnis Ausreißer zu Kern. beta · mu muss größer als 1 sein. Suche 0.1 bis 0.9.",
  epsilon: "DenStream-Radius. Suche 0.01 bis 0.3.",
  mu: "DenStream-Gewicht einer dichten Nachbarschaft. Fest 20.",
  "stream-speed": "DenStream-Punkte je Zeitschritt. Fest 10.",
  "n-samples-init": "DenStream-Punkte vor dem ersten Dichtepass. Fest 40.",
  "micro-cluster-r-factor": "CluStream-Radiusfaktor. Suche 1.5 bis 4.",
  halflife: "CluStream-Halbwertszeit der Makrocluster. Suche 0.1 bis 0.9.",
  sigma: "CluStream-Streuung der Startzentren. Suche 0.1 bis 5.",
  "clu-mu": "CluStream-Mittel der Startzentren. Suche 0 bis 1.",
  "time-gap": "CluStream-Schritte zwischen Makro-Neuberechnungen. Fest 10.",
  "time-window": "CluStream-Horizont. Leer ist je Datei ein Quantil von 10 bis 0.1·n. Eine Zahl oder ein Intervall ist absolut.",
  "max-micro-clusters": "CluStream-Microcluster. Leer ist je Datei ein Quantil von 5κ bis 20κ. Eine Zahl oder ein Intervall ist absolut.",
  "n-macro-clusters": "CluStream-Makrocluster. Leer folgt κ, der Zahl der Ground-Truth-Cluster ohne Rauschen.",
  "val-fraction": "Anteil der vorderen Zeilen für die Hyperparameter-Suche. Der Rest ist der Test.",
  "test-continue": "Das Testmodell lernt erst die Validation und läuft dann weiter. Sonst startet der Test frisch, nur mit den gefundenen Hyperparametern.",
  "repeat-agg": "Wie die Wiederholungen zur KPI werden.",
  "repeat-agg-param": "Stärke des gewählten Operators. Leer lässt seinen Default.",
  "test-score-offset": "Punkte am Anfang des Teststücks, die nicht in die Test-KPI eingehen. Leer übernimmt den Validierungs-Offset.",
  sample: "uniform zieht unabhängig, sobol legt die Punkte gleichmäßiger in den Suchraum.",
  "tpe-startup": "Abgeschlossene Trials, bevor TPE modellbasiert vorschlägt.",
  "tpe-gamma": "Anteil der besten Trials, den TPE als gut behandelt. Größer sucht breiter.",
  "tpe-init": "Startphase gleichverteilt oder mit derselben Sobol-Folge wie sample sobol.",
  "tpe-random": "Wahrscheinlichkeit eines gleichverteilten Vorschlags, nachdem die Startphase vorbei ist.",
  "de-population": "Größe der DE-Population. So viele Trials füllen sie, danach ersetzt ein besserer Punkt einen schlechteren.",
  "stop-patience": "Abbruch, wenn der beste KPI seit so vielen abgeschlossenen Trials nicht mehr um stop-min-delta steigt. n-trials bleibt das Maximum. Leer lässt die Regel aus.",
  "stop-min-delta": "Mindestzuwachs der KPI, der die Patience zurücksetzt. 0 zählt jede Verbesserung.",
  "stop-plateau-window": "Fenster abgeschlossener Trials für das relative Plateau. Zusammen mit stop-plateau-rel. Leer lässt die Regel aus.",
  "stop-plateau-rel": "Abbruch, wenn der relative Zuwachs des bisherigen Besten über das Fenster darunter liegt. 0.01 ist ein Prozent.",
  viz: "viz schreibt den Scatter, no-viz lässt ihn weg. Eine Suche schreibt keinen Scatter.",
};

export function specsFrom(values) {
  const specs = {};
  for (const field of [...SEARCH_FIELDS, ...BASELINE_FIELDS]) {
    const preset = BASELINE_PRESET[field.key];
    specs[field.key] = {
      include: field.core,
      mode: field.core ? "range" : "fixed",
      value: preset ? preset.value : String(values[field.key] ?? ""),
      lo: preset?.lo || "",
      hi: preset?.hi || "",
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
  "penalized-median": "Median minus λ mal der Lücke zum schlechtesten Seed. λ = 0 ist der Median, Default 0.",
  "mean-std": "Mittelwert minus λ mal der Stichproben-Standardabweichung. λ = 0 ist der Mittelwert, Default 0.5.",
  cvar: "Mittel der schlechtesten ceil(α · n) Seeds. Default α = 0.25.",
  "lower-bound": "Mittelwert minus t · s / sqrt(n). t = 0 ist der Mittelwert, Default 1.",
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
  { key: "weighted_sampling", short: "sampling", levels: [["true", "an"], ["false", "aus"]], bool: true },
  { key: "weighted_observe", short: "observe", levels: [["true", "an"], ["false", "aus"]], bool: true },
  { key: "sample_repair", short: "repair", levels: [["full", "full"], ["candidate", "candidate"], ["frozen", "frozen"]] },
  { key: "ratio_agg", short: "ratio", levels: [["geometric-mean", "geometric-mean"], ["mean", "mean"], ["median", "median"], ["min", "min"], ["max", "max"]] },
  { key: "observe_ratio_agg", short: "ratio_o", levels: [["geometric-mean", "geometric-mean"], ["mean", "mean"], ["median", "median"], ["min", "min"], ["max", "max"]] },
  { key: "absolute_outlier_agg", short: "abs", levels: [["geometric-mean", "geometric-mean"], ["mean", "mean"], ["median", "median"], ["min", "min"], ["max", "max"]] },
  { key: "relative_outlier_agg", short: "rel", levels: [["geometric-mean", "geometric-mean"], ["mean", "mean"], ["median", "median"], ["min", "min"], ["max", "max"]] },
  { key: "label_outliers", short: "labels", levels: [["true", "an"], ["false", "aus"]], bool: true },
  { key: "weight_labels_by_fit", short: "fit", levels: [["true", "an"], ["false", "aus"]], bool: true },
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
    const only = { name: "sdo", algorithm: "sdo" };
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
    const arm = { name, algorithm: "sdo", ...combo };
    for (const key of Object.keys(fixed)) {
      if (!(key in arm)) arm[key] = armValue(fixed[key].field, fixed[key].token);
    }
    return arm;
  });
}

/** SDO forks, plus one arm per selected baseline. Forks do not multiply baselines. */
export function expandArms(params) {
  const chosen = selectedAlgorithms(params);
  const baselines = chosen.filter((token) => token !== "sdo");
  let arms = chosen.includes("sdo") ? sdoArms(params) : [];
  if (baselines.length) {
    arms = arms.map((arm) => (arm.name === "sdo" ? arm : { ...arm, name: `sdo_${arm.name}` }));
    for (const token of baselines) arms.push({ name: token, algorithm: token });
  }
  if (!arms.length) arms = [{ name: "sdo", algorithm: "sdo" }];
  return arms.map((arm) => stampRepeat(params, arm));
}

function specIsRanged(field, spec, searchOn, params) {
  if (!searchOn) return false;
  if (!fieldActive(params, field.key)) return false;
  return !!spec.include;
}

/** Search ranges only apply while the field's prerequisite holds. The stored mode stays. */
export function fieldActive(params, key) {
  const sampling = params.weighted_sampling !== false;
  const observe = params.weighted_observe === true;
  const score = params.outlier_score || "both";
  const labels = params.label_outliers !== false;
  if (key === "neutral_ratio" || key === "max_weight") return sampling;
  if (key === "observe_neutral_ratio" || key === "observe_max_weight") return observe;
  if (key === "outlier_ref_ratio") return score === "relative" || score === "both" || labels;
  return true;
}

function specToken(field, spec, searchOn, params) {
  if (specIsRanged(field, spec, searchOn, params)) {
    if (spec.mode === "list") {
      return String(spec.list || "")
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
  const searchOn = params.search === "random" || params.search === "tpe" || params.search === "de";
  const args = [];
  if (params.experiment) {
    args.push("--experiment", "--val-fraction", params.val_fraction || "0.5");
    args.push("--n-experiments", String(params.n_experiments || "1"));
    if (params.test_continue) args.push("--test-continue");
    if (String(params.test_score_offset || "").trim()) {
      args.push("--test-score-offset", String(params.test_score_offset).trim());
    }
    args.push("--test-compute-ts", params.test_compute_ts !== false ? "true" : "false");
    const arms = expandArms(params);
    const custom = arms.length > 1 || arms.some((arm) => arm.algorithm !== "sdo" || Object.keys(arm).length > 2);
    if (custom) args.push("--experiment-spec", "out/.experiment-spec.json");
  }
  const algorithms = selectedAlgorithms(params);
  if (!params.experiment && algorithms[0] !== "sdo") args.push("--baseline", algorithms[0]);
  if (searchOn) {
    args.push(
      "--search",
      params.search,
      "--n-trials",
      params.n_trials,
      "--search-seed",
      params.search_seed,
      "--metric",
      params.metric
    );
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
    }
  }
  const logNames = [];
  if (algorithms.includes("sdo")) {
    for (const field of SEARCH_FIELDS) {
      const spec = params.specs[field.key];
      args.push(`--${field.flag}`, specToken(field, spec, searchOn, params));
      if (
        specIsRanged(field, spec, searchOn, params) &&
        spec.mode !== "list" &&
        spec.log &&
        !field.integer
      ) {
        logNames.push(field.flag);
      }
    }
  }
  if (logNames.length) args.push("--log-scale", logNames.join(","));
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
  }
  args.push(
    "--seed",
    params.seed,
    "--n-repeats",
    params.n_repeats,
    "--repeat-agg",
    params.repeat_agg || "penalized-median",
    "--window",
    params.window,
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
  if (computeTs || (params.experiment && params.test_compute_ts !== false)) {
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
