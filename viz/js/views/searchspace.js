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
import { loadCsv } from "../csv.js";
import {
  BASELINE_FIELDS,
  REPEAT_AGG_DEFAULTS,
  REPEAT_AGG_HELP,
  REPEAT_AGGS,
} from "../params.js";
import { reportFilterBar } from "../report-path.js";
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
  outlier_ref_ratio: "ref_r",
  chi_buffer: "buffer",
  e: "e",
  ...Object.fromEntries(BASELINE_FIELDS.map((field) => [field.key, field.label])),
};

const LOG_HINT = new Set(["t", "chi", "zeta", "rho", "target_sampling_rate", "chi_buffer"]);
const MAX_RATE_HELP =
  "Trials mit target_sampling_rate über diesem Wert fallen weg. Leer lässt den Filter aus.";
const TOP_FRAC_HELP =
  "Behält Trials, deren Score mindestens diesen Anteil des besten Scores erreicht.";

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
  root.classList.add("searchspace-page");
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("h2", { text: "Suchraum" }),
      el("div", {
        className: "meta",
        text: "Parameteranalyse aus Suchläufen (search.csv / search_detail.csv)",
      }),
    ])
  );

  const res = await fetch("/api/reports");
  if (!res.ok) throw new Error(await res.text());
  const reports = ((await res.json()).reports || []).filter((r) => r.search);
  if (!reports.length) {
    root.appendChild(
      el("div", {
        className: "msg warn",
        text: "Kein Suchlauf unter out/. Unter Auswertung eine Suche starten.",
      })
    );
    return;
  }

  const stored = loadUiState();
  const ui = {
    primary: "",
    compare: "",
    compareDataset: stored.compareDataset || "all",
    compareAlgorithm: stored.compareAlgorithm || "all",
    compareMode: stored.compareMode || "all",
    scatterHp: "chi",
    runtimeHp: "k",
    hpImportance: null,
    hpCorr: null,
    hpPar: null,
    eval: evalState(stored),
    ...stored,
    compare: typeof stored.compare === "string" ? stored.compare : "",
  };
  ui.eval = evalState(stored);
  if (!ui.primary && Array.isArray(stored.selected) && stored.selected.length) {
    ui.primary = stored.selected[0];
  }
  if (Array.isArray(ui.compare)) ui.compare = ui.compare.find((id) => id !== ui.primary) || "";
  if (!reports.some((r) => r.id === ui.primary)) ui.primary = reports[0].id;
  if (ui.compare === ui.primary || !reports.some((r) => r.id === ui.compare)) ui.compare = "";

  const picker = reportFilterBar(el, reports, {
    reportLabel: "Suche",
    stored: ui,
  });
  const reportSelect = picker.reportSelect;
  const comparePicker = reportFilterBar(el, reports, {
    reportLabel: "Vergleich",
    allowNone: true,
    stored: {
      dataset: ui.compareDataset,
      algorithm: ui.compareAlgorithm,
      mode: ui.compareMode,
    },
  });
  comparePicker.bar.classList.add("searchspace-compare");

  function fillReports() {
    Object.assign(ui, picker.values());
    ui.primary = picker.fill(reports, ui.primary);
  }

  function fillCompare() {
    const values = comparePicker.values();
    ui.compareDataset = values.dataset;
    ui.compareAlgorithm = values.algorithm;
    ui.compareMode = values.mode;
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
    const detailPath = String(report.search).replace(/search\.csv$/, "search_detail.csv");
    try {
      detailRows = (await loadCsv(`/${detailPath}`)).rows;
      hasDetail = detailRows.length > 0;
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

  function readEval(key) {
    const spec = { ...EVAL_DEFAULT, ...(ui.eval[key] || {}) };
    const maxRateRaw = String(spec.maxRate ?? "").trim();
    const maxRate = maxRateRaw === "" ? Infinity : Number(maxRateRaw);
    const topRaw = String(spec.topFrac ?? "").trim();
    const topFrac = Number(topRaw === "" ? "0.8" : topRaw);
    return {
      ...spec,
      aggParamValue: defaultAggParam(spec.agg, spec.aggParam),
      maxRate: Number.isFinite(maxRate) ? maxRate : Infinity,
      topFrac: Number.isFinite(topFrac) ? topFrac : 0.8,
      metricLabel: METRIC_KEYS.find(([k]) => k === spec.metric)?.[1] || spec.metric,
    };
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
    ui.compareMode = compareValues.mode;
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
      compareMode: ui.compareMode,
      eval: ui.eval,
      scatterHp: ui.scatterHp,
      runtimeHp: ui.runtimeHp,
      hpImportance: ui.hpImportance,
      hpCorr: ui.hpCorr,
      hpPar: ui.hpPar,
    });
  }

  async function seriesFor(report, colorIndex, spec) {
    const loaded = await loadReportData(report);
    const files = [...new Set(loaded.detailRows.map((row) => row.file).filter(Boolean))];
    const file = files[0];
    const data = file
      ? {
          ...loaded,
          searchRows: loaded.searchRows.filter((row) => !row.file || row.file === file),
          detailRows: loaded.detailRows.filter((row) => row.file === file),
        }
      : loaded;
    let scoreByTrial;
    const notes = [];
    if (data.hasDetail) {
      scoreByTrial = scoresFromDetail(data.detailRows, spec.metric, spec.agg, spec.aggParamValue);
    } else {
      scoreByTrial = scoresFromSearch(data.searchRows, spec.metric);
      notes.push(`${data.report.id}: kein search_detail → Fallback auf search.csv`);
    }
    const keys = hpColumns(data.headers);
    const rateLimit = showRate && Number.isFinite(spec.maxRate) ? spec.maxRate : Infinity;
    const trials = filterTrials(joinTrials(data.searchRows, scoreByTrial, keys), {
      maxRate: rateLimit,
    });
    return {
      id: data.report.id,
      label: data.report.id,
      color: colorAt(colorIndex),
      hasDetail: data.hasDetail,
      trials,
      keys,
      notes,
    };
  }

  async function loadPair(spec) {
    const primaryReport = reportById(reportSelect.value);
    const series = [await seriesFor(primaryReport, 0, spec)];
    const compareReport = ui.compare ? reportById(ui.compare) : null;
    if (compareReport) series.push(await seriesFor(compareReport, 1, spec));
    return series;
  }

  function syncArchive(source, target) {
    target.archiveBox.checked = source.archiveBox.checked;
  }

  async function refresh() {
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
      status.textContent = "Suche wählen.";
      return;
    }
    const compareReport = ui.compare ? reportById(ui.compare) : null;
    status.textContent = compareReport
      ? `${primaryReport.id} · Vergleich ${compareReport.id}`
      : primaryReport.id;

    const primaryData = await loadReportData(primaryReport);
    primaryHasDetail = primaryData.hasDetail;
    showRate = hpColumns(primaryData.headers).includes("target_sampling_rate");
    if (compareReport) {
      const compareData = await loadReportData(compareReport);
      showRate =
        showRate || hpColumns(compareData.headers).includes("target_sampling_rate");
    }

    const keySeries = await seriesFor(primaryReport, 0, readEval("hist"));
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
          text: "Keine Hyperparameter in der Suche.",
        })
      );
      keepPlace();
      return;
    }

    await renderHistogram(body);
    await renderScatter(body);
    await renderImportance(body);
    await renderRuntime(body);
    await renderHeatmaps(body);
    await renderParCoords(body);
    if (showRate) await renderRateTables(body);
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

  await refresh();

  function toggleKey(listName, key, on) {
    const current = new Set(ui[listName]);
    if (on) current.add(key);
    else current.delete(key);
    ui[listName] = primaryKeys().filter((k) => current.has(k));
    refresh();
  }

  function hpPicker(listName) {
    const box = el("div", { className: "hp-picker" });
    for (const key of primaryKeys()) {
      const cb = el("input", { type: "checkbox", value: key });
      cb.checked = ui[listName].includes(key);
      cb.addEventListener("change", () => toggleKey(listName, key, cb.checked));
      box.appendChild(
        el("label", { className: "hp-check" }, [
          cb,
          el("span", { text: HP_LABEL[key] || key }),
        ])
      );
    }
    return box;
  }

  function evalPanel(key) {
    const spec = { ...EVAL_DEFAULT, ...(ui.eval[key] || {}) };
    const metricSelect = el("select");
    for (const [metricKey, label] of METRIC_KEYS) {
      metricSelect.appendChild(el("option", { value: metricKey, text: label }));
    }
    metricSelect.value = spec.metric;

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
        const prev = { ...EVAL_DEFAULT, ...(ui.eval[other] || {}) };
        writeEval(other, { ...prev, [field]: next[field] });
      }
      refresh();
    }

    function fieldLabel(text, field, title) {
      const icon = el("button", {
        type: "button",
        className: "eval-broadcast",
        title: "Diesen Wert auf alle Abschnitte setzen",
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
    if (TOP_FRAC_KEYS.has(key)) {
      fields.push(fieldLabel("Top-Frac", "topFrac", TOP_FRAC_HELP), topFracInput);
    }

    const details = el("details", { className: "eval-fold" }, [
      el("summary", { text: "Auswertung" }),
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
    const spec = readEval("hist");
    const series = await loadPair(spec);
    const wrap = el("div", { className: "plot" });
    const canvas = el("canvas");
    wrap.appendChild(canvas);
    host.appendChild(
      section(`Score-Verteilung (${spec.metricLabel}, ≥ ${spec.topFrac} × best)`, wrap, el("div", { className: "section-tools" }, [
        evalPanel("hist"),
      ]))
    );
    const filtered = series.map((s) => ({ ...s, trials: topFraction(s.trials, spec.topFrac) }));
    const allScores = filtered.flatMap((s) => s.trials.map((t) => t.score)).filter(Number.isFinite);
    const { centers, edges } = histogramBins(allScores, 20);
    if (!centers.length) {
      wrap.replaceChildren(el("div", { className: "meta", text: "Keine Scores nach Filter." }));
      return;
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

  async function renderScatter(host) {
    const spec = readEval("scatter");
    const series = await loadPair(spec);
    const scatterHpSelect = el("select");
    for (const key of primaryKeys()) {
      scatterHpSelect.appendChild(el("option", { value: key, text: HP_LABEL[key] || key }));
    }
    scatterHpSelect.value = ui.scatterHp;
    scatterHpSelect.addEventListener("change", () => {
      ui.scatterHp = scatterHpSelect.value;
      refresh();
    });
    const hpKey = ui.scatterHp;
    const wrap = el("div", { className: "plot" });
    const canvas = el("canvas");
    wrap.appendChild(canvas);
    const hpLabel = HP_LABEL[hpKey] || hpKey;
    host.appendChild(
      section(`Param × Score (${hpLabel}, ≥ ${spec.topFrac} × best)`, wrap, el("div", { className: "section-tools" }, [
        el("label", { className: "section-field" }, [
          el("span", { text: "Parameter" }),
          scatterHpSelect,
        ]),
        evalPanel("scatter"),
      ]))
    );
    charts.push(
      scatterChart(canvas.getContext("2d"), {
        datasets: scatterDatasets(
          series.map((item) => ({ ...item, trials: topFraction(item.trials, spec.topFrac) })),
          hpKey
        ),
        xTitle: hpLabel,
        yTitle: spec.metricLabel,
        xLog: LOG_HINT.has(hpKey),
      })
    );
  }

  async function renderImportance(host) {
    const spec = readEval("importance");
    const series = await loadPair(spec);
    const wrap = el("div", { className: "plot plot-tall" });
    const canvas = el("canvas");
    wrap.appendChild(canvas);
    host.appendChild(
      section(
        `Parameter-Importance (|OLS|, Score ≥ ${spec.topFrac} × best)`,
        wrap,
        el("div", { className: "section-tools" }, [
          el("div", { className: "section-tool" }, [
            el("div", { className: "tool-label", text: "Parameter" }),
            hpPicker("hpImportance"),
          ]),
          evalPanel("importance"),
        ])
      )
    );
    const keys = ui.hpImportance;
    if (!keys.length) {
      wrap.replaceChildren(el("div", { className: "meta", text: "Mindestens einen Parameter wählen." }));
      return;
    }
    const labels = keys.map((k) => HP_LABEL[k] || k);
    const datasets = series.map((s) => {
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
  }

  async function renderRuntime(host) {
    const series = [];
    const primaryReport = reportById(reportSelect.value);
    const reports = [primaryReport];
    if (ui.compare) {
      const compareReport = reportById(ui.compare);
      if (compareReport) reports.push(compareReport);
    }
    for (let i = 0; i < reports.length; i++) {
      const data = await loadReportData(reports[i]);
      const keys = hpColumns(data.headers);
      const trials = joinTrials(data.searchRows, new Map(), keys).filter((t) => Number.isFinite(t.elapsed));
      series.push({
        label: data.report.id,
        color: colorAt(i),
        trials,
      });
    }
    const hpKey = ui.runtimeHp;
    const hpSelect = el("select");
    for (const key of currentKeys) {
      hpSelect.appendChild(el("option", { value: key, text: HP_LABEL[key] || key }));
    }
    if ([...hpSelect.options].some((option) => option.value === hpKey)) hpSelect.value = hpKey;
    hpSelect.addEventListener("change", () => {
      ui.runtimeHp = hpSelect.value;
      refresh();
    });
    const hpLabel = HP_LABEL[hpKey] || hpKey;
    const wrap = el("div", { className: "runtime-layout" });
    const plot = el("div", { className: "plot plot-tall" });
    const canvas = el("canvas");
    plot.appendChild(canvas);
    const tableWrap = el("div", { className: "table-wrap" });
    wrap.append(plot, tableWrap);
    host.appendChild(
      section(
        "Laufzeit × Parameter (alle Trials)",
        wrap,
        el("div", { className: "section-tools" }, [
          el("label", { className: "section-field" }, [
            el("span", { text: "Parameter" }),
            hpSelect,
          ]),
        ])
      )
    );
    const points = series.map((s) =>
      s.trials
        .filter((t) => Number.isFinite(t.hparams[hpKey]) && t.elapsed > 0)
        .map((t) => ({ x: t.hparams[hpKey], y: t.elapsed }))
    );
    const yLog = spanWantsLog(points.flatMap((rows) => rows.map((p) => p.y)));
    charts.push(
      scatterChart(canvas.getContext("2d"), {
        datasets: series.map((s, i) => ({
          label: s.label,
          data: points[i],
          color: s.color,
        })),
        xTitle: hpLabel,
        yTitle: yLog ? "Laufzeit (log)" : "Laufzeit",
        xLog: LOG_HINT.has(hpKey),
        yLog,
        ySuggestedMax: null,
      })
    );
    tableWrap.appendChild(runtimeTable(series, hpKey, hpLabel));
  }

  function runtimeTable(series, hpKey, hpLabel) {
    const groups = series.map((s) => groupElapsed(s.trials, hpKey));
    const unique = new Set(groups.flatMap((rows) => rows.map((row) => row.x)));
    if (unique.size > 24) {
      return el("div", {
        className: "meta",
        text: `${unique.size} verschiedene ${hpLabel}-Werte — die Tabelle zeigt nur diskrete Stufen, der Scatter bleibt die Ansicht.`,
      });
    }
    const xs = [...unique].sort((a, b) => a - b);
    const table = el("table", { className: "data" });
    const head = [el("th", { text: hpLabel })];
    for (const s of series) {
      head.push(el("th", { text: `${s.label} Median` }));
      if (series.length === 1) head.push(el("th", { text: "min–max" }));
    }
    table.appendChild(el("tr", {}, head));
    for (const x of xs) {
      const cells = [el("td", { className: "num", text: formatHp(x) })];
      for (const rows of groups) {
        const hit = rows.find((row) => row.x === x);
        cells.push(el("td", { className: "num", text: hit ? formatDuration(hit.median) : "–" }));
        if (series.length === 1) {
          cells.push(
            el("td", {
              className: "num",
              text: hit ? `${formatDuration(hit.min)}–${formatDuration(hit.max)}` : "–",
            })
          );
        }
      }
      table.appendChild(el("tr", {}, cells));
    }
    return table;
  }

  function heatmapBlock(series, frac) {
    const keys = ui.hpCorr;
    const top = topFraction(series.trials, frac);
    const block = el("div", { className: "heatmap-block" });
    block.appendChild(el("h4", { text: `${series.label} · n=${top.length}` }));
    if (!keys.length) {
      block.appendChild(el("div", { className: "meta", text: "Mindestens einen Parameter wählen." }));
    } else if (top.length < 3) {
      block.appendChild(el("div", { className: "meta", text: "Zu wenige Top-Trials." }));
    } else {
      const { keys: used, matrix } = pearsonMatrix(top, keys);
      block.appendChild(heatmapTable({ keys: used, matrix, labels: HP_LABEL }));
    }
    return block;
  }

  async function renderHeatmaps(host) {
    const spec = readEval("corr");
    const series = await loadPair(spec);
    const blocks = series.map((item) => heatmapBlock(item, spec.topFrac));
    host.appendChild(
      section(
        `Korrelationen (Score ≥ ${spec.topFrac} × best)`,
        sideBySide(blocks),
        el("div", { className: "section-tools" }, [
          el("div", { className: "section-tool" }, [
            el("div", { className: "tool-label", text: "Parameter" }),
            hpPicker("hpCorr"),
          ]),
          evalPanel("corr"),
        ])
      )
    );
  }

  function parBlock(series, redraws) {
    const axisKeys = ui.hpPar;
    const block = el("div", { className: "parcoords-block" });
    block.appendChild(el("h4", { text: series.label }));
    if (!axisKeys.length) {
      block.appendChild(el("div", { className: "meta", text: "Mindestens einen Parameter wählen." }));
      return block;
    }
    const canvas = el("canvas", { className: "parcoords-canvas" });
    block.appendChild(canvas);
    const axes = axisKeys.map((key) => ({
      key,
      label: HP_LABEL[key] || key,
      log: LOG_HINT.has(key),
    }));
    const rows = topFraction(series.trials, readEval("par").topFrac)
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

  async function renderParCoords(host) {
    const series = await loadPair(readEval("par"));
    const redraws = [];
    const blocks = series.map((item) => parBlock(item, redraws));
    if (redraws.length) {
      resizeObserver = new ResizeObserver(() => {
        for (const item of redraws) item.draw();
      });
      for (const item of redraws) resizeObserver.observe(item.canvas);
    }
    host.appendChild(
      section(
        `Parallel Coordinates (≥ ${readEval("par").topFrac} × best)`,
        sideBySide(blocks),
        el("div", { className: "section-tools" }, [
          el("div", { className: "section-tool" }, [
            el("div", { className: "tool-label", text: "Parameter" }),
            hpPicker("hpPar"),
          ]),
          evalPanel("par"),
        ])
      )
    );
  }

  function rateBlock(series, metricLabel) {
    const { ks, thresholds, cells, globalBest } = rateTable(series.trials, RATE_THRESHOLDS);
    const block = el("div", { className: "rate-table-block" });
    block.appendChild(el("h4", { text: series.label }));
    if (!ks.length) {
      block.appendChild(el("div", { className: "meta", text: "Keine k/rate-Daten." }));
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
    const series = await loadPair(spec);
    host.appendChild(
      section(
        `Sampling-Rate-Tabelle (best ${spec.metricLabel})`,
        sideBySide(series.map((item) => rateBlock(item, spec.metricLabel))),
        el("div", { className: "section-tools" }, [evalPanel("rate")])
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

function groupElapsed(trials, hpKey) {
  const buckets = new Map();
  for (const trial of trials) {
    const x = trial.hparams[hpKey];
    if (!Number.isFinite(x) || !Number.isFinite(trial.elapsed)) continue;
    const key = String(x);
    if (!buckets.has(key)) buckets.set(key, []);
    buckets.get(key).push(trial.elapsed);
  }
  return [...buckets.entries()].map(([key, values]) => {
    const sorted = [...values].sort((a, b) => a - b);
    const mid = (sorted.length - 1) * 0.5;
    const lo = Math.floor(mid);
    const hi = Math.ceil(mid);
    const median = lo === hi ? sorted[lo] : sorted[lo] * (hi - mid) + sorted[hi] * (mid - lo);
    return { x: Number(key), median, min: sorted[0], max: sorted[sorted.length - 1] };
  });
}

function formatHp(value) {
  if (!Number.isFinite(value)) return "–";
  if (Number.isInteger(value)) return String(value);
  const text = value.toPrecision(4);
  return text.replace(/\.?0+e/, "e").replace(/(\.\d*?)0+$/, "$1");
}
