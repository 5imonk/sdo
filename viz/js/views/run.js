import { el } from "../charts.js";
import {
  ADVANCED,
  CORE,
  DEFAULTS,
  FIXED_FIELDS,
  PRESET_NOV8,
  cloneParams,
  commandsFor,
  formatCommand,
} from "../params.js";

const FORM_STORE_KEY = "sdo-eval.form.v1";

let pollTimer = 0;
let persistForm = null;

export function unmount() {
  window.clearInterval(pollTimer);
  pollTimer = 0;
  if (persistForm) persistForm(false);
  persistForm = null;
}

export async function mount(root) {
  window.clearInterval(pollTimer);
  const catalog = await fetch("/api/datasets").then(async (res) => {
    if (!res.ok) throw new Error(await res.text());
    return res.json();
  });

  const known = new Set(catalog.targets.map((target) => target.id));
  const store = readFormStore();
  let ready = false;
  let restoring = false;
  const state = {
    params: cloneParams(DEFAULTS),
    selected: new Set(),
    running: false,
  };
  state.params.search = "off";

  function persist(commitSlots) {
    if (!ready || restoring) return;
    try {
      const form = JSON.parse(JSON.stringify(state.params));
      store.form = form;
      store.selected = [...state.selected].filter((id) => known.has(id));
      const ids =
        commitSlots === "all" ? store.selected : commitSlots && store.selected.length === 1 ? store.selected : [];
      const slot = form.search === "off" ? "run" : "search";
      for (const id of ids) {
        if (!store.datasets[id]) store.datasets[id] = {};
        store.datasets[id][slot] = form;
      }
      localStorage.setItem(FORM_STORE_KEY, JSON.stringify(store));
    } catch {
      /* privater Modus oder voller Speicher: die Maske läuft ohne Gedächtnis weiter */
    }
  }
  persistForm = persist;

  root.appendChild(
    el("div", { className: "view-header" }, [
      el("h2", { text: "Lauf" }),
      el("div", { className: "meta", text: catalog.data_dir }),
    ])
  );

  const status = el("div", { className: "msg info", text: "Kein Lauf aktiv." });
  root.appendChild(status);

  const actions = el("div", { className: "row-actions" });
  const presetBtn = el("button", { type: "button", text: "Stand 8. Nov." });
  const allBtn = el("button", { type: "button", text: "Alle Datensätze" });
  const noneBtn = el("button", { type: "button", text: "Keine" });
  const startBtn = el("button", { type: "button", className: "primary", text: "Start" });
  const stopBtn = el("button", { type: "button", className: "danger", text: "Stop", disabled: "disabled" });
  actions.append(presetBtn, allBtn, noneBtn, startBtn, stopBtn);
  root.appendChild(actions);

  const datasetPanel = el("div", { className: "panel" }, [el("h3", { text: "Datensätze" })]);
  const grid = el("div", { className: "check-grid" });
  const boxes = [];
  for (const target of catalog.targets) {
    const input = el("input", { type: "checkbox", value: target.id });
    input.addEventListener("change", () => {
      if (input.checked) state.selected.add(target.id);
      else state.selected.delete(target.id);
      if (state.selected.size === 1) loadDatasetSlot([...state.selected][0]);
      refreshPreview();
      persist(false);
    });
    boxes.push({ target, input });
    grid.appendChild(
      el("label", {}, [
        input,
        `${target.label}`,
        el("span", { className: "n", text: ` (${target.n_files})` }),
      ])
    );
  }
  datasetPanel.appendChild(grid);
  root.appendChild(datasetPanel);

  const searchBar = el("div", { className: "controls" });
  const searchMode = el("select", { id: "f-search" });
  for (const [value, label] of [
    ["off", "aus"],
    ["random", "random"],
    ["tpe", "tpe"],
  ]) {
    searchMode.appendChild(el("option", { value, text: label }));
  }
  searchMode.value = state.params.search;
  const nTrials = el("input", { type: "text", id: "f-trials", value: state.params.n_trials });
  const searchSeed = el("input", { type: "text", id: "f-search-seed", value: state.params.search_seed });
  const metric = el("select", { id: "f-metric" });
  for (const name of ["ari", "nmi", "purity"]) {
    metric.appendChild(el("option", { value: name, text: name }));
  }
  metric.value = state.params.metric;
  const trialsWrap = el("div", { className: "control" }, [
    el("label", { text: "trials", for: "f-trials" }),
    nTrials,
  ]);
  const seedWrap = el("div", { className: "control" }, [
    el("label", { text: "search seed", for: "f-search-seed" }),
    searchSeed,
  ]);
  const metricWrap = el("div", { className: "control" }, [
    el("label", { text: "metric", for: "f-metric" }),
    metric,
  ]);
  searchBar.append(
    el("div", { className: "control" }, [el("label", { text: "Suche", for: "f-search" }), searchMode]),
    trialsWrap,
    seedWrap,
    metricWrap
  );
  root.appendChild(searchBar);

  const specWidgets = {};

  function makeSpecRow(field) {
    const spec = state.params.specs[field.key];
    const include = el("input", { type: "checkbox" });
    include.checked = spec.include;
    const includeWrap = el("label", { className: "inline" }, [include, "in die Suche"]);
    const mode = el("select");
    mode.append(el("option", { value: "fixed", text: "fest" }), el("option", { value: "range", text: "Bereich" }));
    mode.value = spec.mode;
    const value = el("input", { type: "text", value: spec.value });
    const lo = el("input", { type: "text", value: spec.lo, placeholder: "von" });
    const hi = el("input", { type: "text", value: spec.hi, placeholder: "bis" });
    const log = el("input", { type: "checkbox" });
    log.checked = spec.log;
    const logWrap = el("label", { className: "inline" }, [log, "log"]);
    const row = el("div", { className: "spec-row" }, [
      el("div", { className: "name", text: field.label }),
      includeWrap,
      mode,
      value,
      lo,
      hi,
      logWrap,
    ]);

    function read() {
      const spec = state.params.specs[field.key];
      spec.include = field.core || include.checked;
      spec.mode = mode.value;
      spec.value = value.value.trim();
      spec.lo = lo.value.trim();
      spec.hi = hi.value.trim();
      spec.log = log.checked && !field.integer;
    }

    function sync() {
      read();
      const searching = state.params.search !== "off";
      const inSearch = field.core || include.checked;
      includeWrap.hidden = !searching || field.core;
      mode.hidden = !searching || !inSearch;
      const ranged = searching && inSearch && mode.value === "range";
      value.hidden = ranged;
      lo.hidden = !ranged;
      hi.hidden = !ranged;
      logWrap.hidden = !ranged || field.integer;
    }

    function onEdit(fromInclude) {
      if (
        fromInclude &&
        !field.core &&
        include.checked &&
        searchMode.value !== "off" &&
        mode.value === "fixed"
      ) {
        mode.value = "range";
        if (!lo.value.trim()) lo.value = value.value.trim();
        if (!hi.value.trim()) hi.value = value.value.trim();
      }
      sync();
      refreshPreview();
      persist(true);
    }
    for (const node of [mode, value, lo, hi, log]) {
      node.addEventListener("input", () => onEdit(false));
      node.addEventListener("change", () => onEdit(false));
    }
    include.addEventListener("change", () => onEdit(true));
    specWidgets[field.key] = { sync, value, lo, hi, mode, include, log };
    return row;
  }

  const corePanel = el("div", { className: "panel" }, [
    el("h3", { text: "Kern" }),
    el("div", { className: "spec-list" }, CORE.map(makeSpecRow)),
  ]);
  root.appendChild(corePanel);

  const advanced = el("details", { className: "advanced" }, [
    el("summary", { text: "Erweitert" }),
    el("div", { className: "spec-list" }, ADVANCED.map(makeSpecRow)),
  ]);
  root.appendChild(advanced);

  const form = el("div", { className: "controls" });
  const inputs = {};
  for (const [key, label] of FIXED_FIELDS) {
    const input = el("input", { type: "text", value: state.params[key], id: `f-${key}` });
    input.addEventListener("input", () => {
      state.params[key] = input.value.trim();
      refreshPreview();
      persist(true);
    });
    inputs[key] = input;
    form.appendChild(el("div", { className: "control" }, [el("label", { text: label, for: `f-${key}` }), input]));
  }
  const batch = el("select", { id: "f-batch" });
  for (const mode of ["parallel", "incremental"]) {
    batch.appendChild(el("option", { value: mode, text: mode }));
  }
  batch.value = state.params.batch_mode;
  batch.addEventListener("change", () => {
    state.params.batch_mode = batch.value;
    refreshPreview();
    persist(true);
  });
  inputs.batch_mode = batch;
  form.appendChild(el("div", { className: "control" }, [el("label", { text: "batch", for: "f-batch" }), batch]));
  root.appendChild(form);

  function defaultRange(field) {
    const spec = state.params.specs[field.key];
    const widget = specWidgets[field.key];
    if (widget.mode.value === "range") return;
    widget.mode.value = "range";
    if (!widget.lo.value.trim()) widget.lo.value = widget.value.value.trim();
    if (!widget.hi.value.trim()) widget.hi.value = widget.value.value.trim();
    spec.mode = "range";
    spec.lo = widget.lo.value.trim();
    spec.hi = widget.hi.value.trim();
  }

  function loadDatasetSlot(id) {
    const slot = state.params.search === "off" ? "run" : "search";
    const saved = sanitizeParams(store.datasets[id]?.[slot]);
    if (!saved) return;
    if (slot === "run") saved.search = "off";
    restoring = true;
    applyStored(saved);
    restoring = false;
  }

  function syncSearch(opts = {}) {
    const prev = state.params.search;
    const next = searchMode.value;
    const crossed = (prev === "off") !== (next === "off");
    if (opts.swap && !restoring && crossed && state.selected.size === 1) {
      const id = [...state.selected][0];
      const saved = sanitizeParams(store.datasets[id]?.[next === "off" ? "run" : "search"]);
      if (saved) {
        if (next === "off") saved.search = "off";
        restoring = true;
        applyStored(saved);
        if (next !== "off") {
          searchMode.value = next;
          state.params.search = next;
        }
        restoring = false;
        syncSearch();
        return;
      }
    }
    state.params.search = next;
    state.params.n_trials = nTrials.value.trim();
    state.params.search_seed = searchSeed.value.trim();
    state.params.metric = metric.value;
    const searching = state.params.search !== "off";
    trialsWrap.hidden = !searching;
    seedWrap.hidden = !searching;
    metricWrap.hidden = !searching;
    if (!restoring && prev === "off" && searching) {
      for (const field of CORE) defaultRange(field);
      for (const field of ADVANCED) {
        if (specWidgets[field.key].include.checked) defaultRange(field);
      }
    }
    for (const widget of Object.values(specWidgets)) widget.sync();
  }
  searchMode.addEventListener("change", () => {
    syncSearch({ swap: true });
    refreshPreview();
    persist(true);
  });
  for (const node of [nTrials, searchSeed, metric]) {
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

  const flagBox = el("div", { className: "panel flags" });
  const flagInputs = {};
  for (const [key, label] of [
    ["no_weighted_sampling", "Sampling aus"],
    ["weighted_observe", "Observe gewichtet"],
    ["no_importance_weighted", "beides aus"],
    ["reverse_warmup", "Reverse-Warmup"],
    ["no_viz", "kein Scatter"],
  ]) {
    const input = el("input", { type: "checkbox" });
    input.checked = state.params[key];
    input.addEventListener("change", () => {
      state.params[key] = input.checked;
      refreshPreview();
      persist(true);
    });
    flagInputs[key] = input;
    flagBox.appendChild(el("label", {}, [input, label]));
  }
  root.appendChild(flagBox);

  root.appendChild(el("h3", { text: "Kommando" }));
  const preview = el("pre", { className: "terminal" });
  root.appendChild(preview);
  root.appendChild(el("h3", { text: "Protokoll" }));
  const log = el("pre", { className: "terminal", text: "" });
  root.appendChild(log);

  function selectedTargets() {
    return catalog.targets.filter((t) => state.selected.has(t.id));
  }

  function refreshPreview() {
    const targets = selectedTargets();
    if (targets.length === 0) {
      preview.textContent = "Keine Datensätze gewählt.";
      return;
    }
    const cmds = commandsFor(targets, state.params, catalog.data_dir);
    preview.textContent = cmds.map(formatCommand).join("\n");
  }

  function applyStored(next) {
    state.params = next;
    searchMode.value = next.search;
    nTrials.value = next.n_trials;
    searchSeed.value = next.search_seed;
    metric.value = next.metric;
    for (const field of [...CORE, ...ADVANCED]) {
      const spec = next.specs[field.key];
      const widget = specWidgets[field.key];
      widget.value.value = spec.value;
      widget.lo.value = spec.lo;
      widget.hi.value = spec.hi;
      widget.mode.value = spec.mode;
      widget.include.checked = spec.include;
      widget.log.checked = spec.log;
    }
    for (const [key] of FIXED_FIELDS) inputs[key].value = next[key];
    inputs.batch_mode.value = next.batch_mode;
    for (const key of Object.keys(flagInputs)) flagInputs[key].checked = next[key];
    syncSearch();
    refreshPreview();
  }

  function applyParams(next) {
    restoring = true;
    applyStored(cloneParams(next));
    restoring = false;
  }

  function setSelection(ids) {
    state.selected = new Set(ids);
    for (const box of boxes) box.input.checked = state.selected.has(box.target.id);
    refreshPreview();
    persist(false);
  }

  presetBtn.addEventListener("click", () => {
    applyParams(PRESET_NOV8);
    setSelection(catalog.targets.map((t) => t.id));
  });
  allBtn.addEventListener("click", () => setSelection(catalog.targets.map((t) => t.id)));
  noneBtn.addEventListener("click", () => setSelection([]));

  function setBusy(running) {
    state.running = running;
    startBtn.disabled = running;
    stopBtn.disabled = !running;
    presetBtn.disabled = running;
  }

  async function refreshStatus() {
    const res = await fetch("/api/run");
    if (!res.ok) return;
    const body = await res.json();
    setBusy(body.running);
    if (!body.running && !body.commands.length) {
      status.className = "msg info";
      status.textContent = "Kein Lauf aktiv.";
    } else if (body.running) {
      status.className = "msg info";
      status.textContent = `Läuft: Ziel ${body.target_index + 1} von ${body.n_targets}.`;
    } else if (body.stopped) {
      status.className = "msg warn";
      status.textContent = "Lauf abgebrochen.";
    } else if (body.exit_code === 0) {
      status.className = "msg info";
      status.textContent = "Lauf fertig (Exit 0). Berichte unter Ergebnisse.";
    } else {
      status.className = "msg warn";
      status.textContent = `Lauf beendet (Exit ${body.exit_code}).`;
    }
    log.textContent = body.log || "";
    log.scrollTop = log.scrollHeight;
    if (body.running && body.commands.length) {
      preview.textContent = body.commands.join("\n");
    }
  }

  startBtn.addEventListener("click", async () => {
    const targets = [...state.selected];
    if (targets.length === 0) {
      status.className = "msg warn";
      status.textContent = "Mindestens einen Datensatz wählen.";
      return;
    }
    persist("all");
    const res = await fetch("/api/run", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ targets, ...state.params }),
    });
    const body = await res.json().catch(() => ({}));
    if (!res.ok) {
      status.className = "msg warn";
      status.textContent = body.error || `Start fehlgeschlagen (HTTP ${res.status}).`;
      return;
    }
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
  } else {
    syncSearch();
    refreshPreview();
  }
  setSelection(store.selected.filter((id) => known.has(id)));
  ready = true;
  await refreshStatus();
  pollTimer = window.setInterval(() => {
    refreshStatus().catch(() => {});
  }, 1000);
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
  "e",
  "seed",
  "window",
  "score_offset",
  "chunk_size",
  "n_trials",
  "search_seed",
];

const BOOL_KEYS = [
  "no_weighted_sampling",
  "weighted_observe",
  "no_importance_weighted",
  "reverse_warmup",
  "no_viz",
];

function readFormStore() {
  const empty = { form: null, selected: [], datasets: {} };
  try {
    const raw = JSON.parse(localStorage.getItem(FORM_STORE_KEY) || "null");
    if (!raw || typeof raw !== "object") return empty;
    return {
      form: sanitizeParams(raw.form),
      selected: Array.isArray(raw.selected) ? raw.selected.filter((id) => typeof id === "string") : [],
      datasets: raw.datasets && typeof raw.datasets === "object" ? raw.datasets : {},
    };
  } catch {
    return empty;
  }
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
  if (raw.search === "off" || raw.search === "random" || raw.search === "tpe") base.search = raw.search;
  if (raw.batch_mode === "parallel" || raw.batch_mode === "incremental") base.batch_mode = raw.batch_mode;
  if (raw.metric === "ari" || raw.metric === "nmi" || raw.metric === "purity") base.metric = raw.metric;
  if (raw.specs && typeof raw.specs === "object") {
    for (const field of [...CORE, ...ADVANCED]) {
      const spec = raw.specs[field.key];
      if (!spec || typeof spec !== "object") continue;
      const dest = base.specs[field.key];
      if (typeof spec.value === "string") dest.value = spec.value;
      if (typeof spec.lo === "string") dest.lo = spec.lo;
      if (typeof spec.hi === "string") dest.hi = spec.hi;
      if (spec.mode === "fixed" || spec.mode === "range") dest.mode = spec.mode;
      if (typeof spec.include === "boolean") dest.include = field.core || spec.include;
      if (typeof spec.log === "boolean") dest.log = spec.log && !field.integer;
    }
  }
  return base;
}
