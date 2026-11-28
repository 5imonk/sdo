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
  window: "1000",
  chunk_size: "16",
  batch_mode: "parallel",
  no_weighted_sampling: false,
  weighted_observe: false,
  no_importance_weighted: false,
  reverse_warmup: false,
  no_viz: false,
};

/** Protocol of the 8 Nov 2026 summaries (absolute χ, not the CLI default 0.15). */
export const PRESET_NOV8 = {
  ...DEFAULTS,
  k: "80",
  t: "200",
  chi: "15",
};

export const NUMBER_FIELDS = [
  ["k", "k"],
  ["x", "x"],
  ["t", "t"],
  ["chi", "chi"],
  ["zeta", "zeta"],
  ["rho", "rho"],
  ["target_sampling_rate", "rate"],
  ["neutral_ratio", "neutral"],
  ["max_weight", "max w"],
  ["e", "e"],
  ["seed", "seed"],
  ["window", "window"],
  ["chunk_size", "chunk"],
];

export function flagArgs(params) {
  const args = [
    "--k",
    params.k,
    "--x",
    params.x,
    "--t",
    params.t,
    "--chi",
    params.chi,
    "--zeta",
    params.zeta,
    "--rho",
    params.rho,
    "--target-sampling-rate",
    params.target_sampling_rate,
    "--neutral-ratio",
    params.neutral_ratio,
    "--max-weight",
    params.max_weight,
    "--e",
    params.e,
    "--seed",
    params.seed,
    "--window",
    params.window,
    "--batch-mode",
    params.batch_mode,
    "--chunk-size",
    params.chunk_size,
  ];
  if (params.no_importance_weighted) {
    args.push("--no-importance-weighted");
  } else {
    if (params.no_weighted_sampling) args.push("--no-weighted-sampling");
    if (params.weighted_observe) args.push("--weighted-observe");
  }
  if (params.reverse_warmup) args.push("--reverse-warmup");
  if (params.no_viz) args.push("--no-viz");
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
