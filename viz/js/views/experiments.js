import { barChart, boxChart, colorAt, destroyChart, el, formatDuration, spanWantsLog } from "../charts.js";
import { loadCsv } from "../csv.js";
import { askDelete, askRestore } from "../dialog.js";
import { eyeToggle, iconButton } from "../icons.js";

const KPIS = [
  ["ari", "ARI"],
  ["nmi", "NMI"],
  ["purity", "Purity"],
  ["ts", "TS"],
  ["outlier_roc_auc", "ROC-AUC"],
  ["outlier_ap", "AP"],
];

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
}

const EXP_ARCHIVE_KEY = "sdo-show-experiment-archive";

export async function mount(root) {
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("h2", { text: "Experimente" }),
      el("div", {
        className: "meta",
        text: "KPI-Boxplot und Matrix teilen Phase und Aggregator. Die Laufzeit darunter nutzt nur die Phase.",
      }),
    ])
  );
  const res = await fetch("/api/experiments");
  if (!res.ok) throw new Error(await res.text());
  const items = (await res.json()).experiments || [];
  if (!items.length) {
    root.appendChild(
      el("div", {
        className: "msg warn",
        text: "Keine Experimente unter out/experiments/ oder out/remote/. Im Formular den Modus Experiment starten.",
      })
    );
    return;
  }

  const experiment = el("select");
  const showArchive = eyeToggle("Archiv anzeigen", sessionStorage.getItem(EXP_ARCHIVE_KEY) === "1");
  const dataset = el("select");
  const folder = el("select");
  const phase = el("select");
  phase.append(el("option", { value: "test", text: "Test" }), el("option", { value: "validation", text: "Validation" }));
  const kpi = el("select");
  for (const [value, label] of KPIS) kpi.appendChild(el("option", { value, text: label }));
  const agg = el("select");
  for (const [value, label] of AGGS) agg.appendChild(el("option", { value, text: label }));
  const param = el("input", { type: "text" });

  const archive = iconButton("archive", { title: "Archivieren" });
  const restore = iconButton("restore", { title: "Wiederherstellen" });
  const remove = iconButton("trash", { title: "Löschen", danger: true, gap: true });
  root.appendChild(
    el("div", { className: "controls" }, [
      el("div", { className: "control report-select" }, [
        el("div", { className: "report-field-head" }, [
          el("label", { text: "Experiment" }),
          el("span", { className: "icon-quiet-row" }, [showArchive, archive, restore, remove]),
        ]),
        experiment,
      ]),
      field("Ordner", folder),
      field("Datensatz", dataset),
      field("Phase", phase),
      field("KPI", kpi),
      field("Aggregator", agg),
      field("Parameter", param),
    ])
  );
  const budgetLine = el("div", { className: "meta" });
  const plotHost = el("div", { className: "chart-wrap" });
  const canvas = el("canvas");
  plotHost.appendChild(canvas);
  const tableHost = el("div", { className: "table-wrap" });
  const timeHost = el("section", { className: "chart-wrap" });
  const timeCanvas = el("canvas");
  const timePlot = el("div", { className: "plot plot-tall" });
  timePlot.appendChild(timeCanvas);
  const timeTable = el("div", { className: "table-wrap" });
  timeHost.append(
    el("h3", { text: "Laufzeit" }),
    timePlot,
    timeTable
  );
  const effortHost = el("section", { className: "chart-wrap" });
  const effortCanvas = el("canvas");
  const effortPlot = el("div", { className: "plot" });
  effortPlot.appendChild(effortCanvas);
  const effortTable = el("div", { className: "table-wrap" });
  effortHost.append(el("h3", { text: "Suchaufwand" }), effortPlot, effortTable);
  const commandHost = el("details", { className: "panel" }, [
    el("summary", { text: "Kommando" }),
    el("pre", { className: "terminal" }),
  ]);
  root.append(budgetLine, plotHost, tableHost, timeHost, effortHost, commandHost);

  let arms = [];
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
    const boxes = arms.map((arm) => nodeFiles.map((group) => fiveNumber(valuesFor(arm[phase.value] || [], group))));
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
    appendTree(table, tree, 0, (group) =>
      arms.map((arm) => scoreCell(valuesFor(arm[phase.value] || [], group), agg.value, paramValue))
    );
    tableHost.replaceChildren(table);

    const timeBoxes = arms.map((arm) => nodeFiles.map((group) => fiveNumber(timeFor(arm[phase.value] || [], group))));
    const yLog = spanWantsLog(timeBoxes.flat().filter(Boolean).flatMap((box) => [box.min, box.max]));
    destroyChart(timeChart);
    timeChart = boxChart(timeCanvas.getContext("2d"), {
      labels: nodes.map((node) => node.label),
      yTitle: yLog ? "Laufzeit (log)" : "Laufzeit",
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
    appendTree(timeRows, tree, 0, (group) => arms.map((arm) => durationCell(timeFor(arm[phase.value] || [], group))));
    timeTable.replaceChildren(timeRows);

    const effortRows = el("table", { className: "data" });
    effortRows.appendChild(headerRow(arms));
    appendTree(effortRows, tree, 0, (group) => arms.map((arm) => countCell(trialCounts(arm, group))));
    effortTable.replaceChildren(effortRows);
    const effortMax = Math.max(1, ...arms.flatMap((arm) => nodeFiles.map((group) => medianCount(trialCounts(arm, group)) || 0)));
    destroyChart(effortChart);
    effortChart = barChart(effortCanvas.getContext("2d"), {
      labels: nodes.map((node) => node.label),
      yTitle: "Trials",
      suggestedMin: 0,
      suggestedMax: effortMax,
      datasets: arms.map((arm, i) => ({
        label: arm.name,
        color: colorAt(i),
        data: nodeFiles.map((group) => medianCount(trialCounts(arm, group))),
      })),
    });
    const stop = policy.stop_reason && policy.stop_reason !== "budget" ? ` · ${titleCase(policy.stop_reason)}` : "";
    const runs = runCount > 1 ? ` · ${runCount} Läufe` : "";
    budgetLine.textContent = policy.n_trials
      ? `${String(policy.search || "–").toUpperCase()} · max ${policy.n_trials} Trials${stop} · Val ${policy.val_fraction || "–"} · ${policy.val_metric || "–"}, ${policy.val_repeat_agg || "–"} ${policy.val_repeat_agg_param || ""} · ${policy.n_repeats || "–"} Wiederholungen${runs}`
      : "";
  }

  function appendTree(table, node, depth, cellsFor) {
    const folders = [...node.children.values()];
    for (const child of folders) {
      const group = filesUnder(child);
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
          ...cellsFor(group),
        ])
      );
      if (opened) appendTree(table, child, depth + 1, cellsFor);
    }
    for (const file of node.files) {
      table.appendChild(
        el("tr", {}, [
          el("td", { style: `padding-left:${depth + 0.5}rem`, text: stem(file) }),
          ...cellsFor([file]),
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
    dataset.replaceChildren(el("option", { value: "all", text: "alle" }));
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
      policy = {};
      render();
      return;
    }
    fillDatasets(item);
    const sets = item.datasets || [];
    fillFolders(sets);
    runCount = Math.max(1, ...sets.map((set) => (set.runs || []).length || 1));
    const chosen = sets.find((set) => dataset.value === "all" || set.id === dataset.value) || sets[0];
    const budgetPath = chosen?.runs?.[0]?.budget || chosen?.budget;
    policy = budgetPath ? (await loadCsv("/" + budgetPath)).rows[0] || {} : {};
    if ([...kpi.options].some((option) => option.value === policy.val_metric)) kpi.value = policy.val_metric;
    if (policy.val_repeat_agg) agg.value = policy.val_repeat_agg;
    param.value = policy.val_repeat_agg_param ?? "";
    const byName = new Map();
    const argv = [];
    for (const set of sets) {
      const runs = set.runs?.length ? set.runs : [{ id: "", arms: set.arms || [] }];
      const multi = runs.length > 1;
      for (const run of runs) {
        const prefix = multi && run.id ? `${set.id}/${run.id}` : set.id;
        for (const arm of run.arms || []) {
          if (!byName.has(arm.name)) byName.set(arm.name, { name: arm.name, test: [], validation: [], trials: new Map() });
          const bucket = byName.get(arm.name);
          for (const phaseName of ["test", "validation"]) {
            if (!arm[phaseName]) continue;
            const rows = (await loadCsv("/" + arm[phaseName])).rows;
            for (const row of rows) {
              bucket[phaseName].push(row.file ? { ...row, file: `${prefix}/${row.file}` } : row);
            }
          }
          const cap = Number(run.n_trials);
          const done = Number(run.trials_done);
          const fallback = Number.isFinite(done) && (!Number.isFinite(cap) || done <= cap) ? done : null;
          const counted = new Set();
          for (const trial of arm.trials || []) {
            if (!trial.file) continue;
            const key = `${prefix}/${trial.file}`;
            bucket.trials.set(key, Number(trial.n));
            counted.add(key);
          }
          if (fallback != null) {
            for (const row of bucket.test.concat(bucket.validation)) {
              if (row.file && row.file.startsWith(`${prefix}/`) && !counted.has(row.file) && !bucket.trials.has(row.file)) {
                bucket.trials.set(row.file, fallback);
              }
            }
          }
          if (arm.argv && !argv.includes(arm.argv)) argv.push(arm.argv);
        }
      }
    }
    arms = [...byName.values()];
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
    folder.replaceChildren(el("option", { value: "all", text: "alle" }));
    for (const prefix of [...prefixes].sort()) folder.appendChild(el("option", { value: prefix, text: prefix }));
    folder.value = [...folder.options].some((option) => option.value === previous) ? previous : "all";
    folder.parentElement.hidden = prefixes.size < 2;
  }

  for (const node of [phase, kpi, agg, param, dataset, folder]) {
    node.addEventListener("change", () => {
      openPaths = new Set();
      pathsReady = false;
      render();
    });
    node.addEventListener("input", render);
  }
  experiment.addEventListener("change", () => {
    dataset.value = "all";
    folder.value = "all";
    load().catch((err) => {
      tableHost.replaceChildren(el("div", { className: "msg warn", text: String(err) }));
    });
  });
  function fillExperiments(preferred) {
    const visible = items.filter((item) => showArchive.checked || !item.archived);
    const current = preferred ?? experiment.value;
    experiment.replaceChildren();
    if (!visible.length) {
      experiment.appendChild(el("option", { value: "", text: "kein Experiment" }));
      syncDispose();
      return;
    }
    for (const item of visible) {
      const origin = item.source === "remote" ? `CI ${item.run_id}` : "lokal";
      const label = item.archived ? `${origin} · ${item.id} (Archiv)` : `${origin} · ${item.id}`;
      experiment.appendChild(el("option", { value: item.id, text: label }));
    }
    experiment.value = visible.some((item) => item.id === current) ? current : visible[0].id;
    syncDispose();
  }
  function syncDispose() {
    const item = items.find((row) => row.id === experiment.value);
    archive.hidden = !item || item.archived;
    restore.hidden = !item || !item.archived;
    remove.hidden = !item;
  }
  experiment.addEventListener("change", syncDispose);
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
      window.alert(body.error || "Archivieren fehlgeschlagen.");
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
      window.alert(body.error || "Wiederherstellen fehlgeschlagen.");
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
      window.alert(body.error || "Löschen fehlgeschlagen.");
      return;
    }
    location.reload();
  });
  fillExperiments();
  await load();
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
  return el("tr", {}, [el("th", { text: "Datensatz" }), ...arms.map((arm) => el("th", { className: "num", text: arm.name }))]);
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

function trialCounts(arm, files) {
  return files.map((file) => arm.trials?.get(file)).filter((n) => Number.isFinite(n));
}

function medianCount(values) {
  const box = fiveNumber(values);
  return box ? box.median : null;
}

function countCell(values) {
  const cell = el("td", { className: "num" });
  if (!values.length) {
    cell.textContent = "–";
    return cell;
  }
  const lo = Math.min(...values);
  const hi = Math.max(...values);
  cell.textContent = lo === hi ? String(lo) : `${lo}–${hi}`;
  return cell;
}
