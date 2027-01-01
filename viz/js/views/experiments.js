// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { boxChart, colorAt, destroyChart, el, formatDuration, spanWantsLog } from "../charts.js";
import { REPORT_MODES, viewTitle } from "../modes.js";
import { loadCsv } from "../csv.js";
import { askDelete, askRestore } from "../dialog.js";
import { eyeToggle, iconButton } from "../icons.js";
import { favoriteEntries, loadFavorites } from "../kpis.js";
import { experimentChoiceLabels, originCaption } from "../report-path.js";
import { mountLogDock, unmountLogDock } from "../logdock.js";

const AGGS = [
  ["penalized-median", "penalized-median"],
  ["mean-std", "mean-std"],
  ["cvar", "cvar"],
  ["lower-bound", "lower-bound"],
];

const AGG_DEFAULT = {
  "penalized-median": 0,
  "mean-std": 0.5,
  cvar: 0.25,
  "lower-bound": 1,
};

let chart = null;
let timeChart = null;
let effortChart = null;

export function unmount() {
  destroyChart(chart);
  destroyChart(timeChart);
  destroyChart(effortChart);
  chart = null;
  timeChart = null;
  effortChart = null;
  unmountLogDock();
}

const EXP_ARCHIVE_KEY = "sdo-show-experiment-archive";
const EXP_UI_KEY = "sdo-experiments-ui";

function loadExperimentUi() {
  try {
    return JSON.parse(localStorage.getItem(EXP_UI_KEY) || "{}") || {};
  } catch {
    return {};
  }
}

function saveExperimentUi(state) {
  try {
    localStorage.setItem(EXP_UI_KEY, JSON.stringify(state));
  } catch {
    /* ignore */
  }
}

export async function mount(root) {
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("div", { className: "title-stack" }, [
        viewTitle("Reports", REPORT_MODES, "experiments"),
        el("div", {
          className: "meta",
          text: "The KPI box plot and matrix share phase and aggregator. Runtime below uses only the phase.",
        }),
      ]),
    ])
  );
  const res = await fetch("/api/experiments");
  if (!res.ok) throw new Error(await res.text());
  const items = (await res.json()).experiments || [];
  if (!items.length) {
    root.appendChild(
      el("div", {
        className: "msg warn",
        text: "No experiments under out/experiments/ or out/remote/. Start the Experiment mode in the form.",
      })
    );
    mountLogDock(root);
    return;
  }

  const experiment = el("select");
  const showArchive = eyeToggle("Show archive", sessionStorage.getItem(EXP_ARCHIVE_KEY) === "1");
  const dataset = el("select");
  const folder = el("select");
  const phase = el("select");
  phase.append(el("option", { value: "test", text: "Test" }), el("option", { value: "validation", text: "Validation" }));
  const favorites = await loadFavorites();
  let KPIS = [];
  const kpi = el("select");
  function fillKpis(task) {
    KPIS = (task === "outlier" ? ["sdostream"] : ["sdostream-c"]).flatMap((family) =>
      favoriteEntries(favorites, family).map((item) => [item.key, item.label])
    );
    const previous = kpi.value;
    kpi.replaceChildren();
    for (const [value, label] of KPIS) kpi.appendChild(el("option", { value, text: label }));
    if ([...kpi.options].some((option) => option.value === previous)) kpi.value = previous;
  }
  fillKpis("cluster");
  const agg = el("select");
  for (const [value, label] of AGGS) agg.appendChild(el("option", { value, text: label }));
  const param = el("input", { type: "text" });

  const archive = iconButton("archive", { title: "Archive" });
  const restore = iconButton("restore", { title: "Restore" });
  const remove = iconButton("trash", { title: "Delete", danger: true, gap: true });
  const experimentOrigin = el("div", { className: "file-note report-origin" });
  const experimentField = el("div", { className: "control report-select" }, [
    el("div", { className: "report-field-head" }, [
      el("label", { text: "Experiment" }),
      el("span", { className: "icon-quiet-row" }, [showArchive, archive, restore, remove]),
    ]),
    experiment,
    experimentOrigin,
  ]);
  root.appendChild(
    el("div", { className: "controls experiment-filters" }, [
      el("div", { className: "filter-cluster" }, [
        el("div", { className: "filter-group" }, [field("Folder", folder), field("Dataset", dataset)]),
        el("div", { className: "filter-group" }, [experimentField]),
      ]),
      el("div", { className: "filter-cluster" }, [
        el("div", { className: "filter-group" }, [field("Phase", phase)]),
        el("div", { className: "filter-group" }, [field("Aggregator", agg), field("Parameter", param)]),
      ]),
    ])
  );
  const budgetLine = el("div", { className: "meta" });
  const kpiHost = el("section", { className: "chart-wrap" });
  const canvas = el("canvas");
  const kpiPlot = el("div", { className: "plot plot-tall" });
  kpiPlot.appendChild(canvas);
  const tableHost = el("div", { className: "table-wrap" });
  kpiHost.append(
    el("div", { className: "chart-head" }, [el("h3", { text: "Score" }), field("KPI", kpi)]),
    kpiPlot,
    tableHost
  );
  const timeHost = el("section", { className: "chart-wrap" });
  const timeCanvas = el("canvas");
  const timePlot = el("div", { className: "plot plot-tall" });
  timePlot.appendChild(timeCanvas);
  const timeTable = el("div", { className: "table-wrap" });
  timeHost.append(
    el("h3", { text: "Runtime" }),
    timePlot,
    timeTable
  );
  const effortHost = el("section", { className: "chart-wrap" });
  const effortCanvas = el("canvas");
  const effortPlot = el("div", { className: "plot" });
  effortPlot.appendChild(effortCanvas);
  const effortTable = el("div", { className: "table-wrap" });
  effortHost.append(el("h3", { text: "Search effort" }), effortPlot, effortTable);
  const commandHost = el("details", { className: "panel" }, [
    el("summary", { text: "Command" }),
    el("pre", { className: "terminal" }),
  ]);
  root.append(budgetLine, kpiHost, timeHost, effortHost, commandHost);
  mountLogDock(root);

  let arms = [];
  let effortSeries = [];
  let openPaths = new Set();
  let pathsReady = false;
  let policy = {};
  let runCount = 1;

  function valuesFor(rows, files) {
    const key = kpi.value;
    const wanted = files ? new Set(files) : null;
    return rows
      .filter((row) => !wanted || wanted.has(row.file))
      .map((row) => Number(row[key]))
      .filter((n) => Number.isFinite(n));
  }

  function timeFor(rows, files) {
    const wanted = files ? new Set(files) : null;
    return rows
      .filter((row) => !wanted || wanted.has(row.file))
      .map((row) => Number(row.elapsed_s))
      .filter((n) => Number.isFinite(n) && n >= 0);
  }

  function selectedFiles() {
    const files = [];
    for (const arm of arms) {
      for (const row of arm[phase.value] || []) {
        if (row.file && !files.includes(row.file)) files.push(row.file);
      }
    }
    return files.filter((file) => {
      if (dataset.value !== "all" && file !== dataset.value && !file.startsWith(`${dataset.value}/`)) return false;
      if (folder.value !== "all" && file !== folder.value && !file.startsWith(`${folder.value}/`)) return false;
      return true;
    });
  }

  function render() {
    const files = selectedFiles();
    const tree = buildTree(files);
    if (!pathsReady) {
      openPaths = defaultOpen(tree);
      pathsReady = true;
    }
    const nodes = visibleNodes(tree, openPaths);
    const paramValue = param.value === "" ? AGG_DEFAULT[agg.value] ?? 0 : Number(param.value);
    const nodeFiles = nodes.map((node) => filesUnder(node));
    const boxes = arms.map((arm) =>
      nodeFiles.map((group) => {
        const values = valuesFor(arm[phase.value] || [], group);
        const box = fiveNumber(values);
        if (!box) return null;
        return { ...box, median: repeatReduce(values, agg.value, paramValue) };
      })
    );
    destroyChart(chart);
    chart = boxChart(canvas.getContext("2d"), {
      labels: nodes.map((node) => node.label),
      yTitle: KPIS.find(([value]) => value === kpi.value)?.[1] || kpi.value,
      datasets: arms.map((arm, i) => ({
        label: arm.name,
        color: colorAt(i),
        data: boxes[i].map((box) => (box ? box.median : null)),
        box: boxes[i],
      })),
    });

    const table = el("table", { className: "data" });
    table.appendChild(headerRow(arms));
    appendTree(table, tree, 0, (node) =>
      arms.map((arm) => scoreCell(valuesFor(arm[phase.value] || [], filesUnder(node)), agg.value, paramValue))
    );
    tableHost.replaceChildren(table);

    const timeBoxes = arms.map((arm) => nodeFiles.map((group) => fiveNumber(timeFor(arm[phase.value] || [], group))));
    const yLog = spanWantsLog(timeBoxes.flat().filter(Boolean).flatMap((box) => [box.min, box.max]));
    destroyChart(timeChart);
    timeChart = boxChart(timeCanvas.getContext("2d"), {
      labels: nodes.map((node) => node.label),
      yTitle: yLog ? "Runtime (log)" : "Runtime",
      yLog,
      ySuggestedMax: null,
      formatValue: formatDuration,
      datasets: arms.map((arm, i) => ({
        label: arm.name,
        color: colorAt(i),
        data: timeBoxes[i].map((box) => (box ? box.median : null)),
        box: timeBoxes[i],
      })),
    });
    const timeRows = el("table", { className: "data" });
    timeRows.appendChild(headerRow(arms));
    appendTree(timeRows, tree, 0, (node) => arms.map((arm) => durationCell(timeFor(arm[phase.value] || [], filesUnder(node)))));
    timeTable.replaceChildren(timeRows);

    const effortRows = el("table", { className: "data" });
    effortRows.appendChild(headerRow(effortSeries));
    appendTree(effortRows, tree, 0, (node) => effortSeries.map((series) => countCell(effortValues(series, node))));
    effortTable.replaceChildren(effortRows);
    const effortBoxes = effortSeries.map((series) => nodes.map((node) => fiveNumber(effortValues(series, node))));
    destroyChart(effortChart);
    effortChart = boxChart(effortCanvas.getContext("2d"), {
      labels: nodes.map((node) => node.label),
      yTitle: "Trials bis zum Gewinner",
      ySuggestedMax: null,
      datasets: effortSeries.map((series, i) => ({
        label: series.name,
        color: colorAt(i),
        data: effortBoxes[i].map((box) => (box ? box.median : null)),
        box: effortBoxes[i],
      })),
    });
    const stop = policy.stop_reason && policy.stop_reason !== "budget" ? ` · ${titleCase(policy.stop_reason)}` : "";
    const runs = runCount > 1 ? ` · ${runCount} runs` : "";
    budgetLine.textContent = policy.n_trials
      ? `${String(policy.search || "–").toUpperCase()} · max ${policy.n_trials} Trials${stop} · Val ${policy.val_fraction || "–"} · ${policy.val_metric || "–"}, ${policy.val_repeat_agg || "–"} ${policy.val_repeat_agg_param || ""} · ${policy.n_repeats || "–"} Wiederholungen${runs}`
      : "";
  }

  function appendTree(table, node, depth, cellsFor) {
    const folders = [...node.children.values()];
    for (const child of folders) {
      const opened = openPaths.has(child.path);
      table.appendChild(
        el("tr", {}, [
          el("td", {}, [
            el("button", {
              type: "button",
              className: "linkish",
              style: `padding-left:${depth}rem`,
              text: `${opened ? "▾" : "▸"} ${child.name}`,
              onclick: () => {
                if (opened) openPaths.delete(child.path);
                else openPaths.add(child.path);
                render();
              },
            }),
          ]),
          ...cellsFor(child),
        ])
      );
      if (opened) appendTree(table, child, depth + 1, cellsFor);
    }
    for (const file of node.files) {
      const leaf = { path: file, leaf: true, children: new Map(), files: [] };
      table.appendChild(
        el("tr", {}, [
          el("td", { style: `padding-left:${depth + 0.5}rem`, text: stem(file) }),
          ...cellsFor(leaf),
        ])
      );
    }
  }

  function fillDatasets(item) {
    const previous = dataset.value;
    const sets = item?.datasets?.length
      ? item.datasets
      : item
        ? [{ id: item.id, budget: item.budget, arms: item.arms || [] }]
        : [];
    dataset.replaceChildren(el("option", { value: "all", text: "all" }));
    for (const set of sets) dataset.appendChild(el("option", { value: set.id, text: set.id }));
    dataset.value = [...dataset.options].some((option) => option.value === previous) ? previous : "all";
    dataset.parentElement.hidden = sets.length < 2;
  }

  async function load() {
    openPaths = new Set();
    pathsReady = false;
    const item = items.find((row) => row.id === experiment.value);
    if (!item) {
      budgetLine.textContent = "";
      arms = [];
      effortSeries = [];
      policy = {};
      render();
      return;
    }
    fillDatasets(item);
    fillKpis(item.task === "outlier" ? "outlier" : "cluster");
    const sets = item.datasets || [];
    fillFolders(sets);
    runCount = Math.max(1, ...sets.map((set) => (set.runs || []).length || 1));
    const chosen = sets.find((set) => dataset.value === "all" || set.id === dataset.value) || sets[0];
    const budgetPath = chosen?.runs?.[0]?.budget || chosen?.budget;
    policy = budgetPath ? (await loadCsv("/" + budgetPath)).rows[0] || {} : {};
    const saved = loadExperimentUi();
    if (!saved.kpi && [...kpi.options].some((option) => option.value === policy.val_metric)) kpi.value = policy.val_metric;
    if (!saved.agg && policy.val_repeat_agg) agg.value = policy.val_repeat_agg;
    if (saved.param == null) param.value = policy.val_repeat_agg_param ?? "";
    const byName = new Map();
    const effortByName = new Map();
    const seenEffort = new Set();
    const legacy = [];
    const argv = [];
    for (const set of sets) {
      const runs = set.runs?.length ? set.runs : [{ id: "", arms: set.arms || [] }];
      for (const run of runs) {
        let sawBest = false;
        for (const arm of run.arms || []) {
          if (!byName.has(arm.name)) byName.set(arm.name, { name: arm.name, test: [], validation: [] });
          const bucket = byName.get(arm.name);
          for (const phaseName of ["test", "validation"]) {
            if (!arm[phaseName]) continue;
            const rows = (await loadCsv("/" + arm[phaseName])).rows;
            for (const row of rows) {
              if (row.file) bucket[phaseName].push(row);
              if (phaseName !== "validation") continue;
              const n = Number(row.trials_to_best);
              const key = `${arm.name}|${run.id}|${row.file}`;
              if (!row.file || !Number.isFinite(n) || seenEffort.has(key)) continue;
              seenEffort.add(key);
              sawBest = true;
              if (!effortByName.has(arm.name)) effortByName.set(arm.name, []);
              effortByName.get(arm.name).push({ file: row.file, n });
            }
          }
          if (arm.argv && !argv.includes(arm.argv)) argv.push(arm.argv);
        }
        const done = Number(run.trials_done);
        const cap = Number(run.n_trials);
        if (!sawBest && Number.isFinite(done) && (!Number.isFinite(cap) || done <= cap)) {
          legacy.push({ file: set.id, n: done, search: String(policy.search || "Search") });
        }
      }
    }
    arms = [...byName.values()];
    effortSeries = effortByName.size
      ? [...effortByName.entries()].map(([name, points]) => ({ name, points }))
      : [...groupLegacy(legacy)];
    const pre = commandHost.querySelector("pre");
    const texts = [];
    for (const path of argv) {
      const res = await fetch("/" + path);
      if (res.ok) texts.push((await res.text()).trim());
    }
    pre.textContent = texts.filter(Boolean).join("\n\n");
    commandHost.hidden = !pre.textContent;
    render();
  }

  function fillFolders(sets) {
    const previous = folder.value;
    const prefixes = new Set();
    for (const set of sets) prefixes.add(set.id);
    for (const id of [...prefixes]) {
      const parts = id.split("/");
      for (let i = 1; i < parts.length; i++) prefixes.add(parts.slice(0, i).join("/"));
    }
    folder.replaceChildren(el("option", { value: "all", text: "all" }));
    for (const prefix of [...prefixes].sort()) folder.appendChild(el("option", { value: prefix, text: prefix }));
    folder.value = [...folder.options].some((option) => option.value === previous) ? previous : "all";
    folder.parentElement.hidden = prefixes.size < 2;
  }

  function remember() {
    saveExperimentUi({
      experiment: experiment.value,
      folder: folder.value,
      dataset: dataset.value,
      phase: phase.value,
      kpi: kpi.value,
      agg: agg.value,
      param: param.value,
    });
  }

  for (const node of [phase, kpi, agg, param, dataset, folder]) {
    node.addEventListener("change", () => {
      openPaths = new Set();
      pathsReady = false;
      remember();
      render();
    });
    node.addEventListener("input", () => {
      remember();
      render();
    });
  }
  experiment.addEventListener("change", () => {
    dataset.value = "all";
    folder.value = "all";
    remember();
    load().catch((err) => {
      tableHost.replaceChildren(el("div", { className: "msg warn", text: String(err) }));
    });
  });
  function paintExperimentOrigin(visible, labels) {
    const item = visible.find((row) => row.id === experiment.value);
    experimentOrigin.textContent = item ? originCaption(item, labels.get(item.id)) : "";
    experimentOrigin.hidden = !experimentOrigin.textContent;
  }
  function fillExperiments(preferred) {
    const visible = items.filter((item) => showArchive.checked || !item.archived);
    const current = preferred ?? experiment.value;
    const labels = experimentChoiceLabels(visible);
    experiment.replaceChildren();
    if (!visible.length) {
      experiment.appendChild(el("option", { value: "", text: "no experiment" }));
      paintExperimentOrigin(visible, labels);
      syncDispose();
      return;
    }
    for (const item of visible) {
      experiment.appendChild(el("option", { value: item.id, text: labels.get(item.id) || item.id }));
    }
    experiment.value = visible.some((item) => item.id === current) ? current : visible[0].id;
    paintExperimentOrigin(visible, labels);
    syncDispose();
  }
  function syncDispose() {
    const item = items.find((row) => row.id === experiment.value);
    archive.hidden = !item || item.archived;
    restore.hidden = !item || !item.archived;
    remove.hidden = !item;
  }
  experiment.addEventListener("change", () => {
    const visible = items.filter((item) => showArchive.checked || !item.archived);
    paintExperimentOrigin(visible, experimentChoiceLabels(visible));
    syncDispose();
  });
  showArchive.addEventListener("change", () => {
    sessionStorage.setItem(EXP_ARCHIVE_KEY, showArchive.checked ? "1" : "0");
    fillExperiments();
    load().catch((err) => {
      tableHost.replaceChildren(el("div", { className: "msg warn", text: String(err) }));
    });
  });
  archive.addEventListener("click", async () => {
    const item = items.find((row) => row.id === experiment.value);
    if (!item || item.archived) return;
    const res = await fetch("/api/experiment/archive", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ id: item.id }),
    });
    const body = await res.json().catch(() => ({}));
    if (!res.ok) {
      window.alert(body.error || "Archive failed.");
      return;
    }
    location.reload();
  });
  restore.addEventListener("click", async () => {
    const item = items.find((row) => row.id === experiment.value);
    if (!item?.archived) return;
    const liveId = item.id.replace(/^archive\//, "");
    const occupied = items.some((row) => row.id === liveId && !row.archived);
    let displaced = null;
    if (occupied) {
      displaced = await askRestore(liveId);
      if (!displaced) return;
    }
    const res = await fetch("/api/experiment/restore", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ id: item.id, displaced }),
    });
    const body = await res.json().catch(() => ({}));
    if (!res.ok) {
      window.alert(body.error || "Restore failed.");
      return;
    }
    location.reload();
  });
  remove.addEventListener("click", async () => {
    const item = items.find((row) => row.id === experiment.value);
    if (!item) return;
    if (!(await askDelete(item.id))) return;
    const res = await fetch("/api/experiment/delete", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ id: item.id }),
    });
    const body = await res.json().catch(() => ({}));
    if (!res.ok) {
      window.alert(body.error || "Delete failed.");
      return;
    }
    location.reload();
  });
  const saved = loadExperimentUi();
  fillExperiments(saved.experiment);
  if (saved.phase) phase.value = saved.phase;
  if (saved.kpi) kpi.value = saved.kpi;
  if (saved.agg) agg.value = saved.agg;
  if (saved.param != null) param.value = saved.param;
  if (saved.dataset) dataset.value = saved.dataset;
  if (saved.folder) folder.value = saved.folder;
  await load();
  remember();
}

function field(label, node, extra) {
  return el("div", { className: extra ? `control ${extra}` : "control" }, [el("label", { text: label }), node]);
}

function durationCell(values) {
  const cell = el("td", { className: "num" });
  const box = fiveNumber(values);
  if (!box) {
    cell.textContent = "–";
    return cell;
  }
  const wrap = el("span", { className: "score" });
  wrap.appendChild(document.createTextNode(formatDuration(box.median)));
  if (box.min !== box.max) {
    wrap.appendChild(el("span", { className: "spread", text: `${formatDuration(box.min)}–${formatDuration(box.max)}` }));
  }
  cell.appendChild(wrap);
  return cell;
}

function scoreCell(values, agg, param) {
  const cell = el("td", { className: "num" });
  const finite = values.filter((n) => Number.isFinite(n));
  if (!finite.length) {
    cell.textContent = "–";
    return cell;
  }
  const wrap = el("span", { className: "score" });
  wrap.appendChild(document.createTextNode(repeatReduce(finite, agg, param).toFixed(4)));
  const lo = Math.min(...finite);
  const hi = Math.max(...finite);
  if (lo.toFixed(2) !== hi.toFixed(2)) {
    wrap.appendChild(el("span", { className: "spread", text: `${lo.toFixed(2)}–${hi.toFixed(2)}` }));
  }
  cell.appendChild(wrap);
  return cell;
}

function repeatReduce(xs, agg, param) {
  if (!xs.length) return NaN;
  if (xs.length === 1) return xs[0];
  if (agg === "penalized-median") {
    const sorted = [...xs].sort((a, b) => a - b);
    return quantile(sorted, 0.5) - param * (quantile(sorted, 0.5) - sorted[0]);
  }
  if (agg === "cvar") {
    const sorted = [...xs].sort((a, b) => a - b);
    const k = Math.min(sorted.length, Math.max(1, Math.ceil(param * sorted.length)));
    return sorted.slice(0, k).reduce((sum, n) => sum + n, 0) / k;
  }
  const mean = xs.reduce((sum, n) => sum + n, 0) / xs.length;
  const std = Math.sqrt(xs.reduce((sum, n) => sum + (n - mean) ** 2, 0) / (xs.length - 1));
  if (agg === "lower-bound") return mean - param * std / Math.sqrt(xs.length);
  return mean - param * std;
}

function quantile(sorted, p) {
  const idx = (sorted.length - 1) * p;
  const lo = Math.floor(idx);
  const hi = Math.ceil(idx);
  if (lo === hi) return sorted[lo];
  return sorted[lo] * (hi - idx) + sorted[hi] * (idx - lo);
}

function fiveNumber(values) {
  const xs = values.filter((n) => Number.isFinite(n)).sort((a, b) => a - b);
  if (!xs.length) return null;
  if (xs.length === 1) {
    return { min: xs[0], q1: xs[0], median: xs[0], q3: xs[0], max: xs[0] };
  }
  return {
    min: xs[0],
    q1: quantile(xs, 0.25),
    median: quantile(xs, 0.5),
    q3: quantile(xs, 0.75),
    max: xs[xs.length - 1],
  };
}

function stem(file) {
  const base = String(file).split("/").pop() || String(file);
  return base.replace(/\.arff$/, "");
}

function titleCase(value) {
  const text = String(value || "");
  return text ? text.charAt(0).toUpperCase() + text.slice(1) : "";
}

function headerRow(arms) {
  return el("tr", {}, [el("th", { text: "Dataset" }), ...arms.map((arm) => el("th", { className: "num", text: arm.name }))]);
}

function buildTree(files) {
  const root = { name: "", path: "", children: new Map(), files: [] };
  for (const file of files) {
    const parts = String(file).split("/");
    let node = root;
    for (let i = 0; i < parts.length - 1; i++) {
      const path = parts.slice(0, i + 1).join("/");
      if (!node.children.has(parts[i])) {
        node.children.set(parts[i], { name: parts[i], path, children: new Map(), files: [] });
      }
      node = node.children.get(parts[i]);
    }
    node.files.push(file);
  }
  return root;
}

function defaultOpen(root) {
  const open = new Set();
  let node = root;
  while (node.children.size === 1 && node.files.length === 0) {
    const only = [...node.children.values()][0];
    if (only.children.size === 0) break;
    open.add(only.path);
    node = only;
  }
  return open;
}

function filesUnder(node) {
  if (node.leaf) return [node.path];
  const out = [...node.files];
  for (const child of node.children.values()) out.push(...filesUnder(child));
  return out;
}

function visibleNodes(node, openPaths) {
  const out = [];
  for (const child of node.children.values()) {
    if (openPaths.has(child.path)) out.push(...visibleNodes(child, openPaths));
    else out.push({ ...child, label: child.name });
  }
  for (const file of node.files) out.push({ path: file, leaf: true, label: stem(file), children: new Map(), files: [] });
  return out;
}

function groupLegacy(points) {
  const bySearch = new Map();
  for (const point of points) {
    const name = String(point.search || "Search").toUpperCase();
    if (!bySearch.has(name)) bySearch.set(name, []);
    bySearch.get(name).push({ file: point.file, n: point.n });
  }
  return [...bySearch.entries()].map(([name, rows]) => ({ name, points: rows }));
}

function effortValues(series, node) {
  const files = new Set(filesUnder(node));
  const path = node.path || "";
  return series.points
    .filter((point) => files.has(point.file) || point.file === path || (path && point.file.startsWith(`${path}/`)))
    .map((point) => point.n);
}

function countCell(values) {
  const cell = el("td", { className: "num" });
  const box = fiveNumber(values);
  if (!box) {
    cell.textContent = "–";
    return cell;
  }
  const wrap = el("span", { className: "score" });
  wrap.appendChild(document.createTextNode(String(Math.round(box.median))));
  if (box.min !== box.max) {
    wrap.appendChild(el("span", { className: "spread", text: `${box.min}–${box.max}` }));
  }
  cell.appendChild(wrap);
  return cell;
}
