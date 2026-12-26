import { el } from "../charts.js";
import { KPI_CATALOG, loadFavorites, searchMetrics } from "../kpis.js";
import { EVAL_MODES, viewTitle } from "../modes.js";
import { askDelete, askOverwrite, askPresetName, askSeedChoice, askSlotAction, askVizChoice, showGithubCommands, showJobLimit } from "../dialog.js";
import { iconButton } from "../icons.js";
import { mountLogDock, unmountLogDock } from "../logdock.js";
import {
  ADVANCED,
  ALGORITHMS,
  BASELINE_FIELDS,
  CLUSTER_FIELDS,
  CLUSTREAM_FIELDS,
  CORE,
  DBSTREAM_FIELDS,
  DEFAULTS,
  DENSTREAM_FIELDS,
  OUTLIER_FIELDS,
  SDO_FIELDS,
  STREAM_FIELDS,
  TRIAL_FIELDS,
  ARM_FIELDS,
  SEARCH_FIELDS,
  selectedAlgorithms,
  REPEAT_AGGS,
  REPEAT_AGG_DEFAULTS,
  REPEAT_AGG_HELP,
  cloneParams,
  commandsFor,
  expandArms,
  fieldActive,
  formatCommand,
  HELP,
} from "../params.js";
import { mountDatasetPicker } from "../dataset-picker.js";
import { openParamEditor, parameterLine } from "../param-editor.js";
import { mountAddList, mountFactorList } from "../add-list.js";
import { coreOffer, loadSchema } from "../schema.js";

const FORM_STORE_KEY = "sdo-eval.form.v1";

let pollTimer = 0;
let persistForm = null;
let persistTimer = 0;
let algorithmUiReady = false;

export function unmount() {
  window.clearInterval(pollTimer);
  pollTimer = 0;
  if (persistForm) persistForm(false, { flush: true });
  persistForm = null;
  unmountLogDock();
}

let favoriteKpis = {
  "sdostream-c": ["ari", "nmi", "purity", "v_measure", "ts"],
  sdostream: ["outlier_roc_auc", "outlier_ap", "outlier_p_at_k"],
};

export async function mount(root, pageMode = "trial") {
  favoriteKpis = await loadFavorites();
  algorithmUiReady = false;
  window.clearInterval(pollTimer);
  const [catalog, store] = await Promise.all([
    fetch("/api/datasets").then(async (res) => {
      if (!res.ok) throw new Error(await res.text());
      return res.json();
    }),
    loadFormStore(),
  ]);

  const known = new Set(catalog.targets.map((target) => target.id));
  let ready = false;
  let restoring = false;
  let scatterClass = null;
  let scatterTouched = false;
  let savedScatter = null;
  let refreshEditor = () => {};
  const state = {
    params: cloneParams(DEFAULTS),
    selected: new Set(),
    running: false,
  };
  state.params.search = "off";
  state.params.viz = false;
  state.params.overwrite = false;
  state.params.archive = false;
  state.params.trial_out = null;
  const taskMemory = { cluster: null, outlier: null };
  function rememberTaskParams() {
    const task = state.params.task === "outlier" ? "outlier" : "cluster";
    taskMemory[task] = JSON.parse(JSON.stringify(state.params));
  }
  store.pages = store.pages || {};
  const opened = store.pages[pageMode];
  if (opened && typeof opened === "object") {
    store.ui = store.ui || {};
    store.ui.place = opened.place === "github" ? "github" : "local";
    const cell = opened[store.ui.place];
    if (cell?.params) {
      store.form = sanitizeParams(cell.params) || cell.params;
      if (Array.isArray(cell.selected)) store.selected = cell.selected;
      taskMemory.cluster = cell.tasks?.cluster || null;
      taskMemory.outlier = cell.tasks?.outlier || null;
    }
  }
  let loadedPreset =
    typeof opened?.preset === "string" && /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/.test(opened.preset)
      ? opened.preset
      : "";

  function snapshotStore(commitSlots) {
    const form = JSON.parse(JSON.stringify(state.params));
    store.form = form;
    store.selected = [...state.selected].filter((id) => known.has(id));
    const ids =
      commitSlots === "all" ? store.selected : commitSlots && store.selected.length === 1 ? store.selected : [];
    const slot = form.experiment ? "experiment" : form.search === "off" ? "run" : "search";
    for (const id of ids) {
      if (!store.datasets[id]) store.datasets[id] = {};
      store.datasets[id][slot] = form;
    }
    const place = store.ui.place === "github" ? "github" : "local";
    store.pages = store.pages || {};
    const bucket = store.pages[pageMode] || {};
    bucket.place = place;
    bucket.preset = loadedPreset;
    bucket[place] = {
      params: form,
      selected: store.selected,
      scenario: scenarioName.value.trim(),
      shards: Object.fromEntries(shardInputs.map((item) => [item.key, item.input.value])),
      tasks: {
        cluster: taskMemory.cluster,
        outlier: taskMemory.outlier,
      },
    };
    store.pages[pageMode] = bucket;
    return {
      form: store.form,
      selected: store.selected,
      datasets: store.datasets,
      ui: store.ui || {},
      pages: store.pages,
    };
  }

  function persist(commitSlots, opts = {}) {
    if (!ready || restoring) return;
    snapshotStore(commitSlots);
    window.clearTimeout(persistTimer);
    const write = () => {
      persistTimer = 0;
      fetch("/api/form", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          form: store.form,
          selected: store.selected,
          datasets: store.datasets,
          ui: store.ui || {},
          pages: store.pages || {},
        }),
      }).catch(() => { });
    };
    if (opts.flush) write();
    else persistTimer = window.setTimeout(write, 250);
  }
  persistForm = persist;

  store.ui = store.ui || {};
  if (store.ui.place !== "github") store.ui.place = "local";
  const placeLocal = el("button", { type: "button", className: "chip place-chip", text: "Local" });
  const placeRemote = el("button", { type: "button", className: "chip place-chip", text: "Remote" });
  function setPlace(value) {
    const next = value === "github" ? "github" : "local";
    if (store.ui.place === next) return;
    snapshotStore(false);
    store.ui.place = next;
    const cell = store.pages?.[pageMode]?.[next];
    if (cell?.params) {
      restoring = true;
      applyStored(cell.params);
      setSelection((cell.selected || []).filter((id) => known.has(id)));
      scenarioName.value = cell.scenario || "";
      for (const item of shardInputs) {
        if (cell.shards?.[item.key] != null) item.input.value = String(cell.shards[item.key]);
      }
      if (cell.tasks) {
        taskMemory.cluster = cell.tasks.cluster || taskMemory.cluster;
        taskMemory.outlier = cell.tasks.outlier || taskMemory.outlier;
      }
      restoring = false;
    }
    placeLocal.classList.toggle("on", next !== "github");
    placeRemote.classList.toggle("on", next === "github");
    paintTask();
    syncAlgorithms();
    syncPlace();
    refreshPreview();
    persist(false);
  }
  placeLocal.addEventListener("click", () => setPlace("local"));
  placeRemote.addEventListener("click", () => setPlace("github"));
  placeLocal.classList.toggle("on", store.ui.place !== "github");
  placeRemote.classList.toggle("on", store.ui.place === "github");
  const taskCluster = el("button", { type: "button", className: "chip place-chip", text: "Clustering" });
  const taskOutlier = el("button", { type: "button", className: "chip place-chip", text: "Outlier" });
  function paintTask() {
    const outlier = state.params.task === "outlier";
    taskCluster.classList.toggle("on", !outlier);
    taskOutlier.classList.toggle("on", outlier);
  }
  function setTask(value) {
    const next = value === "outlier" ? "outlier" : "cluster";
    if (state.params.task === next) return;
    rememberTaskParams();
    state.params.task = next;
    if (next === "outlier") {
      state.params.algorithm = "sdostream";
      state.params.algorithms = ["sdostream"];
      if (["ari", "nmi", "purity", "ts"].includes(state.params.metric)) {
        state.params.metric = "outlier-roc-auc";
      }
      state.params.compute_ts = false;
    } else if (state.params.algorithm === "sdostream") {
      state.params.algorithm = "sdostream-c";
      state.params.algorithms = ["sdostream-c"];
      state.params.metric = pageMode === "experiment" ? "ts" : "ari";
      state.params.compute_ts = true;
    }
    const saved = taskMemory[next];
    if (saved) {
      restoring = true;
      applyStored(saved);
      state.params.task = next;
      restoring = false;
    }
    metric.value = state.params.metric;
    if (valMetric) valMetric.value = state.params.metric;
    paintTask();
    syncAlgorithms();
    syncSearch();
    refreshEditor();
    refreshPreview();
    persist(true);
  }
  taskCluster.addEventListener("click", () => setTask("cluster"));
  taskOutlier.addEventListener("click", () => setTask("outlier"));
  paintTask();
  const scenarioName = el("input", {
    type: "text",
    value: store.ui.scenario || "",
  });
  const shardLabels = { trial: "Trials", file: "Files", repeat: "Repeats", arm: "Arms", experiment: "Runs" };
  const shardInputs = ["file", "trial", "repeat", "arm", "experiment"].map((key) => {
    const input = el("input", {
      type: "number",
      min: "1",
      max: "64",
      value: String(store.ui[`${key}_shards`] || 1),
    });
    input.dataset.shard = key;
    const wrap = el("div", { className: "control", "data-shard": key }, [
      el("label", { text: shardLabels[key] }),
      input,
    ]);
    return { key, input, wrap };
  });
  const cliBtn = el("button", { type: "button", text: "Commands" });
  const scenarioNameWrap = el("div", { className: "control", id: "scenario-name" }, [
    el("label", { text: "Scenario" }),
    scenarioName,
  ]);
  const scenarioCliWrap = el("div", { className: "control", id: "scenario-cli" }, [
    el("label", { text: "CLI" }),
    cliBtn,
  ]);
  const presetPick = el("select");
  presetPick.appendChild(el("option", { value: "", text: "—" }));
  if (loadedPreset) {
    presetPick.appendChild(el("option", { value: loadedPreset, text: loadedPreset }));
    presetPick.value = loadedPreset;
  }
  const presetNew = iconButton("plus", { title: "New" });
  const presetSave = iconButton("save", { title: "Save" });
  const presetDelete = iconButton("trash", { title: "Delete", danger: true });
  const presetBar = el("div", { className: "controls pack" }, [
    el("div", { className: "control" }, [
      paramLabel("Preset", "preset"),
      el("div", { className: "preset-tools" }, [
        presetPick,
        el("div", { className: "icon-quiet-row" }, [presetNew, presetSave, presetDelete]),
      ]),
    ]),
  ]);
  const remoteBar = el("div", { className: "controls pack" }, [
    scenarioNameWrap,
    scenarioCliWrap,
    ...shardInputs.map((item) => item.wrap),
  ]);
  const startBtn = el("button", {
    type: "button",
    className: "primary icon-btn",
    title: "Start",
    text: "▶",
  });
  const stopBtn = el("button", {
    type: "button",
    className: "danger icon-btn",
    title: "Stop",
    text: "■",
    disabled: "disabled",
  });
  const searchCount = el("span", { className: "meta" });
  searchCount.hidden = true;
  root.appendChild(
    el("div", { className: "view-header" }, [
      viewTitle("Evaluation", EVAL_MODES, pageMode),
      el("div", { className: "header-actions" }, [
        el("span", { className: "place-chips" }, [placeLocal, placeRemote]),
        startBtn,
        stopBtn,
        searchCount,
      ]),
    ])
  );
  remoteBar.hidden = store.ui.place !== "github";
  root.appendChild(presetBar);
  root.appendChild(remoteBar);

  const datasetPanel = el("div", { className: "panel" }, [
    el("div", { className: "panel-head" }, [
      el("h3", { text: "Datasets" }),
      el("div", { className: "meta", text: catalog.data_dir }),
    ]),
  ]);
  const picker = mountDatasetPicker(datasetPanel, {
    targets: catalog.targets,
    selected: state.selected,
    multiple: true,
    onChange(ids) {
      state.selected = new Set(ids);
      if (state.selected.size === 1) loadDatasetSlot([...state.selected][0]);
      applyScatterDefault(false);
      refreshPreview();
      persist(false);
    },
  });
  root.appendChild(datasetPanel);

  function syncGroupAll() {
    picker.setSelected([...state.selected]);
  }

  const searchBar = el("details", { className: "panel stack", open: "" });
  const searchMode = chipChoice(
    [
      ["tpe", "tpe"],
      ["de", "de"],
      ["grid", "grid"],
    ],
    state.params.search === "de" ? "de" : state.params.search === "grid" ? "grid" : "tpe",
    () => {
      state.params.search_method = searchMode.value;
      syncSearch({ swap: true });
      refreshPreview();
      persist(true);
    }
  );
  const sampleMode = radioValue(
    "sample",
    [
      ["uniform", "uniform"],
      ["sobol", "sobol"],
    ],
    state.params.sample || "uniform",
    () => {
      syncSearch();
      refreshPreview();
      persist(true);
    }
  );
  const tpeInit = radioValue(
    "tpe-init",
    [
      ["random", "random"],
      ["sobol", "sobol"],
    ],
    state.params.tpe_init || "random",
    () => {
      syncSearch();
      refreshPreview();
      persist(true);
    }
  );
  const nTrials = el("input", { type: "text", id: "f-trials", value: state.params.n_trials });
  const searchSeed = el("input", { type: "text", id: "f-search-seed", value: state.params.search_seed });
  const metricOptions = KPI_CATALOG.filter((item) => item.rank).map((item) => [item.cli, item.label]);
  const metric = metricSelect(metricOptions, state.params.metric, (value) => {
    state.params.metric = value;
    if (valMetric) valMetric.value = value;
    syncTsPanel();
    syncSearch();
    refreshPreview();
    persist(true);
  });
  const trialsWrap = el("div", { className: "control", "data-field": "n-trials" }, [
    paramLabel("n-trials", "n-trials", { for: "f-trials" }),
    nTrials,
  ]);
  const seedWrap = el("div", { className: "control", "data-field": "search-seed" }, [
    paramLabel("search-seed", "search-seed", { for: "f-search-seed" }),
    seedField(searchSeed, () => {
      syncSearch();
      refreshPreview();
      persist(true);
    }),
  ]);
  bindHelp(searchMode.wrap, "search");
  bindHelp(metric.wrap, "metric");
  const metricWrap = el("div", { className: "control" }, [paramLabel("metric", "metric"), metric.wrap]);
  const computeTs = chipChoice(
    [
      ["on", "on"],
      ["off", "off"],
    ],
    state.params.compute_ts !== false ? "on" : "off",
    (value) => {
      state.params.compute_ts = value === "on";
      syncTsPanel();
      refreshPreview();
      persist(true);
    }
  );
  bindHelp(computeTs.wrap, "compute-ts");
  const tpeStartup = el("input", { type: "text", id: "f-tpe-startup", value: state.params.tpe_startup });
  const tpeGamma = el("input", { type: "text", id: "f-tpe-gamma", value: state.params.tpe_gamma });
  const tpeRandom = el("input", { type: "text", id: "f-tpe-random", value: state.params.tpe_random });
  const dePopulation = el("input", { type: "text", id: "f-de-population", value: state.params.de_population });
  const sampleWrap = el("div", { className: "control" }, [paramLabel("sample", "sample"), sampleMode.wrap]);
  const tpeStartupWrap = el("div", { className: "control", "data-field": "tpe-startup" }, [
    paramLabel("tpe-startup", "tpe-startup", { for: "f-tpe-startup" }),
    tpeStartup,
  ]);
  const tpeGammaWrap = el("div", { className: "control", "data-field": "tpe-gamma" }, [
    paramLabel("tpe-gamma", "tpe-gamma", { for: "f-tpe-gamma" }),
    tpeGamma,
  ]);
  const tpeInitWrap = el("div", { className: "control" }, [paramLabel("tpe-init", "tpe-init"), tpeInit.wrap]);
  const tpeRandomWrap = el("div", { className: "control", "data-field": "tpe-random" }, [
    paramLabel("tpe-random", "tpe-random", { for: "f-tpe-random" }),
    tpeRandom,
  ]);
  const dePopWrap = el("div", { className: "control", "data-field": "de-population" }, [
    paramLabel("de-population", "de-population", { for: "f-de-population" }),
    dePopulation,
  ]);
  bindHelp(sampleMode.wrap, "sample");
  bindHelp(tpeInit.wrap, "tpe-init");
  const searchMore = el("details", { className: "subpanel" }, [
    el("summary", { text: "More" }),
    seedWrap,
    sampleWrap,
  ]);
  const tpePanel = el("details", { className: "subpanel", open: "" }, [
    el("summary", { text: "TPE" }),
    tpeStartupWrap,
    tpeGammaWrap,
    tpeInitWrap,
    tpeRandomWrap,
  ]);
  const dePanel = el("details", { className: "subpanel", open: "" }, [
    el("summary", { text: "Differential Evolution" }),
    dePopWrap,
  ]);
  const stopPatience = el("input", { type: "text", id: "f-stop-patience", value: state.params.stop_patience || "" });
  const stopDelta = el("input", { type: "text", id: "f-stop-min-delta", value: state.params.stop_min_delta || "0" });
  const stopWindow = el("input", {
    type: "text",
    id: "f-stop-plateau-window",
    value: state.params.stop_plateau_window || "",
  });
  const stopRel = el("input", {
    type: "text",
    id: "f-stop-plateau-rel",
    value: state.params.stop_plateau_rel || "",
  });
  const repeatPrune = radioValue(
    "repeat-prune",
    [
      ["on", "on"],
      ["off", "off"],
    ],
    state.params.repeat_prune === false ? "off" : "on",
    (value) => {
      state.params.repeat_prune = value === "on";
      refreshPreview();
      persist(true);
    }
  );
  const repeatPruneAfter = el("input", {
    type: "text",
    id: "f-repeat-prune-after",
    value: state.params.repeat_prune_after || "2",
  });
  repeatPruneAfter.addEventListener("input", () => {
    state.params.repeat_prune_after = repeatPruneAfter.value.trim();
    refreshPreview();
    persist(true);
  });
  const stopPanel = el("details", { className: "subpanel" }, [
    el("summary", { text: "Stop" }),
    el("div", { className: "control", "data-field": "stop-patience" }, [
      paramLabel("stop-patience", "stop-patience", { for: "f-stop-patience" }),
      stopPatience,
    ]),
    el("div", { className: "control", "data-field": "stop-min-delta" }, [
      paramLabel("stop-min-delta", "stop-min-delta", { for: "f-stop-min-delta" }),
      stopDelta,
    ]),
    el("div", { className: "control", "data-field": "stop-plateau-window" }, [
      paramLabel("stop-plateau-window", "stop-plateau-window", { for: "f-stop-plateau-window" }),
      stopWindow,
    ]),
    el("div", { className: "control", "data-field": "stop-plateau-rel" }, [
      paramLabel("stop-plateau-rel", "stop-plateau-rel", { for: "f-stop-plateau-rel" }),
      stopRel,
    ]),
    el("div", { className: "control", "data-field": "repeat-prune" }, [
      paramLabel("repeat-prune", "repeat-prune"),
      repeatPrune.wrap,
    ]),
    el("div", { className: "control", "data-field": "repeat-prune-after" }, [
      paramLabel("repeat-prune-after", "repeat-prune-after", { for: "f-repeat-prune-after" }),
      repeatPruneAfter,
    ]),
  ]);
  searchBar.append(heading("Search", searchMode.wrap), trialsWrap, tpePanel, dePanel, stopPanel, searchMore);

  const specWidgets = {};

  function makeSpecRow(field) {
    const spec = state.params.specs[field.key];
    const include = el("input", { type: "checkbox", className: "star-input" });
    include.checked = spec.include;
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
      value: spec.value,
      placeholder: field.omit ? (field.key === "n_macro_clusters" ? "κ" : "per file") : "",
    });
    const lo = el("input", { type: "text", value: spec.lo, placeholder: "from" });
    const hi = el("input", { type: "text", value: spec.hi, placeholder: "to" });
    const list = el("input", {
      type: "text",
      className: "spec-list-input",
      value: spec.list || "",
      placeholder: "100, 140, 200",
    });
    let listed = spec.mode === "list";
    let logged = !!spec.log && !field.integer && !listed;
    const logChip = el("button", { type: "button", className: "chip", text: "log" });
    const listChip = el("button", { type: "button", className: "chip", text: "list" });
    const name = el("div", { className: "name", text: field.label, tabindex: "0" });
    bindHelp(name, field.flag);
    const row = el("div", { className: "spec-row", "data-field": field.key }, [
      el("div", { className: "spec-head" }, [star, name]),
      el("div", { className: "spec-controls" }, [value, lo, hi, list, logChip, listChip]),
    ]);

    function read() {
      const spec = state.params.specs[field.key];
      spec.include = include.checked;
      if (listed) spec.mode = "list";
      else spec.mode = include.checked ? "range" : "fixed";
      spec.value = value.value.trim();
      spec.lo = lo.value.trim();
      spec.hi = hi.value.trim();
      spec.list = list.value.trim();
      spec.log = logged && !field.integer && !listed;
    }

    function sync() {
      read();
      const searching = state.params.search !== "off";
      const ranged = searching && include.checked && fieldActive(state.params, field.key);
      const showList = ranged && listed;
      star.hidden = !searching;
      star.classList.toggle("on", include.checked);
      star.setAttribute("aria-pressed", include.checked ? "true" : "false");
      value.hidden = ranged;
      lo.hidden = !ranged || showList;
      hi.hidden = !ranged || showList;
      list.hidden = !showList;
      logChip.hidden = !ranged || field.integer;
      listChip.hidden = !ranged;
      logChip.classList.toggle("on", logged && !listed);
      listChip.classList.toggle("on", listed);
    }

    function onEdit(fromInclude) {
      if (fromInclude && include.checked && searchMode.value !== "off") {
        if (!lo.value.trim()) lo.value = value.value.trim();
        if (!hi.value.trim()) hi.value = value.value.trim();
      }
      sync();
      refreshPreview();
      persist(true);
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
    specWidgets[field.key] = {
      sync,
      value,
      lo,
      hi,
      list,
      include,
      setFlags(next) {
        listed = next.mode === "list";
        logged = !!next.log && !field.integer && !listed;
      },
    };
    return row;
  }

  const byKey = (fields, keys) => keys.map((key) => makeSpecRow(fields.find((field) => field.key === key)));
  const sdoPanel = el("details", { className: "panel", open: "" }, [
    el("summary", { text: "SDO" }),
    el("div", { className: "spec-list" }, byKey(SDO_FIELDS, ["k", "x", "rho"])),
  ]);

  const trialPanel = el("details", { className: "panel stack", open: "" });
  const inputs = {};
  const trialControls = {};
  for (const [key, label] of TRIAL_FIELDS) {
    const input = el("input", { type: "text", value: state.params[key], id: `f-${key}` });
    input.addEventListener("input", () => {
      state.params[key] = input.value.trim();
      refreshPreview();
      persist(true);
    });
    inputs[key] = input;
    const field = key === "seed" ? seedField(input, () => {
      state.params.seed = input.value.trim();
      refreshPreview();
      persist(true);
    }) : input;
    trialControls[key] = el("div", { className: "control", "data-field": key }, [
      paramLabel(label, label, { for: `f-${key}` }),
      field,
    ]);
  }
  const repeatHint = el("p", { className: "field-hint" });
  repeatHint.hidden = true;
  trialPanel.appendChild(repeatHint);

  const batchMode = chipChoice(
    [
      ["incremental", "incremental"],
      ["parallel", "parallel"],
    ],
    state.params.batch_mode,
    (value) => {
      state.params.batch_mode = value;
      refreshPreview();
      persist(true);
    }
  );
  const samplingMode = chipChoice(
    [
      ["weighted", "on"],
      ["off", "off"],
    ],
    state.params.weighted_sampling === false ? "off" : "weighted",
    (value) => {
      state.params.weighted_sampling = value === "weighted";
      refreshPreview();
      persist(true);
    }
  );
  const repairMode = radioValue(
    "repair",
    [
      ["full", "full"],
      ["candidate", "candidate"],
      ["frozen", "frozen"],
    ],
    state.params.sample_repair || "full",
    (value) => {
      state.params.sample_repair = value;
      refreshPreview();
      persist(true);
    }
  );
  const observeMode = chipChoice(
    [
      ["on", "on"],
      ["off", "off"],
    ],
    state.params.weighted_observe ? "on" : "off",
    (value) => {
      state.params.weighted_observe = value === "on";
      refreshPreview();
      persist(true);
    }
  );
  const chunk = el("input", { type: "text", id: "f-chunk", value: state.params.chunk_size });
  chunk.addEventListener("input", () => {
    state.params.chunk_size = chunk.value.trim();
    refreshPreview();
    persist(true);
  });
  inputs.chunk_size = chunk;
  const warmup = radioValue(
    "warmup",
    [
      ["on", "on"],
      ["off", "off"],
    ],
    state.params.reverse_warmup ? "on" : "off",
    (value) => {
      state.params.reverse_warmup = value === "on";
      refreshPreview();
      persist(true);
    }
  );
  const ratioAgg = radioValue(
    "ratio-agg",
    [
      ["geometric-mean", "geometric-mean"],
      ["mean", "mean"],
      ["median", "median"],
      ["min", "min"],
      ["max", "max"],
    ],
    state.params.ratio_agg || "geometric-mean",
    (value) => {
      state.params.ratio_agg = value;
      refreshPreview();
      persist(true);
    }
  );
  const observeRatioAgg = radioValue(
    "observe-ratio-agg",
    [
      ["geometric-mean", "geometric-mean"],
      ["mean", "mean"],
      ["median", "median"],
      ["min", "min"],
      ["max", "max"],
    ],
    state.params.observe_ratio_agg || "geometric-mean",
    (value) => {
      state.params.observe_ratio_agg = value;
      refreshPreview();
      persist(true);
    }
  );
  const aggOptions = [
    ["geometric-mean", "geometric-mean"],
    ["mean", "mean"],
    ["median", "median"],
    ["min", "min"],
    ["max", "max"],
  ];
  const scoreNow = state.params.outlier_score || "both";
  const absoluteAgg = radioValue(
    "absolute-outlier-agg",
    aggOptions,
    state.params.absolute_outlier_agg || "median",
    (value) => {
      state.params.absolute_outlier_agg = value;
      refreshPreview();
      persist(true);
    }
  );
  const relativeAgg = radioValue(
    "relative-outlier-agg",
    aggOptions,
    state.params.relative_outlier_agg || "geometric-mean",
    (value) => {
      state.params.relative_outlier_agg = value;
      refreshPreview();
      persist(true);
    }
  );
  const labelOutliers = chipChoice(
    [
      ["on", "on"],
      ["off", "off"],
    ],
    state.params.label_outliers ? "on" : "off",
    (value) => {
      state.params.label_outliers = value === "on";
      syncAlgorithms();
      refreshPreview();
      persist(true);
    }
  );
  const fitWeight = radioValue(
    "fit-weight",
    [
      ["on", "on"],
      ["off", "off"],
    ],
    state.params.weight_labels_by_fit ? "on" : "off",
    (value) => {
      state.params.weight_labels_by_fit = value === "on";
      refreshPreview();
      persist(true);
    }
  );
  const sampleCurve = el("div", { className: "spec-list", id: "sample-curve" }, byKey(SDO_FIELDS, ["neutral_ratio", "max_weight"]));
  const ratioWrap = el("div", { className: "control", "data-field": "ratio-agg" }, [paramLabel("ratio-agg", "ratio-agg"), ratioAgg.wrap]);
  const repairWrap = el("div", { className: "control" }, [paramLabel("sample-repair", "sample-repair"), repairMode.wrap]);
  const observeCurve = el("div", { className: "spec-list", id: "observe-curve" }, byKey(SDO_FIELDS, ["observe_neutral_ratio", "observe_max_weight"]));
  const observeRatioWrap = el("div", { className: "control", "data-field": "observe-ratio-agg" }, [
    paramLabel("observe-ratio-agg", "observe-ratio-agg"),
    observeRatioAgg.wrap,
  ]);
  const compPanel = el("details", { className: "panel stack", open: "" }, [
    el("summary", { text: "Complementarity" }),
    el("details", { className: "subpanel", open: "" }, [
      heading("Sampling", samplingMode.wrap),
      sampleCurve,
      ratioWrap,
      repairWrap,
    ]),
    el("details", { className: "subpanel", open: "" }, [
      heading("Observing", observeMode.wrap),
      observeCurve,
      observeRatioWrap,
    ]),
  ]);
  const chunkWrap = el("div", { className: "control", "data-field": "chunk_size" }, [paramLabel("chunk-size", "chunk-size", { for: "f-chunk" }), chunk]);
  const streamSub = el("details", { className: "subpanel" }, [
    el("summary", { text: "Batch details" }),
    chunkWrap,
  ]);
  const streamPanel = el("details", { className: "panel stack", open: "" }, [
    heading("Stream", bindHelp(batchMode.wrap, "batch-mode")),
    el("div", { className: "spec-list" }, STREAM_FIELDS.map(makeSpecRow)),
    streamSub,
  ]);
  const refProb = el("input", { type: "text", id: "f-ref-prob", value: state.params.outlier_ref_prob });
  refProb.addEventListener("input", () => {
    state.params.outlier_ref_prob = refProb.value.trim();
    refreshPreview();
    persist(true);
  });
  const relativeChip = chipChoice(
    [
      ["on", "on"],
      ["off", "off"],
    ],
    scoreNow === "absolute" ? "off" : "on",
    () => applyScoreChips()
  );
  const absoluteChip = chipChoice(
    [
      ["on", "on"],
      ["off", "off"],
    ],
    scoreNow === "relative" ? "off" : "on",
    () => applyScoreChips()
  );
  function applyScoreChips() {
    let rel = relativeChip.value === "on";
    let abs = absoluteChip.value === "on";
    if (!rel && !abs) {
      absoluteChip.value = "on";
      abs = true;
    }
    state.params.outlier_score = rel && abs ? "both" : rel ? "relative" : "absolute";
    refreshPreview();
    persist(true);
  }
  const relFields = el("div", {}, [
    el("div", { className: "spec-list" }, OUTLIER_FIELDS.map(makeSpecRow)),
    el("div", { className: "control", "data-field": "outlier-ref-prob" }, [paramLabel("outlier-ref-prob", "outlier-ref-prob", { for: "f-ref-prob" }), refProb]),
    el("div", { className: "control", "data-field": "relative_outlier_agg" }, [paramLabel("relative-outlier-agg", "relative-outlier-agg"), relativeAgg.wrap]),
  ]);
  const absFields = el("div", { className: "control", "data-field": "absolute_outlier_agg" }, [
    paramLabel("absolute-outlier-agg", "absolute-outlier-agg"),
    absoluteAgg.wrap,
  ]);
  const relBlock = el("details", { className: "subpanel", open: "" }, [heading("Relative", relativeChip.wrap), relFields]);
  const absBlock = el("details", { className: "subpanel", open: "" }, [heading("Absolute", absoluteChip.wrap), absFields]);
  const outlierPanel = el("details", { className: "panel stack", open: "" }, [
    heading("Outlier score", labelOutliers.wrap),
    relBlock,
    absBlock,
  ]);
  const fitWrap = el("div", { className: "control" }, [paramLabel("weight-labels-by-fit", "weight-labels-by-fit"), fitWeight.wrap]);
  const clusterPanel = el("details", { className: "panel stack", open: "" }, [
    el("summary", { text: "Clustering" }),
    el("div", { className: "spec-list" }, byKey(CLUSTER_FIELDS, ["chi", "zeta"])),
    el("details", { className: "subpanel" }, [
      el("summary", { text: "More" }),
      el("div", { className: "spec-list" }, byKey(CLUSTER_FIELDS, ["e", "chi_buffer"])),
      fitWrap,
    ]),
  ]);
  const nExperiments = el("input", { type: "text", id: "f-n-experiments", value: state.params.n_experiments || "1" });
  const valFraction = el("input", { type: "text", id: "f-val-fraction", value: state.params.val_fraction || "0.5" });
  const valOffset = el("input", { type: "text", id: "f-val-offset", value: state.params.score_offset });
  const testOffset = el("input", { type: "text", id: "f-test-offset", value: state.params.test_score_offset || state.params.score_offset });
  const valMetric = metricSelect(metricOptions, state.params.metric || "ari", (value) => {
    state.params.metric = value;
    metric.value = value;
    syncTsPanel();
    syncSearch();
    refreshPreview();
    persist(true);
  });
  const repeatAgg = radioValue(
    "repeat-agg",
    REPEAT_AGGS,
    state.params.repeat_agg || "penalized-median",
    (value) => {
      state.params.repeat_agg = value;
      repeatParam.placeholder = REPEAT_AGG_DEFAULTS[value] || "";
      refreshPreview();
      persist(true);
    }
  );
  const repeatParam = el("input", {
    type: "text",
    id: "f-repeat-param",
    value: state.params.repeat_agg_param || "",
    placeholder: REPEAT_AGG_DEFAULTS[state.params.repeat_agg || "penalized-median"] || "0",
  });
  repeatParam.addEventListener("input", () => {
    state.params.repeat_agg_param = repeatParam.value.trim();
    refreshPreview();
    persist(true);
  });
  const testContinue = radioValue(
    "test-continue",
    [
      ["on", "on"],
      ["off", "off"],
    ],
    state.params.test_continue ? "on" : "off",
    (value) => {
      state.params.test_continue = value === "on";
      refreshPreview();
      persist(true);
    }
  );
  const repeatHelp = () => REPEAT_AGG_HELP[state.params.repeat_agg || "penalized-median"] || "";
  const valOffsetWrap = el("div", { className: "control" }, [paramLabel("score-offset", "score-offset", { for: "f-val-offset" }), valOffset]);
  const valMetricWrap = el("div", { className: "control" }, [paramLabel("metric", "metric"), valMetric.wrap]);
  const repeatAggWrap = el("div", { className: "control" }, [liveLabel("repeat-agg", repeatHelp), repeatAgg.wrap]);
  const repeatParamWrap = el("div", { className: "control" }, [liveLabel("repeat-agg-param", repeatHelp, { for: "f-repeat-param" }), repeatParam]);
  const testOffsetWrap = el("div", { className: "control" }, [paramLabel("test-score-offset", "test-score-offset", { for: "f-test-offset" }), testOffset]);
  const valFields = el("div", { className: "stack" });
  const testFields = el("div", { className: "stack" });
  const experimentOn = el("input", { type: "checkbox" });
  experimentOn.checked = pageMode !== "trial" && state.params.experiment === true;
  experimentOn.addEventListener("click", (event) => event.stopPropagation());
  experimentOn.addEventListener("change", () => {
    syncSearch({ swap: true });
    refreshPreview();
    persist(true);
  });
  const experimentToggle = el("label", { className: "radio" }, [experimentOn, "on"]);
  experimentToggle.addEventListener("click", (event) => event.stopPropagation());
  const experimentPanel = el("details", { className: "panel stack", open: "" }, [
    el("summary", { text: "Experiment" }),
    el("div", { className: "control" }, [paramLabel("Runs", "n-experiments", { for: "f-n-experiments" }), nExperiments]),
    el("div", { className: "control" }, [paramLabel("Validation fraction", "val-fraction", { for: "f-val-fraction" }), valFraction]),
    el("div", { className: "control" }, [paramLabel("Continue", "test-continue"), testContinue.wrap]),
    el("details", { className: "subpanel", open: "" }, [
      el("summary", { text: "Validation" }),
      valFields,
    ]),
    el("details", { className: "subpanel", open: "" }, [
      el("summary", { text: "Test" }),
      testFields,
    ]),
  ]);
  valOffset.addEventListener("input", () => {
    state.params.score_offset = valOffset.value.trim();
    const trialOffset = trialControls.score_offset.querySelector("input");
    if (trialOffset) trialOffset.value = state.params.score_offset;
    refreshPreview();
    persist(true);
  });
  inputs.score_offset.addEventListener("input", () => {
    valOffset.value = state.params.score_offset;
  });
  nExperiments.addEventListener("input", () => {
    state.params.n_experiments = nExperiments.value.trim();
    syncPlace();
    refreshPreview();
    persist(true);
  });
  valFraction.addEventListener("input", () => {
    state.params.val_fraction = valFraction.value.trim();
    refreshPreview();
    persist(true);
  });
  testOffset.addEventListener("input", () => {
    state.params.test_score_offset = testOffset.value.trim();
    refreshPreview();
    persist(true);
  });
  const algorithmMode = radioValue("algorithm", ALGORITHMS, state.params.algorithm || "sdostream-c", (value) => {
    state.params.algorithm = value;
    syncAlgorithms();
    refreshEditor();
    refreshPreview();
    persist(true);
  });
  bindHelp(algorithmMode.wrap, "algorithm");
  const algorithmChecks = el("div", { className: "radio-row" });
  const algoBoxes = {};
  for (const [value, label] of ALGORITHMS) {
    const box = el("input", { type: "checkbox", value });
    box.checked = (state.params.algorithms || ["sdostream-c"]).includes(value);
    box.addEventListener("change", () => {
      const picked = ALGORITHMS.map(([token]) => token).filter((token) => algoBoxes[token].checked);
      if (!picked.length) {
        box.checked = true;
        return;
      }
      state.params.algorithms = picked;
      syncAlgorithms();
      refreshPreview();
      persist(true);
    });
    algoBoxes[value] = box;
    algorithmChecks.appendChild(el("label", { className: "radio" }, [box, label]));
  }
  const algoButtons = [];
  const algoWrap = el("span", { className: "place-chips" });
  function paintAlgos() {
    const outlier = state.params.task === "outlier";
    const selected = new Set(selectedAlgorithms(state.params));
    for (const button of algoButtons) {
      const token = button.dataset.value;
      const allowed = outlier ? token === "sdostream" : token !== "sdostream";
      button.hidden = !allowed;
      button.classList.toggle("on", allowed && selected.has(token));
    }
  }
  for (const [token, label] of ALGORITHMS) {
    const button = el("button", { type: "button", className: "chip place-chip", text: label });
    button.dataset.value = token;
    button.addEventListener("click", () => {
      if (state.params.task === "outlier") return;
      if (state.params.experiment) {
        const picked = new Set(selectedAlgorithms(state.params));
        if (picked.has(token)) {
          if (picked.size === 1) return;
          picked.delete(token);
        } else picked.add(token);
        state.params.algorithms = [...picked];
        state.params.algorithm = state.params.algorithms[0];
      } else {
        state.params.algorithm = token;
        state.params.algorithms = [token];
      }
      paintAlgos();
      syncAlgorithms();
      refreshEditor();
      refreshPreview();
      persist(true);
    });
    algoButtons.push(button);
    algoWrap.appendChild(button);
  }
  const algoPanel = el("div", { className: "panel stack" }, [
    el("div", { className: "panel-head" }, [el("span", { text: "Algorithms" }), algoWrap]),
  ]);
  trialPanel.append(
    heading("Evaluation", el("span", { className: "place-chips" }, [taskCluster, taskOutlier])),
    trialControls.n_repeats,
    metricWrap,
    repeatAggWrap,
    repeatParamWrap,
    repeatHint,
    el("details", { className: "subpanel" }, [
      el("summary", { text: "More" }),
      trialControls.seed,
      el("div", { className: "control" }, [paramLabel("reverse-warmup", "reverse-warmup"), warmup.wrap]),
    ])
  );
  const tsInputs = {};
  for (const [key, flag] of [
    ["ts_window", "ts-window"],
    ["ts_neighbors", "ts-neighbors"],
    ["ts_sigma", "ts-sigma"],
  ]) {
    const input = el("input", { type: "text", value: state.params[key] ?? "", id: `f-${key}` });
    input.addEventListener("input", () => {
      state.params[key] = input.value.trim();
      refreshPreview();
      persist(true);
    });
    tsInputs[key] = input;
    tsInputs[`${key}_wrap`] = el("div", { className: "control", "data-field": key }, [
      paramLabel(flag, flag, { for: `f-${key}` }),
      input,
    ]);
  }
  const tsBlock = el("details", { className: "subpanel", open: "" }, [
    heading("Temporal Silhouette", computeTs.wrap),
    tsInputs.ts_window_wrap,
    tsInputs.ts_neighbors_wrap,
    tsInputs.ts_sigma_wrap,
  ]);
  const windowGroup = trialControls.window;
  const cmmGroup = trialControls.cmm_horizon;
  const outlierKpiGroup = trialControls.outlier_fpr;
  const offsetGroup = trialControls.score_offset;
  const kpiPanel = el("details", { className: "panel stack", open: "" }, [
    el("summary", { text: "KPI" }),
    offsetGroup,
    trialControls.horizon,
    windowGroup,
    cmmGroup,
    outlierKpiGroup,
    tsBlock,
  ]);
  const dbPanel = el("details", { className: "panel", open: "" }, [
    el("summary", { text: "DBSTREAM" }),
    el("div", { className: "spec-list" }, DBSTREAM_FIELDS.map(makeSpecRow)),
  ]);
  const denPanel = el("details", { className: "panel", open: "" }, [
    el("summary", { text: "DenStream" }),
    el("div", { className: "spec-list" }, DENSTREAM_FIELDS.map(makeSpecRow)),
  ]);
  const cluPanel = el("details", { className: "panel", open: "" }, [
    el("summary", { text: "CluStream" }),
    el("div", { className: "spec-list" }, CLUSTREAM_FIELDS.map(makeSpecRow)),
  ]);
  root.append(
    algoPanel,
    trialPanel,
    experimentPanel,
    searchBar,
    sdoPanel,
    streamPanel,
    compPanel,
    outlierPanel,
    clusterPanel,
    dbPanel,
    denPanel,
    cluPanel,
    kpiPanel
  );

  const schema = await loadSchema().catch(() => null);
  const settingsRes = await fetch("/api/settings").catch(() => null);
  const settings = settingsRes && settingsRes.ok ? await settingsRes.json() : {};
  const paramCatalog = settings.catalog && typeof settings.catalog === "object" ? settings.catalog : {};
  function currentAlgorithm() {
    if (state.params.task === "outlier") return "sdostream";
    return state.params.algorithm || "sdostream-c";
  }
  function fieldsFor(algorithmName) {
    if (algorithmName === "dbstream") return DBSTREAM_FIELDS;
    if (algorithmName === "denstream") return DENSTREAM_FIELDS;
    if (algorithmName === "clustream") return CLUSTREAM_FIELDS;
    return SEARCH_FIELDS.filter(
      (field) => algorithmName !== "sdostream" || !CLUSTER_FIELDS.some((item) => item.key === field.key)
    );
  }
  function editorFieldsNow() {
    const algorithmName = currentAlgorithm();
    return fieldsFor(algorithmName)
      .filter((field) => {
        const flag = field.flag || field.label || field.key.replaceAll("_", "-");
        const entry = paramCatalog[`${algorithmName}:${flag}`];
        if (pageMode === "trial") return true;
        return !entry || entry.search !== false;
      })
      .map((field) => {
        const flag = field.flag || field.label || field.key.replaceAll("_", "-");
        const schemaField = (schema?.algorithms || [])
          .find((item) => item.name === algorithmName)
          ?.fields?.find((item) => item.name === flag);
        return { ...field, depends_on: schemaField?.depends_on || field.depends_on };
      });
  }
  const paramLineNode = el("div", { className: "meta param-line" });
  const editParams = el("button", { type: "button", text: "Edit parameters" });
  function paintParamLine() {
    paramLineNode.textContent = parameterLine(state.params, editorFieldsNow());
  }
  editParams.addEventListener("click", () => {
    openParamEditor({
      title: "Parameters",
      mode: state.params.search === "off" ? "fixed" : "search",
      fields: editorFieldsNow(),
      params: state.params,
      onApply() {
        paintParamLine();
        refreshPreview();
        persist(true);
      },
    });
  });
  root.appendChild(
    el("div", { className: "panel stack" }, [
      el("h3", { text: "Parameters" }),
      paramLineNode,
      editParams,
    ])
  );
  paintParamLine();

  const addHost = el("div", { className: "panel stack" }, [el("h3", { text: "Search dimensions" })]);
  let addList = null;
  let addAlgo = "";
  let addGrid = false;
  function paintAddList() {
    addHost.hidden = pageMode === "trial";
    if (pageMode === "trial") {
      return;
    }
    const algo = currentAlgorithm();
    const grid = state.params.search === "grid";
    if (!addList || addAlgo !== algo || addGrid !== grid) {
      addHost.querySelector(".add-list")?.remove();
      addList = mountAddList(addHost, {
        fields: editorFieldsNow(),
        params: state.params,
        core: coreOffer(schema, algo),
        catalog: paramCatalog,
        algorithm: algo,
        grid,
        onChange() {
          refreshPreview();
          persist(true);
        },
      });
      addAlgo = algo;
      addGrid = grid;
    } else {
      addList.paint();
    }
  }
  root.appendChild(addHost);
  paintAddList();
  refreshEditor = () => {
    paintParamLine();
    paintAddList();
    refreshPreview();
  };
  if (pageMode === "experiment") {
    const factorHost = el("div", { className: "panel stack" }, [el("h3", { text: "Arms and factors" })]);
    const armFields = ARM_FIELDS.filter((field) => {
      const flag = String(field.key || "").replaceAll("_", "-");
      const names = selectedAlgorithms(state.params);
      return names.some((name) => {
        const entry = paramCatalog[`${name}:${flag}`];
        return !entry || entry.arm !== false;
      });
    });
    mountFactorList(factorHost, {
      fields: armFields,
      params: state.params,
      onChange() {
        refreshPreview();
        persist(true);
      },
    });
    root.appendChild(factorHost);
  }
  for (const panel of [sdoPanel, streamPanel, compPanel, outlierPanel, clusterPanel, dbPanel, denPanel, cluPanel]) {
    panel.hidden = true;
  }
  for (const star of root.querySelectorAll(".spec-row .star")) star.hidden = true;

  function syncAlgorithms() {
    if (!algorithmUiReady) return;
    const experiment = state.params.experiment === true;
    algorithmMode.wrap.hidden = experiment;
    algorithmChecks.hidden = !experiment || state.params.task === "outlier";
    const active = new Set(selectedAlgorithms(state.params));
    const stream = active.has("sdostream-c") || active.has("sdostream");
    sdoPanel.hidden = !stream;
    streamPanel.hidden = !stream;
    compPanel.hidden = !stream;
    outlierPanel.hidden = !stream;
    clusterPanel.hidden = !active.has("sdostream-c");
    const clusterTask = state.params.task !== "outlier";
    windowGroup.hidden = !clusterTask;
    cmmGroup.hidden = !clusterTask;
    tsBlock.hidden = !clusterTask;
    outlierKpiGroup.hidden = clusterTask && state.params.label_outliers === false;
    paintAlgos();
    const family = state.params.task === "outlier" ? "sdostream" : "sdostream-c";
    const allowed = new Set(
      searchMetrics(favoriteKpis, family, { labelOutliers: state.params.label_outliers !== false }).map((item) => item.cli)
    );
    for (const [token] of metricOptions) {
      const off = !allowed.has(token);
      metric.setOptionDisabled(token, off);
      if (valMetric) valMetric.setOptionDisabled(token, off);
    }
    if (algorithmMode) algorithmMode.wrap.hidden = experiment || state.params.task === "outlier";
    dbPanel.hidden = !active.has("dbstream");
    denPanel.hidden = !active.has("denstream");
    cluPanel.hidden = !active.has("clustream");
    const deterministic =
      active.size > 0 && [...active].every((token) => token === "dbstream" || token === "denstream");
    const repeats = inputs.n_repeats;
    if (repeats) {
      repeats.disabled = deterministic;
      if (deterministic && state.params.n_repeats !== "1") {
        repeats.value = "1";
        state.params.n_repeats = "1";
      }
    }
    for (const [token, box] of Object.entries(algoBoxes)) {
      box.checked = (state.params.algorithms || ["sdostream-c"]).includes(token);
    }
    algorithmMode.value = state.params.algorithm || "sdostream-c";
    algorithmMode.setOptionDisabled("sdostream", state.params.task !== "outlier");
    for (const label of algorithmMode.wrap.querySelectorAll("label")) {
      const input = label.querySelector("input");
      if (input?.value === "sdostream") label.hidden = state.params.task !== "outlier";
    }
    for (const label of algorithmChecks.querySelectorAll("label")) {
      const input = label.querySelector("input");
      if (input) label.hidden = input.value === "sdostream" ? state.params.task !== "outlier" : false;
    }
    sdoPanel.hidden = true;
    dbPanel.hidden = true;
    denPanel.hidden = true;
    cluPanel.hidden = true;
    streamPanel.hidden = !stream;
    compPanel.hidden = !stream;
    outlierPanel.hidden = !stream;
    clusterPanel.hidden = !active.has("sdostream-c");
    for (const panel of [streamPanel, compPanel, outlierPanel, clusterPanel]) {
      for (const list of panel.querySelectorAll(".spec-list")) list.hidden = true;
    }
  }
  algorithmUiReady = true;
  syncAlgorithms();

  const forkWidgets = [];
  const forkSvg =
    '<svg viewBox="0 0 24 24" aria-hidden="true"><line x1="6" x2="6" y1="3" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/></svg>';
  function attachFork(key) {
    const field = ARM_FIELDS.find((item) => item.key === key);
    const wrap = {
      weighted_sampling: samplingMode.wrap,
      weighted_observe: observeMode.wrap,
      sample_repair: repairMode.wrap,
      ratio_agg: ratioAgg.wrap,
      observe_ratio_agg: observeRatioAgg.wrap,
      absolute_outlier_agg: absoluteAgg.wrap,
      relative_outlier_agg: relativeAgg.wrap,
      label_outliers: labelOutliers.wrap,
      weight_labels_by_fit: fitWeight.wrap,
    }[key];
    if (!field || !wrap || !wrap.parentElement) return;
    const fork = el("button", {
      type: "button",
      className: "fork",
      title: "Arme aus diesem Schalter",
      "aria-label": "Arme aus diesem Schalter",
    });
    fork.innerHTML = forkSvg;
    const parent = wrap.parentElement;
    const name = [...parent.children].find(
      (node) => node.tagName === "LABEL" || node.classList.contains("summary-label")
    );
    const line = el("span", { className: "fork-line" });
    if (name) {
      name.replaceWith(line);
      line.append(fork, name);
    } else {
      parent.insertBefore(line, wrap);
      line.append(fork);
    }
    let picks = el("div", { className: "radio-row fork-picks" });
    for (const [value, label] of field.levels) {
      const box = el("input", { type: "checkbox", value });
      box.addEventListener("change", () => {
        const flag = state.params.arm_flags[key] || { on: true, values: [] };
        const values = new Set(flag.values || []);
        if (box.checked) values.add(value);
        else values.delete(value);
        state.params.arm_flags[key] = { on: true, values: [...values] };
        refreshPreview();
        persist(true);
      });
      picks.appendChild(el("label", { className: "radio" }, [box, label]));
    }
    parent.insertBefore(picks, wrap);
    fork.addEventListener("click", () => {
      const flag = state.params.arm_flags[key] || { on: false, values: [] };
      const on = !flag.on;
      const values = on ? (flag.values && flag.values.length ? flag.values : field.levels.map((level) => level[0])) : flag.values || [];
      state.params.arm_flags[key] = { on, values };
      syncForks();
      refreshPreview();
      persist(true);
    });
    forkWidgets.push({ key, fork, picks, wrap, field });
  }
  for (const field of ARM_FIELDS) attachFork(field.key);

  function syncForks() {
    const show = false && state.params.experiment === true;
    for (const widget of forkWidgets) {
      const flag = state.params.arm_flags[widget.key] || {};
      widget.fork.hidden = !show;
      widget.fork.classList.toggle("on", !!flag.on);
      widget.fork.setAttribute("aria-pressed", flag.on ? "true" : "false");
      const picking = show && !!flag.on;
      widget.wrap.hidden = picking;
      widget.picks.hidden = !picking;
      const picked = new Set(flag.values || []);
      for (const box of widget.picks.querySelectorAll("input")) box.checked = picked.has(box.value);
    }
  }

  function setGroupDisabled(node, disabled) {
    if (!node) return;
    for (const input of node.querySelectorAll("input, select, button")) input.disabled = disabled;
  }

  function syncDeps() {
    const score = state.params.outlier_score || "both";
    const samplingOn = state.params.weighted_sampling !== false;
    const observeOn = state.params.weighted_observe === true;
    const clusterTask = state.params.task !== "outlier";
    const relativeOn = score === "relative" || score === "both";
    const absoluteOn = score === "absolute" || score === "both";
    labelOutliers.wrap.hidden = !clusterTask;
    relativeChip.setDisabled(!clusterTask ? false : true);
    if (clusterTask && relativeChip.value !== "on") relativeChip.value = "on";
    setGroupDisabled(sampleCurve, !samplingOn);
    setGroupDisabled(ratioWrap, !samplingOn);
    setGroupDisabled(repairWrap, !samplingOn);
    setGroupDisabled(observeCurve, !observeOn);
    setGroupDisabled(observeRatioWrap, !observeOn);
    chunkWrap.hidden = state.params.batch_mode !== "parallel";
    setGroupDisabled(chunkWrap, state.params.batch_mode !== "parallel");
    streamSub.hidden = chunkWrap.hidden;
    setGroupDisabled(relFields, !relativeOn);
    setGroupDisabled(absFields, !absoluteOn);
    fitWrap.hidden = !absoluteOn && score === "relative";
  }

  function loadDatasetSlot(id) {
    const slot = state.params.experiment ? "experiment" : state.params.search === "off" ? "run" : "search";
    const saved = sanitizeParams(store.datasets[id]?.[slot]);
    if (!saved) return;
    if (slot === "run") {
      saved.search = "off";
      saved.experiment = false;
    }
    if (slot === "search") saved.experiment = false;
    if (slot === "experiment") saved.experiment = true;
    restoring = true;
    applyStored(saved);
    restoring = false;
  }

  function placeEvalRows(experiment) {
    offsetGroup.hidden = experiment;
    metricWrap.hidden = experiment;
    if (experiment) {
      valFields.replaceChildren(valOffsetWrap, valMetricWrap, repeatAggWrap, repeatParamWrap);
      testFields.replaceChildren(testOffsetWrap);
    } else {
      trialControls.n_repeats.after(metricWrap, repeatAggWrap, repeatParamWrap);
    }
    syncTsPanel();
  }

  function ensureComputeTs(on) {
    state.params.compute_ts = on;
    computeTs.value = on ? "on" : "off";
  }

  function syncTsPanel() {
    const experiment = state.params.experiment === true;
    const metricIsTs = state.params.metric === "ts";
    if (!experiment && metricIsTs && state.params.compute_ts === false) ensureComputeTs(true);
    const computeOn = state.params.compute_ts !== false;
    metric.setOptionDisabled("ts", !experiment && !computeOn);
    valMetric.setOptionDisabled("ts", false);
    computeTs.setOptionDisabled("off", !experiment && metricIsTs);
    const needed = computeOn || (experiment && metricIsTs);
    tsBlock.classList.toggle("is-disabled", !needed);
    for (const key of ["ts_window", "ts_neighbors", "ts_sigma"]) {
      tsInputs[key].disabled = !needed;
    }
  }

  function syncSearch(opts = {}) {
    const prev = state.params.search;
    const prevExperiment = state.params.experiment === true;
    const experiment = pageMode === "experiment";
    const method = searchMode.value === "de" ? "de" : searchMode.value === "grid" ? "grid" : "tpe";
    const next = pageMode === "trial" ? "off" : pageMode === "random" ? "random" : method;
    state.params.search_method = pageMode === "random" ? "random" : method;
    const slotFor = (mode, isExperiment) => (isExperiment ? "experiment" : mode === "off" ? "run" : "search");
    const crossed = slotFor(prev, prevExperiment) !== slotFor(next, experiment);
    if (opts.swap && !restoring && crossed && state.selected.size === 1) {
      const id = [...state.selected][0];
      const saved = sanitizeParams(store.datasets[id]?.[slotFor(next, experiment)]);
      if (saved) {
        if (next === "off") saved.search = "off";
        saved.experiment = experiment;
        restoring = true;
        applyStored(saved);
        state.params.search = next;
        state.params.experiment = experiment;
        state.params.search_method = state.params.search_method || method;
        if (next === "tpe" || next === "de" || next === "grid") searchMode.value = next;
        experimentOn.checked = experiment;
        restoring = false;
        syncSearch();
        return;
      }
    }
    state.params.search = next;
    state.params.experiment = experiment;
    experimentPanel.hidden = pageMode !== "experiment";
    for (const node of experimentPanel.children) {
      if (node.tagName !== "SUMMARY") node.hidden = !experiment;
    }
    placeEvalRows(experiment);
    syncAlgorithms();
    if (experiment && !prevExperiment && state.params.task !== "outlier") {
      state.params.metric = "ts";
      ensureComputeTs(true);
      if (!String(state.params.test_score_offset || "").trim()) {
        state.params.test_score_offset = state.params.score_offset;
        testOffset.value = state.params.score_offset;
      }
      metric.value = "ts";
      valMetric.value = "ts";
      syncTsPanel();
    }
    syncForks();
    paintAddList();
    paintParamLine();
    state.params.n_trials = nTrials.value.trim();
    state.params.search_seed = searchSeed.value.trim();
    state.params.metric = metric.value;
    state.params.sample = sampleMode.value;
    state.params.tpe_init = tpeInit.value;
    state.params.tpe_startup = tpeStartup.value.trim();
    state.params.tpe_gamma = tpeGamma.value.trim();
    state.params.tpe_random = tpeRandom.value.trim();
    state.params.de_population = dePopulation.value.trim();
    state.params.stop_patience = stopPatience.value.trim();
    state.params.stop_min_delta = stopDelta.value.trim();
    state.params.stop_plateau_window = stopWindow.value.trim();
    state.params.stop_plateau_rel = stopRel.value.trim();
    state.params.repeat_prune = repeatPrune.value !== "off";
    state.params.repeat_prune_after = repeatPruneAfter.value.trim() || "2";
    const searching = state.params.search !== "off";
    searchBar.hidden = !searching;
    searchMode.wrap.hidden = !searching || next === "random";
    sampleWrap.hidden = next !== "random";
    tpePanel.hidden = next !== "tpe";
    dePanel.hidden = next !== "de";
    stopPanel.hidden = next !== "tpe" && next !== "de";
    if (searching) {
      if (prev === "off") {
        savedScatter = {
          no_viz: state.params.no_viz,
          viz: state.params.viz,
          touched: scatterTouched,
        };
      }
      state.params.no_viz = true;
      state.params.viz = false;
    } else if (prev !== "off" && savedScatter) {
      if (savedScatter.touched) {
        state.params.no_viz = savedScatter.no_viz;
        state.params.viz = savedScatter.viz;
        scatterTouched = true;
      } else {
        scatterTouched = false;
        applyScatterDefault(true);
      }
      savedScatter = null;
    }
    syncRepeatHint();
  }
  for (const node of [nTrials, searchSeed, tpeStartup, tpeGamma, tpeRandom, dePopulation, stopPatience, stopDelta, stopWindow, stopRel]) {
    node.addEventListener("input", () => {
      syncSearch();
      refreshPreview();
      persist(true);
    });
    node.addEventListener("change", () => {
      syncSearch();
      refreshPreview();
      persist(true);
    });
  }

  const preview = el("pre", { className: "terminal" });
  root.appendChild(el("div", { className: "panel" }, [el("h3", { text: "Command" }), preview]));
  const logDock = mountLogDock(root);

  function updateSearchCount() {
    const searching = state.params.search !== "off";
    const nSearch = [...CORE, ...ADVANCED].filter((field) => {
      const spec = state.params.specs[field.key];
      return spec && spec.include && fieldActive(state.params, field.key);
    }).length;
    if (state.params.experiment) {
      const nArms = expandArms(state.params).length;
      const names = selectedAlgorithms(state.params).map(
        (token) => ALGORITHMS.find(([value]) => value === token)?.[1] || token
      );
      searchCount.hidden = false;
      searchCount.textContent = nArms === 1 ? `1 Arm · ${names.join(", ")}` : `${nArms} Arme · ${names.join(", ")}`;
      searchCount.classList.toggle("warn", nArms >= 9);
      return;
    }
    searchCount.classList.remove("warn");
    searchCount.hidden = !searching;
    searchCount.textContent = searching
      ? nSearch === 1
        ? "Search over 1 parameter"
        : `Search over ${nSearch} parameters`
      : "";
  }

  function selectedTargets() {
    return catalog.targets.filter((t) => state.selected.has(t.id));
  }

  const EXPERIMENT_SHARD_CAP = 60;
  let lastExperimentShardDefault = 1;

  function sequentialSearch() {
    return state.params.search === "tpe" || state.params.search === "de";
  }

  function experimentShardDefault() {
    if (!state.params.experiment) return 1;
    return Math.min(EXPERIMENT_SHARD_CAP, Math.max(1, Number(state.params.n_experiments) || 1));
  }

  function shardMax(key) {
    if (key === "trial") {
      if (sequentialSearch()) return 1;
      if (state.params.search === "random") return Math.max(1, Number(state.params.n_trials) || 1);
      return 64;
    }
    if (key === "file") {
      const selected = selectedTargets();
      if (!selected.length) return 64;
      return Math.max(1, ...selected.map((target) => Number(target.n_files) || 1));
    }
    if (key === "repeat") {
      if (sequentialSearch()) return 1;
      return Math.max(1, Number(state.params.n_repeats) || 1);
    }
    if (key === "arm") return state.params.experiment ? Math.max(1, expandArms(state.params).length) : 1;
    if (key === "experiment") return experimentShardDefault();
    return 64;
  }

  function syncPlace() {
    const github = store.ui.place === "github";
    const sequential = sequentialSearch();
    const nextExperimentDefault = experimentShardDefault();
    remoteBar.hidden = !github;
    scenarioNameWrap.hidden = !github;
    scenarioCliWrap.hidden = !github;
    stopBtn.hidden = false;
    startBtn.textContent = "▶";
    startBtn.title = "Start";
    for (const item of shardInputs) {
      const show = github && ((item.key !== "arm" && item.key !== "experiment") || state.params.experiment);
      item.wrap.hidden = !show;
      const max = shardMax(item.key);
      item.input.max = String(max);
      item.input.disabled = !github || (sequential && (item.key === "trial" || item.key === "repeat"));
      let count = Math.round(Number(item.input.value) || 1);
      if (item.key === "experiment" && count === lastExperimentShardDefault) count = nextExperimentDefault;
      if (count > max) count = max;
      if (count < 1) count = 1;
      item.input.value = String(count);
    }
    lastExperimentShardDefault = nextExperimentDefault;
  }

  function shardPayload() {
    const extra = {};
    for (const item of shardInputs) {
      const max = shardMax(item.key);
      let count = Math.round(Number(item.input.value) || 1);
      if (!state.params.experiment && (item.key === "arm" || item.key === "experiment")) count = 1;
      if (sequentialSearch() && (item.key === "trial" || item.key === "repeat")) count = 1;
      count = Math.min(max, Math.max(1, count));
      extra[`${item.key}_shards`] = count;
      store.ui[`${item.key}_shards`] = count;
    }
    store.ui.place = store.ui.place === "github" ? "github" : "local";
    store.ui.scenario = scenarioName.value.trim();
    return extra;
  }

  async function submitScenario() {
    const targets = [...state.selected];
    if (targets.length === 0) {
      logDock.setStatus("Select at least one dataset.", "warn");
      return;
    }
    const name = scenarioName.value.trim();
    if (!/^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/.test(name)) {
      logDock.setStatus("Scenario name is missing or has invalid characters.", "warn");
      return;
    }
    if (!(await confirmSeeds())) return;
    persist("all", { flush: true });
    const shards = shardPayload();
    const jobs =
      shards.trial_shards *
      shards.file_shards *
      shards.repeat_shards *
      shards.arm_shards *
      shards.experiment_shards *
      Math.max(1, targets.length);
    if (jobs > 256) {
      state.statusHold = true;
      logDock.setStatus(`Shard product is ${jobs}; GitHub allows at most 256 jobs.`, "warn");
      await showJobLimit({
        jobs,
        trials: shards.trial_shards,
        files: shards.file_shards,
        repeats: shards.repeat_shards,
        arms: shards.arm_shards,
        experiments: shards.experiment_shards,
        datasets: targets.length,
      });
      return;
    }
    const payload = {
      ...state.params,
      ...shards,
      scenario: name,
      page: pageMode,
      form: {
        params: JSON.parse(JSON.stringify(state.params)),
        targets,
        page: pageMode,
      },
      mode: "draft",
      targets,
      overwrite: false,
      archive: false,
      activate: false,
      trial_out: null,
      no_viz: true,
      viz: false,
    };
    let res;
    let body = {};
    try {
      const settingsRes = await fetch("/api/settings");
      const settings = settingsRes.ok ? await settingsRes.json() : {};
      if (settings.dispatch && settings.token_set) payload.mode = "dispatch";
      res = await fetch("/api/scenario", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(payload),
      });
      body = await res.json().catch(() => ({}));
    } catch (err) {
      const message = err instanceof Error ? err.message : "Szenario-Anfrage fehlgeschlagen.";
      logDock.setStatus(message, "warn");
      return;
    }
    if (!res.ok) {
      const message = body.error || `Szenario fehlgeschlagen (HTTP ${res.status}).`;
      logDock.setStatus(message, "warn");
      const match = /Shard-Produkt ist (\d+)/.exec(message);
      if (match) {
        await showJobLimit({
          jobs: Number(match[1]),
          trials: shards.trial_shards,
          files: shards.file_shards,
          repeats: shards.repeat_shards,
          arms: shards.arm_shards,
          experiments: shards.experiment_shards,
          datasets: targets.length,
        });
      }
      return;
    }
    const lines = [body.path, body.command, body.warning].filter(Boolean);
    logDock.setStatus(lines.join(" · "), body.warning ? "warn" : "info");
    gitBranch = body.branch || gitBranch;
    await showGithubCommands({
      name,
      command: body.command,
      commands: body.commands,
    });
    fillBranch().catch(() => {});
  }

  let gitBranch = "HEAD";

  function scenarioCli(name) {
    const branch = gitBranch || "HEAD";
    const command = `gh workflow run eval.yml --ref ${branch} -f scenario=${name}.json`;
    const commands = [
      `git add ci/scenarios/${name}.json`,
      `git commit -m "Add scenario ${name}"`,
      "git push",
      command,
    ].join("\n");
    return { name, command, commands };
  }
  async function fillBranch() {
    const res = await fetch("/api/scenarios");
    if (!res.ok) return;
    const body = await res.json();
    if (body.branch) gitBranch = body.branch;
  }

  const PRESET_NAME = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;
  let presetNames = [];

  function presetNameValue() {
    return loadedPreset;
  }

  function setLoadedPreset(name) {
    loadedPreset = name || "";
    presetPick.value = loadedPreset && [...presetPick.options].some((option) => option.value === loadedPreset)
      ? loadedPreset
      : "";
  }

  function applyPreset(doc) {
    const params = sanitizeParams(doc.params);
    if (!params) {
      state.statusHold = true;
      logDock.setStatus(`Preset ${doc.name || ""} has no form state and cannot be loaded.`, "warn");
      return;
    }
    const nextPlace = doc.place === "github" ? "github" : "local";
    if (store.ui.place !== nextPlace) setPlace(nextPlace);
    restoring = true;
    applyStored(params);
    taskMemory.cluster = sanitizeParams(doc.tasks?.cluster);
    taskMemory.outlier = sanitizeParams(doc.tasks?.outlier);
    rememberTaskParams();
    scenarioName.value = typeof doc.scenario === "string" ? doc.scenario : "";
    store.ui.scenario = scenarioName.value.trim();
    const shards = doc.shards && typeof doc.shards === "object" ? doc.shards : {};
    for (const item of shardInputs) {
      if (shards[item.key] != null) item.input.value = String(shards[item.key]);
    }
    const wanted = Array.isArray(doc.selected) ? doc.selected.filter((id) => typeof id === "string") : [];
    const ids = wanted.filter((id) => known.has(id));
    const missing = wanted.filter((id) => !known.has(id));
    setSelection(ids);
    paintTask();
    syncAlgorithms();
    syncSearch();
    refreshPreview();
    restoring = false;
    setLoadedPreset(doc.name || presetNameValue());
    persist(true);
    state.statusHold = true;
    logDock.setStatus(
      missing.length
        ? `Loaded preset ${doc.name}. Unknown datasets: ${missing.join(", ")}.`
        : `Loaded preset ${doc.name}.`,
      missing.length ? "warn" : "info"
    );
  }

  async function fillPresets() {
    const res = await fetch(`/api/presets?page=${encodeURIComponent(pageMode)}`);
    if (!res.ok) return;
    const body = await res.json();
    presetNames = Array.isArray(body.presets) ? body.presets.filter((name) => typeof name === "string") : [];
    presetPick.replaceChildren(el("option", { value: "", text: "—" }));
    for (const name of presetNames) {
      presetPick.appendChild(el("option", { value: name, text: name }));
    }
    setLoadedPreset(presetNames.includes(loadedPreset) ? loadedPreset : "");
  }

  async function savePreset() {
    let name = presetNameValue();
    if (!name) {
      const asked = await askPresetName();
      if (asked == null) return;
      name = asked.trim();
    }
    if (!PRESET_NAME.test(name)) {
      state.statusHold = true;
      logDock.setStatus("Preset name is missing or has invalid characters.", "warn");
      return;
    }
    if (presetNames.includes(name) && !(await askOverwrite(`Preset ${name}`))) return;
    rememberTaskParams();
    snapshotStore(true);
    const place = store.ui.place === "github" ? "github" : "local";
    const cell = store.pages?.[pageMode]?.[place] || {};
    const payload = {
      name,
      page: pageMode,
      place,
      params: JSON.parse(JSON.stringify(state.params)),
      selected: [...state.selected].filter((id) => known.has(id)),
      tasks: {
        cluster: taskMemory.cluster,
        outlier: taskMemory.outlier,
      },
      scenario: cell.scenario || scenarioName.value.trim(),
      shards: cell.shards || Object.fromEntries(shardInputs.map((item) => [item.key, item.input.value])),
    };
    let res;
    let body = {};
    try {
      res = await fetch("/api/presets", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(payload),
      });
      body = await res.json().catch(() => ({}));
    } catch (err) {
      state.statusHold = true;
      logDock.setStatus(err instanceof Error ? err.message : "Failed to save preset.", "warn");
      return;
    }
    if (!res.ok) {
      state.statusHold = true;
      logDock.setStatus(body.error || `Preset save failed (HTTP ${res.status}).`, "warn");
      return;
    }
    loadedPreset = name;
    await fillPresets();
    persist(true);
    state.statusHold = true;
    logDock.setStatus(`Saved preset ${name}.`, "info");
  }

  async function loadPreset(name) {
    const res = await fetch(`/api/presets/${encodeURIComponent(pageMode)}/${encodeURIComponent(name)}`);
    const doc = await res.json().catch(() => ({}));
    if (!res.ok) {
      state.statusHold = true;
      logDock.setStatus(doc.error || `Preset missing (HTTP ${res.status}).`, "warn");
      return;
    }
    if (doc.page && doc.page !== pageMode) {
      state.statusHold = true;
      logDock.setStatus(`Preset ${name} belongs to ${doc.page} and cannot be loaded here.`, "warn");
      return;
    }
    applyPreset(doc);
  }

  function newPreset() {
    setLoadedPreset("");
    persist(true);
    state.statusHold = true;
    logDock.setStatus("Cleared the loaded preset name. The form is unchanged.", "info");
  }

  async function deletePreset() {
    const name = presetNameValue();
    if (!PRESET_NAME.test(name)) {
      state.statusHold = true;
      logDock.setStatus("No preset is loaded.", "warn");
      return;
    }
    if (!(await askDelete(`preset ${name}`))) return;
    let res;
    let body = {};
    try {
      res = await fetch("/api/presets/delete", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ page: pageMode, name }),
      });
      body = await res.json().catch(() => ({}));
    } catch (err) {
      state.statusHold = true;
      logDock.setStatus(err instanceof Error ? err.message : "Failed to delete preset.", "warn");
      return;
    }
    if (!res.ok) {
      state.statusHold = true;
      logDock.setStatus(body.error || `Preset delete failed (HTTP ${res.status}).`, "warn");
      return;
    }
    setLoadedPreset("");
    await fillPresets();
    persist(true);
    state.statusHold = true;
    logDock.setStatus(`Deleted preset ${name}.`, "info");
  }

  function refreshPreview() {
    syncPlace();
    syncDeps();
    updateSearchCount();
    const targets = selectedTargets();
    if (targets.length === 0) {
      preview.textContent = "No datasets selected.";
      return;
    }
    const cmds = commandsFor(targets, state.params, catalog.data_dir);
    preview.textContent = cmds.map(formatCommand).join("\n");
  }

  function applyStored(next) {
    state.params = next;
    if (!next.arm_flags || typeof next.arm_flags !== "object") next.arm_flags = {};
    experimentOn.checked = pageMode === "experiment";
    if (next.search === "de" || next.search === "tpe") searchMode.value = next.search;
    else if (next.search_method === "de" || next.search_method === "tpe" || next.search_method === "grid") {
      searchMode.value = next.search_method;
    }
    nExperiments.value = next.n_experiments || "1";
    valFraction.value = next.val_fraction || "0.5";
    valOffset.value = next.score_offset ?? "";
    testOffset.value = next.test_score_offset || next.score_offset || "0";
    testContinue.value = next.test_continue ? "on" : "off";
    valMetric.value = next.metric || "ts";
    computeTs.value = next.compute_ts !== false ? "on" : "off";
    repeatAgg.value = next.repeat_agg || "penalized-median";
    repeatParam.value = next.repeat_agg_param || "";
    repeatParam.placeholder = REPEAT_AGG_DEFAULTS[repeatAgg.value] || "0";
    metric.value = next.metric || "ari";
    syncForks();
    syncAlgorithms();
    sampleMode.value = next.sample || "uniform";
    tpeInit.value = next.tpe_init || "random";
    tpeStartup.value = next.tpe_startup;
    tpeGamma.value = next.tpe_gamma;
    tpeRandom.value = next.tpe_random;
    dePopulation.value = next.de_population || "20";
    stopPatience.value = next.stop_patience || "";
    stopDelta.value = next.stop_min_delta || "0";
    stopWindow.value = next.stop_plateau_window || "";
    stopRel.value = next.stop_plateau_rel || "";
    repeatPrune.value = next.repeat_prune === false ? "off" : "on";
    repeatPruneAfter.value = next.repeat_prune_after || "2";
    nTrials.value = next.n_trials;
    searchSeed.value = next.search_seed;
    metric.value = next.metric;
    for (const field of [...CORE, ...ADVANCED, ...BASELINE_FIELDS]) {
      const spec = next.specs[field.key];
      const widget = specWidgets[field.key];
      widget.value.value = spec.value;
      widget.lo.value = spec.lo;
      widget.hi.value = spec.hi;
      widget.include.checked = spec.include;
      widget.list.value = spec.list || "";
      widget.setFlags(spec);
    }
    for (const [key] of TRIAL_FIELDS) inputs[key].value = next[key];
    for (const key of ["ts_window", "ts_neighbors", "ts_sigma"]) {
      tsInputs[key].value = next[key] ?? "";
    }
    inputs.chunk_size.value = next.chunk_size;
    batchMode.value = next.batch_mode;
    samplingMode.value = samplingChoice(next);
    observeMode.value = next.weighted_observe ? "on" : "off";
    warmup.value = next.reverse_warmup ? "on" : "off";
    repairMode.value = next.sample_repair || "full";
    ratioAgg.value = next.ratio_agg || "geometric-mean";
    observeRatioAgg.value = next.observe_ratio_agg || "geometric-mean";
    const restoredScore = next.outlier_score || "both";
    relativeChip.value = restoredScore === "absolute" ? "off" : "on";
    absoluteChip.value = restoredScore === "relative" ? "off" : "on";
    state.params.outlier_score = restoredScore;
    absoluteAgg.value = next.absolute_outlier_agg || "median";
    relativeAgg.value = next.relative_outlier_agg || "geometric-mean";
    refProb.value = next.outlier_ref_prob || "0.5";
    labelOutliers.value = next.label_outliers ? "on" : "off";
    fitWeight.value = next.weight_labels_by_fit ? "on" : "off";
    if (!ALGORITHMS.some(([token]) => token === next.algorithm)) next.algorithm = "sdostream-c";
    if (!Array.isArray(next.algorithms) || !next.algorithms.length) next.algorithms = ["sdostream-c"];
    if (next.task === "outlier" && ["ari", "nmi", "purity", "ts"].includes(next.metric)) {
      next.metric = "outlier-roc-auc";
      metric.value = next.metric;
      valMetric.value = next.metric;
    }
    syncSearch();
    syncAlgorithms();
    syncTsPanel();
    refreshPreview();
  }

  function selectionScatterClass() {
    const selected = catalog.targets.filter((target) => state.selected.has(target.id));
    if (!selected.length) return null;
    return selected.some((target) => Number(target.n_files) > 1) ? "multi" : "single";
  }

  function applyScatterDefault(force) {
    const next = selectionScatterClass();
    if (next == null) return;
    if (state.params.search !== "off") {
      scatterClass = next;
      state.params.no_viz = true;
      state.params.viz = false;
      syncRepeatHint();
      return;
    }
    if (scatterClass !== next) scatterTouched = false;
    if (!force && scatterTouched) {
      scatterClass = next;
      return;
    }
    scatterClass = next;
    const wantNoViz = next === "multi";
    state.params.no_viz = wantNoViz;
    state.params.viz = false;
    syncRepeatHint();
  }

  function syncRepeatHint() {
    const scatter = state.params.search === "off" && !state.params.no_viz;
    repeatHint.hidden = !scatter;
    repeatHint.textContent = scatter
      ? "Also a visualization run with a random seed."
      : "";
  }

  function reportIdForTarget(target) {
    if (target.kind === "glob") return target.id;
    return String(target.file || target.id).replace(/\.arff$/, "");
  }

  function setSelection(ids) {
    state.selected = new Set(ids);
    picker.setSelected(ids);
    syncGroupAll();
    applyScatterDefault(false);
    refreshPreview();
    persist(false);
  }

  async function confirmSeeds() {
    const seeds = await askSeedChoice();
    if (seeds == null) return false;
    if (seeds === "yes") {
      inputs.seed.value = drawSeed();
      state.params.seed = inputs.seed.value;
      if (state.params.search !== "off") {
        searchSeed.value = drawSeed();
        state.params.search_seed = searchSeed.value;
      }
      refreshPreview();
    }
    return true;
  }

  function setBusy(running) {
    state.running = running;
    startBtn.disabled = running;
    stopBtn.disabled = !running;
  }

  function clearFieldMarks() {
    for (const node of root.querySelectorAll(".field-error")) node.classList.remove("field-error");
  }

  function markErrorField(message) {
    clearFieldMarks();
    const text = String(message);
    const nodes = [...root.querySelectorAll("[data-field]")];
    nodes.sort((a, b) => b.dataset.field.length - a.dataset.field.length);
    const hit = nodes.find((node) => {
      const field = node.dataset.field;
      const escaped = field.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      return new RegExp(`(?:^|[^\\w-])${escaped}(?:[^\\w-]|$)`).test(text);
    });
    if (!hit) return;
    const panel = hit.closest("details");
    if (panel) panel.open = true;
    hit.classList.add("field-error");
    hit.scrollIntoView({ block: "center" });
  }

  root.addEventListener("input", clearFieldMarks);

  async function refreshStatus() {
    const res = await fetch("/api/run");
    if (!res.ok) return;
    const body = await res.json();
    setBusy(body.running);
    if (!body.running && !body.commands.length) {
      if (!state.statusHold) logDock.setStatus("No run active.", "info");
    } else if (body.running) {
      state.statusHold = false;
      logDock.setStatus(`Running: target ${body.target_index + 1} of ${body.n_targets}.`, "info");
    } else if (body.stopped) {
      state.statusHold = false;
      logDock.setStatus("Run cancelled.", "warn");
    } else if (body.exit_code === 0) {
      state.statusHold = false;
      logDock.setStatus("Run finished (exit 0). See Reports.", "info");
    } else {
      logDock.setStatus(`Run ended (exit ${body.exit_code}).`, "warn");
    }
    logDock.noteRunning(body.running);
    logDock.setLog(body.log || "");
    if (body.running && body.commands.length) {
      preview.textContent = body.commands.join("\n");
    }
  }

  scenarioName.addEventListener("change", () => {
    store.ui.scenario = scenarioName.value.trim();
    persist(false);
  });
  cliBtn.addEventListener("click", async () => {
    const name = scenarioName.value.trim();
    if (!/^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/.test(name)) {
      state.statusHold = true;
      logDock.setStatus("Scenario name is missing or has invalid characters.", "warn");
      return;
    }
    await showGithubCommands(scenarioCli(name));
  });
  presetNew.addEventListener("click", () => {
    newPreset();
  });
  presetSave.addEventListener("click", () => {
    savePreset().catch((err) => {
      state.statusHold = true;
      logDock.setStatus(err instanceof Error ? err.message : "Failed to save preset.", "warn");
    });
  });
  presetPick.addEventListener("change", () => {
    const name = presetPick.value;
    if (!name) {
      setLoadedPreset("");
      persist(true);
      return;
    }
    loadedPreset = name;
    loadPreset(name).catch((err) => {
      state.statusHold = true;
      logDock.setStatus(err instanceof Error ? err.message : "Failed to load preset.", "warn");
    });
  });
  presetDelete.addEventListener("click", () => {
    deletePreset().catch((err) => {
      state.statusHold = true;
      logDock.setStatus(err instanceof Error ? err.message : "Failed to delete preset.", "warn");
    });
  });
  startBtn.addEventListener("click", async () => {
    if (store.ui.place === "github") {
      try {
        await submitScenario();
      } catch (err) {
        logDock.setStatus(String(err), "warn");
      }
      return;
    }
    const targets = [...state.selected];
    if (targets.length === 0) {
      state.statusHold = true;
      logDock.setStatus("Select at least one dataset.", "warn");
      return;
    }
    if (
      state.params.search !== "off" &&
      (state.params.algorithm === "clustream" || (state.params.algorithms || []).includes("clustream")) &&
      !String(state.params.n_macro_clusters || state.params.specs?.n_macro_clusters?.value || "").trim()
    ) {
      state.statusHold = true;
      logDock.setStatus("CluStream search requires n-macro-clusters.", "warn");
      return;
    }
    if (state.params.search === "off") {
      const vizChoice = await askVizChoice();
      if (vizChoice == null) return;
      scatterTouched = true;
      state.params.no_viz = vizChoice === "off";
      state.params.viz = vizChoice === "on" && selectionScatterClass() === "multi";
      syncRepeatHint();
      refreshPreview();
    }
    if (!(await confirmSeeds())) return;
    persist("all", { flush: true });
    const payload = {
      ...state.params,
      targets,
      overwrite: false,
      archive: false,
      activate: false,
      trial_out: null,
      viz: !state.params.no_viz && selectionScatterClass() === "multi",
    };
    if (payload.no_viz) payload.viz = false;
    try {
      const reportsRes = await fetch("/api/reports");
      if (reportsRes.ok) {
        const reports = (await reportsRes.json()).reports || [];
        const byId = new Map(reports.map((report) => [report.id, report]));
        const searching = payload.search !== "off" && !payload.experiment;
        // Single runs land under trials/trial-eN — no eval-slot dialog.
        if (searching) {
          const algo = payload.algorithm || "sdostream-c";
          const occupied = targets.some((id) => {
            const target = catalog.targets.find((item) => item.id === id);
            if (!target) return false;
            const report = byId.get(`${reportIdForTarget(target)}/${algo}/${payload.search}`);
            if (!report || report.archived) return false;
            return report.search_occupied;
          });
          if (occupied) {
            const action = await askSlotAction("the search");
            if (!action) return;
            if (action === "archive") payload.archive = true;
            else payload.overwrite = true;
          }
        }
      }
    } catch {
      /* Belegung unbekannt: Binary bricht ggf. mit Hinweis ab */
    }
    const res = await fetch("/api/run", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(payload),
    });
    const body = await res.json().catch(() => ({}));
    if (!res.ok) {
      state.statusHold = true;
      const message = body.error || `Start fehlgeschlagen (HTTP ${res.status}).`;
      logDock.setStatus(message, "warn");
      markErrorField(message);
      return;
    }
    state.statusHold = false;
    clearFieldMarks();
    if (body.commands) preview.textContent = body.commands.join("\n");
    await refreshStatus();
  });

  stopBtn.addEventListener("click", async () => {
    await fetch("/api/run/stop", { method: "POST" });
    await refreshStatus();
  });

  if (store.form) {
    restoring = true;
    applyStored(store.form);
    restoring = false;
    scatterTouched = true;
    const cell = store.pages?.[pageMode]?.[store.ui.place === "github" ? "github" : "local"];
    if (cell) {
      scenarioName.value = cell.scenario || "";
      for (const item of shardInputs) {
        if (cell.shards?.[item.key] != null) item.input.value = String(cell.shards[item.key]);
      }
    }
    paintTask();
  } else {
    syncSearch();
    refreshPreview();
  }
  setSelection(store.selected.filter((id) => known.has(id)));
  const front = sessionStorage.getItem("sdo-front-preset");
  if (front) {
    sessionStorage.removeItem("sdo-front-preset");
    try {
      const point = JSON.parse(front);
      for (const [key, value] of Object.entries(point)) {
        const field = key.replaceAll("-", "_");
        if (state.params.specs?.[field]) state.params.specs[field].value = String(value);
        if (field in state.params) state.params[field] = String(value);
      }
      applyStored(state.params);
    } catch {
      /* ignore a broken front point */
    }
  }
  if (!store.form) applyScatterDefault(true);
  ready = true;
  fillBranch().catch(() => {});
  fillPresets().catch(() => {});
  await refreshStatus();
  pollTimer = window.setInterval(() => {
    refreshStatus().catch(() => { });
  }, 1000);
}

function samplingChoice(params) {
  return params.weighted_sampling === false ? "off" : "weighted";
}

function metricSelect(options, current, onChange) {
  const select = el("select");
  for (const [value, label] of options) {
    select.appendChild(el("option", { value, text: label }));
  }
  if ([...select.options].some((option) => option.value === current)) select.value = current;
  select.addEventListener("change", () => onChange(select.value));
  return {
    wrap: select,
    get value() {
      return select.value;
    },
    set value(next) {
      select.value = next;
    },
    setDisabled(disabled) {
      select.disabled = disabled;
    },
    setOptionDisabled(value, disabled) {
      const option = [...select.options].find((item) => item.value === value);
      if (option) option.disabled = disabled;
    },
  };
}

function chipChoice(options, current, onChange) {
  const buttons = [];
  const wrap = el("span", { className: "place-chips" });
  let value = current;
  const api = {
    wrap,
    get value() {
      return value;
    },
    set value(next) {
      value = next;
      paint();
    },
    setDisabled(disabled) {
      wrap.hidden = disabled;
    },
    setOptionDisabled(option, disabled) {
      const button = buttons.find((item) => item.dataset.value === option);
      if (button) button.disabled = disabled;
    },
  };
  function paint() {
    for (const button of buttons) button.classList.toggle("on", button.dataset.value === value);
  }
  for (const [option, label] of options) {
    const button = el("button", { type: "button", className: "chip place-chip", text: label });
    button.dataset.value = option;
    button.addEventListener("click", (event) => {
      event.preventDefault();
      event.stopPropagation();
      if (value === option) return;
      value = option;
      paint();
      onChange(option);
    });
    buttons.push(button);
    wrap.appendChild(button);
  }
  paint();
  return api;
}

function radioValue(name, options, current, onChange) {
  const inputs = [];
  const wrap = el("div", { className: "radio-row", role: "radiogroup" });
  const api = {
    wrap,
    get value() {
      return inputs.find((input) => input.checked)?.value ?? current;
    },
    set value(next) {
      for (const input of inputs) input.checked = input.value === next;
    },
    setDisabled(disabled) {
      for (const input of inputs) input.disabled = disabled;
    },
    setOptionDisabled(value, disabled) {
      const input = inputs.find((item) => item.value === value);
      if (!input) return;
      input.disabled = disabled;
      input.closest("label")?.classList.toggle("is-disabled", disabled);
    },
  };
  for (const [value, label] of options) {
    const input = el("input", { type: "radio", name, value });
    input.checked = value === current;
    input.addEventListener("change", () => {
      if (input.checked) onChange(value);
    });
    inputs.push(input);
    wrap.appendChild(el("label", { className: "radio" }, [input, label]));
  }
  return api;
}

let paramTip = null;

function bindLiveHelp(node, read) {
  const show = () => {
    const text = read();
    if (!text) return;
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

function liveLabel(text, read, attrs = {}) {
  return bindLiveHelp(el("label", { ...attrs, text, tabindex: "0" }), read);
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

function drawSeed() {
  return String(Math.floor(Math.random() * 2147483647));
}

function heading(title, choice) {
  choice.addEventListener("click", (event) => event.stopPropagation());
  return el("summary", { className: "with-choice" }, [
    el("span", { className: "summary-label", text: title }),
    choice,
  ]);
}

function seedField(input, onRoll) {
  const btn = el("button", { type: "button", className: "dice", title: "Random seed", text: "⚄" });
  btn.addEventListener("click", () => {
    input.value = drawSeed();
    input.dispatchEvent(new Event("input", { bubbles: true }));
    onRoll();
  });
  return el("div", { className: "seed-field" }, [input, btn]);
}

const TEXT_KEYS = [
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
  "outlier_ref_ratio",
  "chi_buffer",
  "outlier_ref_prob",
  "seed",
  "n_repeats",
  "window",
  "horizon",
  "cmm_horizon",
  "outlier_fpr",
  "score_offset",
  "chunk_size",
  "n_trials",
  "search_seed",
  "search_method",
  "sample",
  "tpe_startup",
  "tpe_gamma",
  "tpe_init",
  "tpe_random",
  "de_population",
  "stop_patience",
  "stop_min_delta",
  "stop_plateau_window",
  "stop_plateau_rel",
  "repeat_prune_after",
  "initial_points",
  "n_experiments",
  "val_fraction",
  "test_score_offset",
  "repeat_agg_param",
  "ts_window",
  "ts_neighbors",
  "ts_sigma",
];

const BOOL_KEYS = [
  "weighted_sampling",
  "weighted_observe",
  "reverse_warmup",
  "label_outliers",
  "weight_labels_by_fit",
  "no_viz",
  "experiment",
  "test_continue",
  "compute_ts",
  "repeat_prune",
];

async function loadFormStore() {
  const empty = { form: null, selected: [], datasets: {}, ui: {}, pages: {} };
  try {
    const res = await fetch("/api/form");
    if (res.ok) {
      const raw = await res.json();
      const parsed = parseFormStore(raw);
      if (
        parsed.form ||
        parsed.selected.length ||
        Object.keys(parsed.datasets).length ||
        Object.keys(parsed.ui).length ||
        Object.keys(parsed.pages || {}).length
      ) {
        return parsed;
      }
    }
  } catch {
    /* Server noch ohne /api/form oder offline: unten ggf. Browser-Stand */
  }
  const legacy = readLegacyBrowserStore();
  if (legacy.form || legacy.selected.length || Object.keys(legacy.datasets).length) {
    try {
      await fetch("/api/form", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(legacy),
      });
      localStorage.removeItem(FORM_STORE_KEY);
    } catch {
      /* Migration optional */
    }
    return legacy;
  }
  return empty;
}

function readLegacyBrowserStore() {
  try {
    return parseFormStore(JSON.parse(localStorage.getItem(FORM_STORE_KEY) || "null"));
  } catch {
    return { form: null, selected: [], datasets: {}, ui: {} };
  }
}

function parsePageCell(raw) {
  if (!raw || typeof raw !== "object") return null;
  const params = sanitizeParams(raw.params);
  if (!params) return null;
  const shards = {};
  if (raw.shards && typeof raw.shards === "object") {
    for (const key of ["file", "trial", "repeat", "arm", "experiment"]) {
      if (raw.shards[key] != null) shards[key] = String(raw.shards[key]);
    }
  }
  return {
    params,
    selected: Array.isArray(raw.selected) ? raw.selected.filter((id) => typeof id === "string") : [],
    scenario: typeof raw.scenario === "string" ? raw.scenario : "",
    shards,
    tasks: {
      cluster: sanitizeParams(raw.tasks?.cluster),
      outlier: sanitizeParams(raw.tasks?.outlier),
    },
  };
}

function parseFormStore(raw) {
  if (!raw || typeof raw !== "object") return { form: null, selected: [], datasets: {}, ui: {}, pages: {} };
  const datasets = {};
  if (raw.datasets && typeof raw.datasets === "object") {
    for (const [id, slots] of Object.entries(raw.datasets)) {
      if (!slots || typeof slots !== "object") continue;
      datasets[id] = {};
      for (const slot of ["run", "search", "experiment"]) {
        const cleaned = sanitizeParams(slots[slot]);
        if (cleaned) datasets[id][slot] = cleaned;
      }
    }
  }
  const ui = {};
  if (raw.ui && typeof raw.ui === "object" && typeof raw.ui.results_report === "string") {
    const report = raw.ui.results_report.trim();
    if (report && !report.split("/").includes("..")) ui.results_report = report;
  }
  const form = sanitizeParams(raw.form);
  const selected = Array.isArray(raw.selected) ? raw.selected.filter((id) => typeof id === "string") : [];
  const pages = {};
  if (raw.pages && typeof raw.pages === "object") {
    for (const page of ["trial", "random", "optimizer", "experiment"]) {
      const bucket = raw.pages[page];
      if (!bucket || typeof bucket !== "object") continue;
      const local = parsePageCell(bucket.local);
      const github = parsePageCell(bucket.github);
      if (!local && !github) continue;
      pages[page] = { place: bucket.place === "github" ? "github" : "local" };
      if (local) pages[page].local = local;
      if (github) pages[page].github = github;
      if (typeof bucket.preset === "string" && /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/.test(bucket.preset)) {
        pages[page].preset = bucket.preset;
      }
    }
    const pareo = raw.pages.pareo;
    if (pareo && typeof pareo === "object") pages.pareo = pareo;
  } else if (form) {
    const page = form.experiment
      ? "experiment"
      : form.search === "random"
        ? "random"
        : form.search === "tpe" || form.search === "de"
          ? "optimizer"
          : "trial";
    pages[page] = {
      place: "local",
      local: { params: form, selected, scenario: "", shards: {}, tasks: { cluster: null, outlier: null } },
    };
  }
  return { form, selected, datasets, ui, pages };
}

function sanitizeParams(raw) {
  if (!raw || typeof raw !== "object") return null;
  const base = cloneParams(DEFAULTS);
  for (const key of TEXT_KEYS) {
    if (typeof raw[key] === "string") base[key] = raw[key];
  }
  for (const key of BOOL_KEYS) {
    if (typeof raw[key] === "boolean") base[key] = raw[key];
  }
  if (raw.search === "off" || raw.search === "random" || raw.search === "tpe" || raw.search === "de" || raw.search === "grid") {
    base.search = raw.search;
  }
  if (raw.search_method === "random" || raw.search_method === "tpe" || raw.search_method === "de" || raw.search_method === "grid") {
    base.search_method = raw.search_method;
  } else if (base.search !== "off") {
    base.search_method = base.search;
  }
  if (raw.sample === "uniform" || raw.sample === "sobol") base.sample = raw.sample;
  if (raw.tpe_init === "random" || raw.tpe_init === "sobol") base.tpe_init = raw.tpe_init;
  if (raw.no_importance_weighted === true || raw.no_weighted_sampling === true) {
    base.weighted_sampling = false;
  }
  if (raw.sample_repair === "full" || raw.sample_repair === "candidate" || raw.sample_repair === "frozen") {
    base.sample_repair = raw.sample_repair;
  }
  if (
    raw.ratio_agg === "geometric-mean" ||
    raw.ratio_agg === "mean" ||
    raw.ratio_agg === "median" ||
    raw.ratio_agg === "min" ||
    raw.ratio_agg === "max"
  ) {
    base.ratio_agg = raw.ratio_agg;
  }
  if (
    raw.observe_ratio_agg === "geometric-mean" ||
    raw.observe_ratio_agg === "mean" ||
    raw.observe_ratio_agg === "median" ||
    raw.observe_ratio_agg === "min" ||
    raw.observe_ratio_agg === "max"
  ) {
    base.observe_ratio_agg = raw.observe_ratio_agg;
  }
  if (REPEAT_AGGS.some(([token]) => token === raw.repeat_agg)) base.repeat_agg = raw.repeat_agg;
  for (const key of ["absolute_outlier_agg", "relative_outlier_agg"]) {
    if (["geometric-mean", "mean", "median", "min", "max"].includes(raw[key])) base[key] = raw[key];
  }
  if (raw.outlier_score === "both" || raw.outlier_score === "absolute" || raw.outlier_score === "relative") {
    base.outlier_score = raw.outlier_score;
  }
  if (raw.batch_mode === "parallel" || raw.batch_mode === "incremental") base.batch_mode = raw.batch_mode;
  const metricTokens = new Set([
    "ari",
    "nmi",
    "purity",
    "v-measure",
    "macro-f1",
    "ami",
    "cmm",
    "ts",
    "h-ari",
    "h-nmi",
    "h-purity",
    "h-v-measure",
    "h-macro-f1",
    "h-ami",
    "h-cmm",
    "outlier-roc-auc",
    "outlier-ap",
    "outlier-p-at-k",
    "outlier-tpr-at-fpr",
    "h-outlier-roc-auc",
    "h-outlier-ap",
    "h-outlier-p-at-k",
    "h-outlier-tpr-at-fpr",
  ]);
  if (metricTokens.has(raw.metric)) base.metric = raw.metric;
  if (raw.task === "outlier" || raw.task === "cluster") base.task = raw.task;
  if (ALGORITHMS.some(([token]) => token === raw.algorithm)) base.algorithm = raw.algorithm;
  if (Array.isArray(raw.algorithms)) {
    const picked = raw.algorithms.filter((token) => ALGORITHMS.some(([value]) => value === token));
    if (picked.length) base.algorithms = picked;
  }
  if (raw.arm_flags && typeof raw.arm_flags === "object") {
    const flags = {};
    for (const field of ARM_FIELDS) {
      const flag = raw.arm_flags[field.key];
      if (!flag || typeof flag !== "object" || flag.on !== true) continue;
      const allowed = new Set(field.levels.map((level) => level[0]));
      const values = Array.isArray(flag.values) ? flag.values.filter((value) => allowed.has(value)) : [];
      flags[field.key] = { on: true, values };
    }
    base.arm_flags = flags;
  }
  if (raw.specs && typeof raw.specs === "object") {
    for (const field of [...CORE, ...ADVANCED, ...BASELINE_FIELDS]) {
      const spec = raw.specs[field.key];
      if (!spec || typeof spec !== "object") continue;
      const dest = base.specs[field.key];
      if (typeof spec.value === "string") dest.value = spec.value;
      if (typeof spec.lo === "string") dest.lo = spec.lo;
      if (typeof spec.hi === "string") dest.hi = spec.hi;
      if (typeof spec.list === "string") dest.list = spec.list;
      if (spec.mode === "fixed" || spec.mode === "range" || spec.mode === "list") dest.mode = spec.mode;
      if (typeof spec.include === "boolean") dest.include = field.core || spec.include;
      if (typeof spec.log === "boolean") dest.log = spec.log && !field.integer;
    }
  }
  return base;
}
