// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { el } from "../charts.js";
import { askDelete, askOverwrite, askPresetName, askWorkflowDispatch, showGithubCommands } from "../dialog.js";
import { mountLogDock, unmountLogDock } from "../logdock.js";
import { EVAL_MODES, viewTitle } from "../modes.js";
import {
  DEFAULTS,
  HELP,
  SEARCH_FIELDS,
  editorFields,
  fillIncludedRanges,
  rangeIsOpen,
  specsFrom,
  extractAlgorithmConfig,
  extractPareoRun,
  applyPareoRun,
  applyPareoAlgorithm,
} from "../params.js";
import {
  configBar,
  fillPick,
  listRunPresets,
  listAlgoPresets,
  readRunPreset,
  readAlgoPreset,
  writePreset,
  deletePreset as deleteNamedPreset,
} from "../presets.js";
import { mountDatasetPicker } from "../dataset-picker.js";
import { mountAddList } from "../add-list.js";
import { openParamEditor, parameterLine } from "../param-editor.js";
import { coreOffer, loadSchema } from "../schema.js";

const PRESET_NAME = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;
const CLUSTER_KPIS = [
  ["h_ami", "h-AMI"],
  ["h_ari", "h-ARI"],
  ["h_nmi", "h-NMI"],
  ["h_purity", "h-Purity"],
  ["h_v_measure", "h-V-measure"],
  ["h_macro_f1", "h-Macro-F1"],
  ["h_cmm", "h-CMM"],
  ["ami", "AMI"],
  ["ari", "ARI"],
  ["nmi", "NMI"],
  ["purity", "Purity"],
  ["v_measure", "V-measure"],
  ["macro_f1", "Macro-F1"],
  ["cmm", "CMM"],
  ["elapsed_s", "elapsed_s"],
  ["k", "k"],
  ["target_sampling_rate", "rate"],
];
const MIN_OBJECTIVES = new Set(["elapsed_s", "k", "target_sampling_rate"]);
const SEARCH_KEYS = new Set(SEARCH_FIELDS.map((field) => field.key));
const SEARCH_DEFAULTS = {
  k: { include: true, mode: "range", value: "100", lo: "20", hi: "150", list: "", log: false },
  chi: { include: true, mode: "range", value: "0.15", lo: "0.005", hi: "0.4", list: "", log: true },
  x: { include: true, mode: "range", value: "5", lo: "2", hi: "5", list: "", log: false },
  t: { include: true, mode: "range", value: "250", lo: "200", hi: "2000", list: "", log: true },
};

let persistTimer = 0;
let persistForm = null;
let paramTip = null;

export function unmount() {
  window.clearTimeout(persistTimer);
  persistTimer = 0;
  if (persistForm) persistForm({ flush: true });
  persistForm = null;
  unmountLogDock();
  if (paramTip) paramTip.hidden = true;
}

function defaultStudy() {
  return {
    scenario_slug: "",
    scenario_seed: "11",
    max_regions: "4",
    trials_per_shard: "8",
    profile: "fast",
    runner_class: "hosted",
    expected_trial_elapsed_s: "2",
    trial_timeout_s: "60",
    shard_wall_budget_s: "1800",
    epsilon0: "0",
    epsilon1: "0",
    epsilon_auto: false,
    epsilon_auto_factor: "0.25",
    epsilon_auto_min_trials: "5",
    epsilon_auto_max0: "",
    epsilon_auto_max1: "",
    sampler: "lhs",
    sampler_threshold: "32",
    hv_scale: "fixed_after_round",
    hv_scale_fixed_after_round: "0",
    max_rounds: "4",
    max_evals: "128",
    hv_eps: "0.01",
    hv_patience: "2",
    compute_budget_s: "",
    seed: "0",
    n_repeats: "5",
    compute_ts: false,
  };
}

function defaultObjectives() {
  return [
    { name: "h_ami", sense: "max" },
    { name: "elapsed_s", sense: "min" },
  ];
}

function defaultSpecs() {
  const specs = specsFrom(DEFAULTS);
  for (const [key, spec] of Object.entries(SEARCH_DEFAULTS)) {
    specs[key] = { ...specs[key], ...spec };
  }
  for (const field of SEARCH_FIELDS) {
    if (!SEARCH_DEFAULTS[field.key]) {
      specs[field.key] = { ...specs[field.key], include: false, mode: "fixed" };
    }
  }
  return specs;
}

function clone(value) {
  return JSON.parse(JSON.stringify(value));
}

function bindHelp(node, key) {
  const text = HELP[key];
  if (!text) return node;
  const show = () => {
    if (!paramTip) {
      paramTip = document.createElement("div");
      paramTip.className = "param-tip";
      paramTip.setAttribute("role", "tooltip");
      document.body.appendChild(paramTip);
    }
    paramTip.textContent = text;
    paramTip.hidden = false;
    const rect = node.getBoundingClientRect();
    const width = 260;
    const left = Math.max(8, Math.min(rect.left, window.innerWidth - width - 8));
    paramTip.style.width = `${width}px`;
    paramTip.style.left = `${left}px`;
    paramTip.style.top = `${rect.bottom + 6}px`;
  };
  const hide = () => {
    if (paramTip) paramTip.hidden = true;
  };
  node.addEventListener("mouseenter", show);
  node.addEventListener("mouseleave", hide);
  node.addEventListener("focus", show);
  node.addEventListener("blur", hide);
  return node;
}

function paramLabel(text, helpKey, attrs = {}) {
  return bindHelp(el("label", { ...attrs, text, tabindex: "0" }), helpKey);
}

function chipChoice(options, current, onChange) {
  const wrap = el("span", { className: "place-chips" });
  let value = current;
  const paint = () => {
    for (const button of wrap.children) {
      button.classList.toggle("on", button.dataset.value === value);
    }
  };
  for (const [token, label] of options) {
    const button = el("button", { type: "button", className: "chip place-chip", text: label });
    button.dataset.value = token;
    button.addEventListener("click", () => {
      if (value === token) return;
      value = token;
      paint();
      onChange(token);
    });
    wrap.appendChild(button);
  }
  paint();
  return {
    wrap,
    get value() {
      return value;
    },
    set value(next) {
      value = next;
      paint();
    },
  };
}

function defaultSense(name) {
  return MIN_OBJECTIVES.has(name) ? "min" : "max";
}

function kpiOptions(computeTs) {
  const options = CLUSTER_KPIS.slice();
  if (computeTs) {
    const at = options.findIndex(([key]) => key === "elapsed_s");
    options.splice(at < 0 ? options.length : at, 0, ["ts", "TS"]);
  }
  return options;
}

function collapsedObjective(objectives, specs) {
  for (const objective of objectives) {
    const name = objective?.name;
    if (!SEARCH_KEYS.has(name)) continue;
    if (!specs?.[name]?.include) {
      return `${name} is a hyperparameter objective and must be a search parameter; otherwise it stays constant and the front collapses.`;
    }
  }
  return "";
}

export async function mount(root) {
  const [filesBody, store, settings] = await Promise.all([
    fetch("/api/pareo-files").then(async (res) => {
      const body = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(body.error || "Cannot list ARFF files.");
      return body;
    }),
    fetch("/api/form").then(async (res) => (res.ok ? res.json() : { pages: {} })),
    fetch("/api/settings")
      .then(async (res) => (res.ok ? res.json() : {}))
      .catch(() => ({})),
  ]);
  const files = Array.isArray(filesBody.files) ? filesBody.files : [];
  const schema = await loadSchema().catch(() => null);
  const known = new Set(files.map((item) => item.id));
  const opened = store.pages?.pareo && typeof store.pages.pareo === "object" ? store.pages.pareo : {};
  const workplace = settings && typeof settings === "object" ? settings : {};
  const studyDefaults = defaultStudy();
  if (!(opened.study && typeof opened.study === "object")) {
    if (workplace.seed != null && workplace.seed !== "") studyDefaults.seed = String(workplace.seed);
    if (workplace.n_repeats != null && workplace.n_repeats !== "") {
      studyDefaults.n_repeats = String(workplace.n_repeats);
    }
  }
  const state = {
    file: typeof opened.file === "string" && known.has(opened.file) ? opened.file : preferredFile(files),
    scenario: typeof opened.scenario === "string" ? opened.scenario : "",
    objectives: Array.isArray(opened.objectives) ? opened.objectives : defaultObjectives(),
    specs: fillIncludedRanges(
      { specs: opened.specs && typeof opened.specs === "object" ? { ...defaultSpecs(), ...opened.specs } : defaultSpecs() },
      null,
      "sdostream-c"
    ).specs,
    study: { ...studyDefaults, ...(opened.study && typeof opened.study === "object" ? opened.study : {}) },
    form: {
      ...DEFAULTS,
      ...(opened.form && typeof opened.form === "object" ? opened.form : {}),
      weighted_sampling: opened.form?.weighted_sampling !== false,
      weighted_observe: opened.form?.weighted_observe === true,
      label_outliers: opened.form?.label_outliers !== false,
      batch_mode: opened.form?.batch_mode || "parallel",
      chunk_size: opened.form?.chunk_size || "16",
    },
  };
  if (!Array.isArray(state.objectives) || state.objectives.length !== 2) state.objectives = defaultObjectives();
  const storedRunName = opened.runPreset || opened.preset;
  let loadedRunPreset =
    typeof storedRunName === "string" && PRESET_NAME.test(storedRunName) ? storedRunName : "";
  let loadedAlgoPreset =
    typeof opened.algoPreset === "string" && PRESET_NAME.test(opened.algoPreset) ? opened.algoPreset : "";
  let ready = false;
  let restoring = false;
  let gitBranch = "HEAD";
  let lastCommands = null;
  let logDock = null;
  let startBusy = false;

  const startBtn = el("button", {
    type: "button",
    className: "primary icon-btn",
    title: "Write scenario",
    "aria-label": "Write scenario",
    text: "▶",
  });
  root.appendChild(
    el("div", { className: "view-header" }, [
      viewTitle("Evaluation", EVAL_MODES, "pareo"),
      el("div", { className: "header-actions" }, [startBtn]),
    ])
  );

  const runBar = configBar("Run", "pareo-preset");
  const algoBar = configBar("Algorithm", "algo-preset");
  const scenarioName = el("input", { type: "text", value: state.scenario, placeholder: "synth_nonstat_ci" });
  const cliBtn = el("button", { type: "button", text: "Commands" });
  root.appendChild(runBar.bar);
  root.appendChild(algoBar.bar);
  root.appendChild(
    el("div", { className: "controls pack" }, [
      el("div", { className: "control", id: "scenario-name" }, [paramLabel("Scenario", "scenario"), scenarioName]),
      el("div", { className: "control", id: "scenario-cli" }, [paramLabel("Commands", "commands"), cliBtn]),
    ])
  );

  const datasetPanel = el("div", { className: "panel" }, [
    el("div", { className: "panel-head" }, [
      el("h3", { text: "Dataset" }),
      el("div", { className: "meta", text: filesBody.data_dir || "" }),
    ]),
  ]);
  const picker = mountDatasetPicker(datasetPanel, {
    targets: files,
    selected: state.file ? [state.file] : [],
    multiple: false,
    onChange(ids) {
      state.file = ids[0] || "";
      persist();
    },
  });
  root.appendChild(datasetPanel);

  const obj0 = el("select");
  const obj1 = el("select");
  const sense0 = chipChoice(
    [
      ["max", "max"],
      ["min", "min"],
    ],
    state.objectives[0].sense === "min" ? "min" : "max",
    (value) => {
      state.objectives[0].sense = value;
      persist();
    }
  );
  const sense1 = chipChoice(
    [
      ["max", "max"],
      ["min", "min"],
    ],
    state.objectives[1].sense === "min" ? "min" : "max",
    (value) => {
      state.objectives[1].sense = value;
      persist();
    }
  );
  bindHelp(sense0.wrap, "pareo-sense");
  bindHelp(sense1.wrap, "pareo-sense");
  const computeTs = chipChoice(
    [
      ["on", "on"],
      ["off", "off"],
    ],
    state.study.compute_ts ? "on" : "off",
    (value) => {
      state.study.compute_ts = value === "on";
      fillKpis();
      persist();
    }
  );
  bindHelp(computeTs.wrap, "pareo-compute-ts");
  const seedInput = el("input", { type: "text", value: state.study.seed });
  const repeatsInput = el("input", { type: "text", value: state.study.n_repeats });
  const objectivesPanel = el("details", { className: "panel stack", open: "" }, [
    el("summary", { text: "Objectives" }),
    el("div", { className: "controls pack" }, [
      el("div", { className: "control" }, [paramLabel("objective 1", "pareo-objective-0"), obj0, sense0.wrap]),
      el("div", { className: "control" }, [paramLabel("objective 2", "pareo-objective-1"), obj1, sense1.wrap]),
      el("div", { className: "control" }, [paramLabel("compute-ts", "pareo-compute-ts"), computeTs.wrap]),
      el("div", { className: "control" }, [paramLabel("seed", "pareo-seed"), seedField(seedInput)]),
      el("div", { className: "control" }, [paramLabel("n-repeats", "pareo-n-repeats"), repeatsInput]),
    ]),
  ]);
  root.appendChild(objectivesPanel);

  const specWidgets = {};
  const specList = el("div", { className: "spec-list" });
  for (const field of SEARCH_FIELDS) specList.appendChild(makeSpecRow(field));
  const searchPanel = el("details", { className: "panel", open: "" }, [
    el("summary", { text: "Search space" }),
    specList,
  ]);
  searchPanel.hidden = true;
  root.appendChild(searchPanel);
  const addHost = el("div", { className: "panel stack" });
  function remountAddList() {
    addHost.replaceChildren(el("h3", { text: "Search dimensions" }));
    mountAddList(addHost, {
      fields: SEARCH_FIELDS,
      params: {
        specs: state.specs,
        algorithm: "sdostream-c",
        weighted_sampling: state.form.weighted_sampling,
        weighted_observe: state.form.weighted_observe,
        outlier_score: "both",
        label_outliers: state.form.label_outliers,
      },
      core: coreOffer(schema, state.form?.algorithm || "sdostream-c").length
        ? coreOffer(schema, state.form?.algorithm || "sdostream-c")
        : ["k", "x", "rho", "t", "target-sampling-rate", "chi", "zeta"],
      grid: false,
      onChange() {
        persist();
      },
    });
  }
  remountAddList();
  root.appendChild(addHost);
  const pareoAlgo = state.form?.algorithm || "sdostream-c";
  const paramLineNode = el("div", {
    className: "meta param-line",
    text: parameterLine({ ...state.form, specs: state.specs }, editorFields(pareoAlgo)),
  });
  const editParams = el("button", { type: "button", text: "Edit parameters" });
  editParams.addEventListener("click", () => {
    openParamEditor({
      title: `${pareoAlgo} parameters`,
      mode: "search",
      algorithm: pareoAlgo,
      params: Object.assign(state.form, { specs: state.specs, algorithm: pareoAlgo }),
      onApply() {
        paramLineNode.textContent = parameterLine({ ...state.form, specs: state.specs }, editorFields(pareoAlgo));
        persist();
      },
    });
  });
  root.appendChild(el("div", { className: "panel stack" }, [el("h3", { text: "Parameters" }), paramLineNode, editParams]));

  const studyInputs = {};
  function studyField(key, label, helpKey) {
    const input = el("input", { type: "text", value: state.study[key] ?? "" });
    input.addEventListener("input", () => {
      state.study[key] = input.value.trim();
      persist();
    });
    studyInputs[key] = input;
    return el("div", { className: "control" }, [paramLabel(label, helpKey), input]);
  }
  const profile = el("select");
  for (const value of ["fast", "slow", "custom"]) profile.appendChild(el("option", { value, text: value }));
  profile.value = state.study.profile;
  profile.addEventListener("change", () => {
    state.study.profile = profile.value;
    persist();
  });
  const runner = el("select");
  for (const [value, label] of [
    ["hosted", "hosted"],
    ["self_hosted", "self-hosted"],
  ]) {
    runner.appendChild(el("option", { value, text: label }));
  }
  runner.value = state.study.runner_class;
  runner.addEventListener("change", () => {
    state.study.runner_class = runner.value;
    persist();
  });
  const sampler = chipChoice(
    [
      ["lhs", "lhs"],
      ["sobol", "sobol"],
      ["nsga2", "nsga2"],
      ["auto", "auto"],
    ],
    ["lhs", "sobol", "nsga2", "auto"].includes(state.study.sampler) ? state.study.sampler : "lhs",
    (value) => {
      state.study.sampler = value;
      persist();
    }
  );
  bindHelp(sampler.wrap, "pareo-sampler");
  const samplerThreshold = studyField("sampler_threshold", "sampler-threshold", "pareo-sampler-threshold");
  const epsilonAuto = chipChoice(
    [
      ["off", "off"],
      ["on", "on"],
    ],
    state.study.epsilon_auto ? "on" : "off",
    (value) => {
      state.study.epsilon_auto = value === "on";
      syncEpsilonAuto();
      persist();
    }
  );
  bindHelp(epsilonAuto.wrap, "pareo-epsilon-auto");
  const epsilonAutoFactor = studyField(
    "epsilon_auto_factor",
    "auto-epsilon factor",
    "pareo-epsilon-auto-factor"
  );
  const epsilonAutoMin = studyField(
    "epsilon_auto_min_trials",
    "auto-epsilon min-trials",
    "pareo-epsilon-auto-min-trials"
  );
  const epsilonAutoMax0 = studyField(
    "epsilon_auto_max0",
    "auto-epsilon max 1",
    "pareo-epsilon-auto-max"
  );
  const epsilonAutoMax1 = studyField(
    "epsilon_auto_max1",
    "auto-epsilon max 2",
    "pareo-epsilon-auto-max"
  );
  const epsilonAutoFields = [epsilonAutoFactor, epsilonAutoMin, epsilonAutoMax0, epsilonAutoMax1];
  const hvScale = chipChoice(
    [
      ["running", "running"],
      ["fixed_after_round", "fixed_after_round"],
    ],
    state.study.hv_scale === "running" ? "running" : "fixed_after_round",
    (value) => {
      state.study.hv_scale = value;
      syncHv();
      persist();
    }
  );
  bindHelp(hvScale.wrap, "hv-scale");
  const hvAfter = studyField("hv_scale_fixed_after_round", "hv-scale-fixed-after-round", "hv-scale-fixed-after-round");
  const studyPanel = el("details", { className: "panel stack", open: "" }, [
    el("summary", { text: "Study" }),
    el("div", { className: "controls pack" }, [
      studyField("scenario_slug", "scenario-slug", "scenario-slug"),
      studyField("scenario_seed", "scenario-seed", "scenario-seed"),
      studyField("max_regions", "max-regions", "max-regions"),
      studyField("trials_per_shard", "trials-per-shard", "trials-per-shard"),
      el("div", { className: "control" }, [paramLabel("profile", "eval-profile"), profile]),
      el("div", { className: "control" }, [paramLabel("runner-class", "runner-class"), runner]),
      studyField("expected_trial_elapsed_s", "expected-trial-elapsed-s", "expected-trial-elapsed-s"),
      studyField("trial_timeout_s", "trial-timeout-s", "trial-timeout-s"),
      studyField("shard_wall_budget_s", "shard-wall-budget-s", "shard-wall-budget-s"),
      studyField("epsilon0", "epsilon 1", "pareto-epsilon"),
      studyField("epsilon1", "epsilon 2", "pareto-epsilon"),
      el("div", { className: "control" }, [paramLabel("auto epsilon", "pareo-epsilon-auto"), epsilonAuto.wrap]),
      ...epsilonAutoFields,
      el("div", { className: "control" }, [paramLabel("sampler", "pareo-sampler"), sampler.wrap]),
      samplerThreshold,
      el("div", { className: "control" }, [paramLabel("hv-scale", "hv-scale"), hvScale.wrap]),
      hvAfter,
      studyField("max_rounds", "max-rounds", "max-rounds"),
      studyField("max_evals", "max-evals", "max-evals"),
      studyField("hv_eps", "hv-eps", "hv-eps"),
      studyField("hv_patience", "hv-patience", "hv-patience"),
      studyField("compute_budget_s", "compute-budget-s", "compute-budget-s"),
    ]),
  ]);
  root.appendChild(studyPanel);

  function seedField(input) {
    const btn = el("button", {
      type: "button",
      className: "dice",
      title: "Random seed",
      "aria-label": "Random seed",
      text: "⚄",
    });
    btn.addEventListener("click", () => {
      input.value = String(Math.floor(Math.random() * 2147483647));
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    return el("div", { className: "seed-field" }, [input, btn]);
  }

  function fillKpis() {
    const options = kpiOptions(state.study.compute_ts);
    for (const [select, index] of [
      [obj0, 0],
      [obj1, 1],
    ]) {
      const current = state.objectives[index].name;
      select.replaceChildren();
      for (const [value, label] of options) select.appendChild(el("option", { value, text: label }));
      select.value = options.some(([value]) => value === current) ? current : options[0][0];
      state.objectives[index].name = select.value;
    }
  }

  function makeSpecRow(field) {
    const spec = state.specs[field.key] || defaultSpecs()[field.key];
    state.specs[field.key] = spec;
    const include = el("input", { type: "checkbox" });
    include.checked = !!spec.include;
    const star = el("button", {
      type: "button",
      className: "star",
      title: "Include in the search",
      "aria-label": "Include in the search",
    });
    star.innerHTML =
      '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 2.6l2.7 5.5 6.1.9-4.4 4.3 1 6.1L12 16.5 6.6 19.4l1-6.1L3.2 9l6.1-.9z"/></svg>';
    const value = el("input", {
      type: "text",
      value: spec.value || "",
      "aria-label": `${field.label} value`,
    });
    const lo = el("input", {
      type: "text",
      value: spec.lo || "",
      placeholder: "from",
      "aria-label": `${field.label} from`,
    });
    const hi = el("input", {
      type: "text",
      value: spec.hi || "",
      placeholder: "to",
      "aria-label": `${field.label} to`,
    });
    const list = el("input", {
      type: "text",
      className: "spec-list-input",
      value: spec.list || "",
      placeholder: "100, 140, 200",
      "aria-label": `${field.label} list`,
    });
    let listed = spec.mode === "list";
    let logged = !!spec.log && !listed;
    const logChip = el("button", { type: "button", className: "chip", text: "log" });
    const listChip = el("button", { type: "button", className: "chip", text: "list" });
    const name = el("div", { className: "name", text: field.label, tabindex: "0" });
    bindHelp(name, field.flag);
    const row = el("div", { className: "spec-row", "data-field": field.key }, [
      el("div", { className: "spec-head" }, [star, name]),
      el("div", { className: "spec-controls" }, [value, lo, hi, list, logChip, listChip]),
    ]);

    function read() {
      spec.include = include.checked;
      if (listed) spec.mode = "list";
      else spec.mode = include.checked ? "range" : "fixed";
      spec.value = value.value.trim();
      spec.lo = lo.value.trim();
      spec.hi = hi.value.trim();
      spec.list = list.value.trim();
      spec.log = logged && !listed;
    }

    function sync() {
      read();
      const ranged = include.checked;
      const showList = ranged && listed;
      star.classList.toggle("on", include.checked);
      star.setAttribute("aria-pressed", include.checked ? "true" : "false");
      value.hidden = ranged;
      lo.hidden = !ranged || showList;
      hi.hidden = !ranged || showList;
      list.hidden = !showList;
      logChip.hidden = !ranged;
      listChip.hidden = !ranged;
      logChip.classList.toggle("on", logged && !listed);
      listChip.classList.toggle("on", listed);
    }

    function onEdit(fromInclude) {
      if (fromInclude && include.checked) {
        if (!lo.value.trim()) lo.value = value.value.trim();
        if (!hi.value.trim()) hi.value = value.value.trim();
      }
      sync();
      persist();
    }
    for (const node of [value, lo, hi, list]) {
      node.addEventListener("input", () => onEdit(false));
      node.addEventListener("change", () => onEdit(false));
    }
    logChip.addEventListener("click", () => {
      logged = !logged;
      if (logged) listed = false;
      onEdit(false);
    });
    listChip.addEventListener("click", () => {
      listed = !listed;
      if (listed) logged = false;
      onEdit(false);
    });
    star.addEventListener("click", () => {
      include.checked = !include.checked;
      onEdit(true);
    });
    specWidgets[field.key] = { sync, value, lo, hi, list, include, setFlags(next) {
      listed = next.mode === "list";
      logged = !!next.log && !listed;
    } };
    sync();
    return row;
  }

  function syncHv() {
    hvAfter.hidden = state.study.hv_scale !== "fixed_after_round";
  }

  function syncEpsilonAuto() {
    for (const field of epsilonAutoFields) field.hidden = !state.study.epsilon_auto;
  }

  function applyState() {
    restoring = true;
    scenarioName.value = state.scenario;
    picker.setSelected(state.file ? [state.file] : []);
    fillKpis();
    sense0.value = state.objectives[0].sense === "min" ? "min" : "max";
    sense1.value = state.objectives[1].sense === "min" ? "min" : "max";
    computeTs.value = state.study.compute_ts ? "on" : "off";
    seedInput.value = state.study.seed;
    repeatsInput.value = state.study.n_repeats;
    for (const field of SEARCH_FIELDS) {
      const spec = state.specs[field.key] || defaultSpecs()[field.key];
      state.specs[field.key] = spec;
      const widget = specWidgets[field.key];
      widget.include.checked = !!spec.include;
      widget.value.value = spec.value || "";
      widget.lo.value = spec.lo || "";
      widget.hi.value = spec.hi || "";
      widget.list.value = spec.list || "";
      widget.setFlags(spec);
      widget.sync();
    }
    for (const [key, input] of Object.entries(studyInputs)) input.value = state.study[key] ?? "";
    profile.value = state.study.profile || "fast";
    runner.value = state.study.runner_class || "hosted";
    sampler.value = ["lhs", "sobol", "nsga2", "auto"].includes(state.study.sampler) ? state.study.sampler : "lhs";
    epsilonAuto.value = state.study.epsilon_auto ? "on" : "off";
    syncEpsilonAuto();
    hvScale.value = state.study.hv_scale === "running" ? "running" : "fixed_after_round";
    syncHv();
    restoring = false;
  }

  function snapshot() {
    state.scenario = scenarioName.value.trim();
    state.study.seed = seedInput.value.trim();
    state.study.n_repeats = repeatsInput.value.trim();
    state.objectives[0].name = obj0.value;
    state.objectives[1].name = obj1.value;
    return {
      file: state.file,
      scenario: state.scenario,
      objectives: clone(state.objectives),
      specs: clone(state.specs),
      study: clone(state.study),
      form: clone(state.form),
      preset: loadedRunPreset,
      runPreset: loadedRunPreset,
      algoPreset: loadedAlgoPreset,
    };
  }

  async function persist(opts = {}) {
    if (!ready || restoring) return;
    const write = async () => {
      persistTimer = 0;
      try {
        const current = await fetch("/api/form").then((res) => (res.ok ? res.json() : {}));
        const pages = current.pages && typeof current.pages === "object" ? current.pages : {};
        pages.pareo = snapshot();
        await fetch("/api/form", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            form: current.form || null,
            selected: Array.isArray(current.selected) ? current.selected : [],
            datasets: current.datasets && typeof current.datasets === "object" ? current.datasets : {},
            ui: current.ui && typeof current.ui === "object" ? current.ui : {},
            pages,
          }),
        });
      } catch {
        /* form state is optional */
      }
    };
    if (opts.flush) await write();
    else {
      window.clearTimeout(persistTimer);
      persistTimer = window.setTimeout(() => {
        write().catch(() => {});
      }, 250);
    }
  }
  persistForm = persist;

  function payload() {
    const snap = snapshot();
    return {
      scenario: snap.scenario,
      file: snap.file,
      objectives: snap.objectives,
      specs: snap.specs,
      study: snap.study,
      form: snap.form,
    };
  }

  async function readDispatchSettings() {
    try {
      const settingsRes = await fetch("/api/settings");
      return settingsRes.ok ? await settingsRes.json() : {};
    } catch {
      return {};
    }
  }

  function setStartBusy(busy) {
    startBusy = busy;
    startBtn.disabled = busy;
    cliBtn.disabled = busy;
  }

  async function withStartLock(work) {
    if (startBusy) return;
    setStartBusy(true);
    try {
      await work();
    } finally {
      setStartBusy(false);
    }
  }

  async function writeScenario({ dispatch = false } = {}) {
    const body = payload();
    if (dispatch) {
      body.mode = "dispatch";
      body.confirm_dispatch = true;
    }
    if (!PRESET_NAME.test(body.scenario)) {
      logDock.setStatus("Scenario name is missing or has invalid characters.", "warn");
      return null;
    }
    if (!body.file || body.file.includes("*") || !known.has(body.file)) {
      logDock.setStatus("Choose one ARFF file. A folder is not allowed.", "warn");
      return null;
    }
    const collapsed = collapsedObjective(body.objectives, body.specs);
    if (collapsed) {
      logDock.setStatus(collapsed, "warn");
      return null;
    }
    fillIncludedRanges({ specs: state.specs }, null, "sdostream-c");
    for (const field of SEARCH_FIELDS) {
      const spec = state.specs[field.key];
      if (!spec?.include || spec.mode === "list") continue;
      if (!rangeIsOpen(spec)) {
        logDock.setStatus(`${field.label}: ranges need lo < hi`, "warn");
        return null;
      }
    }
    let res;
    let result = {};
    try {
      res = await fetch("/api/pareo-scenario", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
      });
      result = await res.json().catch(() => ({}));
    } catch (err) {
      logDock.setStatus(err instanceof Error ? err.message : "Pareo scenario request failed.", "warn");
      return null;
    }
    if (!res.ok) {
      logDock.setStatus(result.error || `Pareo scenario failed (HTTP ${res.status}).`, "warn");
      return null;
    }
    lastCommands = result;
    gitBranch = result.branch || gitBranch;
    const lines = [result.path, result.warning].filter(Boolean);
    logDock.setStatus(lines.join(" · ") || `Wrote ${body.scenario}.`, result.warning ? "warn" : "info");
    return result;
  }

  async function showCommands(result) {
    const doc = result || lastCommands;
    if (!doc) {
      logDock.setStatus("Write the scenario first, or press play.", "warn");
      return;
    }
    await showGithubCommands({
      name: doc.scenario_name || scenarioName.value.trim(),
      hint: doc.dispatched
        ? "The dashboard dispatched pareo-round.yml after confirmation. The commands remain available for a manual resume."
        : "Work in the Pareo checkout. Commit and push yourself. Play asks before a dispatch when Settings allow it.",
      notes: doc.notes,
      blocks: doc.blocks,
      commands: doc.commands,
    });
  }

  let runPresetNames = [];
  let algoPresetNames = [];

  function setLoadedRunPreset(name) {
    loadedRunPreset = name || "";
    runBar.pick.value = loadedRunPreset && [...runBar.pick.options].some((option) => option.value === loadedRunPreset)
      ? loadedRunPreset
      : "";
  }

  function setLoadedAlgoPreset(name) {
    loadedAlgoPreset = name || "";
    algoBar.pick.value = loadedAlgoPreset && [...algoBar.pick.options].some((option) => option.value === loadedAlgoPreset)
      ? loadedAlgoPreset
      : "";
  }

  function refreshPareoForm() {
    applyState();
    remountAddList();
    paramLineNode.textContent = parameterLine(
      { ...state.form, specs: state.specs },
      editorFields(state.form?.algorithm || "sdostream-c"),
    );
  }

  async function fillPresets() {
    runPresetNames = await listRunPresets("pareo");
    fillPick(runBar.pick, runPresetNames, loadedRunPreset);
    setLoadedRunPreset(runPresetNames.includes(loadedRunPreset) ? loadedRunPreset : "");
    algoPresetNames = await listAlgoPresets("sdostream-c");
    fillPick(algoBar.pick, algoPresetNames, loadedAlgoPreset);
    setLoadedAlgoPreset(algoPresetNames.includes(loadedAlgoPreset) ? loadedAlgoPreset : "");
  }

  async function askName(current, names, label) {
    let name = current;
    if (!name) {
      const asked = await askPresetName();
      if (asked == null) return "";
      name = asked.trim();
    }
    if (!PRESET_NAME.test(name)) {
      logDock.setStatus("Preset name is missing or has invalid characters.", "warn");
      return "";
    }
    if (names.includes(name) && !(await askOverwrite(`${label} ${name}`))) return "";
    return name;
  }

  async function saveRunPreset() {
    const name = await askName(loadedRunPreset, runPresetNames, "Run configuration");
    if (!name) return;
    const snap = snapshot();
    try {
      await writePreset({
        kind: "run",
        name,
        page: "pareo",
        place: "github",
        params: extractPareoRun({ ...snap, specs: state.specs, form: state.form }),
        selected: snap.file ? [snap.file] : [],
        scenario: snap.scenario,
      });
    } catch (err) {
      logDock.setStatus(err instanceof Error ? err.message : "Failed to save run configuration.", "warn");
      return;
    }
    loadedRunPreset = name;
    await fillPresets();
    persist({ flush: true });
    logDock.setStatus(`Saved run configuration ${name}.`, "info");
  }

  async function saveAlgoPreset() {
    const name = await askName(loadedAlgoPreset, algoPresetNames, "Algorithm configuration");
    if (!name) return;
    const config = extractAlgorithmConfig({ ...state.form, specs: state.specs }, "sdostream-c");
    try {
      await writePreset({
        kind: "algo",
        name,
        algorithm: "sdostream-c",
        values: config.values,
        switches: config.switches,
      });
    } catch (err) {
      logDock.setStatus(err instanceof Error ? err.message : "Failed to save algorithm configuration.", "warn");
      return;
    }
    loadedAlgoPreset = name;
    await fillPresets();
    persist({ flush: true });
    logDock.setStatus(`Saved algorithm configuration ${name}.`, "info");
  }

  function applyPareoRunDoc(doc) {
    const params = doc.params && typeof doc.params === "object" ? doc.params : null;
    if (!params) {
      logDock.setStatus(`Run configuration ${doc.name || ""} has no form state and cannot be loaded.`, "warn");
      return;
    }
    applyPareoRun(state, {
      ...params,
      file: typeof params.file === "string" && known.has(params.file) ? params.file : state.file,
      scenario: typeof params.scenario === "string" ? params.scenario : typeof doc.scenario === "string" ? doc.scenario : state.scenario,
    });
    state.specs = fillIncludedRanges({ specs: state.specs }, null, "sdostream-c").specs;
    refreshPareoForm();
    setLoadedRunPreset(doc.name || loadedRunPreset);
    persist({ flush: true });
    logDock.setStatus(`Loaded run configuration ${doc.name}.`, "info");
  }

  async function loadRunPreset(name) {
    const doc = await readRunPreset("pareo", name);
    if (doc.kind === "legacy") {
      const params = doc.params && typeof doc.params === "object" ? doc.params : {};
      applyPareoRunDoc({ ...doc, params: extractPareoRun({ ...state, ...params, specs: params.specs || state.specs, form: params.form || state.form }) });
      applyPareoAlgorithm(state, extractAlgorithmConfig({ ...(params.form || {}), specs: params.specs || state.specs }, "sdostream-c"));
      refreshPareoForm();
      setLoadedRunPreset(doc.name || name);
      setLoadedAlgoPreset("");
      persist({ flush: true });
      return;
    }
    applyPareoRunDoc(doc);
  }

  async function loadAlgoPreset(name) {
    const doc = await readAlgoPreset("sdostream-c", name);
    applyPareoAlgorithm(state, doc);
    refreshPareoForm();
    setLoadedAlgoPreset(doc.name || name);
    persist({ flush: true });
    logDock.setStatus(`Loaded algorithm configuration ${name}.`, "info");
  }

  obj0.addEventListener("change", () => {
    state.objectives[0].name = obj0.value;
    state.objectives[0].sense = defaultSense(obj0.value);
    sense0.value = state.objectives[0].sense;
    persist();
  });
  obj1.addEventListener("change", () => {
    state.objectives[1].name = obj1.value;
    state.objectives[1].sense = defaultSense(obj1.value);
    sense1.value = state.objectives[1].sense;
    persist();
  });
  seedInput.addEventListener("input", () => {
    state.study.seed = seedInput.value.trim();
    persist();
  });
  repeatsInput.addEventListener("input", () => {
    state.study.n_repeats = repeatsInput.value.trim();
    persist();
  });
  scenarioName.addEventListener("input", () => {
    state.scenario = scenarioName.value.trim();
    persist();
  });
  function rejectStart() {
    const body = payload();
    if (!PRESET_NAME.test(body.scenario)) {
      logDock.setStatus("Scenario name is missing or has invalid characters.", "warn");
      return true;
    }
    if (!body.file || body.file.includes("*") || !known.has(body.file)) {
      logDock.setStatus("Choose one ARFF file. A folder is not allowed.", "warn");
      return true;
    }
    const collapsed = collapsedObjective(body.objectives, body.specs);
    if (collapsed) {
      logDock.setStatus(collapsed, "warn");
      return true;
    }
    return false;
  }

  startBtn.addEventListener("click", () => {
    withStartLock(async () => {
      if (rejectStart()) return;
      const settings = await readDispatchSettings();
      let dispatch = false;
      if (settings.dispatch && settings.token_set) {
        const name = scenarioName.value.trim();
        const confirmed = await askWorkflowDispatch({
          workflow: "pareo-round.yml",
          scenario: `${name}.json`,
          detail: "This starts a new Pareo study at round 0. A running chain for the same scenario should not be started twice.",
        });
        if (!confirmed) {
          logDock.setStatus("Dispatch cancelled.", "info");
          return;
        }
        dispatch = true;
      }
      const result = await writeScenario({ dispatch });
      if (result) await showCommands(result);
    }).catch((err) => {
      logDock.setStatus(err instanceof Error ? err.message : String(err), "warn");
    });
  });
  cliBtn.addEventListener("click", () => {
    withStartLock(async () => {
      if (lastCommands && lastCommands.scenario_name === scenarioName.value.trim()) {
        await showCommands(lastCommands);
        return;
      }
      const result = await writeScenario({ dispatch: false });
      if (result) await showCommands(result);
    }).catch((err) => {
      logDock.setStatus(err instanceof Error ? err.message : String(err), "warn");
    });
  });
  runBar.pick.addEventListener("change", () => {
    if (runBar.pick.value) loadRunPreset(runBar.pick.value).catch((err) => {
      logDock.setStatus(err instanceof Error ? err.message : "Failed to load run configuration.", "warn");
    });
    else setLoadedRunPreset("");
  });
  runBar.neu.addEventListener("click", () => {
    setLoadedRunPreset("");
    persist();
    logDock.setStatus("Cleared the loaded run configuration name. The form is unchanged.", "info");
  });
  runBar.save.addEventListener("click", () => {
    saveRunPreset().catch(() => {});
  });
  runBar.remove.addEventListener("click", async () => {
    const name = loadedRunPreset;
    if (!PRESET_NAME.test(name)) {
      logDock.setStatus("No run configuration is loaded.", "warn");
      return;
    }
    if (!(await askDelete(`run configuration ${name}`))) return;
    try {
      await deleteNamedPreset({ kind: "run", page: "pareo", name });
    } catch (err) {
      logDock.setStatus(err instanceof Error ? err.message : "Failed to delete run configuration.", "warn");
      return;
    }
    setLoadedRunPreset("");
    await fillPresets();
    persist({ flush: true });
    logDock.setStatus(`Deleted run configuration ${name}.`, "info");
  });
  algoBar.pick.addEventListener("change", () => {
    if (algoBar.pick.value) loadAlgoPreset(algoBar.pick.value).catch((err) => {
      logDock.setStatus(err instanceof Error ? err.message : "Failed to load algorithm configuration.", "warn");
    });
    else setLoadedAlgoPreset("");
  });
  algoBar.neu.addEventListener("click", () => {
    setLoadedAlgoPreset("");
    persist();
    logDock.setStatus("Cleared the loaded algorithm configuration name. The form is unchanged.", "info");
  });
  algoBar.save.addEventListener("click", () => {
    saveAlgoPreset().catch(() => {});
  });
  algoBar.remove.addEventListener("click", async () => {
    const name = loadedAlgoPreset;
    if (!PRESET_NAME.test(name)) {
      logDock.setStatus("No algorithm configuration is loaded.", "warn");
      return;
    }
    if (!(await askDelete(`algorithm configuration ${name}`))) return;
    try {
      await deleteNamedPreset({ kind: "algo", algorithm: "sdostream-c", name });
    } catch (err) {
      logDock.setStatus(err instanceof Error ? err.message : "Failed to delete algorithm configuration.", "warn");
      return;
    }
    setLoadedAlgoPreset("");
    await fillPresets();
    persist({ flush: true });
    logDock.setStatus(`Deleted algorithm configuration ${name}.`, "info");
  });

  fillKpis();
  applyState();
  logDock = mountLogDock(root);
  ready = true;
  persist();
  fillPresets().catch(() => {});
  fetch("/api/pareo-scenarios")
    .then((res) => (res.ok ? res.json() : {}))
    .then((body) => {
      if (body.branch) gitBranch = body.branch;
      if (body.missing) logDock.setStatus(body.missing, "warn");
    })
    .catch(() => {});
  logDock.setStatus("Pareo writes a scenario and shows commands. It does not start a local run.", "info");
}

function preferredFile(files) {
  const wanted = "synthetic/nonstat_clean/nonstatdata_clean_1.arff";
  if (files.some((item) => item.id === wanted)) return wanted;
  return files[0]?.id || "";
}
