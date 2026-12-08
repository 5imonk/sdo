import { boxChart, colorAt, destroyChart, el, formatDuration, spanWantsLog } from "../charts.js";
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

export function unmount() {
  destroyChart(chart);
  destroyChart(timeChart);
  chart = null;
  timeChart = null;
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
  root.append(budgetLine, plotHost, tableHost, timeHost);

  let arms = [];
  let open = false;

  function valuesFor(rows, file) {
    const key = kpi.value;
    return rows
      .filter((row) => file == null || row.file === file)
      .map((row) => Number(row[key]))
      .filter((n) => Number.isFinite(n));
  }

  function render() {
    const files = [];
    for (const arm of arms) {
      const rows = arm[phase.value] || [];
      for (const row of rows) {
        if (row.file != null && row.file !== "" && !files.includes(row.file)) files.push(row.file);
      }
    }
    const paramValue = param.value === "" ? AGG_DEFAULT[agg.value] ?? 0 : Number(param.value);
    const boxes = arms.map((arm) => {
      const rows = arm[phase.value] || [];
      return files.map((file) => fiveNumber(valuesFor(rows, file)));
    });
    destroyChart(chart);
    chart = boxChart(canvas.getContext("2d"), {
      labels: files.map(stem),
      yTitle: KPIS.find(([value]) => value === kpi.value)?.[1] || kpi.value,
      datasets: arms.map((arm, i) => ({
        label: arm.name,
        color: colorAt(i),
        data: boxes[i].map((box) => (box ? box.median : null)),
        box: boxes[i],
      })),
    });

    const table = el("table", { className: "data" });
    table.appendChild(
      el("tr", {}, [el("th", { text: "Datensatz" }), ...arms.map((arm) => el("th", { text: arm.name }))])
    );
    const groupCells = arms.map((arm) =>
      scoreCell(valuesFor(arm[phase.value] || [], null), agg.value, paramValue)
    );
    const groupRow = el("tr", {}, [
      el("td", {}, [
        files.length > 1
          ? el("button", {
              type: "button",
              className: "linkish",
              text: `${open ? "▾" : "▸"} ${groupLabel(experiment.value)}`,
              onclick: () => {
                open = !open;
                render();
              },
            })
          : document.createTextNode(files.length === 1 ? stem(files[0]) : groupLabel(experiment.value)),
      ]),
      ...groupCells,
    ]);
    table.appendChild(groupRow);
    if (open && files.length > 1) {
      for (const file of files) {
        table.appendChild(
          el("tr", {}, [
            el("td", { text: stem(file) }),
            ...arms.map((arm) => scoreCell(valuesFor(arm[phase.value] || [], file), agg.value, paramValue)),
          ])
        );
      }
    }
    tableHost.replaceChildren(table);

    const timeValues = (rows, file) =>
      rows
        .filter((row) => file == null || row.file === file)
        .map((row) => Number(row.elapsed_s))
        .filter((n) => Number.isFinite(n) && n >= 0);
    const timeBoxes = arms.map((arm) => {
      const rows = arm[phase.value] || [];
      return files.map((file) => fiveNumber(timeValues(rows, file)));
    });
    const yLog = spanWantsLog(timeBoxes.flat().filter(Boolean).flatMap((box) => [box.min, box.max]));
    destroyChart(timeChart);
    timeChart = boxChart(timeCanvas.getContext("2d"), {
      labels: files.map(stem),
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
    timeRows.appendChild(
      el("tr", {}, [el("th", { text: "Datensatz" }), ...arms.map((arm) => el("th", { text: arm.name }))])
    );
    const timeGroup = el("tr", {}, [
      el("td", { text: files.length === 1 ? stem(files[0]) : "alle" }),
      ...arms.map((arm) => durationCell(timeValues(arm[phase.value] || [], null))),
    ]);
    timeRows.appendChild(timeGroup);
    if (files.length > 1) {
      for (const file of files) {
        timeRows.appendChild(
          el("tr", {}, [
            el("td", { text: stem(file) }),
            ...arms.map((arm) => durationCell(timeValues(arm[phase.value] || [], file))),
          ])
        );
      }
    }
    timeTable.replaceChildren(timeRows);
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
    open = false;
    const item = items.find((row) => row.id === experiment.value);
    if (!item) {
      budgetLine.textContent = "";
      arms = [];
      render();
      return;
    }
    fillDatasets(item);
    const sets = (item.datasets || []).filter((set) => dataset.value === "all" || set.id === dataset.value);
    const chosen = sets[0];
    const budget = chosen ? (await loadCsv("/" + chosen.budget)).rows[0] || {} : {};
    const done = budget.trials_done && budget.trials_done !== budget.n_trials
      ? `${budget.trials_done}/${budget.n_trials}`
      : budget.n_trials;
    const stopped = budget.stop_reason ? ` · Stopp ${budget.stop_reason}` : "";
    budgetLine.textContent = `${done || "–"} Trials${stopped} · ${budget.search || "–"} · Seed ${budget.search_seed || "–"} · Validierung ${budget.val_fraction || "–"} auf ${budget.val_metric || "–"} (${budget.val_repeat_agg || "–"} ${budget.val_repeat_agg_param || ""}) · ${budget.n_repeats || "–"} Seeds`;
    if ([...kpi.options].some((option) => option.value === budget.val_metric)) kpi.value = budget.val_metric;
    if (budget.val_repeat_agg) agg.value = budget.val_repeat_agg;
    param.value = budget.val_repeat_agg_param ?? "";
    const prefix = sets.length > 1;
    const byName = new Map();
    for (const set of sets) {
      for (const arm of set.arms || []) {
        if (!byName.has(arm.name)) byName.set(arm.name, { name: arm.name, test: [], validation: [] });
        const bucket = byName.get(arm.name);
        for (const phaseName of ["test", "validation"]) {
          if (!arm[phaseName]) continue;
          const rows = (await loadCsv("/" + arm[phaseName])).rows;
          for (const row of rows) {
            bucket[phaseName].push(prefix && row.file ? { ...row, file: `${set.id}/${row.file}` } : row);
          }
        }
      }
    }
    arms = [...byName.values()];
    render();
  }

  for (const node of [phase, kpi, agg, param, dataset]) {
    node.addEventListener("change", render);
    node.addEventListener("input", render);
  }
  experiment.addEventListener("change", () => {
    dataset.value = "all";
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

function groupLabel(id) {
  const parts = String(id).split("/");
  return parts[parts.length - 1] || id;
}
