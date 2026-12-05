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
  const bits = [];
  for (const [key, label] of PARAM_DISPLAY) {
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
  "neutral-ratio": "Dichteverhältnis r, bei dem das Komplementärgewicht w = 1 ist. Nur bei weighted-sampling oder weighted-observe.",
  "max-weight": "Obergrenze von w. Dünne Regionen nähern sich diesem Wert. Nur wenn eine der beiden Gewichtungen an ist.",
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
  "ts-window": "Fenster des gleitenden zeitlichen Schwerpunkts für den Temporal Silhouette. Default 100.",
  "ts-neighbors": "Zeitlich nächste Punkte anderer Cluster für den Temporal Silhouette. Default 1000.",
  "ts-sigma": "Gewicht der Ankunftsstrafe im Temporal Silhouette. Default 1.",
  "chunk-size": "Punkte je Schritt bei batch-mode parallel. Die erste Abfrage eines Chunks sieht den Modellstand am Chunk-Anfang.",
  "n-trials": "Anzahl abgeschlossener Suchläufe.",
  "search-seed": "Zufall der Ziehung bei random, TPE und DE. Nicht der Modell-Seed.",
  "weighted-sampling": "Zieht Samples mit Gewicht w(p): dünne Regionen eher, dichte seltener.",
  "weighted-observe": "Zählt einen Treffer mit w(o) statt mit 1. Die Stichprobe bleibt ungewichtet.",
  "sample-repair": "Aktualisierung von w(p) nach einem Ersatz im Batch: full jedes Mal, candidate nur beim Sieger, frozen nie. Nur bei weighted-sampling.",
  "ratio-agg": "Fasst die Nachbarverhältnisse d/cutoff zum Dichteverhältnis r zusammen. Nur wenn sampling oder observe gewichtet ist.",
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
  "run-kind": "Einzellauf nutzt die festen Werte. Suche öffnet die Bereiche der markierten Parameter.",
  sample: "uniform zieht unabhängig, sobol legt die Punkte gleichmäßiger in den Suchraum.",
  "tpe-startup": "Abgeschlossene Trials, bevor TPE modellbasiert vorschlägt.",
  "tpe-gamma": "Anteil der besten Trials, den TPE als gut behandelt. Größer sucht breiter.",
  "tpe-init": "Startphase gleichverteilt oder mit derselben Sobol-Folge wie sample sobol.",
  "tpe-random": "Wahrscheinlichkeit eines gleichverteilten Vorschlags, nachdem die Startphase vorbei ist.",
  "de-population": "Größe der DE-Population. So viele Trials füllen sie, danach ersetzt ein besserer Punkt einen schlechteren.",
  viz: "viz schreibt den Scatter, no-viz lässt ihn weg. Eine Suche schreibt keinen Scatter.",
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
  const searchOn = params.search === "random" || params.search === "tpe" || params.search === "de";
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
