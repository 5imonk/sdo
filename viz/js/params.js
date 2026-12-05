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
  e: "3",
  seed: "0",
  n_repeats: "1",
  window: "1000",
  score_offset: "0",
  chunk_size: "16",
  batch_mode: "parallel",
  weighted_sampling: true,
  weighted_observe: false,
  sample_repair: "full",
  ratio_agg: "geometric-mean",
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
  no_viz: false,
  viz: false,
  overwrite: false,
  archive: false,
  activate: false,
  trial_out: null,
  search: "off",
  n_trials: "20",
  search_seed: "0",
  metric: "ari",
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

export const CORE = SEARCH_FIELDS.filter((item) => item.core);
export const ADVANCED = SEARCH_FIELDS.filter((item) => !item.core);

export const TRIAL_FIELDS = [
  ["seed", "seed"],
  ["n_repeats", "n-repeats"],
  ["window", "window"],
  ["score_offset", "score-offset"],
];

/** Short description shown when the technical name is hovered. */
export const HELP = {
  k: "Anzahl der Beobachter.",
  x: "Größe der aktiven Menge je Beobachter.",
  rho: "Dichteparameter der Stichprobe.",
  "neutral-ratio": "Gewicht des neutralen Komplements. Wirkt nur bei weighted-sampling oder weighted-observe.",
  "max-weight": "Obergrenze der Komplementärgewichte. Wirkt nur bei weighted-sampling oder weighted-observe.",
  t: "Fading-Horizont. Das Vergessen ist exp(-1/t).",
  "target-sampling-rate": "Angestrebter Anteil der Punkte, die in die Stichprobe kommen.",
  "outlier-ref-ratio": "Skala der relativen Outlier-Referenz, γ = artanh(outlier-ref-prob) / ratio. Muss > 0 sein. Wird auch bei Score absolute gesucht, wenn label-outliers an ist.",
  chi: "Kante eines Clusters: Punkte innerhalb chi gelten als verbunden.",
  zeta: "Weicher Übergang der Clusterkante. Bei zeta = 1 bleibt die Kante auf chi, chi-buffer ändert dann nichts.",
  e: "Anzahl der nächsten Nachbarn, die eine Clusterkante stützen.",
  "chi-buffer": "Zusätzliche Nachbarn über chi. Ein Wert in (0, 1) ist ein Anteil, eine ganze Zahl eine Anzahl. Die Suche erlaubt nur den Anteil.",
  seed: "Startwert der Modell-Seeds. Wiederholungen nutzen seed, seed+1, …",
  "n-repeats": "Wie oft dieselben Parameter mit aufeinanderfolgenden Seeds laufen.",
  window: "Länge des Fensters für die zusätzlichen ARI/NMI/Purity der letzten Punkte und für den sichtbaren Schwanz im Scatter.",
  "score-offset": "So viele Punkte am Anfang zählen nicht in den gemeldeten Score. Das Modell sieht sie trotzdem.",
  "chunk-size": "Punkte je Batch. Nur bei batch-mode parallel.",
  "n-trials": "Anzahl der Ziehungen in der Suche.",
  "search-seed": "Seed der Suchziehung, nicht der Modell-Seed.",
  "weighted-sampling": "Zieht die Stichprobe mit den Komplementärgewichten.",
  "weighted-observe": "Wichtet die Beobachtung mit denselben Gewichten, ohne die Stichprobe zu ändern.",
  "sample-repair": "Wie die Stichprobe nach einem Ersatz repariert wird. Nur bei weighted-sampling; sonst bleibt Full.",
  "ratio-agg": "Aggregator der Komplementärverhältnisse. Nur bei weighted-sampling oder weighted-observe.",
  "absolute-outlier-agg": "Aggregator des absoluten Outlier-Scores. Nur bei outlier-score absolute oder both.",
  "relative-outlier-agg": "Aggregator des relativen Outlier-Scores. Auch bei absolute, wenn label-outliers an ist.",
  "outlier-ref-prob": "Referenzwahrscheinlichkeit in (0, 1). Bleibt bei der Suche fest.",
  "outlier-score": "Welcher Outlier-Score berechnet wird: both, absolute oder relative.",
  "label-outliers": "Markiert Ausreißer als eigene Labels und erzwingt dafür den relativen Score.",
  "weight-labels-by-fit": "Wichtet Labels mit dem Fit. Bei outlier-score absolute wird das ignoriert und als false geschickt.",
  "reverse-warmup": "Zählt den Warmup vom Ende des Stroms statt vom Anfang.",
  "batch-mode": "parallel verarbeitet chunk-size Punkte je Schritt, incremental einen.",
  metric: "Kennzahl, nach der die Suche sortiert.",
  search: "aus ist ein einzelner Lauf. random und tpe suchen über die angehakten Bereiche.",
  viz: "viz schreibt den Scatter. no-viz lässt ihn weg. Bei einer Suche ist no-viz fest.",
};

export function specsFrom(values) {
  const specs = {};
  for (const field of SEARCH_FIELDS) {
    specs[field.key] = {
      include: field.core,
      mode: "fixed",
      value: String(values[field.key]),
      lo: "",
      hi: "",
      log: false,
    };
  }
  return specs;
}

export function cloneParams(values) {
  return { ...values, specs: specsFrom(values) };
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
  if (key === "neutral_ratio" || key === "max_weight") return sampling || observe;
  if (key === "outlier_ref_ratio") return score === "relative" || score === "both" || labels;
  return true;
}

function specToken(field, spec, searchOn, params) {
  if (specIsRanged(field, spec, searchOn, params)) return `${spec.lo}:${spec.hi}`;
  return spec.value;
}

export function flagArgs(params) {
  const searchOn = params.search === "random" || params.search === "tpe";
  const args = [];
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
  }
  const logNames = [];
  for (const field of SEARCH_FIELDS) {
    const spec = params.specs[field.key];
    args.push(`--${field.flag}`, specToken(field, spec, searchOn, params));
    if (specIsRanged(field, spec, searchOn, params) && spec.log && !field.integer) {
      logNames.push(field.flag);
    }
  }
  if (logNames.length) args.push("--log-scale", logNames.join(","));
  args.push(
    "--seed",
    params.seed,
    "--n-repeats",
    params.n_repeats,
    "--window",
    params.window,
    "--score-offset",
    params.score_offset,
    "--batch-mode",
    params.batch_mode,
    "--chunk-size",
    params.chunk_size
  );
  args.push("--weighted-sampling", params.weighted_sampling ? "true" : "false");
  args.push("--weighted-observe", params.weighted_observe ? "true" : "false");
  if (params.weighted_sampling !== false && params.sample_repair && params.sample_repair !== "full") {
    args.push("--sample-repair", params.sample_repair);
  }
  if (params.ratio_agg && params.ratio_agg !== "geometric-mean") {
    args.push("--ratio-agg", params.ratio_agg);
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
