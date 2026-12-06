import {
  barChart,
  colorAt,
  destroyChart,
  el,
  heatmapTable,
  histogramChart,
  parallelCoordsChart,
  scatterChart,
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
  "Behält Trials, deren Score mindestens diesen Anteil des besten Scores erreicht. Gilt für Importance und Korrelation.";

let charts = [];
let resizeObserver = null;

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
    compare: [],
    metric: "ari",
    agg: "penalized-median",
    aggParam: "",
    maxRate: "0.5",
    topFrac: "0.8",
    scatterHp: "chi",
    hpImportance: null,
    hpCorr: null,
    hpPar: null,
    ...stored,
  };
  if (!ui.primary && Array.isArray(stored.selected) && stored.selected.length) {
    ui.primary = stored.selected[0];
  }
  if (!reports.some((r) => r.id === ui.primary)) ui.primary = reports[0].id;
  ui.compare = (Array.isArray(ui.compare) ? ui.compare : []).filter(
    (id) => id !== ui.primary && reports.some((r) => r.id === id)
  );

  const picker = reportFilterBar(el, reports, {
    reportLabel: "Suche",
    stored: ui,
  });
  const reportSelect = picker.reportSelect;

  function fillReports() {
    Object.assign(ui, picker.values());
    ui.primary = picker.fill(reports, ui.primary);
  }
  fillReports();

  const metricSelect = el("select");
  for (const [key, label] of METRIC_KEYS) {
    metricSelect.appendChild(el("option", { value: key, text: label }));
  }
  metricSelect.value = ui.metric;

  const aggSelect = el("select");
  for (const [token, label] of REPEAT_AGGS) {
    aggSelect.appendChild(el("option", { value: token, text: label }));
  }
  aggSelect.value = ui.agg;

  const aggParamInput = el("input", {
    type: "text",
    value: ui.aggParam || "",
    placeholder: REPEAT_AGG_DEFAULTS[ui.agg] || "0",
  });
  const aggControl = el("div", { className: "control", title: REPEAT_AGG_HELP[ui.agg] || "" }, [
    el("label", { text: "Repeat-Agg" }),
    aggSelect,
  ]);

  const maxRateInput = el("input", {
    type: "text",
    value: ui.maxRate,
    placeholder: "0.5",
  });
  const topFracInput = el("input", {
    type: "text",
    value: ui.topFrac,
    placeholder: "0.8",
  });
  let maxRateControl;

  root.append(
    el("div", { className: "controls" }, [picker.bar]),
    el("div", { className: "controls" }, [
      el("div", { className: "filter-cluster" }, [
        el("div", { className: "filter-caption", text: "Auswertung" }),
        el("div", { className: "filter-group" }, [
          el("div", { className: "control" }, [el("label", { text: "Kennzahl" }), metricSelect]),
          aggControl,
          el("div", { className: "control" }, [el("label", { text: "Agg-Param" }), aggParamInput]),
          (maxRateControl = el("div", { className: "control" }, [
            el("label", { text: "Max rate", title: MAX_RATE_HELP }),
            maxRateInput,
          ])),
          el("div", { className: "control" }, [
            el("label", { text: "Top-Frac", title: TOP_FRAC_HELP }),
            topFracInput,
          ]),
        ]),
      ]),
    ])
  );

  const status = el("div", { className: "meta searchspace-status" });
  root.appendChild(status);

  const body = el("div", { className: "searchspace-body" });
  root.appendChild(body);

  const cache = new Map();
  let currentKeys = [];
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

  function persist() {
    ui.primary = reportSelect.value;
    ui.metric = metricSelect.value;
    ui.agg = aggSelect.value;
    ui.aggParam = aggParamInput.value.trim();
    ui.maxRate = maxRateInput.value.trim();
    ui.topFrac = topFracInput.value.trim();
    saveUiState(ui);
  }

  async function seriesFor(report, colorIndex, metric, agg, aggParam, maxRate) {
    const data = await loadReportData(report);
    let scoreByTrial;
    const notes = [];
    if (data.hasDetail) {
      scoreByTrial = scoresFromDetail(data.detailRows, metric, agg, aggParam);
    } else {
      scoreByTrial = scoresFromSearch(data.searchRows, metric);
      notes.push(`${data.report.id}: kein search_detail → Fallback auf search.csv`);
    }
    const keys = hpColumns(data.headers);
    const trials = filterTrials(joinTrials(data.searchRows, scoreByTrial, keys), {
      maxRate: Number.isFinite(maxRate) ? maxRate : Infinity,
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

  async function refresh() {
    persist();
    for (const c of charts) destroyChart(c);
    charts = [];
    if (resizeObserver) {
      resizeObserver.disconnect();
      resizeObserver = null;
    }
    body.innerHTML = "";

    const primaryReport = reportById(reportSelect.value);
    if (!primaryReport) {
      status.textContent = "Suche wählen.";
      return;
    }
    ui.compare = ui.compare.filter((id) => id !== primaryReport.id && reportById(id));

    const metric = metricSelect.value;
    const agg = aggSelect.value;
    const aggParam = defaultAggParam(agg, aggParamInput.value);
    const maxRateRaw = maxRateInput.value.trim();
    const maxRate = maxRateRaw === "" ? Infinity : Number(maxRateRaw);
    const topFrac = Number(topFracInput.value.trim() || "0.8");
    const frac = Number.isFinite(topFrac) ? topFrac : 0.8;
    const metricLabel = METRIC_KEYS.find(([k]) => k === metric)?.[1] || metric;

    aggParamInput.placeholder = REPEAT_AGG_DEFAULTS[agg] || "0";
    const aggHelp = REPEAT_AGG_HELP[agg] || "";
    aggControl.title = aggHelp;
    aggSelect.title = aggHelp;

    const hasRate = hpColumns(
      (await loadReportData(primaryReport)).headers
    ).includes("target_sampling_rate");
    if (maxRateControl) maxRateControl.hidden = !hasRate;
    const rateLimit = hasRate && Number.isFinite(maxRate) ? maxRate : Infinity;
    const primary = await seriesFor(primaryReport, 0, metric, agg, aggParam, rateLimit);
    status.textContent = [
      `${primary.label} · ${primary.trials.length} Trials nach Filter`,
      `Agg ${agg}${aggParamInput.value.trim() === "" ? "" : ` (${aggParam})`}`,
      hasRate ? (Number.isFinite(maxRate) ? `rate ≤ ${maxRate}` : "ohne rate-Filter") : null,
      ...primary.notes,
    ]
      .filter(Boolean)
      .join(" · ");

    if (!primary.trials.length) {
      body.appendChild(
        el("div", {
          className: "msg warn",
          text: "Keine Trials nach Filter. Max rate lockern oder andere Suche wählen.",
        })
      );
      return;
    }

    aggSelect.disabled = !primary.hasDetail;
    aggParamInput.disabled = !primary.hasDetail;
    if (!primary.hasDetail) {
      body.appendChild(
        el("div", {
          className: "msg warn",
          text: "Kein search_detail.csv — Repeat-Agg wirkt nicht; Scores aus search.csv (kpi/median/mean).",
        })
      );
    }

    const paramKeys = primary.keys;
    currentKeys = paramKeys;
    const varied = varyingKeys(primary.trials, paramKeys);
    ui.hpImportance = keptKeys(ui.hpImportance, paramKeys, varied);
    ui.hpCorr = keptKeys(ui.hpCorr, paramKeys, varied);
    ui.hpPar = keptKeys(ui.hpPar, paramKeys, varied);
    if (!paramKeys.includes(ui.scatterHp)) ui.scatterHp = varied[0] || paramKeys[0] || "";

    renderHistogram(body, [primary], metricLabel);
    renderScatter(body, primary, metricLabel);
    await renderImportance(body, primary, metric, agg, aggParam, rateLimit, frac);
    renderHeatmaps(body, primary, frac);
    renderParCoords(body, primary);
    if (hasRate) renderRateTables(body, [primary], metricLabel);
  }

  reportSelect.addEventListener("change", () => refresh());
  picker.onFilter(() => {
    fillReports();
    refresh();
  });
  for (const node of [metricSelect, aggSelect]) {
    node.addEventListener("change", () => refresh());
  }
  for (const node of [aggParamInput, maxRateInput, topFracInput]) {
    node.addEventListener("change", () => refresh());
    node.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") refresh();
    });
  }

  await refresh();

  function toggleKey(listName, key, on) {
    const current = new Set(ui[listName]);
    if (on) current.add(key);
    else current.delete(key);
    ui[listName] = (primaryKeys()).filter((k) => current.has(k));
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

  function renderScatter(host, series, metricLabel) {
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
      section(`Param × Score (${hpLabel})`, wrap, el("label", { className: "section-field" }, [
        el("span", { text: "Parameter" }),
        scatterHpSelect,
      ]))
    );
    const xLog = LOG_HINT.has(hpKey);
    const datasets = [
      {
        label: series.label,
        color: series.color,
        data: series.trials
          .filter((t) => {
            const x = t.hparams[hpKey];
            if (!Number.isFinite(x) || !Number.isFinite(t.score)) return false;
            if (xLog && !(x > 0)) return false;
            return true;
          })
          .map((t) => ({ x: t.hparams[hpKey], y: t.score })),
      },
    ];
    charts.push(
      scatterChart(canvas.getContext("2d"), {
        datasets,
        xTitle: hpLabel,
        yTitle: metricLabel,
        xLog,
      })
    );
  }

  async function renderImportance(host, primary, metric, agg, aggParam, maxRate, frac) {
    const compareBox = el("div", { className: "report-check-list compare-list" });
    const others = reports.filter((r) => r.id !== primary.id);
    if (!others.length) {
      compareBox.appendChild(el("div", { className: "meta", text: "Keine weitere Suche." }));
    }
    for (const report of others) {
      const label = report.archived ? `${report.id} (Archiv)` : report.id;
      const cb = el("input", { type: "checkbox", value: report.id });
      cb.checked = ui.compare.includes(report.id);
      cb.addEventListener("change", () => {
        const set = new Set(ui.compare);
        if (cb.checked) set.add(report.id);
        else set.delete(report.id);
        ui.compare = [...set];
        refresh();
      });
      compareBox.appendChild(
        el("label", { className: "report-check" }, [cb, el("span", { text: label })])
      );
    }

    const tools = el("div", { className: "section-tools" }, [
      el("div", { className: "section-tool" }, [
        el("div", { className: "tool-label", text: "Vergleich" }),
        compareBox,
      ]),
      el("div", { className: "section-tool" }, [
        el("div", { className: "tool-label", text: "Parameter" }),
        hpPicker("hpImportance"),
      ]),
    ]);

    const wrap = el("div", { className: "plot plot-tall" });
    const canvas = el("canvas");
    wrap.appendChild(canvas);
    host.appendChild(
      section(`Parameter-Importance (|OLS|, Score ≥ ${frac} × best)`, wrap, tools)
    );

    const keys = ui.hpImportance;
    if (!keys.length) {
      wrap.replaceChildren(el("div", { className: "meta", text: "Mindestens einen Parameter wählen." }));
      return;
    }

    const series = [primary];
    let color = 1;
    for (const id of ui.compare) {
      const report = reportById(id);
      if (!report) continue;
      series.push(await seriesFor(report, color, metric, agg, aggParam, maxRate));
      color += 1;
    }

    const labels = keys.map((k) => HP_LABEL[k] || k);
    const datasets = series.map((s) => {
      const top = olsImportance(topFraction(s.trials, frac), keys);
      const byKey = Object.fromEntries(top.map((r) => [r.key, r.weight]));
      return {
        label: s.label,
        data: keys.map((k) => byKey[k] || 0),
        color: s.color,
      };
    });
    charts.push(
      barChart(canvas.getContext("2d"), {
        labels,
        datasets,
        yTitle: "|β|",
        suggestedMin: 0,
        suggestedMax: undefined,
      })
    );
  }

  function renderHeatmaps(host, series, frac) {
    const grid = el("div", { className: "heatmap-grid" });
    const tools = el("div", { className: "section-tools" }, [
      el("div", { className: "section-tool" }, [
        el("div", { className: "tool-label", text: "Parameter" }),
        hpPicker("hpCorr"),
      ]),
    ]);
    host.appendChild(section(`Korrelationen (Score ≥ ${frac} × best)`, grid, tools));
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
    grid.appendChild(block);
  }

  function renderParCoords(host, series) {
    const wrap = el("div", { className: "parcoords-wrap" });
    const tools = el("div", { className: "section-tools" }, [
      el("div", { className: "section-tool" }, [
        el("div", { className: "tool-label", text: "Parameter" }),
        hpPicker("hpPar"),
      ]),
    ]);
    host.appendChild(section("Parallel Coordinates", wrap, tools));
    const axisKeys = ui.hpPar;
    const block = el("div", { className: "parcoords-block" });
    block.appendChild(el("h4", { text: series.label }));
    if (!axisKeys.length) {
      block.appendChild(el("div", { className: "meta", text: "Mindestens einen Parameter wählen." }));
      wrap.appendChild(block);
      return;
    }
    const canvas = el("canvas", { className: "parcoords-canvas" });
    block.appendChild(canvas);
    wrap.appendChild(block);
    const axes = axisKeys.map((key) => ({
      key,
      label: HP_LABEL[key] || key,
      log: LOG_HINT.has(key),
    }));
    const rows = series.trials
      .filter((t) => Number.isFinite(t.score))
      .map((t) => ({
        score: t.score,
        values: Object.fromEntries(axisKeys.map((k) => [k, t.hparams[k]])),
      }));
    const draw = () => parallelCoordsChart(canvas, { axes, rows });
    draw();
    if (!resizeObserver) resizeObserver = new ResizeObserver(() => draw());
    resizeObserver.observe(canvas);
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

function renderHistogram(body, series, metricLabel) {
  const wrap = el("div", { className: "plot" });
  const canvas = el("canvas");
  wrap.appendChild(canvas);
  body.appendChild(section(`Score-Verteilung (${metricLabel})`, wrap));

  const allScores = series.flatMap((s) => s.trials.map((t) => t.score)).filter(Number.isFinite);
  const { centers, edges } = histogramBins(allScores, 20);
  if (!centers.length) return;
  const labels = centers.map((c) => c.toFixed(2));
  const width = edges[1] - edges[0];
  const datasets = series.map((s) => {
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
  charts.push(histogramChart(canvas.getContext("2d"), { labels, datasets, xTitle: metricLabel }));
}

function renderRateTables(body, series, metricLabel) {
  const wrap = el("div", { className: "rate-tables" });
  body.appendChild(section(`Sampling-Rate-Tabelle (best ${metricLabel})`, wrap));
  for (const s of series) {
    const { ks, thresholds, cells, globalBest } = rateTable(s.trials, RATE_THRESHOLDS);
    const block = el("div", { className: "rate-table-block" });
    block.appendChild(el("h4", { text: s.label }));
    if (!ks.length) {
      block.appendChild(el("div", { className: "meta", text: "Keine k/rate-Daten." }));
      wrap.appendChild(block);
      continue;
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
        const td = el("td", {
          className: `num${cell.inferred ? " inferred" : ""}${nearBest ? " bestish" : ""}`,
          text: cell.score.toFixed(3),
        });
        tr.appendChild(td);
      }
      tbody.appendChild(tr);
    }
    table.appendChild(tbody);
    block.appendChild(table);
    wrap.appendChild(block);
  }
}
