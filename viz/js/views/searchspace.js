// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import {
  barChart,
  colorAt,
  destroyChart,
  el,
  formatDuration,
  heatmapTable,
  histogramChart,
  parallelCoordsChart,
  scatterChart,
  spanWantsLog,
} from "../charts.js";
import { REPORT_MODES, viewTitle } from "../modes.js";
import { loadCsv, searchDetailPath } from "../csv.js";
import {
  BASELINE_FIELDS,
  HELP,
  REPEAT_AGG_DEFAULTS,
  REPEAT_AGG_HELP,
  REPEAT_AGGS,
} from "../params.js";
import { favoriteEntries, loadFavorites } from "../kpis.js";
import { classifyReport, reportFilterBar, shortReportLabel } from "../report-path.js";
import { mountLogDock, unmountLogDock } from "../logdock.js";
import {
  hpColumns,
  METRIC_KEYS,
  RATE_THRESHOLDS,
  defaultAggParam,
  filterTrials,
  histogramBins,
  joinTrials,
  olsImportance,
  pearsonMatrix,
  rateTable,
  scoresFromDetail,
  scoresFromSearch,
  topFraction,
} from "../stats.js";

const STATE_KEY = "sdo-searchspace-ui";
const ALL_FILES = "all";
const EVAL_KEYS = ["hist", "scatter", "importance", "corr", "par", "rate"];
const TOP_FRAC_KEYS = new Set(["hist", "scatter", "importance", "corr", "par"]);
const EVAL_DEFAULT = {
  metric: "ari",
  agg: "penalized-median",
  aggParam: "",
  maxRate: "0.5",
  topFrac: "0.8",
};
const HP_LABEL = {
  k: "k",
  x: "x",
  t: "t",
  chi: "chi",
  zeta: "zeta",
  rho: "rho",
  target_sampling_rate: "rate",
  neutral_ratio: "neutral",
  max_weight: "max_w",
  observe_neutral_ratio: "neutral_o",
  observe_max_weight: "max_w_o",
  outlier_ref_ratio: "ref_r",
  chi_buffer: "chi-buffer",
  e: "e",
  ...Object.fromEntries(BASELINE_FIELDS.map((field) => [field.key, field.label])),
};

const LOG_HINT = new Set(["t", "chi", "zeta", "rho", "target_sampling_rate", "chi_buffer"]);
const MAX_RATE_HELP =
  "Trials with target_sampling_rate above this value are dropped. Empty turns the filter off.";
const TOP_FRAC_HELP =
  "Keeps trials whose score is at least this fraction of the best score.";

let charts = [];
let resizeObserver = null;
const openEval = new Set();

export function unmount() {
  for (const c of charts) destroyChart(c);
  charts = [];
  if (resizeObserver) {
    resizeObserver.disconnect();
    resizeObserver = null;
  }
  unmountLogDock();
}

function loadUiState() {
  try {
    return JSON.parse(sessionStorage.getItem(STATE_KEY) || "{}") || {};
  } catch {
    return {};
  }
}

function saveUiState(state) {
  try {
    sessionStorage.setItem(STATE_KEY, JSON.stringify(state));
  } catch {
    /* ignore */
  }
}

function evalState(stored) {
  const legacy = {
    metric: stored.metric || EVAL_DEFAULT.metric,
    agg: stored.agg || EVAL_DEFAULT.agg,
    aggParam: stored.aggParam ?? EVAL_DEFAULT.aggParam,
    maxRate: stored.maxRate ?? EVAL_DEFAULT.maxRate,
    topFrac: stored.topFrac ?? EVAL_DEFAULT.topFrac,
  };
  const saved = stored.eval && typeof stored.eval === "object" ? stored.eval : {};
  return Object.fromEntries(
    EVAL_KEYS.map((key) => [key, { ...legacy, ...(saved[key] || {}) }])
  );
}

export async function mount(root) {
  unmount();
  const favorites = await loadFavorites();
  root.classList.add("searchspace-page");
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("div", { className: "title-stack" }, [
        viewTitle("Reports", REPORT_MODES, "searchspace"),
        el("div", {
          className: "meta",
          text: "Parameter analysis from search runs (search.csv / search_detail.csv)",
        }),
      ]),
    ])
  );

  const res = await fetch("/api/reports");
  if (!res.ok) throw new Error(await res.text());
  const reports = ((await res.json()).reports || []).filter((r) => r.search);
  if (!reports.length) {
    root.appendChild(
      el("div", {
        className: "msg warn",
        text: "No search run under out/. Start a search under Evaluation.",
      })
    );
    mountLogDock(root);
    return;
  }

  const stored = loadUiState();
  const ui = {
    primary: "",
    compare: "",
    compareDataset: stored.compareDataset || "all",
    compareAlgorithm: stored.compareAlgorithm || "all",
    compareTask: stored.compareTask || stored.compareMode || "all",
    task: stored.task || "all",
    comparePlace: stored.comparePlace || "all",
    scatterHp: "chi",
    runtimeHp: "k",
    hpImportance: null,
    hpCorr: null,
    hpPar: null,
    pairX: "k",
    pairY: "chi",
    mask: {
      ...EVAL_DEFAULT,
      ...(stored.mask || stored.eval?.hist || {}),
    },
    eval: evalState(stored),
    hpLocal: stored.hpLocal && typeof stored.hpLocal === "object" ? stored.hpLocal : {},
    ...stored,
    compare: typeof stored.compare === "string" ? stored.compare : "",
  };
  ui.eval = evalState(stored);
  ui.hpLocal = stored.hpLocal && typeof stored.hpLocal === "object" ? stored.hpLocal : {};
  if (!ui.primary && Array.isArray(stored.selected) && stored.selected.length) {
    ui.primary = stored.selected[0];
  }
  if (Array.isArray(ui.compare)) ui.compare = ui.compare.find((id) => id !== ui.primary) || "";
  if (!reports.some((r) => r.id === ui.primary)) ui.primary = reports[0].id;
  if (ui.compare === ui.primary || !reports.some((r) => r.id === ui.compare)) ui.compare = "";
  if (typeof ui.primaryFile !== "string" || !ui.primaryFile) ui.primaryFile = ALL_FILES;
  if (typeof ui.compareFile !== "string" || !ui.compareFile) ui.compareFile = ALL_FILES;
  if (typeof ui.pairX !== "string" || !ui.pairX) ui.pairX = "k";
  if (typeof ui.pairY !== "string" || !ui.pairY) ui.pairY = "chi";

  const picker = reportFilterBar(el, reports, {
    reportLabel: "Search",
    stored: ui,
  });
  const reportSelect = picker.reportSelect;
  const comparePicker = reportFilterBar(el, reports, {
    reportLabel: "Compare",
    allowNone: true,
    stored: {
      dataset: ui.compareDataset,
      algorithm: ui.compareAlgorithm,
      task: ui.compareTask,
      place: ui.comparePlace,
    },
  });
  comparePicker.bar.classList.add("searchspace-compare");
  const primaryFileSelect = el("select");
  const primaryFileNote = el("div", { className: "file-note" });
  const primaryFileWrap = el("div", { className: "control file-select", hidden: true }, [
    bindHelp(el("label", { text: "File", tabindex: "0" }), "file"),
    primaryFileSelect,
    primaryFileNote,
  ]);
  const compareFileSelect = el("select");
  const compareFileNote = el("div", { className: "file-note" });
  const compareFileWrap = el("div", { className: "control file-select", hidden: true }, [
    bindHelp(el("label", { text: "File", tabindex: "0" }), "file"),
    compareFileSelect,
    compareFileNote,
  ]);
  picker.reportPick.appendChild(primaryFileWrap);
  comparePicker.reportPick.appendChild(compareFileWrap);

  function fillReports() {
    Object.assign(ui, picker.values());
    ui.primary = picker.fill(reports, ui.primary);
  }

  function fillCompare() {
    const values = comparePicker.values();
    ui.compareDataset = values.dataset;
    ui.compareAlgorithm = values.algorithm;
    ui.compareTask = values.task;
    ui.comparePlace = values.place;
    let id = comparePicker.fill(reports, ui.compare);
    if (id && id === reportSelect.value) id = comparePicker.fill(reports, "");
    ui.compare = id || "";
  }

  fillReports();
  fillCompare();

  root.append(el("div", { className: "controls searchspace-pickers" }, [picker.bar, comparePicker.bar]));

  const status = el("div", { className: "meta searchspace-status" });
  root.appendChild(status);

  const body = el("div", { className: "searchspace-body" });
  root.appendChild(body);

  const cache = new Map();
  let currentKeys = [];
  let showRate = false;
  let primaryHasDetail = false;

  function primaryKeys() {
    return currentKeys;
  }

  async function loadReportData(report) {
    if (cache.has(report.id)) return cache.get(report.id);
    const search = await loadCsv(`/${report.search}`);
    let detailRows = [];
    let hasDetail = false;
    const detailPath = searchDetailPath(report.search);
    try {
      detailRows = (await loadCsv(`/${detailPath}`)).rows;
      hasDetail = detailRows.length > 0 && detailRows.some((row) => row.seed != null || row.ari != null || row.h_ami != null);
    } catch {
      hasDetail = false;
    }
    const packed = {
      report,
      searchRows: search.rows,
      headers: search.headers,
      detailRows,
      hasDetail,
    };
    cache.set(report.id, packed);
    return packed;
  }

  function reportById(id) {
    return reports.find((r) => r.id === id);
  }

  function analysisFavorites(report) {
    const algorithm = classifyReport(report || {}).algorithm;
    if (algorithm === "sdostream") return favoriteEntries(favorites, "sdostream");
    const items = [...favoriteEntries(favorites, "sdostream-c")];
    if (report?.replay?.label_outliers !== false) items.push(...favoriteEntries(favorites, "sdostream"));
    return items;
  }

  function fileChoice(report) {
    if (!report) return "";
    if (report.id === reportSelect.value) return ui.primaryFile;
    if (report.id === ui.compare) return ui.compareFile;
    return ALL_FILES;
  }

  function readEval(_key) {
    const spec = { ...EVAL_DEFAULT, ...(ui.mask || {}) };
    const maxRateRaw = String(spec.maxRate ?? "").trim();
    const maxRate = maxRateRaw === "" ? Infinity : Number(maxRateRaw);
    const topRaw = String(spec.topFrac ?? "").trim();
    const topFrac = Number(topRaw === "" ? "0.8" : topRaw);
    const allowed = analysisFavorites(reportById(ui.primary));
    if (allowed.length && !allowed.some((item) => item.key === spec.metric)) {
      spec.metric = allowed[0].key;
    }
    return {
      ...spec,
      aggParamValue: defaultAggParam(spec.agg, spec.aggParam),
      maxRate: Number.isFinite(maxRate) ? maxRate : Infinity,
      topFrac: Number.isFinite(topFrac) ? topFrac : 0.8,
      metricLabel: METRIC_KEYS.find(([k]) => k === spec.metric)?.[1] || spec.metric,
    };
  }

  function maskBar() {
    const spec = readEval();
    const metricSelect = el("select");
    for (const item of analysisFavorites(reportById(ui.primary))) {
      metricSelect.appendChild(el("option", { value: item.key, text: item.label }));
    }
    metricSelect.value = spec.metric;
    const aggSelect = el("select");
    for (const [token, label] of REPEAT_AGGS) {
      aggSelect.appendChild(el("option", { value: token, text: label }));
    }
    aggSelect.value = spec.agg;
    aggSelect.disabled = !primaryHasDetail;
    const aggParamInput = el("input", { type: "text", value: spec.aggParam || "" });
    aggParamInput.disabled = !primaryHasDetail;
    const topFracInput = el("input", { type: "text", value: spec.topFrac });
    const maxRateInput = el("input", { type: "text", value: spec.maxRate === Infinity ? "" : spec.maxRate });
    const commit = () => {
      ui.mask = {
        metric: metricSelect.value,
        agg: aggSelect.value,
        aggParam: aggParamInput.value.trim(),
        maxRate: maxRateInput.value.trim(),
        topFrac: topFracInput.value.trim(),
      };
      refresh();
    };
    for (const node of [metricSelect, aggSelect]) node.addEventListener("change", commit);
    for (const node of [aggParamInput, topFracInput, maxRateInput]) {
      node.addEventListener("change", commit);
    }
    const fields = [
      el("div", { className: "control" }, [el("label", { text: "KPI" }), metricSelect]),
      el("div", { className: "control" }, [el("label", { text: "Aggregator" }), aggSelect]),
      el("div", { className: "control" }, [el("label", { text: "Agg-Param" }), aggParamInput]),
      el("div", { className: "control" }, [el("label", { text: "Top-Frac" }), topFracInput]),
    ];
    if (showRate) {
      fields.push(el("div", { className: "control" }, [el("label", { text: "Max rate" }), maxRateInput]));
    }
    return el("div", { className: "controls searchspace-mask" }, fields);
  }

  function writeEval(key, spec) {
    ui.eval[key] = {
      metric: spec.metric,
      agg: spec.agg,
      aggParam: spec.aggParam,
      maxRate: spec.maxRate,
      topFrac: spec.topFrac,
    };
  }

  function persist() {
    ui.primary = reportSelect.value;
    const compareValues = comparePicker.values();
    ui.compareDataset = compareValues.dataset;
    ui.compareAlgorithm = compareValues.algorithm;
    ui.compareTask = compareValues.task;
    ui.comparePlace = compareValues.place;
    ui.compare = comparePicker.reportSelect.value;
    if (ui.compare === ui.primary) ui.compare = "";
    Object.assign(ui, picker.values());
    saveUiState({
      primary: ui.primary,
      dataset: ui.dataset,
      algorithm: ui.algorithm,
      mode: ui.mode,
      compare: ui.compare,
      compareDataset: ui.compareDataset,
      compareAlgorithm: ui.compareAlgorithm,
      compareTask: ui.compareTask,
      task: ui.task,
      mask: ui.mask,
      comparePlace: ui.comparePlace,
      place: ui.place,
      eval: ui.eval,
      scatterHp: ui.scatterHp,
      runtimeHp: ui.runtimeHp,
      hpImportance: ui.hpImportance,
      hpCorr: ui.hpCorr,
      hpPar: ui.hpPar,
      hpLocal: ui.hpLocal,
      primaryFile: ui.primaryFile,
      compareFile: ui.compareFile,
    });
  }

  async function seriesFor(report, colorIndex, spec) {
    const loaded = await loadReportData(report);
    const data = filterLoaded(loaded, fileChoice(report));
    let scoreByTrial;
    const notes = [];
    if (data.hasDetail) {
      scoreByTrial = scoresFromDetail(
        data.detailRows,
        spec.metric,
        spec.agg,
        spec.aggParamValue,
        data.searchRows
      );
    } else {
      scoreByTrial = scoresFromSearch(data.searchRows, spec.metric);
      notes.push(`${data.report.id}: no search_detail, falling back to search.csv`);
    }
    const keys = hpColumns(data.headers);
    const rateLimit = showRate && Number.isFinite(spec.maxRate) ? spec.maxRate : Infinity;
    const trials = filterTrials(joinTrials(data.searchRows, scoreByTrial, keys), {
      maxRate: rateLimit,
    });
    return {
      id: data.report.id,
      dataset: data.report.dataset || classifyReport(data.report).dataset,
      algorithm: data.report.algorithm || classifyReport(data.report).algorithm,
      label: shortReportLabel(data.report.id, reports),
      color: colorAt(colorIndex),
      hasDetail: data.hasDetail,
      trials,
      keys,
      notes,
      logScale: String(data.report.replay?.log_scale || "")
        .split(/[^A-Za-z0-9_]+/)
        .filter((token) => token && token !== "none"),
    };
  }

  function pairIds() {
    const ids = [reportSelect.value];
    if (ui.compare && ui.compare !== reportSelect.value) ids.push(ui.compare);
    return ids.filter(Boolean);
  }

  function willSplit(same) {
    const ids = pairIds();
    if (ids.length < 2) return false;
    return !same({ id: ids[0] }, { id: ids[1] });
  }

  function evalKeyFor(base, id, split) {
    return split ? `${base}::${id}` : base;
  }

  async function loadPair(_base, _split) {
    const ids = pairIds();
    const series = [];
    const spec = readEval();
    for (let i = 0; i < ids.length; i += 1) {
      const report = reportById(ids[i]);
      if (!report) continue;
      series.push(await seriesFor(report, i, spec));
    }
    return series;
  }

  function syncArchive(source, target) {
    target.archiveBox.checked = source.archiveBox.checked;
    target.archiveBox.classList.toggle("on", source.archiveBox.checked);
  }

  let refreshGeneration = 0;

  async function refresh() {
    const generation = ++refreshGeneration;
    const stale = () => generation !== refreshGeneration;
    if (comparePicker.reportSelect.value === reportSelect.value) {
      comparePicker.reportSelect.value = "";
      ui.compare = "";
    }
    persist();
    const scrollY = window.scrollY;
    for (const c of charts) destroyChart(c);
    charts = [];
    if (resizeObserver) {
      resizeObserver.disconnect();
      resizeObserver = null;
    }

    const primaryReport = reportById(reportSelect.value);
    if (!primaryReport) {
      status.textContent = "Choose a search.";
      return;
    }
    const compareReport = ui.compare ? reportById(ui.compare) : null;
    status.textContent = compareReport
      ? `${shortReportLabel(primaryReport.id, reports)} · Compare ${shortReportLabel(compareReport.id, reports)}`
      : shortReportLabel(primaryReport.id, reports);

    const primaryData = await loadReportData(primaryReport);
    if (stale()) return;
    ui.primaryFile = fillFileSelect(
      primaryFileWrap,
      primaryFileSelect,
      primaryReport,
      filesFromLoaded(primaryData),
      ui.primaryFile
    );
    if (compareReport) {
      const compareLoaded = await loadReportData(compareReport);
      if (stale()) return;
      ui.compareFile = fillFileSelect(
        compareFileWrap,
        compareFileSelect,
        compareReport,
        filesFromLoaded(compareLoaded),
        ui.compareFile
      );
    } else {
      compareFileWrap.hidden = true;
      compareFileNote.textContent = "";
    }
    primaryHasDetail = primaryData.hasDetail;
    showRate = hpColumns(primaryData.headers).includes("target_sampling_rate");
    if (compareReport) {
      const compareData = await loadReportData(compareReport);
      if (stale()) return;
      showRate =
        showRate || hpColumns(compareData.headers).includes("target_sampling_rate");
    }

    const keySeries = await seriesFor(primaryReport, 0, readEval("hist"));
    if (stale()) return;
    const paramKeys = keySeries.keys;
    currentKeys = paramKeys;
    const varied = varyingKeys(keySeries.trials, paramKeys);
    ui.hpImportance = keptKeys(ui.hpImportance, paramKeys, varied);
    ui.hpCorr = keptKeys(ui.hpCorr, paramKeys, varied);
    ui.hpPar = keptKeys(ui.hpPar, paramKeys, varied);
    if (!paramKeys.includes(ui.scatterHp)) ui.scatterHp = varied[0] || paramKeys[0] || "";
    if (!paramKeys.includes(ui.runtimeHp)) ui.runtimeHp = paramKeys.includes("k") ? "k" : varied[0] || paramKeys[0] || "";

    body.replaceChildren();
    const keepPlace = () => window.scrollTo(0, scrollY);
    keepPlace();
    if (!paramKeys.length) {
      body.appendChild(
        el("div", {
          className: "msg warn",
          text: "No hyperparameters in this search.",
        })
      );
      keepPlace();
      return;
    }

    body.appendChild(maskBar());
    await renderBestTrials(body);
    if (stale()) return;
    await renderHistogram(body);
    if (stale()) return;
    await renderScatter(body);
    if (stale()) return;
    const hints = el("details", { className: "eval-fold" }, [el("summary", { text: "Importance and correlations" })]);
    body.appendChild(hints);
    await renderImportance(hints);
    if (stale()) return;
    await renderRuntime(body);
    if (stale()) return;
    await renderHeatmaps(hints);
    if (stale()) return;
    await renderTwoAxis(body);
    if (stale()) return;
    if (showRate) await renderRateTables(body);
    if (stale()) return;
    await renderTrialTable(body);
    if (stale()) return;
    keepPlace();
    requestAnimationFrame(keepPlace);
  }

  reportSelect.addEventListener("change", () => {
    if (comparePicker.reportSelect.value === reportSelect.value) {
      ui.compare = "";
      comparePicker.fill(reports, "");
    }
    refresh();
  });
  picker.onFilter(() => {
    syncArchive(picker, comparePicker);
    fillReports();
    fillCompare();
    refresh();
  });
  comparePicker.reportSelect.addEventListener("change", () => {
    if (comparePicker.reportSelect.value === reportSelect.value) {
      comparePicker.reportSelect.value = "";
    }
    ui.compare = comparePicker.reportSelect.value;
    refresh();
  });
  comparePicker.onFilter(() => {
    syncArchive(comparePicker, picker);
    fillReports();
    fillCompare();
    refresh();
  });
  primaryFileSelect.addEventListener("change", () => {
    ui.primaryFile = primaryFileSelect.value;
    refresh();
  });
  compareFileSelect.addEventListener("change", () => {
    ui.compareFile = compareFileSelect.value;
    refresh();
  });

  await refresh();
  mountLogDock(root);

  function toggleKey(listName, key, on, owner) {
    const current = new Set(owner);
    if (on) current.add(key);
    else current.delete(key);
    const next = primaryKeys().filter((item) => current.has(item));
    owner.splice(0, owner.length, ...next);
    refresh();
  }

  function localList(listName, id, split) {
    if (!split) return ui[listName];
    const key = `${listName}::${id}`;
    if (!Array.isArray(ui.hpLocal[key])) ui.hpLocal[key] = [...(ui[listName] || [])];
    return ui.hpLocal[key];
  }

  function localChoice(field, id, split) {
    if (!split) return ui[field];
    const key = `${field}::${id}`;
    if (ui.hpLocal[key] == null || ui.hpLocal[key] === "") ui.hpLocal[key] = ui[field];
    return ui.hpLocal[key];
  }

  function broadcastList(listName, values) {
    ui[listName] = [...values];
    for (const key of Object.keys(ui.hpLocal)) {
      if (key.startsWith(`${listName}::`)) ui.hpLocal[key] = [...values];
    }
    refresh();
  }

  function broadcastChoice(field, value) {
    ui[field] = value;
    for (const key of Object.keys(ui.hpLocal)) {
      if (key.startsWith(`${field}::`)) ui.hpLocal[key] = value;
    }
    refresh();
  }

  function spreadButton(title, onClick) {
    const icon = el("button", {
      type: "button",
      className: "eval-broadcast",
      title,
      text: "⇉",
    });
    icon.addEventListener("click", (event) => {
      event.preventDefault();
      onClick();
    });
    return icon;
  }

  function hpPicker(listName, id, split) {
    const owner = localList(listName, id, split);
    const box = el("div", { className: "hp-picker" });
    for (const key of primaryKeys()) {
      const cb = el("input", { type: "checkbox", value: key });
      cb.checked = owner.includes(key);
      cb.addEventListener("change", () => toggleKey(listName, key, cb.checked, owner));
      box.appendChild(
        el("label", { className: "hp-check" }, [
          cb,
          el("span", { text: HP_LABEL[key] || key }),
        ])
      );
    }
    return el("div", { className: "param-own" }, [
      box,
      spreadButton("Apply parameters to every chart", () => broadcastList(listName, owner)),
    ]);
  }

  function hpSelect(field, id, split, keys) {
    const select = el("select");
    for (const key of keys) {
      select.appendChild(el("option", { value: key, text: HP_LABEL[key] || key }));
    }
    const current = localChoice(field, id, split);
    if ([...select.options].some((option) => option.value === current)) select.value = current;
    select.addEventListener("change", () => {
      if (split) ui.hpLocal[`${field}::${id}`] = select.value;
      else ui[field] = select.value;
      refresh();
    });
    return el("span", { className: "param-own" }, [
      select,
      spreadButton("Apply parameters to every chart", () => broadcastChoice(field, select.value)),
    ]);
  }

  function evalPanel(key) {
    const base = String(key).split("::")[0];
    const spec = {
      ...EVAL_DEFAULT,
      ...(ui.eval[base] || {}),
      ...(key === base ? {} : ui.eval[key] || {}),
    };
    const metricSelect = el("select");
    metricSelect.replaceChildren();
    for (const item of analysisFavorites(reportById(ui.primary))) {
      metricSelect.appendChild(el("option", { value: item.key, text: item.label }));
    }
    if (![...metricSelect.options].some((option) => option.value === spec.metric)) {
      spec.metric = metricSelect.value;
    } else {
      metricSelect.value = spec.metric;
    }

    const aggSelect = el("select");
    for (const [token, label] of REPEAT_AGGS) {
      aggSelect.appendChild(el("option", { value: token, text: label }));
    }
    aggSelect.value = spec.agg;
    aggSelect.disabled = !primaryHasDetail;

    const aggParamInput = el("input", {
      type: "text",
      value: spec.aggParam || "",
      placeholder: REPEAT_AGG_DEFAULTS[spec.agg] || "0",
    });
    aggParamInput.disabled = !primaryHasDetail;
    const aggHelp = REPEAT_AGG_HELP[spec.agg] || "";

    const maxRateInput = el("input", {
      type: "text",
      value: spec.maxRate,
      placeholder: "0.5",
    });
    const topFracInput = el("input", {
      type: "text",
      value: spec.topFrac,
      placeholder: "0.8",
    });

    function snapshot() {
      return {
        metric: metricSelect.value,
        agg: aggSelect.value,
        aggParam: aggParamInput.value.trim(),
        maxRate: maxRateInput.value.trim(),
        topFrac: topFracInput.value.trim(),
      };
    }

    function commit() {
      writeEval(key, snapshot());
      refresh();
    }

    function broadcast(field) {
      const next = snapshot();
      for (const other of EVAL_KEYS) {
        if (field === "topFrac" && !TOP_FRAC_KEYS.has(other)) continue;
        const keys = Object.keys(ui.eval).filter((stored) => stored === other || stored.startsWith(`${other}::`));
        if (!keys.includes(other)) keys.push(other);
        for (const stored of keys) {
          const base = stored.split("::")[0];
          const prev = {
            ...EVAL_DEFAULT,
            ...(ui.eval[base] || {}),
            ...(stored === base ? {} : ui.eval[stored] || {}),
          };
          writeEval(stored, { ...prev, [field]: next[field] });
        }
      }
      refresh();
    }

    function fieldLabel(text, field, title) {
      const icon = el("button", {
        type: "button",
        className: "eval-broadcast",
        title: "Apply this value to every section",
        text: "⇉",
      });
      icon.addEventListener("click", (ev) => {
        ev.preventDefault();
        broadcast(field);
      });
      return el("div", { className: "eval-label", title: title || "" }, [
        el("span", { text }),
        icon,
      ]);
    }

    const fields = [
      fieldLabel("Kennzahl", "metric"),
      metricSelect,
      fieldLabel("Repeat-Agg", "agg", aggHelp),
      aggSelect,
      fieldLabel("Agg-Param", "aggParam", aggHelp),
      aggParamInput,
    ];
    if (showRate) {
      fields.push(fieldLabel("Max rate", "maxRate", MAX_RATE_HELP), maxRateInput);
    }
    if (TOP_FRAC_KEYS.has(base)) {
      fields.push(fieldLabel("Top-Frac", "topFrac", TOP_FRAC_HELP), topFracInput);
    }

    const details = el("details", { className: "eval-fold" }, [
      el("summary", { text: "Evaluation" }),
      el("div", { className: "eval-fields" }, fields),
    ]);
    details.open = openEval.has(key);
    details.addEventListener("toggle", () => {
      if (details.open) openEval.add(key);
      else openEval.delete(key);
    });
    for (const node of [metricSelect, aggSelect]) node.addEventListener("change", commit);
    for (const node of [aggParamInput, maxRateInput, topFracInput]) {
      node.addEventListener("change", commit);
      node.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter") commit();
      });
    }
    return details;
  }

  function scatterDatasets(series, hpKey) {
    const xLog = LOG_HINT.has(hpKey);
    return series.map((item) => ({
      label: item.label,
      color: item.color,
      data: item.trials
        .filter((t) => {
          const x = t.hparams[hpKey];
          if (!Number.isFinite(x) || !Number.isFinite(t.score)) return false;
          if (xLog && !(x > 0)) return false;
          return true;
        })
        .map((t) => ({ x: t.hparams[hpKey], y: t.score })),
    }));
  }

  async function renderHistogram(host) {
    const splitOn = willSplit(sameDataset);
    const series = await loadPair("hist", splitOn);
    const groups = chartGroups(series, sameDataset);
    const split = openSplit();
    for (const group of groups) {
      const own = groups.length > 1;
      const spec = readEval(evalKeyFor("hist", group[0].id, own));
      const wrap = el("div", { className: "plot" });
      const canvas = el("canvas");
      wrap.appendChild(canvas);
      const title = `Score distribution (${spec.metricLabel}, ≥ ${spec.topFrac} × best)`;
      split.add(
        section(own ? `${title} · ${group[0].label}` : title, wrap)
      );
      const filtered = group.map((s) => ({ ...s, trials: topFraction(s.trials, spec.topFrac) }));
      const allScores = filtered.flatMap((s) => s.trials.map((t) => t.score)).filter(Number.isFinite);
      const { centers, edges } = histogramBins(allScores, 20);
      if (!centers.length) {
        wrap.replaceChildren(el("div", { className: "meta", text: "No scores after the filter." }));
        continue;
      }
      const labels = centers.map((c) => c.toFixed(2));
      const width = edges[1] - edges[0];
      const datasets = filtered.map((s) => {
        const shared = new Array(centers.length).fill(0);
        for (const t of s.trials) {
          if (!Number.isFinite(t.score)) continue;
          let i = Math.floor((t.score - edges[0]) / width);
          if (i >= shared.length) i = shared.length - 1;
          if (i < 0) i = 0;
          shared[i]++;
        }
        return { label: s.label, data: shared, color: s.color };
      });
      charts.push(histogramChart(canvas.getContext("2d"), { labels, datasets, xTitle: spec.metricLabel }));
    }
    split.mount(host);
  }

  async function renderScatter(host) {
    const splitOn = willSplit(sameDataset);
    const series = await loadPair("scatter", splitOn);
    const groups = chartGroups(series, sameDataset);
    const split = openSplit();
    groups.forEach((group) => {
      const own = groups.length > 1;
      const spec = readEval(evalKeyFor("scatter", group[0].id, own));
      const hpKey = localChoice("scatterHp", group[0].id, own);
      const hpLabel = HP_LABEL[hpKey] || hpKey;
      const wrap = el("div", { className: "plot" });
      const canvas = el("canvas");
      wrap.appendChild(canvas);
      const title = `Param × Score (${hpLabel}, ≥ ${spec.topFrac} × best)`;
      split.add(
        section(own ? `${title} · ${group[0].label}` : title, wrap, el("div", { className: "section-tools" }, [
          el("label", { className: "section-field" }, [
            el("span", { text: "Parameter" }),
            hpSelect("scatterHp", group[0].id, own, primaryKeys()),
          ]),
        ]))
      );
      charts.push(
        scatterChart(canvas.getContext("2d"), {
          datasets: scatterDatasets(
            group.map((item) => ({ ...item, trials: topFraction(item.trials, spec.topFrac) })),
            hpKey
          ),
          xTitle: hpLabel,
          yTitle: spec.metricLabel,
          xLog: loggedParam(group, hpKey) || LOG_HINT.has(hpKey),
        })
      );
    });
    split.mount(host);
  }

  async function renderImportance(host) {
    const splitOn = willSplit(sameAlgorithm);
    const series = await loadPair("importance", splitOn);
    const groups = chartGroups(series, sameAlgorithm);
    const split = openSplit();
    groups.forEach((group) => {
      const own = groups.length > 1;
      const spec = readEval(evalKeyFor("importance", group[0].id, own));
      const keys = localList("hpImportance", group[0].id, own);
      const wrap = el("div", { className: "plot plot-tall" });
      const canvas = el("canvas");
      wrap.appendChild(canvas);
      const title = `Parameter importance (|OLS|, Score ≥ ${spec.topFrac} × best)`;
      split.add(
        section(
          own ? `${title} · ${group[0].label}` : title,
          wrap,
          el("div", { className: "section-tools" }, [
            el("div", { className: "section-tool" }, [
              el("div", { className: "tool-label", text: "Parameter" }),
              hpPicker("hpImportance", group[0].id, own),
            ]),
          ])
        )
      );
      if (!keys.length) {
        wrap.replaceChildren(el("div", { className: "meta", text: "Select at least one parameter." }));
        return;
      }
      const labels = keys.map((k) => HP_LABEL[k] || k);
      const datasets = group.map((s) => {
        const top = olsImportance(topFraction(s.trials, spec.topFrac), keys);
        const byKey = Object.fromEntries(top.map((r) => [r.key, r.weight]));
        const raw = keys.map((k) => byKey[k] || 0);
        const max = Math.max(...raw, 0);
        return {
          label: s.label,
          data: max > 0 ? raw.map((v) => v / max) : raw,
          color: s.color,
        };
      });
      charts.push(
        barChart(canvas.getContext("2d"), {
          labels,
          datasets,
          yTitle: "relative importance",
          suggestedMin: 0,
          suggestedMax: 1,
          horizontal: true,
        })
      );
    });
    split.mount(host);
  }

  async function renderRuntime(host) {
    const series = [];
    const primaryReport = reportById(reportSelect.value);
    const picked = [primaryReport];
    if (ui.compare) {
      const compareReport = reportById(ui.compare);
      if (compareReport) picked.push(compareReport);
    }
    for (let i = 0; i < picked.length; i++) {
      const data = filterLoaded(await loadReportData(picked[i]), fileChoice(picked[i]));
      const keys = hpColumns(data.headers);
      const fromDetail = elapsedByTrial(data.detailRows);
      const trials = joinTrials(data.searchRows, new Map(), keys)
        .map((trial) => {
          if (Number.isFinite(trial.elapsed)) return trial;
          const elapsed = fromDetail.get(trial.trial);
          return Number.isFinite(elapsed) ? { ...trial, elapsed } : trial;
        })
        .filter((t) => Number.isFinite(t.elapsed));
      series.push({
        id: data.report.id,
        label: shortReportLabel(data.report.id, reports),
        color: colorAt(i),
        trials,
        logScale: String(data.report.replay?.log_scale || "")
          .split(/[^A-Za-z0-9_]+/)
          .filter((token) => token && token !== "none"),
      });
    }
    const groups = chartGroups(series, sameDataset);
    const splitBox = openSplit();
    const own = groups.length > 1;
    groups.forEach((group) => {
      const hpKey = localChoice("runtimeHp", group[0].id, own);
      const hpLabel = HP_LABEL[hpKey] || hpKey;
      const wrap = el("div", { className: own ? "runtime-layout stacked" : "runtime-layout" });
      const plot = el("div", { className: "plot plot-tall" });
      const canvas = el("canvas");
      plot.appendChild(canvas);
      const tableWrap = el("div", { className: "table-wrap" });
      wrap.append(plot, tableWrap);
      const title = "Runtime × parameter (all trials)";
      splitBox.add(
        section(
          own ? `${title} · ${group[0].label}` : title,
          wrap,
          el("div", { className: "section-tools" }, [
            el("label", { className: "section-field" }, [
              el("span", { text: "Parameter" }),
              hpSelect("runtimeHp", group[0].id, own, currentKeys),
            ]),
          ])
        )
      );
      const log = loggedParam(group, hpKey);
      const points = group.map((s) =>
        s.trials
          .filter((t) => Number.isFinite(t.hparams[hpKey]) && t.elapsed > 0)
          .map((t) => ({ x: t.hparams[hpKey], y: t.elapsed }))
      );
      const yLog = spanWantsLog(points.flatMap((rows) => rows.map((p) => p.y)));
      charts.push(
        scatterChart(canvas.getContext("2d"), {
          datasets: group.map((s, i) => ({
            label: s.label,
            data: points[i],
            color: s.color,
          })),
          xTitle: hpLabel,
          yTitle: yLog ? "Runtime (log)" : "Runtime",
          xLog: log,
          yLog,
          ySuggestedMax: null,
        })
      );
      tableWrap.appendChild(runtimeTable(group, hpKey, hpLabel, log));
    });
    splitBox.mount(host);
  }

  function runtimeTable(series, hpKey, hpLabel, log) {
    const groups = series.map((s) => elapsedBuckets(s.trials, hpKey, log));
    const ranges = [];
    for (const rows of groups) {
      for (const row of rows) {
        if (!ranges.some((range) => range.lo === row.lo && range.hi === row.hi)) ranges.push(row);
      }
    }
    ranges.sort((a, b) => a.lo - b.lo || a.hi - b.hi);
    const table = el("table", { className: "data runtime-table" });
    table.appendChild(
      el("tr", {}, [el("th", { text: hpLabel }), el("th", { text: "Runtime" })])
    );
    for (const range of ranges) {
      const time = el("td", { className: "num runtime-time" });
      for (const rows of groups) {
        const hit = rows.find((row) => row.lo === range.lo && row.hi === range.hi);
        const block = el("div", { className: "runtime-stat" });
        if (groups.length > 1) {
          const label = series[groups.indexOf(rows)]?.label || "";
          block.appendChild(el("span", { className: "runtime-series", text: label }));
        }
        block.appendChild(
          el("span", { className: "runtime-median", text: hit ? formatDuration(hit.median) : "–" })
        );
        block.appendChild(
          el("span", {
            className: "runtime-span",
            text: hit ? `${formatDuration(hit.min)}–${formatDuration(hit.max)}` : "",
          })
        );
        time.appendChild(block);
      }
      table.appendChild(
        el("tr", {}, [el("td", { className: "num runtime-range" }, [rangeLabel(range.lo, range.hi)]), time])
      );
    }
    return table;
  }

  function heatmapBlock(series, frac, keys) {
    const top = topFraction(series.trials, frac);
    const block = el("div", { className: "heatmap-block" });
    block.appendChild(el("h4", { text: `${series.label} · n=${top.length}` }));
    if (!keys.length) {
      block.appendChild(el("div", { className: "meta", text: "Select at least one parameter." }));
    } else if (top.length < 3) {
      block.appendChild(el("div", { className: "meta", text: "Too few top trials." }));
    } else {
      const { keys: used, matrix } = pearsonMatrix(top, keys);
      block.appendChild(heatmapTable({ keys: used, matrix, labels: HP_LABEL }));
    }
    return block;
  }

  async function renderHeatmaps(host) {
    const splitOn = willSplit(sameAlgorithm);
    const series = await loadPair("corr", splitOn);
    const groups = chartGroups(series, sameAlgorithm);
    const split = openSplit();
    groups.forEach((group) => {
      const own = groups.length > 1;
      const spec = readEval(evalKeyFor("corr", group[0].id, own));
      const keys = localList("hpCorr", group[0].id, own);
      const blocks = group.map((item) => heatmapBlock(item, spec.topFrac, keys));
      const title = `Correlations (Score ≥ ${spec.topFrac} × best)`;
      split.add(
        section(
          own ? `${title} · ${group[0].label}` : title,
          sideBySide(blocks),
          el("div", { className: "section-tools" }, [
            el("div", { className: "section-tool" }, [
              el("div", { className: "tool-label", text: "Parameter" }),
              hpPicker("hpCorr", group[0].id, own),
            ]),
          ])
        )
      );
    });
    split.mount(host);
  }

  function parBlock(series, redraws, axisKeys, frac) {
    const block = el("div", { className: "parcoords-block" });
    block.appendChild(el("h4", { text: series.label }));
    if (!axisKeys.length) {
      block.appendChild(el("div", { className: "meta", text: "Select at least one parameter." }));
      return block;
    }
    const canvas = el("canvas", { className: "parcoords-canvas" });
    block.appendChild(canvas);
    const axes = axisKeys.map((key) => ({
      key,
      label: HP_LABEL[key] || key,
      log: LOG_HINT.has(key),
    }));
    const rows = topFraction(series.trials, frac)
      .filter((t) => Number.isFinite(t.score))
      .map((t) => ({
        score: t.score,
        values: Object.fromEntries(axisKeys.map((k) => [k, t.hparams[k]])),
      }));
    const draw = () => parallelCoordsChart(canvas, { axes, rows });
    redraws.push({ canvas, draw });
    draw();
    return block;
  }

  async function renderBestTrials(host) {
    const spec = readEval();
    const series = await loadPair("hist", false);
    const wrap = el("div", { className: "plot" });
    const canvas = el("canvas");
    wrap.appendChild(canvas);
    host.appendChild(section(`Best trials (${spec.metricLabel})`, wrap));
    const labels = [];
    const byLabel = new Map();
    for (const item of series) {
      for (const trial of item.trials) {
        const id = String(trial.trial);
        if (!byLabel.has(id)) {
          byLabel.set(id, {});
          labels.push(id);
        }
        byLabel.get(id)[item.label] = trial.score;
      }
    }
    const ranked = labels
      .map((id) => ({ id, score: Math.max(...series.map((item) => Number(byLabel.get(id)?.[item.label]) || -Infinity)) }))
      .sort((a, b) => b.score - a.score)
      .slice(0, 40);
    charts.push(
      barChart(canvas.getContext("2d"), {
        labels: ranked.map((row) => row.id),
        yTitle: spec.metricLabel,
        datasets: series.map((item) => ({
          label: item.label,
          color: item.color,
          data: ranked.map((row) => {
            const value = byLabel.get(row.id)?.[item.label];
            return Number.isFinite(value) ? value : null;
          }),
        })),
      })
    );
  }

  async function renderTrialTable(host) {
    const spec = readEval();
    const series = await loadPair("hist", false);
    const table = el("table", { className: "data" });
    const head = el("tr");
    head.appendChild(el("th", { text: "Search" }));
    head.appendChild(el("th", { text: "Trial" }));
    const keys = series[0]?.keys || primaryKeys();
    for (const key of keys) head.appendChild(el("th", { text: HP_LABEL[key] || key }));
    head.appendChild(el("th", { text: spec.metricLabel }));
    table.appendChild(el("thead", {}, [head]));
    const body = el("tbody");
    const rows = series.flatMap((item) =>
      item.trials.map((trial) => ({ item, trial }))
    ).sort((a, b) => (Number(b.trial.score) || -Infinity) - (Number(a.trial.score) || -Infinity));
    for (const { item, trial } of rows) {
      const tr = el("tr");
      tr.appendChild(el("td", { text: item.label }));
      tr.appendChild(el("td", { text: String(trial.trial) }));
      for (const key of keys) {
        const value = trial.hparams?.[key];
        tr.appendChild(el("td", { className: "num", text: Number.isFinite(value) ? formatHp(value) : "–" }));
      }
      tr.appendChild(el("td", { className: "num", text: Number.isFinite(trial.score) ? trial.score.toFixed(4) : "–" }));
      body.appendChild(tr);
    }
    table.appendChild(body);
    host.appendChild(el("details", { className: "panel", open: "" }, [
      el("summary", { text: "Trials" }),
      el("div", { className: "table-wrap" }, [table]),
    ]));
  }

  async function renderTwoAxis(host) {
    const splitOn = willSplit(sameAlgorithm);
    const series = await loadPair("par", splitOn);
    const groups = chartGroups(series, sameAlgorithm);
    const split = openSplit();
    groups.forEach((group) => {
      const own = groups.length > 1;
      const spec = readEval();
      const keys = group[0].keys || primaryKeys();
      let xKey = localChoice("pairX", group[0].id, own) || keys[0] || "k";
      let yKey = localChoice("pairY", group[0].id, own) || keys[1] || keys[0] || "chi";
      if (!keys.includes(xKey)) xKey = keys[0] || "k";
      if (!keys.includes(yKey)) yKey = keys[1] || keys[0] || "chi";
      const canvas = el("canvas");
      const wrap = el("div", { className: "plot" }, [canvas]);
      split.add(
        section(
          own ? `Two parameters · ${group[0].label}` : "Two parameters",
          wrap,
          el("div", { className: "section-tools" }, [
            el("label", { className: "section-field" }, [
              el("span", { text: "X" }),
              hpSelect("pairX", group[0].id, own, keys),
            ]),
            el("label", { className: "section-field" }, [
              el("span", { text: "Y" }),
              hpSelect("pairY", group[0].id, own, keys),
            ]),
          ])
        )
      );
      charts.push(
        scatterChart(canvas.getContext("2d"), {
          datasets: group.map((item) => ({
            label: item.label,
            color: item.color,
            data: topFraction(item.trials, spec.topFrac)
              .filter((trial) => Number.isFinite(trial.score))
              .map((trial) => ({
                x: Number(trial.hparams[xKey]),
                y: Number(trial.hparams[yKey]),
              })),
          })),
          xTitle: HP_LABEL[xKey] || xKey,
          yTitle: HP_LABEL[yKey] || yKey,
          ySuggestedMax: null,
        })
      );
    });
    split.mount(host);
  }

  async function renderParCoords(host) {
    const splitOn = willSplit(sameAlgorithm);
    const series = await loadPair("par", splitOn);
    const groups = chartGroups(series, sameAlgorithm);
    const split = openSplit();
    groups.forEach((group) => {
      const own = groups.length > 1;
      const spec = readEval(evalKeyFor("par", group[0].id, own));
      const keys = group[0].keys || primaryKeys();
      let xKey = localChoice("pairX", group[0].id, own) || keys[0] || "k";
      let yKey = localChoice("pairY", group[0].id, own) || keys[1] || keys[0] || "chi";
      if (!keys.includes(xKey)) xKey = keys[0] || "k";
      if (!keys.includes(yKey)) yKey = keys[1] || keys[0] || "chi";
      const canvas = el("canvas");
      const wrap = el("div", { className: "plot" }, [canvas]);
      const points = topFraction(group[0].trials, spec.topFrac)
        .filter((trial) => Number.isFinite(trial.score))
        .map((trial) => ({
          x: Number(trial.hparams[xKey]),
          y: Number(trial.hparams[yKey]),
          score: trial.score,
        }));
      split.add(
        section(
          own ? `Two parameters · ${group[0].label}` : "Two parameters",
          wrap,
          el("div", { className: "section-tools" }, [
            el("label", { className: "section-field" }, [
              el("span", { text: "X" }),
              hpSelect("pairX", group[0].id, own, keys),
            ]),
            el("label", { className: "section-field" }, [
              el("span", { text: "Y" }),
              hpSelect("pairY", group[0].id, own, keys),
            ]),
            evalPanel(evalKeyFor("par", group[0].id, own)),
          ])
        )
      );
      charts.push(
        scatterChart(canvas.getContext("2d"), {
          datasets: [
            {
              label: spec.metricLabel || "score",
              data: points,
              backgroundColor: points.map((point) => colorAt(Math.round((point.score || 0) * 8))),
            },
          ],
          xTitle: xKey,
          yTitle: yKey,
        })
      );
    });
    split.mount(host);
  }

  function rateBlock(series, metricLabel) {
    const { ks, thresholds, cells, globalBest } = rateTable(series.trials, RATE_THRESHOLDS);
    const block = el("div", { className: "rate-table-block" });
    block.appendChild(el("h4", { text: series.label }));
    if (!ks.length) {
      block.appendChild(el("div", { className: "meta", text: "No k/rate data." }));
      return block;
    }
    const table = el("table", { className: "rate-table" });
    const head = el("thead");
    const hr = el("tr");
    hr.appendChild(el("th", { text: "k" }));
    for (const thr of thresholds) hr.appendChild(el("th", { text: `≤ ${thr.toFixed(2)}` }));
    head.appendChild(hr);
    table.appendChild(head);
    const tbody = el("tbody");
    for (const k of ks) {
      const tr = el("tr");
      tr.appendChild(el("td", { className: "num", text: String(k) }));
      for (const thr of thresholds) {
        const cell = cells[k][thr];
        if (!cell) {
          tr.appendChild(el("td", { className: "num muted", text: "" }));
          continue;
        }
        const nearBest = globalBest > -Infinity && cell.score >= globalBest * 0.97;
        tr.appendChild(
          el("td", {
            className: `num${cell.inferred ? " inferred" : ""}${nearBest ? " bestish" : ""}`,
            text: cell.score.toFixed(3),
          })
        );
      }
      tbody.appendChild(tr);
    }
    table.appendChild(tbody);
    block.appendChild(table);
    return block;
  }

  async function renderRateTables(host) {
    const spec = readEval("rate");
    const series = await loadPair("rate", false);
    host.appendChild(
      section(
        `Sampling-rate table (best ${spec.metricLabel})`,
        sideBySide(series.map((item) => rateBlock(item, spec.metricLabel)))
      )
    );
  }
}

function keptKeys(saved, keys, fallback) {
  if (!Array.isArray(saved)) return fallback.slice();
  const kept = saved.filter((key) => keys.includes(key));
  return kept.length ? kept : fallback.slice();
}

function varyingKeys(trials, keys) {
  return keys.filter((key) => {
    const xs = trials.map((t) => t.hparams[key]).filter(Number.isFinite);
    if (xs.length < 2) return false;
    return Math.max(...xs) - Math.min(...xs) > 1e-12;
  });
}

function section(title, child, extra) {
  const head = el("div", { className: "section-head" }, [el("h3", { text: title })]);
  if (extra) head.appendChild(extra);
  return el("section", { className: "chart-wrap searchspace-section" }, [head, child]);
}

function sideBySide(nodes) {
  if (nodes.length < 2) return nodes[0];
  return el("div", { className: "searchspace-pair" }, nodes);
}

function elapsedByTrial(rows) {
  const byTrial = new Map();
  for (const row of rows || []) {
    const time = Number(row.elapsed_s);
    if (!Number.isFinite(time)) continue;
    const trial = String(row.trial);
    if (!byTrial.has(trial)) byTrial.set(trial, []);
    byTrial.get(trial).push(time);
  }
  const out = new Map();
  for (const [trial, values] of byTrial) {
    out.set(trial, values.reduce((sum, value) => sum + value, 0) / values.length);
  }
  return out;
}

function rangeLabel(lo, hi) {
  if (lo === hi) return document.createTextNode(formatHp(lo));
  return el("span", { className: "runtime-bounds" }, [
    el("span", { text: `[${formatHp(lo)}` }),
    el("span", { text: `${formatHp(hi)}]` }),
  ]);
}

function elapsedBuckets(trials, hpKey, log) {
  const usable = trials.filter((trial) => {
    const x = Number(trial.hparams[hpKey]);
    return Number.isFinite(x) && Number.isFinite(trial.elapsed) && (!log || x > 0);
  });
  const xs = usable.map((trial) => Number(trial.hparams[hpKey]));
  const unique = [...new Set(xs.map((value) => String(value)))].map(Number).sort((a, b) => a - b);
  let ranges;
  if (unique.length <= 12) {
    ranges = unique.map((value) => ({ lo: value, hi: value }));
  } else {
    const lo = log ? Math.log(Math.min(...xs)) : Math.min(...xs);
    const hi = log ? Math.log(Math.max(...xs)) : Math.max(...xs);
    const count = 8;
    const span = hi === lo ? 1 : hi - lo;
    ranges = [];
    for (let i = 0; i < count; i += 1) {
      const left = lo + (span * i) / count;
      const right = lo + (span * (i + 1)) / count;
      ranges.push({
        lo: log ? Math.exp(left) : left,
        hi: log ? Math.exp(right) : right,
      });
    }
  }
  return ranges
    .map((range, index) => {
      const last = index === ranges.length - 1;
      const values = usable
        .filter((trial) => {
          const x = Number(trial.hparams[hpKey]);
          if (range.lo === range.hi) return x === range.lo;
          return x >= range.lo && (x < range.hi || (last && x <= range.hi));
        })
        .map((trial) => trial.elapsed)
        .sort((a, b) => a - b);
      if (!values.length) return null;
      const mid = (values.length - 1) * 0.5;
      const lo = Math.floor(mid);
      const hi = Math.ceil(mid);
      const median = lo === hi ? values[lo] : values[lo] * (hi - mid) + values[hi] * (mid - lo);
      return { lo: range.lo, hi: range.hi, median, min: values[0], max: values[values.length - 1] };
    })
    .filter(Boolean);
}

function formatHp(value) {
  if (!Number.isFinite(value)) return "–";
  if (Number.isInteger(value)) return String(value);
  const text = value.toPrecision(4);
  return text.replace(/\.?0+e/, "e").replace(/(\.\d*?)0+$/, "$1");
}

function sameDataset(a, b) {
  const left = a?.dataset ?? classifyReport(a).dataset;
  const right = b?.dataset ?? classifyReport(b).dataset;
  return left === right;
}

function sameAlgorithm(a, b) {
  const left = a?.algorithm ?? classifyReport(a).algorithm;
  const right = b?.algorithm ?? classifyReport(b).algorithm;
  return left !== "" && left === right;
}

function chartGroups(series, same) {
  if (series.length < 2 || same(series[0], series[1])) return [series];
  return series.map((item) => [item]);
}

function openSplit() {
  const nodes = [];
  return {
    add(node) {
      nodes.push(node);
    },
    mount(parent) {
      if (nodes.length > 1) parent.appendChild(el("div", { className: "chart-split" }, nodes));
      else if (nodes[0]) parent.appendChild(nodes[0]);
    },
  };
}

function loggedParam(series, hpKey) {
  return series.some((item) => (item.logScale || []).includes(hpKey));
}

function addFile(files, name) {
  const text = String(name || "").trim();
  if (text && !files.includes(text)) files.push(text);
}

function filesFromLoaded(loaded) {
  const files = [];
  for (const row of loaded.searchRows || []) addFile(files, row.file);
  if (files.length <= 1) {
    for (const row of loaded.detailRows || []) addFile(files, row.file);
  }
  return files;
}

function optimizerReport(_report) {
  return false;
}

function sameFile(left, right) {
  const a = String(left || "").replace(/\\/g, "/");
  const b = String(right || "").replace(/\\/g, "/");
  if (!a || !b) return false;
  return a === b || a.endsWith(`/${b}`) || b.endsWith(`/${a}`);
}

function fillFileSelect(wrap, select, report, files, current) {
  const note = wrap.querySelector(".file-note");
  select.replaceChildren();
  if (files.length <= 1) {
    wrap.hidden = true;
    if (note) note.textContent = "";
    return files[0] || "";
  }
  const optimizer = optimizerReport(report);
  let next = current;
  if (optimizer) {
    if (!files.includes(next)) next = files[0];
  } else if (next !== ALL_FILES && !files.includes(next)) {
    next = ALL_FILES;
  } else if (!next) {
    next = ALL_FILES;
  }
  if (!optimizer) {
    select.appendChild(el("option", { value: ALL_FILES, text: "all files" }));
  }
  for (const file of files) {
    select.appendChild(el("option", { value: file, text: file }));
  }
  select.value = next;
  wrap.hidden = false;
  if (note) note.textContent = `${files.length} files`;
  return next;
}

function filterLoaded(loaded, file) {
  if (!file || file === ALL_FILES) return loaded;
  return {
    ...loaded,
    searchRows: loaded.searchRows.filter((row) => !row.file || sameFile(row.file, file)),
    detailRows: loaded.detailRows.filter((row) => sameFile(row.file, file)),
  };
}

let paramTip = null;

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

