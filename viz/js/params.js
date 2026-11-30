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

export const CORE = [
  { key: "k", label: "k", integer: true, flag: "k", core: true },
  { key: "x", label: "x", integer: true, flag: "x", core: true },
  { key: "t", label: "t", integer: false, flag: "t", core: true },
  { key: "chi", label: "chi", integer: false, flag: "chi", core: true },
  { key: "zeta", label: "zeta", integer: false, flag: "zeta", core: true },
  { key: "rho", label: "rho", integer: false, flag: "rho", core: true },
  {
    key: "target_sampling_rate",
    label: "rate",
    integer: false,
    flag: "target-sampling-rate",
    core: true,
  },
];

export const ADVANCED = [
  {
    key: "neutral_ratio",
    label: "neutral",
    integer: false,
    flag: "neutral-ratio",
    core: false,
  },
  {
    key: "max_weight",
    label: "max w",
    integer: false,
    flag: "max-weight",
    core: false,
  },
  { key: "e", label: "e", integer: true, flag: "e", core: false },
];

export const SEARCH_FIELDS = [...CORE, ...ADVANCED];

export const TRIAL_FIELDS = [
  ["seed", "seed"],
  ["n_repeats", "Wiederholungen"],
  ["window", "window"],
  ["score_offset", "offset"],
];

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

function specIsRanged(field, spec, searchOn) {
  if (!searchOn) return false;
  if (!field.core && !spec.include) return false;
  return spec.mode === "range";
}

function specToken(field, spec, searchOn) {
  if (specIsRanged(field, spec, searchOn)) return `${spec.lo}:${spec.hi}`;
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
    args.push(`--${field.flag}`, specToken(field, spec, searchOn));
    if (specIsRanged(field, spec, searchOn) && spec.log && !field.integer) {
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
  if (params.sample_repair && params.sample_repair !== "full") {
    args.push("--sample-repair", params.sample_repair);
  }
  if (params.ratio_agg && params.ratio_agg !== "geometric-mean") {
    args.push("--ratio-agg", params.ratio_agg);
  }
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
