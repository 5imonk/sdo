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
  REPEAT_AGG_DEFAULTS,
  REPEAT_AGG_HELP,
  REPEAT_AGGS,
} from "../params.js";
import {
  HP_KEYS,
  METRIC_KEYS,
  RATE_THRESHOLDS,
  defaultAggParam,
  filterTrials,
  histogramBins,
  joinTrials,
  olsImportance,
  pearson,
  pearsonMatrix,
  rateTable,
  scoresFromDetail,
  scoresFromSearch,
  topFraction,
  topPercent,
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
};

const LOG_HINT = new Set(["t", "chi", "zeta", "rho", "target_sampling_rate", "chi_buffer"]);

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

  const ui = {
    selected: [],
    metric: "ari",
    agg: "penalized-median",
    aggParam: "",
    maxRate: "0.5",
    topFrac: "0.8",
    scatterHp: "chi",
    focusHp: "chi",
    ...loadUiState(),
  };
  if (!ui.selected?.length) ui.selected = [reports[0].id];
  ui.selected = ui.selected.filter((id) => reports.some((r) => r.id === id));
  if (!ui.selected.length) ui.selected = [reports[0].id];

  const controls = el("div", { className: "controls searchspace-controls" });
  const reportBox = el("div", { className: "control report-multi" });
  reportBox.appendChild(el("label", { text: "Berichte" }));
  const reportList = el("div", { className: "report-check-list" });
  const reportChecks = new Map();
  for (const report of reports) {
    const label = report.archived ? `${report.id} (Archiv)` : report.id;
    const cb = el("input", { type: "checkbox", value: report.id });
    cb.checked = ui.selected.includes(report.id);
    reportChecks.set(report.id, cb);
    reportList.appendChild(
      el("label", { className: "report-check" }, [cb, el("span", { text: label })])
    );
  }
  reportBox.appendChild(reportList);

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
  const aggHint = el("div", {
    className: "field-hint",
    text: REPEAT_AGG_HELP[ui.agg] || "",
  });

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

  const scatterHpSelect = el("select");
  const focusHpSelect = el("select");
  for (const key of HP_KEYS) {
    const label = HP_LABEL[key] || key;
    scatterHpSelect.appendChild(el("option", { value: key, text: label }));
    focusHpSelect.appendChild(el("option", { value: key, text: label }));
  }
  scatterHpSelect.value = HP_KEYS.includes(ui.scatterHp) ? ui.scatterHp : "chi";
  focusHpSelect.value = HP_KEYS.includes(ui.focusHp) ? ui.focusHp : "chi";

  controls.append(
    reportBox,
    el("div", { className: "control" }, [el("label", { text: "Kennzahl" }), metricSelect]),
    el("div", { className: "control" }, [el("label", { text: "Repeat-Agg" }), aggSelect]),
    el("div", { className: "control" }, [el("label", { text: "Agg-Param" }), aggParamInput]),
    el("div", { className: "control" }, [el("label", { text: "Max rate" }), maxRateInput]),
    el("div", { className: "control" }, [el("label", { text: "Top-Frac" }), topFracInput]),
    el("div", { className: "control" }, [el("label", { text: "Scatter-HP" }), scatterHpSelect]),
    el("div", { className: "control" }, [el("label", { text: "ParCoords-Fokus" }), focusHpSelect]),
    aggHint
  );
  root.appendChild(controls);

  const status = el("div", { className: "meta searchspace-status" });
  root.appendChild(status);

  const body = el("div", { className: "searchspace-body" });
  root.appendChild(body);

  const cache = new Map();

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
    const packed = { report, searchRows: search.rows, detailRows, hasDetail };
    cache.set(report.id, packed);
    return packed;
  }

  function selectedReports() {
    return reports.filter((r) => reportChecks.get(r.id)?.checked);
  }

  function persist() {
    ui.selected = selectedReports().map((r) => r.id);
    ui.metric = metricSelect.value;
    ui.agg = aggSelect.value;
    ui.aggParam = aggParamInput.value.trim();
    ui.maxRate = maxRateInput.value.trim();
    ui.topFrac = topFracInput.value.trim();
    ui.scatterHp = scatterHpSelect.value;
    ui.focusHp = focusHpSelect.value;
    saveUiState(ui);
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

    const picked = selectedReports();
    if (!picked.length) {
      status.textContent = "Mindestens einen Bericht wählen.";
      body.appendChild(el("div", { className: "msg warn", text: "Kein Bericht ausgewählt." }));
      return;
    }

    const metric = metricSelect.value;
    const agg = aggSelect.value;
    const aggParam = defaultAggParam(agg, aggParamInput.value);
    const maxRateRaw = maxRateInput.value.trim();
    const maxRate = maxRateRaw === "" ? Infinity : Number(maxRateRaw);
    const topFrac = Number(topFracInput.value.trim() || "0.8");
    const metricLabel = METRIC_KEYS.find(([k]) => k === metric)?.[1] || metric;

    aggParamInput.placeholder = REPEAT_AGG_DEFAULTS[agg] || "0";
    aggHint.textContent = REPEAT_AGG_HELP[agg] || "";

    const series = [];
    const notes = [];
    for (let i = 0; i < picked.length; i++) {
      const data = await loadReportData(picked[i]);
      let scoreByTrial;
      if (data.hasDetail) {
        scoreByTrial = scoresFromDetail(data.detailRows, metric, agg, aggParam);
      } else {
        scoreByTrial = scoresFromSearch(data.searchRows, metric);
        notes.push(`${data.report.id}: kein search_detail → Fallback auf search.csv`);
      }
      const trials = filterTrials(joinTrials(data.searchRows, scoreByTrial), {
        maxRate: Number.isFinite(maxRate) ? maxRate : Infinity,
      });
      series.push({
        id: data.report.id,
        label: data.report.id,
        color: colorAt(i),
        hasDetail: data.hasDetail,
        trials,
      });
    }

    const nTrials = series.reduce((sum, s) => sum + s.trials.length, 0);
    status.textContent = [
      `${series.length} Bericht(e) · ${nTrials} Trials nach Filter`,
      `Agg ${agg}${aggParamInput.value.trim() === "" ? "" : ` (${aggParam})`}`,
      Number.isFinite(maxRate) ? `rate ≤ ${maxRate}` : "ohne rate-Filter",
      ...notes,
    ].join(" · ");

    if (!nTrials) {
      body.appendChild(
        el("div", {
          className: "msg warn",
          text: "Keine Trials nach Filter. Max rate lockern oder anderen Bericht wählen.",
        })
      );
      return;
    }

    const anyDetail = series.some((s) => s.hasDetail);
    if (!anyDetail) {
      body.appendChild(
        el("div", {
          className: "msg warn",
          text: "Kein search_detail.csv — Repeat-Agg wirkt nicht; Scores aus search.csv (kpi/median/mean).",
        })
      );
      aggSelect.disabled = true;
      aggParamInput.disabled = true;
    } else {
      aggSelect.disabled = false;
      aggParamInput.disabled = false;
    }

    renderHistogram(body, series, metricLabel);
    renderScatter(body, series, scatterHpSelect.value, metricLabel);
    renderImportance(body, series);
    renderHeatmaps(body, series, Number.isFinite(topFrac) ? topFrac : 0.8);
    renderParCoords(body, series, focusHpSelect.value, metricLabel);
    renderRateTables(body, series, metricLabel);
  }

  for (const cb of reportChecks.values()) cb.addEventListener("change", () => refresh());
  for (const node of [
    metricSelect,
    aggSelect,
    scatterHpSelect,
    focusHpSelect,
  ]) {
    node.addEventListener("change", () => refresh());
  }
  for (const node of [aggParamInput, maxRateInput, topFracInput]) {
    node.addEventListener("change", () => refresh());
    node.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") refresh();
    });
  }

  await refresh();
}

function section(title, child) {
  return el("section", { className: "chart-wrap searchspace-section" }, [
    el("h3", { text: title }),
    child,
  ]);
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

function renderScatter(body, series, hpKey, metricLabel) {
  const wrap = el("div", { className: "plot" });
  const canvas = el("canvas");
  wrap.appendChild(canvas);
  const hpLabel = HP_LABEL[hpKey] || hpKey;
  body.appendChild(section(`Param × Score (${hpLabel})`, wrap));
  const xLog = LOG_HINT.has(hpKey);
  const datasets = series.map((s) => ({
    label: s.label,
    color: s.color,
    data: s.trials
      .filter((t) => {
        const x = t.hparams[hpKey];
        if (!Number.isFinite(x) || !Number.isFinite(t.score)) return false;
        if (xLog && !(x > 0)) return false;
        return true;
      })
      .map((t) => ({ x: t.hparams[hpKey], y: t.score })),
  }));
  charts.push(
    scatterChart(canvas.getContext("2d"), {
      datasets,
      xTitle: hpLabel,
      yTitle: metricLabel,
      xLog,
    })
  );
}

function renderImportance(body, series) {
  const wrap = el("div", { className: "plot plot-tall" });
  const canvas = el("canvas");
  wrap.appendChild(canvas);
  body.appendChild(section("Parameter-Importance (|OLS|, alle vs. Top-50%)", wrap));

  const keys = HP_KEYS.filter((key) =>
    series.some((s) => s.trials.some((t) => Number.isFinite(t.hparams[key])))
  );
  const labels = keys.map((k) => HP_LABEL[k] || k);
  const datasets = [];
  for (const s of series) {
    const all = olsImportance(s.trials, keys);
    const top = olsImportance(topPercent(s.trials, 0.5), keys);
    const byKeyAll = Object.fromEntries(all.map((r) => [r.key, r.weight]));
    const byKeyTop = Object.fromEntries(top.map((r) => [r.key, r.weight]));
    datasets.push({
      label: `${s.label} · alle`,
      data: keys.map((k) => byKeyAll[k] || 0),
      color: s.color,
    });
    datasets.push({
      label: `${s.label} · Top-50%`,
      data: keys.map((k) => byKeyTop[k] || 0),
      color: fade(s.color, 0.55),
    });
  }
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

function fade(hex, alpha) {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex);
  if (!m) return hex;
  const n = parseInt(m[1], 16);
  const r = (n >> 16) & 255;
  const g = (n >> 8) & 255;
  const b = n & 255;
  return `rgba(${r},${g},${b},${alpha})`;
}

function renderHeatmaps(body, series, topFrac) {
  const grid = el("div", { className: "heatmap-grid" });
  body.appendChild(
    section(`Korrelationen (Score ≥ ${topFrac} × best)`, grid)
  );
  for (const s of series) {
    const top = topFraction(s.trials, topFrac);
    const block = el("div", { className: "heatmap-block" });
    block.appendChild(el("h4", { text: `${s.label} · n=${top.length}` }));
    if (top.length < 3) {
      block.appendChild(el("div", { className: "meta", text: "Zu wenige Top-Trials." }));
    } else {
      const { keys, matrix } = pearsonMatrix(top, HP_KEYS);
      block.appendChild(heatmapTable({ keys, matrix, labels: HP_LABEL }));
    }
    grid.appendChild(block);
  }
}

function renderParCoords(body, series, focusHp, metricLabel) {
  const wrap = el("div", { className: "parcoords-wrap" });
  body.appendChild(section(`Parallel Coordinates (Fokus ${HP_LABEL[focusHp] || focusHp})`, wrap));

  for (const s of series) {
    const block = el("div", { className: "parcoords-block" });
    block.appendChild(el("h4", { text: s.label }));
    const canvas = el("canvas", { className: "parcoords-canvas" });
    block.appendChild(canvas);
    wrap.appendChild(block);

    const corrKeys = correlatedKeys(s.trials, focusHp, 5);
    const axisKeys = uniqueKeys([focusHp, ...corrKeys, "k", "t", "target_sampling_rate"]);
    const axes = axisKeys.map((key) => ({
      key,
      label: HP_LABEL[key] || key,
      log: LOG_HINT.has(key),
    }));
    const rows = s.trials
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

function correlatedKeys(trials, focus, n) {
  if (!trials.length) return [];
  const focusVals = trials.map((t) => t.hparams[focus]);
  const ranked = HP_KEYS.filter((k) => k !== focus)
    .map((key) => {
      const ys = trials.map((t) => t.hparams[key]);
      const r = pearson(focusVals, ys);
      return { key, abs: Number.isFinite(r) ? Math.abs(r) : 0 };
    })
    .sort((a, b) => b.abs - a.abs);
  return ranked.slice(0, n).map((r) => r.key);
}

function uniqueKeys(keys) {
  const out = [];
  for (const k of keys) {
    if (HP_KEYS.includes(k) && !out.includes(k)) out.push(k);
  }
  return out;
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
