// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { barChart, boxChart, destroyChart, el, lineChart } from "../charts.js";
import { REPORT_MODES, viewTitle } from "../modes.js";
import { CLUSTREAM_FIELDS, DBSTREAM_FIELDS, DENSTREAM_FIELDS, HELP, paramLine } from "../params.js";
import { classifyReport, reportFilterBar } from "../report-path.js";
import { rememberViz } from "./viz.js";
import { loadCsv, searchDetailPath } from "../csv.js";
import { askDelete, askRestore } from "../dialog.js";
import { iconButton } from "../icons.js";
import { KPI_CATALOG, favoriteEntries, kpiByKey, loadFavorites } from "../kpis.js";
import { mountLogDock, unmountLogDock } from "../logdock.js";

let chart = null;
let outlierChart = null;
let horizonChart = null;
let searchChart = null;
let searchView = "box";
let searchMetrics = ["ari"];
let activeView = "box";
let activePlot = null;
let searchPlot = null;
let pollTimer = null;
let logDock = null;

const PAGE_SIZE = 40;

const PALETTE = [
  "#5b9fd4",
  "#5cad7a",
  "#d4a05b",
  "#6a8fd4",
  "#c47ad4",
  "#d46a6a",
  "#7a8fd4",
  "#d48a5b",
  "#5bbd9a",
  "#d45b8a",
  "#3d7eae",
  "#c45b8a",
  "#8a5bd4",
  "#8a9a4a",
  "#b56b4a",
  "#4a8a9a",
];

const METRICS = KPI_CATALOG.map((item, index) => [item.key, item.label, PALETTE[index % PALETTE.length]]);

export function unmount() {
  if (pollTimer != null) {
    window.clearInterval(pollTimer);
    pollTimer = null;
  }
  unmountLogDock();
  logDock = null;
}

const HP_KEYS = [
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
];

export async function mount(root) {
  unmount();
  destroyChart(chart);
  destroyChart(outlierChart);
  destroyChart(horizonChart);
  destroyChart(searchChart);
  chart = null;
  outlierChart = null;
  searchChart = null;

  root.appendChild(
    el("div", { className: "view-header" }, [
      el("div", { className: "title-stack" }, [
        viewTitle("Reports", REPORT_MODES, "results"),
        el("div", { className: "meta", text: "How good this run was: scores, horizon, parameters, and protocol." }),
      ]),
    ])
  );

  const [res, dataRes, settingsRes] = await Promise.all([
    fetch("/api/reports"),
    fetch("/api/datasets"),
    fetch("/api/settings"),
  ]);
  if (!res.ok) throw new Error(await res.text());
  if (!dataRes.ok) throw new Error(await dataRes.text());
  let reports = (await res.json()).reports;
  const targets = (await dataRes.json()).targets || [];
  const settings = settingsRes.ok ? await settingsRes.json() : {};
  const chartDefault = settings.chart_default === "scores" ? "scores" : "horizon";
  if (!reports.length) {
    root.appendChild(
      el("div", {
        className: "msg warn",
        text: "No reports under out/. Start a run first.",
      })
    );
    logDock = mountLogDock(root);
    return;
  }

  const picker = reportFilterBar(el, reports, { reportLabel: "Report" });
  const select = picker.reportSelect;
  const fileNote = el("div", { className: "file-note" });
  const disposeRow = searchIcons(() => select.value, () => reports);
  picker.headTools.appendChild(disposeRow);
  const linkHost = el("div", { className: "kpi-links" });
  const favorites = await loadFavorites();
  const clusterFavorites = favoriteEntries(favorites, "sdostream-c");
  const outlierFavorites = favoriteEntries(favorites, "sdostream");
  root.appendChild(el("div", { className: "controls" }, [picker.bar]));

  function fillReports(preferred) {
    return picker.fill(reports, preferred ?? select.value);
  }

  const stats = el("div", { className: "stats" });
  const statNodes = {};
  function statGroup(title, items, share) {
    const values = el("div", { className: "group-stats" });
    for (const [key, label] of items) {
      const value = el("div", { className: "value", text: "–" });
      statNodes[key] = value;
      values.appendChild(el("div", { className: "stat" }, [el("div", { className: "label", text: label }), value]));
    }
    const group = el("div", { className: "stat-group" }, [
      el("div", { className: "group-label", text: title }),
      values,
    ]);
    group.style.setProperty("--share", String(share));
    return group;
  }
  const laufStats = el("div", { className: "group-stats" });
  for (const [key, label] of [
    ["elapsed", "Time"],
    ["trial", "Trial"],
  ]) {
    const value = el("div", { className: "value", text: "–" });
    statNodes[key] = value;
    laufStats.appendChild(el("div", { className: "stat" }, [el("div", { className: "label", text: label }), value]));
  }
  const clusterGroup = statGroup("Cluster / Label", [], 1);
  const outlierGroup = statGroup("Outlier", [], 1);
  stats.append(
    clusterGroup,
    el("div", { className: "stat-group", style: "--share: 4" }, [
      el("div", { className: "group-label", text: "Run" }),
      el("div", { className: "lauf-body" }, [laufStats, linkHost]),
    ]),
    outlierGroup
  );
  root.appendChild(stats);

  const canvas = el("canvas");
  const outlierCanvas = el("canvas");
  const activeTitle = el("h3", { text: "Cluster" });
  const activeBarBtn = el("button", { type: "button", className: "chart-toggle", text: "Bars" });
  const activeBoxBtn = el("button", { type: "button", className: "chart-toggle", text: "Boxplot" });
  const outlierBarBtn = el("button", { type: "button", className: "chart-toggle", text: "Bars" });
  const outlierBoxBtn = el("button", { type: "button", className: "chart-toggle", text: "Boxplot" });
  const clusterWrap = el("div", { className: "chart-wrap cluster" }, [
    el("div", { className: "chart-head" }, [
      activeTitle,
      el("div", { className: "chart-toggle-row" }, [activeBarBtn, activeBoxBtn]),
    ]),
    el("div", { className: "plot" }, [canvas]),
  ]);
  const outlierWrap = el("div", { className: "chart-wrap outlier" }, [
    el("div", { className: "chart-head" }, [
      el("h3", { text: "Outlier" }),
      el("div", { className: "chart-toggle-row" }, [outlierBarBtn, outlierBoxBtn]),
    ]),
    el("div", { className: "plot" }, [outlierCanvas]),
  ]);
  const chartRow = el("div", { className: "chart-row" }, [clusterWrap, outlierWrap]);
  root.appendChild(chartRow);
  const horizonCanvas = el("canvas");
  const horizonKpi = el("select", { className: "kpi-select" });
  let horizonMetric = "";
  const horizonWrap = el("div", { className: "chart-wrap" }, [
    el("div", { className: "chart-head" }, [
      el("h3", { text: "Horizon" }),
      el("div", { className: "control" }, [el("label", { text: "KPI" }), horizonKpi]),
    ]),
    el("div", { className: "plot" }, [horizonCanvas]),
  ]);
  horizonWrap.hidden = true;
  root.appendChild(horizonWrap);
  if (chartDefault === "horizon") root.insertBefore(horizonWrap, chartRow);

  const einzelHost = el("div", { className: "table-wrap" });
  root.appendChild(einzelHost);

  const searchCanvas = el("canvas");
  const searchBarBtn = el("button", { type: "button", className: "chart-toggle", text: "Bars" });
  const searchBoxBtn = el("button", { type: "button", className: "chart-toggle", text: "Boxplot" });
  const searchMetricBtns = METRICS.map(([key, label]) => {
    const btn = el("button", { type: "button", className: "chart-toggle", text: label });
    btn.dataset.metric = key;
    return btn;
  });
  const ALL_FILES = "all";
  let searchFile = ALL_FILES;
  let reportFiles = [];
  let showGeneration = 0;
  let searchFamily = "sdostream-c";
  let searchReportId = "";
  let rankKey = "";
  const familyCluster = el("button", { type: "button", className: "chip place-chip on", text: "sdostream-c" });
  const familyOutlier = el("button", { type: "button", className: "chip place-chip", text: "sdostream" });
  function paintSearchFamily() {
    familyCluster.classList.toggle("on", searchFamily === "sdostream-c");
    familyOutlier.classList.toggle("on", searchFamily === "sdostream");
    const keys = new Set(favoriteEntries(favorites, searchFamily).map((item) => item.key));
    for (const btn of searchMetricBtns) btn.hidden = !keys.has(btn.dataset.metric);
    const kept = searchMetrics.filter((key) => keys.has(key));
    if (kept.length) searchMetrics = kept;
    else {
      const first = favoriteEntries(favorites, searchFamily)[0];
      if (first) searchMetrics = [first.key];
    }
  }
  familyCluster.addEventListener("click", () => {
    searchFamily = "sdostream-c";
    paintSearchFamily();
    paintSearch();
  });
  familyOutlier.addEventListener("click", () => {
    searchFamily = "sdostream";
    paintSearchFamily();
    paintSearch();
  });
  paintSearchFamily();
  const searchTitle = el("h3", { text: "Search" });
  const searchFileSelect = el("select");
  const searchFileWrap = el("div", { className: "control file-select", hidden: true }, [
    bindHelp(el("label", { text: "File", tabindex: "0" }), "file"),
    searchFileSelect,
    fileNote,
  ]);
  picker.reportPick.appendChild(searchFileWrap);
  const searchWrap = el("div", { className: "chart-wrap" }, [
    el("div", { className: "chart-head" }, [
      el("span", { className: "panel-head" }, [searchTitle, el("span", { className: "place-chips" }, [familyCluster, familyOutlier])]),
      el("div", { className: "chart-toggle-row" }, [
        el("div", { className: "chart-toggle-group" }, searchMetricBtns),
        el("div", { className: "chart-toggle-group" }, [searchBarBtn, searchBoxBtn]),
      ]),
    ]),
    el("div", { className: "plot" }, [searchCanvas]),
  ]);
  const searchTableBody = el("div", { className: "table-wrap" });
  const searchTable = el("details", { className: "panel", open: "" }, [
    el("summary", { text: "Trials" }),
    searchTableBody,
  ]);
  root.appendChild(searchTable);
  const appendCount = el("input", { type: "text", id: "append-trials", value: "200" });
  const appendBtn = el("button", { type: "button", text: "Append trials" });
  const appendWrap = el("div", { className: "controls" }, [
    el("div", { className: "control" }, [el("label", { for: "append-trials", text: "More trials" }), appendCount]),
    appendBtn,
  ]);
  appendWrap.hidden = true;
  root.appendChild(appendWrap);

  root.appendChild(el("h3", { text: "Command" }));
  const preview = el("pre", { className: "terminal", text: "No run from this view yet." });
  root.appendChild(preview);
  logDock = mountLogDock(root);

  let vizBusy = false;
  let savedRunSeq = null;
  let trialIndex = new Map();

  function paintActive() {
    destroyChart(chart);
    destroyChart(outlierChart);
    chart = null;
    outlierChart = null;
    for (const btn of [activeBarBtn, outlierBarBtn]) btn.classList.toggle("active", activeView === "bar");
    for (const btn of [activeBoxBtn, outlierBoxBtn]) btn.classList.toggle("active", activeView === "box");
    if (!activePlot) return;
    const draw = (target, keys) => {
      const bars = activePlot.bars.filter((ds) => keys.includes(ds.key));
      const boxes = activePlot.boxes.filter((ds) => keys.includes(ds.key));
      const ctx = target.getContext("2d");
      if (activeView === "box") return boxChart(ctx, { labels: activePlot.labels, datasets: boxes, yTitle: "Score" });
      return barChart(ctx, { labels: activePlot.labels, datasets: bars, yTitle: "Score" });
    };
    chart = draw(canvas, clusterFavorites.map((item) => item.key));
    outlierChart = draw(outlierCanvas, outlierFavorites.map((item) => item.key));
  }
  for (const btn of [activeBarBtn, outlierBarBtn]) {
    btn.addEventListener("click", () => {
      activeView = "bar";
      paintActive();
    });
  }
  for (const btn of [activeBoxBtn, outlierBoxBtn]) {
    btn.addEventListener("click", () => {
      activeView = "box";
      paintActive();
    });
  }

  function elapsedForDisplay(_rowOrReport, elapsed) {
    if (elapsed == null || elapsed === "") return null;
    const n = Number(elapsed);
    return Number.isFinite(n) ? n : null;
  }

  function paintSearch() {
    if (!searchCanvas.isConnected) return;
    destroyChart(searchChart);
    searchChart = null;
    searchBarBtn.classList.toggle("active", searchView === "bar");
    searchBoxBtn.classList.toggle("active", searchView === "box");
    for (const btn of searchMetricBtns) {
      btn.classList.toggle("active", searchMetrics.includes(btn.dataset.metric));
    }
    if (!searchPlot) return;
    const view = searchSlice(searchPlot, searchMetrics, rankKey);
    const limited = searchMetrics.length > 1 && searchPlot.labels.length > 40;
    const fileBit = filteringOneFile() ? ` · ${searchFile}` : "";
    searchTitle.textContent = `${limited ? "Search — best 40" : "Search"}${fileBit}`;
    const ctx = searchCanvas.getContext("2d");
    if (searchView === "box") {
      searchChart = boxChart(ctx, { labels: view.labels, datasets: view.boxes, yTitle: "Score" });
    } else {
      searchChart = barChart(ctx, { labels: view.labels, datasets: view.bars, yTitle: "Score" });
    }
  }
  searchBarBtn.addEventListener("click", () => {
    searchView = "bar";
    paintSearch();
  });
  searchBoxBtn.addEventListener("click", () => {
    searchView = "box";
    paintSearch();
  });
  for (const btn of searchMetricBtns) {
    btn.addEventListener("click", () => {
      const key = btn.dataset.metric;
      if (searchMetrics.includes(key)) {
        if (searchMetrics.length > 1) searchMetrics = searchMetrics.filter((item) => item !== key);
      } else if (searchMetrics.length < 2) {
        searchMetrics = [...searchMetrics, key];
      } else {
        searchMetrics = [searchMetrics[0], key];
      }
      paintSearch();
    });
  }

  function setActiveTitle(trial) {
    statNodes.trial.textContent = trial == null || trial === "" ? "–" : String(trial);
  }

  function setKpis({ scores, elapsed, elapsedMin, elapsedMax, trial, spans, vizSeed }) {
    const span = spans || {};
    const values = scores || {};
    for (const [key, node] of Object.entries(statNodes)) {
      if (key === "elapsed" || key === "trial") continue;
      fillScore(node, values[key], span[key]?.min, span[key]?.max);
    }
    const showElapsed = elapsed != null && Number.isFinite(Number(elapsed));
    if (showElapsed) {
      statNodes.elapsed.replaceChildren(elapsedNode(elapsed, elapsedMin, elapsedMax));
    } else {
      statNodes.elapsed.textContent = "–";
    }
    setActiveTitle(trial, vizSeed);
  }

  function clearKpis() {
    setKpis({});
  }

  function indexTrials(report) {
    trialIndex = new Map();
    for (const row of report.trials || []) {
      trialIndex.set(String(row.trial), row);
    }
  }

  function trialRecord(trial) {
    return trialIndex.get(String(trial)) || null;
  }

  function isOutlierReport(report) {
    return classifyReport(report).algorithm === "sdostream";
  }

  function filteringOneFile() {
    return !searchFileWrap.hidden && Boolean(searchFile) && searchFile !== ALL_FILES;
  }

  function fillFileSelect(report, files) {
    searchFileSelect.replaceChildren();
    if (files.length <= 1) {
      searchFile = files[0] || "";
      searchFileWrap.hidden = true;
      fileNote.textContent = "";
      return;
    }
    if (searchFile !== ALL_FILES && !files.includes(searchFile)) {
      searchFile = ALL_FILES;
    } else if (!searchFile) {
      searchFile = ALL_FILES;
    }
    searchFileSelect.appendChild(el("option", { value: ALL_FILES, text: "all files" }));
    for (const file of files) {
      searchFileSelect.appendChild(el("option", { value: file, text: file }));
    }
    searchFileSelect.value = searchFile;
    searchFileWrap.hidden = false;
    fileNote.textContent = `${files.length} files`;
  }

  function outlierScoresOn(report) {
    if (isOutlierReport(report)) return true;
    return report.replay?.label_outliers !== false;
  }

  function fillGroup(group, items) {
    const values = group.querySelector(".group-stats");
    values.replaceChildren();
    for (const item of items) {
      if (!statNodes[item.key]) statNodes[item.key] = el("div", { className: "value", text: "–" });
      values.appendChild(
        el("div", { className: "stat" }, [el("div", { className: "label", text: item.label }), statNodes[item.key]])
      );
    }
    group.hidden = items.length === 0;
    group.style.setProperty("--share", String(Math.max(items.length, 1)));
  }

  function fillHorizonKpis(report) {
    const items = report ? tableMetrics(report) : [];
    const previous = horizonKpi.value;
    horizonKpi.replaceChildren();
    for (const item of items) {
      horizonKpi.appendChild(el("option", { value: item.key, text: item.label }));
    }
    const primary = kpiByKey(report?.replay?.metric || "");
    const start = items.some((item) => item.key === previous)
      ? previous
      : primary && items.some((item) => item.key === primary.key)
        ? primary.key
        : items[0]?.key || "";
    horizonKpi.value = start;
    horizonMetric = start;
  }

  function tableMetrics(report) {
    const items = [];
    if (!isOutlierReport(report)) items.push(...clusterFavorites);
    if (outlierScoresOn(report)) items.push(...outlierFavorites);
    const primary = kpiByKey(report.replay?.metric || "");
    if (primary && !items.some((item) => item.key === primary.key)) items.unshift(primary);
    return items;
  }

  function layoutFor(report) {
    const primary = kpiByKey(report?.replay?.metric || "");
    const clusterOn = Boolean(report) && !isOutlierReport(report);
    const outlierOn = Boolean(report) && outlierScoresOn(report);
    fillGroup(clusterGroup, clusterOn ? clusterFavorites : []);
    fillGroup(outlierGroup, outlierOn ? outlierFavorites : []);
    clusterWrap.hidden = !clusterOn;
    outlierWrap.hidden = !Boolean(report) || !isOutlierReport(report);
    fillHorizonKpis(report);
    if (!report || searchReportId === report.id) return;
    searchReportId = report.id;
    searchFile = ALL_FILES;
    searchFamily = isOutlierReport(report) ? "sdostream" : "sdostream-c";
    rankKey = primary?.key || "";
    const familyItems = favoriteEntries(favorites, searchFamily);
    const start = primary && primary.family === searchFamily ? primary.key : familyItems[0]?.key;
    searchMetrics = start ? [start] : [];
    paintSearchFamily();
  }

  async function show(id) {
    const generation = ++showGeneration;
    const stale = () => generation !== showGeneration;
    const report = reports.find((r) => r.id === id);
    if (!report) {
      disposeRow.sync();
      stats.hidden = true;
      chartRow.hidden = true;
      searchTable.hidden = true;
      appendWrap.hidden = true;
      searchFileWrap.hidden = true;
      fileNote.textContent = "";
      preview.textContent = "No report for these filters.";
      return;
    }
    layoutFor(report);
    indexTrials(report);
    disposeRow.sync();
    fillReportLinks(linkHost, report);
    loadReportLog(report.id);

    const hasActive = Boolean(report.summary);
    let einzelRows = (report.trials || []).filter((row) => row.kind === "einzel");
    const hasSearch = Boolean(report.search);
    stats.hidden = !(hasActive || einzelRows.length || hasSearch);
    chartRow.hidden = !hasActive;
    searchTable.hidden = !hasSearch;
    appendWrap.hidden = !(hasSearch && report.replay?.mode === "random" && !report.archived);
    destroyChart(chart);
    destroyChart(outlierChart);
    destroyChart(horizonChart);
    destroyChart(searchChart);
    chart = null;
    outlierChart = null;
    horizonChart = null;
    searchChart = null;
    horizonWrap.hidden = true;
    searchPlot = null;
    activePlot = null;
    clearKpis();

    let searchRows = [];
    let detailRows = [];
    let summaryRows = [];
    if (hasSearch) {
      const loaded = await loadCsv(`/${report.search}`);
      if (stale()) return;
      searchRows = loaded.rows;
      detailRows = await loadSearchDetail(report.search);
      if (stale()) return;
    }
    reportFiles = await filesForReport(report, searchRows, detailRows, einzelRows);
    if (stale()) return;
    fillFileSelect(report, reportFiles);
    const oneFile = filteringOneFile();
    einzelRows = await einzelRowsForFile(einzelRows, oneFile ? searchFile : "");
    if (stale()) return;

    if (hasActive) {
      let { rows } = await loadCsv(`/${report.summary}`);
      if (stale()) return;
      if (oneFile) rows = rows.filter((row) => sameFile(row.file, searchFile));
      summaryRows = rows;
      await paintHorizon(report.horizon || report.summary, horizonCanvas, horizonWrap, oneFile ? searchFile : "", horizonMetric);
      if (stale()) return;
      const labels = rows.map((row) => stem(String(row.file || "")));
      const emptyStats = {};
      const samples = {};
      for (const [name] of METRICS) {
        samples[name] = rows.map((row) => {
          const n = finiteMetric(metricValue(row, name).value);
          return Number.isFinite(n) ? n : null;
        });
        emptyStats[name] = rows.map(() => null);
      }
      activePlot = scorePlot(labels, samples, emptyStats);
      paintActive();
      fillReportLinks(linkHost, report);
      const kpi = oneFile ? null : await loadTrialKpi(report.summary);
      if (stale()) return;
      const vizOnly = kpi && Number(kpi.n_repeats) === 0;
      if (!vizOnly) {
        const headline = headlineScores(rows, tableMetrics(report), kpi);
        const elapsedVals = rows.map((row) => Number(row.elapsed_s)).filter((n) => Number.isFinite(n));
        setKpis({
          scores: headline.scores,
          spans: headline.spans,
          elapsed: kpi?.elapsed_s ?? (elapsedVals.length ? elapsedVals.reduce((a, b) => a + b, 0) / elapsedVals.length : null),
          elapsedMin: kpi?.elapsed_min ?? (elapsedVals.length ? Math.min(...elapsedVals) : null),
          elapsedMax: kpi?.elapsed_max ?? (elapsedVals.length ? Math.max(...elapsedVals) : null),
          trial: report.active_trial,
          vizSeed: kpi?.viz_seed,
        });
      }
    }

    einzelHost.hidden = einzelRows.length === 0;
    einzelHost.replaceChildren(
      einzelRows.length ? pagedTrials(einzelRows, report, { kind: "einzel", sort: sortFor(report), metrics: tableMetrics(report) }) : []
    );

    if (hasSearch) {
      let rows = searchRows;
      const searchHasFile = searchRows.some((row) => row.file);
      if (searchHasFile && reportFiles.length > 1) {
        rows = rows.filter((row) => sameFile(row.file, searchFile));
        searchTitle.textContent = `Search · ${searchFile}`;
      } else if (oneFile) {
        searchTitle.textContent = `Search · ${searchFile}`;
      } else {
        searchTitle.textContent = "Search";
      }
      const labels = rows.map((row) => String(row.trial));
      if (oneFile) {
        detailRows = detailRows.filter((row) => sameFile(row.file, searchFile));
      } else if (reportFiles.length === 1) {
        detailRows = detailRows.filter((row) => !row.file || sameFile(row.file, reportFiles[0]));
      }
      const boxes = boxStatsFromDetails(detailRows);
      const metricPoint = (row, name) => {
        const stat = boxes.get(String(row.trial))?.[name];
        if (stat && Number.isFinite(stat.median)) return stat.median;
        const score = finiteMetric(metricValue(row, name).value);
        return Number.isFinite(score) ? score : null;
      };
      searchPlot = {
        labels,
        bars: METRICS.map(([name, label, color]) => ({
          key: name,
          label,
          color,
          data: rows.map((row) => metricPoint(row, name)),
        })),
        boxes: METRICS.map(([name, label, color]) => ({
          key: name,
          label,
          color,
          data: rows.map((row) => {
            const stat = boxes.get(String(row.trial))?.[name];
            if (stat) return stat.max;
            const score = finiteMetric(metricValue(row, name).value);
            return Number.isFinite(score) ? score : null;
          }),
          box: rows.map((row) => boxes.get(String(row.trial))?.[name] || null),
        })),
      };
      paintSearch();
      const fileBuckets = bucketsForTrial(detailRows, report.active_trial);
      if (fileBuckets.size) {
        if (!hasActive) {
          const files = [...fileBuckets.keys()];
          const samples = {};
          const stats = {};
          for (const [name] of METRICS) {
            samples[name] = files.map((file) => medianOf(fileBuckets.get(file)[name]));
            stats[name] = files.map((file) => fiveNumber(fileBuckets.get(file)[name]));
          }
          activePlot = scorePlot(files.map((file) => stem(file)), samples, stats);
          chartRow.hidden = false;
          paintActive();
          fillReportLinks(linkHost, report);
        } else if (activePlot) {
          const byStem = new Map([...fileBuckets.entries()].map(([file, bucket]) => [stem(file), bucket]));
          const labelsMatch = activePlot.labels.some((label) => byStem.has(label));
          if (!labelsMatch) {
            const files = [...fileBuckets.keys()];
            const samples = {};
            const stats = {};
            for (const [name] of METRICS) {
              samples[name] = files.map((file) => medianOf(fileBuckets.get(file)[name]));
              stats[name] = files.map((file) => fiveNumber(fileBuckets.get(file)[name]));
            }
            activePlot = scorePlot(files.map((file) => stem(file)), samples, stats);
          } else {
            const stats = {};
            for (const [name] of METRICS) {
              stats[name] = activePlot.labels.map((label) => fiveNumber(byStem.get(label)?.[name] || []));
            }
            const samples = {};
            for (const series of activePlot.bars) samples[series.key] = series.data;
            activePlot = scorePlot(activePlot.labels, samples, stats);
          }
          paintActive();
        }
      }
      const scoreKeys = [
        "mean_ari",
        "std_ari",
        "mean_nmi",
        "std_nmi",
        "mean_purity",
        "std_purity",
        "mean_ts",
        "std_ts",
        "median_ari",
        "min_ari",
        "max_ari",
        "median_nmi",
        "min_nmi",
        "max_nmi",
        "median_purity",
        "min_purity",
        "max_purity",
        "median_ts",
        "min_ts",
        "max_ts",
        "n_files",
      ];
      const merged = rows.map((row) => {
        const folder = trialRecord(row.trial);
        if (!folder) return { ...row, kind: "search" };
        const kept = {};
        for (const key of scoreKeys) {
          if (row[key] != null && row[key] !== "") kept[key] = row[key];
        }
        return {
          ...row,
          ...folder,
          ...kept,
          trial: row.trial,
          kind: "search",
          // Behalte Search-Zeit (ohne Scatter), nicht die langsamere Materialisierungs-Zeit.
          elapsed_s: row.elapsed_s,
          elapsed_min: row.elapsed_min,
          elapsed_max: row.elapsed_max,
        };
      });
      const elapsedByTrial = elapsedSpansFromDetails(detailRows);
      for (const row of merged) {
        const span = elapsedByTrial.get(String(row.trial));
        if (span) {
          row.elapsed_min = span.min;
          row.elapsed_max = span.max;
          if (oneFile || row.elapsed_s == null || row.elapsed_s === "" || !Number.isFinite(Number(row.elapsed_s))) {
            row.elapsed_s = (span.min + span.max) / 2;
          }
        }
        const trialBoxes = boxes.get(String(row.trial));
        for (const [name] of METRICS) {
          const stat = trialBoxes?.[name];
          if (!stat) continue;
          row[`median_${name}`] = stat.median;
          row[`min_${name}`] = stat.min;
          row[`max_${name}`] = stat.max;
        }
      }
      searchTableBody.replaceChildren(
        pagedTrials(merged, report, { kind: "search", sort: sortFor(report), metrics: tableMetrics(report) })
      );
      if (report.active_trial) {
        const active = merged.find((row) => String(row.trial) === String(report.active_trial));
        if (active) {
          const folderKpi = !oneFile && active.summary ? await loadTrialKpi(active.summary) : null;
          if (stale()) return;
          let headlineRows = [active];
          if (oneFile && active.summary) {
            try {
              const summaryRows = (await loadCsv(`/${active.summary}`)).rows.filter((row) => sameFile(row.file, searchFile));
              if (stale()) return;
              if (summaryRows.length) headlineRows = summaryRows;
            } catch {
              /* keep the search row for this file */
            }
          }
          const headline = headlineScores(headlineRows, tableMetrics(report), folderKpi);
          if (!report.summary && active.n_files != null && active.n_files !== "") {
            fillReportLinks(linkHost, report);
          }
          setKpis({
            scores: headline.scores,
            spans: headline.spans,
            elapsed: elapsedForDisplay(active, active.elapsed_s),
            elapsedMin: active.elapsed_min,
            elapsedMax: active.elapsed_max,
            trial: active.trial,
            vizSeed: folderKpi?.viz_seed || active.viz_seed,
          });
          fillReportLinks(linkHost, {
            ...report,
            scatters: (report.trials || []).find((item) => String(item.trial) === String(active.trial))?.scatters || report.scatters,
            index: (report.trials || []).find((item) => String(item.trial) === String(active.trial))?.index || report.index,
          });
          const activeTrial = (report.trials || []).find((item) => String(item.trial) === String(active.trial));
          await paintHorizon(
            activeTrial?.horizon || report.horizon || active.summary || report.summary,
            horizonCanvas,
            horizonWrap,
            oneFile ? searchFile : "",
            horizonMetric
          );
        }
      }
    }
    if (!scoreChartHasSpread(summaryRows, detailRows, report)) {
      chartRow.hidden = true;
    }
  }

  function isActiveTrial(report, row) {
    if (report.archived) return false;
    return report.active_trial != null && String(report.active_trial) === String(row.trial);
  }

  function starCell(report, row) {
    const active = isActiveTrial(report, row);
    const btn = el("button", {
      type: "button",
      className: `star-btn${active ? " active" : ""}`,
      title: active ? "Active run" : "Set as the active run",
      "aria-label": active ? "Active run" : "Set as the active run",
      "aria-pressed": active ? "true" : "false",
    });
    btn.textContent = active ? "★" : "☆";
    if (report.archived) {
      btn.disabled = true;
      return btn;
    }
    btn.addEventListener("click", () => {
      if (vizBusy || active) return;
      btn.disabled = true;
      activateTrial(report, row).finally(() => {
        btn.disabled = false;
      });
    });
    return btn;
  }

  function deleteCell(report, row) {
    const folder = trialRecord(row.trial);
    if (report.archived || !folder?.summary) {
      return el("span", { className: "missing", text: "" });
    }
    const btn = el("button", {
      type: "button",
      className: "icon-btn danger-icon",
      title: "Delete trial folder",
      "aria-label": "Delete trial folder",
      text: "✕",
    });
    btn.addEventListener("click", async () => {
      if (vizBusy) return;
      if (!window.confirm(`Delete trial ${row.trial}?`)) return;
      vizBusy = true;
      try {
        const resDel = await fetch("/api/trial/delete", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ report_id: report.id, trial: String(row.trial) }),
        });
        const body = await resDel.json().catch(() => ({}));
        if (!resDel.ok) {
          say(body.error || "Delete failed.", "warn");
          return;
        }
        reports = await reloadReports(reports);
        fillReports(select.value);
        await say(`Deleted trial ${row.trial}.`);
        await show(select.value);
      } finally {
        vizBusy = false;
      }
    });
    return btn;
  }

  function runCell(report, row) {
    if (report.archived) return el("span", { className: "missing", text: "Archive" });
    const host = el("div", { className: "row-actions" });
    const viz = trialRecord(row.trial);
    const btn = el("button", {
      type: "button",
      className: "icon-btn",
      title: "Visualize",
      "aria-label": "Visualize",
      text: "◉",
    });
    const existing = viz?.scatters?.[0] || viz?.index;
    if (existing) {
      btn.addEventListener("click", () => {
        rememberViz(report.id, row.trial);
        location.hash = "#viz";
      });
    } else {
      btn.addEventListener("click", () => {
        if (vizBusy) return;
        btn.disabled = true;
        visualize(report, row, { activate: false }).finally(() => {
          btn.disabled = false;
        });
      });
    }
    host.append(btn);
    if (existing) {
      const rerun = el("button", {
        type: "button",
        className: "icon-btn",
        title: "Repeat visualization with a new seed",
        "aria-label": "Repeat visualization with a new seed",
        text: "↻",
      });
      rerun.addEventListener("click", () => {
        if (vizBusy) return;
        rerun.disabled = true;
        visualize(report, row, { activate: false, overwrite: true }).finally(() => {
          rerun.disabled = false;
        });
      });
      host.append(rerun);
    }
    host.append(deleteCell(report, row));
    return host;
  }

  function toggleDetail(tr, detailTr) {
    const open = !detailTr.hidden;
    detailTr.hidden = open;
    tr.classList.toggle("expanded", !open);
  }

  function detailRow(row, report, colSpan) {
    const text = paramLine(row, report.replay);
    const tr = el("tr", { className: "trial-detail" });
    tr.hidden = true;
    tr.appendChild(
      el("td", {
        colSpan,
        className: "detail",
        text: text || "Keine Zusatzparameter.",
      })
    );
    return tr;
  }

  function hpColumns(row) {
    const present = (key) => row && row[key] != null && row[key] !== "";
    const sdo = [
      ["k", "k", null],
      ["x", "x", null],
      ["t", "t", 1],
      ["chi", "chi", 3],
      ["zeta", "zeta", 3],
      ["rho", "rho", 3],
      ["target_sampling_rate", "rate", 3],
    ];
    if (present("k")) return sdo;
    for (const fields of [DBSTREAM_FIELDS, DENSTREAM_FIELDS, CLUSTREAM_FIELDS]) {
      if (fields.some((field) => present(field.key))) {
        return fields
          .filter((field) => present(field.key))
          .map((field) => [field.key, field.label, field.integer ? 0 : 3]);
      }
    }
    return sdo;
  }

  function runTable(rows, report, opts) {
    const { kind } = opts;
    const sort = opts.sort || { key: "", dir: -1 };
    const table = el("table", { className: "data" });
    const head = el("tr");
    const hp = hpColumns(rows[0]);
    const metrics = (opts.metrics || []).filter((item) =>
      rows.some((row) => Number.isFinite(finiteMetric(metricValue(row, item.key).value)))
    );
    const cols = [
      ["", "star", ""],
      ["", "toggle", ""],
      ["trial", "num", "trial"],
      ...hp.map(([key, label]) => [label, "num", key]),
      ...metrics.map((item) => [item.label, "num", item.key]),
      ...(kind === "search" ? [["Repeats", "num", "repeats_done"]] : []),
      ["Time", "num", "elapsed"],
      ["Viz", "run", ""],
    ];
    for (const [label, cls, key] of cols) {
      const th = el("th", { className: cls });
      if (!key) {
        th.textContent = label;
      } else {
        const mark = sort.key === key ? (sort.dir > 0 ? " ↑" : " ↓") : "";
        const btn = el("button", { type: "button", className: "linkish", text: `${label}${mark}` });
        btn.addEventListener("click", () => opts.onSort && opts.onSort(key));
        th.appendChild(btn);
      }
      head.appendChild(th);
    }
    table.appendChild(el("thead", {}, [head]));
    const body = el("tbody");
    const colSpan = cols.length;
    for (const row of rows) {
      const metricCells = metrics.map((item) => {
        const score = metricValue(row, item.key);
        return el("td", { className: "num" }, [scoreNode(score.value, score.min, score.max)]);
      });
      const detail = detailRow(row, report, colSpan);
      const toggle = el("button", {
        type: "button",
        className: "row-toggle",
        title: "Parameter",
        "aria-label": "Parameter",
        text: "▸",
      });
      const tr = el("tr", {}, [
        el("td", { className: "star" }, [starCell(report, row)]),
        el("td", { className: "toggle" }, [toggle]),
        el("td", { className: "num", text: String(row.trial) }),
        ...hp.map(([key, , digits]) =>
          el("td", {
            className: "num",
            text: digits == null ? String(row[key] ?? "") : fmtParam(row[key], digits),
          })
        ),
        ...metricCells,
        ...(kind === "search"
          ? [
              el("td", {
                className: "num",
                text: repeatCell(row),
              }),
            ]
          : []),
        el("td", { className: "num" }, [
          elapsedNode(elapsedForDisplay(row, row.elapsed_s), row.elapsed_min, row.elapsed_max),
        ]),
        el("td", { className: "run" }, [runCell(report, row)]),
      ]);
      toggle.addEventListener("click", () => {
        toggleDetail(tr, detail);
        toggle.textContent = detail.hidden ? "▸" : "▾";
      });
      if (isActiveTrial(report, row)) tr.classList.add("active-trial");
      if (kind === "einzel") tr.classList.add("einzel-trial");
      body.appendChild(tr);
      body.appendChild(detail);
    }
    table.appendChild(body);
    return table;
  }

  function pagedTrials(rows, report, opts) {
    const host = el("div");
    let page = 0;
    const sort = opts.sort || { key: "", dir: -1 };
    function ordered() {
      if (!sort.key) return rows;
      const dir = sort.dir;
      return rows.slice().sort((a, b) => {
        const left = sortValue(a, sort.key);
        const right = sortValue(b, sort.key);
        const ln = Number.isFinite(left) ? left : -Infinity;
        const rn = Number.isFinite(right) ? right : -Infinity;
        if (ln === rn) return 0;
        return ln < rn ? -dir : dir;
      });
    }
    function render() {
      const sorted = ordered();
      const pages = Math.max(1, Math.ceil(sorted.length / PAGE_SIZE));
      if (page > pages - 1) page = pages - 1;
      const start = page * PAGE_SIZE;
      const slice = sorted.slice(start, start + PAGE_SIZE);
      const parts = [
        runTable(slice, report, {
          ...opts,
          sort,
          onSort: (key) => {
            sort.dir = sort.key === key ? -sort.dir : -1;
            sort.key = key;
            page = 0;
            render();
          },
        }),
      ];
      if (rows.length > PAGE_SIZE) {
        const prev = el("button", { type: "button", text: "back" });
        const next = el("button", { type: "button", text: "next" });
        prev.disabled = page === 0;
        next.disabled = page >= pages - 1;
        prev.addEventListener("click", () => {
          page -= 1;
          render();
        });
        next.addEventListener("click", () => {
          page += 1;
          render();
        });
        parts.push(
          el("div", { className: "pager" }, [
            prev,
            el("span", { text: `${start + 1}–${start + slice.length} von ${rows.length}` }),
            next,
          ])
        );
      }
      host.replaceChildren(...parts);
    }
    render();
    return host;
  }

  function stopPolling() {
    if (pollTimer != null) {
      window.clearInterval(pollTimer);
      pollTimer = null;
    }
    followingRun = false;
  }

  let followingRun = false;
  let sawRunning = false;

  function say(text, kind = "info") {
    logDock.setStatus(text, kind);
    const reportId = select.value;
    if (!reportId || !text) return Promise.resolve();
    return fetch("/api/ui-log", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ report_id: reportId, text: `${text}\n` }),
    })
      .then((res) => (res.ok ? res.json() : null))
      .then((body) => {
        if (body && typeof body.log === "string" && !followingRun) logDock.setLog(body.log);
      })
      .catch(() => {});
  }

  function applyRunStatus(body) {
    const reportId = select.value;
    const blob = (body.commands || []).join("\n");
    if (reportId && !blob.includes(reportId)) return;
    if (body.commands && body.commands.length) preview.textContent = body.commands.join("\n");
    if (body.running) {
      followingRun = true;
      sawRunning = true;
      logDock.setLog(body.log || "");
      logDock.noteRunning(true);
      return;
    }
    followingRun = false;
    logDock.noteRunning(false);
    if (sawRunning && body.log && body.run_seq != null && savedRunSeq !== body.run_seq) {
      sawRunning = false;
      savedRunSeq = body.run_seq;
      const text = body.log.endsWith("\n") ? body.log : `${body.log}\n`;
      fetch("/api/ui-log", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ report_id: reportId, text }),
      })
        .then((res) => (res.ok ? res.json() : null))
        .then((saved) => {
          if (saved && typeof saved.log === "string") logDock.setLog(saved.log);
        })
        .catch(() => {});
    }
  }

  function startPolling() {
    stopPolling();
    followingRun = true;
    pollTimer = window.setInterval(() => {
      fetch("/api/run")
        .then((r) => (r.ok ? r.json() : null))
        .then((body) => {
          if (body) applyRunStatus(body);
        })
        .catch(() => {});
    }, 1000);
  }

  async function loadReportLog(reportId) {
    try {
      const res = await fetch(`/api/ui-log?report_id=${encodeURIComponent(reportId)}`);
      if (!res.ok || followingRun) return;
      const body = await res.json();
      logDock.setLog(body.log || "");
    } catch {
      /* Log optional */
    }
  }

  async function activateTrial(report, row) {
    vizBusy = true;
    say(`Trial ${row.trial} wird aktiv …`);
    try {
      const mark = await fetch("/api/active-trial", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ report_id: report.id, trial: String(row.trial) }),
      });
      const errBody = await mark.json().catch(() => ({}));
      if (!mark.ok) {
        say(errBody.error || "Aktiv setzen fehlgeschlagen.", "warn");
        return;
      }
      reports = await reloadReports(reports);
        fillReports(select.value);
      await say(`Trial ${row.trial} is now the active run.`);
      await show(select.value);
    } finally {
      vizBusy = false;
    }
  }

  async function visualize(report, row, { activate }) {
    if (vizBusy) return;
    const oneFile = filteringOneFile() ? searchFile : "";
    const targetId = oneFile || targetIdFor(report, targets);
    const target = oneFile ? { id: oneFile } : targets.find((item) => item.id === targetId);
    if (!targetId || !target) {
      say("No dataset for this report.", "warn");
      return;
    }
    vizBusy = true;
    say(`Trial ${row.trial} is running …`);
    try {
      reports = await reloadReports(reports);
        fillReports(select.value);
      const fresh = reports.find((item) => item.id === report.id) || report;
      const body = replayBody(fresh, row, targetId, {
        trial_out: String(row.trial),
        activate,
      });
      const resRun = await fetch("/api/run", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
      });
      const payload = await resRun.json().catch(() => ({}));
      if (!resRun.ok) {
        say(payload.error || `Start fehlgeschlagen (HTTP ${resRun.status}).`, "warn");
        applyRunStatus(payload);
        return;
      }
      applyRunStatus(payload);
      startPolling();
      const done = await waitForRun(payload.run_seq);
      stopPolling();
      const finalRes = await fetch("/api/run");
      if (finalRes.ok) applyRunStatus(await finalRes.json());
      if (!done.ok) {
        say(done.message, "warn");
        await show(select.value);
        return;
      }
      reports = await reloadReports(reports);
        fillReports(select.value);
      await say(
        activate
          ? `Trial ${row.trial} is now the active run.`
          : `Trial ${row.trial} ist visualisiert.`
      );
      if (!activate) {
        rememberViz(report.id, row.trial);
        location.hash = "#viz";
        return;
      }
      await show(select.value);
    } catch (err) {
      say(String(err), "warn");
      stopPolling();
      await show(select.value);
    } finally {
      vizBusy = false;
    }
  }

  appendBtn.addEventListener("click", () => {
    const report = reports.find((item) => item.id === select.value);
    if (!report || vizBusy) return;
    const extra = Number(appendCount.value.trim());
    if (!Number.isInteger(extra) || extra < 1) {
      say("More trials must be an integer ≥ 1.", "warn");
      return;
    }
    appendRandom(report, extra).catch((err) => say(String(err), "warn"));
  });

  async function appendRandom(report, extra) {
    vizBusy = true;
    say(`Appending ${extra} trials to ${report.id} …`);
    try {
      const resRun = await fetch("/api/search/append", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ report_id: report.id, n_trials: extra }),
      });
      const payload = await resRun.json().catch(() => ({}));
      if (!resRun.ok) {
        say(payload.error || `Start fehlgeschlagen (HTTP ${resRun.status}).`, "warn");
        applyRunStatus(payload);
        return;
      }
      applyRunStatus(payload);
      startPolling();
      const done = await waitForRun(payload.run_seq);
      stopPolling();
      const finalRes = await fetch("/api/run");
      if (finalRes.ok) applyRunStatus(await finalRes.json());
      if (!done.ok) {
        say(done.message, "warn");
        await show(select.value);
        return;
      }
      reports = await reloadReports(reports);
        fillReports(select.value);
      await say(`Appended ${extra} trials.`);
      await show(select.value);
    } finally {
      vizBusy = false;
    }
  }

  select.addEventListener("change", () => {
    persistResultsReport(select.value);
    show(select.value).catch((err) => {
      preview.textContent = String(err);
    });
  });
  searchFileSelect.addEventListener("change", () => {
    searchFile = searchFileSelect.value;
    show(select.value).catch((err) => {
      preview.textContent = String(err);
    });
  });
  horizonKpi.addEventListener("change", () => {
    horizonMetric = horizonKpi.value;
    show(select.value).catch((err) => {
      preview.textContent = String(err);
    });
  });
  picker.onFilter(() => {
    const id = fillReports();
    show(id).catch((err) => {
      preview.textContent = String(err);
    });
  });
  const openId = sessionStorage.getItem("sdo-open-report");
  sessionStorage.removeItem("sdo-open-report");
  const remembered = openId || (await loadResultsReport());
  const matched =
    remembered &&
    (reports.find((report) => report.id === remembered) ||
      reports.find((report) => report.run_id === remembered || String(report.id).endsWith(remembered)));
  const preferred = matched || (openId ? null : reports.find((report) => !report.archived) || reports[0]);
  const shown = fillReports(preferred?.id || "");
  await show(shown);

  fetch("/api/run")
    .then((r) => (r.ok ? r.json() : null))
    .then((body) => {
      if (body && (body.running || body.commands?.length || body.log)) applyRunStatus(body);
      if (body?.running) startPolling();
    })
    .catch(() => {});
}

function fillReportLinks(host, report) {
  const links = [
    fileLink(report.index, "index.html", "no index.html"),
    fileLink(report.search_html, "search.html", "no search.html"),
  ];
  const scatters = report.scatters || [];
  if (!scatters.length) links.push(el("span", { className: "missing", text: "no scatter.html" }));
  for (const path of scatters) {
    links.push(el("a", { href: `/${path}`, text: "scatter.html", target: "_blank" }));
  }
  host.replaceChildren(...links);
}

function fileLink(path, ready, missing) {
  if (!path) return el("span", { className: "missing", text: missing });
  return el("a", { href: `/${path}`, text: ready, target: "_blank" });
}

function targetIdFor(report, targets) {
  const ids = new Set(targets.map((item) => item.id));
  const reportId = typeof report === "string" ? report : report?.id;
  const dataset = classifyReport(report).dataset || "";
  const base = String(reportId).replace(/^archive\//, "").replace(/\/(eval|search)\/[^/]+$/, "");
  const parts = base.split("/").filter(Boolean);
  const candidates = dataset ? [dataset] : [];
  while (parts.length) {
    candidates.push(parts.join("/"));
    parts.pop();
  }
  for (const id of candidates) {
    if (ids.has(id)) return id;
    if (ids.has(`${id}.arff`)) return `${id}.arff`;
  }
  return null;
}

function presentHp(value) {
  return value != null && value !== "";
}

function replayHp(report, row, key, fallback) {
  const sources = [row, report.replay, report.run && report.run.parameters];
  const names =
    key === "observe_neutral_ratio"
      ? ["observe_neutral_ratio", "neutral_ratio"]
      : key === "observe_max_weight"
        ? ["observe_max_weight", "max_weight"]
        : [key];
  for (const source of sources) {
    if (!source) continue;
    for (const name of names) {
      if (presentHp(source[name])) return String(source[name]);
    }
  }
  return fallback || "";
}

function replayBody(report, row, targetId, opts) {
  const meta = report.replay || {};
  const sampling = meta.weighted_sampling !== false;
  const observe = meta.weighted_observe === true;
  const specs = {};
  const fallback = {
    e: "3",
    outlier_ref_ratio: "5",
    chi_buffer: "1",
  };
  for (const key of HP_KEYS) {
    specs[key] = {
      include: true,
      mode: "fixed",
      value: replayHp(report, row, key, fallback[key]),
      lo: "",
      hi: "",
      log: false,
    };
  }
  const info = classifyReport(report);
  return {
    targets: [targetId],
    search: "off",
    algorithm: info.algorithm || report.replay?.algorithm || "sdostream-c",
    task: info.algorithm === "sdostream" ? "outlier" : "cluster",
    out_dir: report.id,
    seed: String(meta.seed ?? "0"),
    n_repeats: "1",
    n_experiments: "1",
    viz_only: true,
    window: String(meta.window ?? "1000"),
    score_offset: String(meta.score_offset ?? "0"),
    chunk_size: String(meta.chunk_size ?? "16"),
    batch_mode: meta.batch_mode || "parallel",
    ratio_agg: meta.ratio_agg || "geometric-mean",
    observe_ratio_agg: meta.observe_ratio_agg || meta.ratio_agg || "geometric-mean",
    outlier_score: meta.outlier_score || "both",
    absolute_outlier_agg: meta.absolute_outlier_agg || "median",
    relative_outlier_agg: meta.relative_outlier_agg || "geometric-mean",
    label_outliers: meta.label_outliers !== false,
    weight_labels_by_fit: meta.weight_labels_by_fit !== false,
    outlier_ref_prob: meta.outlier_ref_prob || "0.5",
    n_trials: "1",
    search_seed: "0",
    metric: "ari",
    specs,
    weighted_sampling: sampling,
    weighted_observe: observe,
    sample_repair: meta.sample_repair || "full",
    reverse_warmup: meta.reverse_warmup === true,
    no_viz: false,
    viz: true,
    overwrite: opts.overwrite === true,
    archive: false,
    activate: opts.activate === true,
    trial_out: opts.trial_out,
    replay_trial: row.kind === "search" ? { report_id: report.id, trial: String(row.trial) } : null,
  };
}

async function waitForRun(runSeq) {
  for (;;) {
    await new Promise((resolve) => window.setTimeout(resolve, 1000));
    const res = await fetch("/api/run");
    if (!res.ok) return { ok: false, message: "Status nicht lesbar." };
    const body = await res.json();
    if (body.running) continue;
    if (runSeq != null && body.run_seq != null && Number(body.run_seq) < Number(runSeq)) {
      continue;
    }
    if (body.stopped) return { ok: false, message: "Run cancelled." };
    if (body.exit_code === 0) return { ok: true };
    return { ok: false, message: `Run ended (exit ${body.exit_code}).` };
  }
}

async function loadResultsReport() {
  try {
    const res = await fetch("/api/form");
    if (!res.ok) return null;
    const body = await res.json();
    const report = body?.ui?.results_report;
    return typeof report === "string" && report.trim() ? report.trim() : null;
  } catch {
    return null;
  }
}

async function persistResultsReport(reportId) {
  if (!reportId) return;
  try {
    const res = await fetch("/api/form");
    const prev = res.ok ? await res.json() : {};
    await fetch("/api/form", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        form: prev.form ?? null,
        selected: Array.isArray(prev.selected) ? prev.selected : [],
        datasets: prev.datasets && typeof prev.datasets === "object" ? prev.datasets : {},
        ui: { ...(prev.ui && typeof prev.ui === "object" ? prev.ui : {}), results_report: reportId },
      }),
    });
  } catch {
    /* Persistenz optional */
  }
}

async function reloadReports(previous) {
  const res = await fetch("/api/reports");
  if (!res.ok) return previous;
  return (await res.json()).reports;
}

async function paintHorizon(summaryPath, canvas, wrap, fileName, metricName) {
  destroyChart(horizonChart);
  horizonChart = null;
  wrap.hidden = true;
  const raw = String(summaryPath || "");
  const path = raw.endsWith("horizon.csv")
    ? raw
    : raw.replace(/(?:summary|scores)\.csv$/, "horizon.csv");
  if (!path.endsWith("horizon.csv")) return;
  let rows = [];
  try {
    rows = (await loadCsv(`/${path}`)).rows;
  } catch {
    return;
  }
  if (fileName) rows = rows.filter((row) => sameFile(row.file, fileName));
  if (!rows.length) return;
  const byFile = new Map();
  for (const row of rows) {
    const file = stem(String(row.file || "stream"));
    if (!byFile.has(file)) byFile.set(file, []);
    byFile.get(file).push(row);
  }
  const ends = [...new Set(rows.map((row) => String(row.end)))];
  const datasets = [];
  for (const [file, points] of byFile) {
    const byEnd = new Map(points.map((row) => [String(row.end), row]));
    const metric = metricName || "ari";
    const column = String(metric).replaceAll("-", "_");
    const block = column.replace(/^h_/, "");
    const values = ends.map((end) =>
      Number(byEnd.get(end)?.[column] ?? byEnd.get(end)?.[block] ?? byEnd.get(end)?.[metric])
    );
    if (values.some((value) => Number.isFinite(value))) datasets.push({ label: `${file} ${metric}`, data: values });
  }
  if (!datasets.length) return;
  wrap.hidden = false;
  horizonChart = lineChart(canvas.getContext("2d"), {
    labels: ends,
    datasets,
    yTitle: "Score",
    xTitle: "End",
  });
}

function repeatCell(row) {
  const done = row.repeats_done;
  if (done == null || done === "") return "";
  const pruned = row.repeat_pruned === true || row.repeat_pruned === "true" || row.repeat_pruned === "1";
  return pruned ? `${done} pruned` : String(done);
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

function sameFile(left, right) {
  const a = String(left || "").replace(/\\/g, "/");
  const b = String(right || "").replace(/\\/g, "/");
  if (!a || !b) return false;
  return a === b || a.endsWith(`/${b}`) || b.endsWith(`/${a}`);
}

function addFile(files, name) {
  const text = String(name || "").trim();
  if (text && !files.includes(text)) files.push(text);
}

async function filesForReport(report, searchRows, detailRows, einzelRows) {
  const files = [];
  for (const row of searchRows || []) addFile(files, row.file);
  if (files.length <= 1) {
    for (const row of detailRows || []) addFile(files, row.file);
  }
  if (files.length <= 1 && report.summary) {
    try {
      const { rows } = await loadCsv(`/${report.summary}`);
      for (const row of rows) addFile(files, row.file);
    } catch {
      /* summary optional for the file list */
    }
  }
  if (files.length <= 1) {
    for (const row of einzelRows || []) {
      if (!row.summary) continue;
      try {
        const { rows } = await loadCsv(`/${row.summary}`);
        for (const item of rows) addFile(files, item.file);
      } catch {
        /* einzel summary optional */
      }
      if (files.length > 1) break;
    }
  }
  return files;
}

function overlaySummaryFile(row, hit) {
  const next = { ...row, n_files: 1, file: hit.file };
  for (const [key] of METRICS) {
    if (hit[key] != null && hit[key] !== "") {
      next[key] = hit[key];
      next[`median_${key}`] = hit[key];
    }
    if (hit[`${key}_min`] != null && hit[`${key}_min`] !== "") next[`min_${key}`] = hit[`${key}_min`];
    if (hit[`${key}_max`] != null && hit[`${key}_max`] !== "") next[`max_${key}`] = hit[`${key}_max`];
  }
  if (hit.elapsed_s != null && hit.elapsed_s !== "") {
    next.elapsed_s = hit.elapsed_s;
    next.elapsed_min = hit.elapsed_s;
    next.elapsed_max = hit.elapsed_s;
  }
  return next;
}

async function einzelRowsForFile(rows, fileName) {
  if (!fileName) return rows;
  const out = [];
  for (const row of rows) {
    if (!row.summary) {
      out.push(row);
      continue;
    }
    try {
      const { rows: summaryRows } = await loadCsv(`/${row.summary}`);
      const hit = summaryRows.find((item) => sameFile(item.file, fileName));
      out.push(hit ? overlaySummaryFile(row, hit) : row);
    } catch {
      out.push(row);
    }
  }
  return out;
}

function stem(file) {
  const base = file.split("/").pop() || file;
  return base.replace(/\.arff$/, "");
}

const trialSorts = new Map();

function sortFor(report) {
  if (!trialSorts.has(report.id)) {
    trialSorts.set(report.id, { key: kpiByKey(report.replay?.metric || "")?.key || "", dir: -1 });
  }
  return trialSorts.get(report.id);
}

function sortValue(row, key) {
  if (key === "trial") {
    const text = String(row.trial);
    if (text.startsWith("e")) return Number(text.slice(1));
    const n = Number(text);
    return Number.isFinite(n) ? n : NaN;
  }
  if (key === "elapsed") return Number(row.elapsed_s);
  if (kpiByKey(key)) return finiteMetric(metricValue(row, key).value);
  return Number(row[key]);
}

function headlineScores(rows, items, kpi) {
  const scores = {};
  const spans = {};
  for (const item of items) {
    const fromKpi = kpi && ((kpi[`kpi_${item.key}`] != null && kpi[`kpi_${item.key}`] !== "") || (kpi[item.key] != null && kpi[item.key] !== ""));
    if (fromKpi) {
      scores[item.key] = kpi[`kpi_${item.key}`] ?? kpi[item.key];
      spans[item.key] = { min: kpi[`min_${item.key}`], max: kpi[`max_${item.key}`] };
      continue;
    }
    const values = rows
      .map((row) => finiteMetric(metricValue(row, item.key).value))
      .filter((n) => Number.isFinite(n));
    scores[item.key] = values.length ? values.reduce((sum, value) => sum + value, 0) / values.length : null;
    spans[item.key] = {};
  }
  return { scores, spans };
}

function liveSearchId(archivedId) {
  const parts = String(archivedId).split("/").filter(Boolean);
  const at = parts.lastIndexOf("search");
  if (at < 0) return parts.filter((part) => part !== "archive").join("/");
  return parts.slice(0, at).filter((part) => part !== "archive").join("/");
}

function searchIcons(currentId, reportList) {
  const archive = iconButton("archive", { title: "Archive" });
  const restore = iconButton("restore", { title: "Restore" });
  const remove = iconButton("trash", { title: "Delete", danger: true, gap: true });
  const row = el("span", { className: "icon-quiet-row" }, [archive, restore, remove]);

  function current() {
    return reportList().find((item) => item.id === currentId());
  }

  function sync() {
    const report = current();
    const live = Boolean(report) && !report.archived;
    archive.hidden = !live;
    restore.hidden = !report?.archived;
    remove.hidden = !report;
  }

  archive.addEventListener("click", async () => {
    const report = current();
    if (!report || report.archived) return;
    const res = await fetch("/api/report/archive", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ report_id: report.id }),
    });
    const body = await res.json().catch(() => ({}));
    if (!res.ok) {
      window.alert(body.error || "Archive failed.");
      return;
    }
    location.reload();
  });
  restore.addEventListener("click", async () => {
    const report = current();
    if (!report?.archived) return;
    const liveId = liveSearchId(report.id);
    const occupied = reportList().some((item) => item.id === liveId && !item.archived);
    let displaced = null;
    if (occupied) {
      displaced = await askRestore(liveId);
      if (!displaced) return;
    }
    const res = await fetch("/api/report/restore", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ report_id: report.id, displaced }),
    });
    const body = await res.json().catch(() => ({}));
    if (!res.ok) {
      window.alert(body.error || "Restore failed.");
      return;
    }
    location.reload();
  });
  remove.addEventListener("click", async () => {
    const report = current();
    if (!report) return;
    if (!(await askDelete(report.id))) return;
    const res = await fetch("/api/report/delete-search", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ report_id: report.id }),
    });
    const body = await res.json().catch(() => ({}));
    if (!res.ok) {
      window.alert(body.error || "Delete failed.");
      return;
    }
    location.reload();
  });
  sync();
  row.sync = sync;
  return row;
}

function scoreChartHasSpread(summaryRows, detailRows, report) {
  const files = new Set();
  for (const row of [...(summaryRows || []), ...(detailRows || [])]) {
    if (row?.file) files.add(String(row.file));
  }
  if (files.size > 1) return true;
  const repeats = Number(report?.replay?.n_repeats);
  if (Number.isFinite(repeats) && repeats > 1) return true;
  const seeds = new Set((detailRows || []).map((row) => String(row.seed ?? "")).filter(Boolean));
  return seeds.size > 1;
}

function firstFilled(...values) {
  for (const value of values) {
    if (value != null && value !== "") return value;
  }
  return null;
}

function finiteMetric(raw) {
  if (raw == null || raw === "") return NaN;
  const n = Number(raw);
  return Number.isFinite(n) ? n : NaN;
}

function metricValue(row, name) {
  const value = firstFilled(row[`kpi_${name}`], row[name], row[`median_${name}`], row[`mean_${name}`]);
  const minKey = row[`min_${name}`];
  const maxKey = row[`max_${name}`];
  const min = minKey != null && minKey !== "" ? minKey : row[`${name}_min`];
  const max = maxKey != null && maxKey !== "" ? maxKey : row[`${name}_max`];
  return { value, min, max };
}

function elapsedNode(value, min, max) {
  if (value == null || value === "" || !Number.isFinite(Number(value))) {
    return document.createTextNode("");
  }
  const wrap = el("span", { className: "score" });
  wrap.appendChild(document.createTextNode(fmtElapsed(value)));
  const lo = Number(min);
  const hi = Number(max);
  if (Number.isFinite(lo) && Number.isFinite(hi) && Math.abs(hi - lo) >= 0.05) {
    wrap.appendChild(el("span", { className: "spread", text: `${fmtElapsed(lo)}–${fmtElapsed(hi)}` }));
  }
  return wrap;
}

function searchSlice(plot, keys, primaryKey) {
  let indexes = plot.labels.map((_, index) => index);
  const primary = plot.bars.find((ds) => ds.key === primaryKey) || plot.bars.find((ds) => ds.key === keys[0]);
  indexes.sort((a, b) => {
    const left = Number(primary?.data[a]);
    const right = Number(primary?.data[b]);
    return (Number.isFinite(right) ? right : -Infinity) - (Number.isFinite(left) ? left : -Infinity);
  });
  if (keys.length > 1 && plot.labels.length > 40) {
    indexes = indexes.slice(0, 40);
  }
  const pick = (values) => indexes.map((index) => values[index]);
  const series = (list) =>
    keys.map((key) => {
      const ds = list.find((item) => item.key === key);
      return { ...ds, data: pick(ds.data), box: ds.box ? pick(ds.box) : undefined };
    });
  return { labels: pick(plot.labels), bars: series(plot.bars), boxes: series(plot.boxes) };
}

function scorePlot(labels, samples, stats) {
  return {
    labels,
    bars: METRICS.map(([name, label, color]) => ({
      key: name,
      label,
      color,
      data: samples[name] || [],
    })),
    boxes: METRICS.map(([name, label, color]) => ({
      key: name,
      label,
      color,
      data: labels.map((_, point) => {
        const stat = stats[name]?.[point];
        const sample = samples[name]?.[point];
        return stat ? stat.max : sample;
      }),
      box: stats[name] || [],
    })),
  };
}

function bucketsForTrial(rows, trial) {
  const byFile = new Map();
  if (trial == null) return byFile;
  for (const row of rows) {
    if (String(row.trial) !== String(trial)) continue;
    const file = String(row.file || "");
    if (!byFile.has(file)) {
      byFile.set(file, metricBucket());
    }
    const bucket = byFile.get(file);
    for (const [key] of METRICS) {
      const n = Number(row[key]);
      if (Number.isFinite(n)) bucket[key].push(n);
    }
  }
  return byFile;
}

function metricBucket() {
  const bucket = {};
  for (const [key] of METRICS) bucket[key] = [];
  return bucket;
}

function medianOf(values) {
  if (!values || !values.length) return null;
  const xs = values.slice().sort((a, b) => a - b);
  const mid = Math.floor(xs.length / 2);
  return xs.length % 2 ? xs[mid] : (xs[mid - 1] + xs[mid]) / 2;
}

async function loadSearchDetail(searchPath) {
  if (!searchPath) return [];
  const detailPath = searchDetailPath(searchPath);
  try {
    const rows = (await loadCsv(`/${detailPath}`)).rows;
    if (!rows.some((row) => row.seed != null || row.ari != null || row.h_ami != null)) return [];
    return rows;
  } catch {
    return [];
  }
}

function quantile(sorted, p) {
  if (!sorted.length) return null;
  const idx = (sorted.length - 1) * p;
  const lo = Math.floor(idx);
  const hi = Math.ceil(idx);
  if (lo === hi) return sorted[lo];
  return sorted[lo] * (hi - idx) + sorted[hi] * (idx - lo);
}

function atLeastMedian(values) {
  const box = fiveNumber(values);
  if (box) return box;
  if (values.length !== 1) return null;
  const value = values[0];
  return { min: value, q1: value, median: value, q3: value, max: value };
}

function fiveNumber(values) {
  if (!values || values.length < 2) return null;
  const xs = values.slice().sort((a, b) => a - b);
  return {
    min: xs[0],
    q1: quantile(xs, 0.25),
    median: quantile(xs, 0.5),
    q3: quantile(xs, 0.75),
    max: xs[xs.length - 1],
  };
}

/** Per trial: Q1/median/Q3 of the per-seed mean score. Whiskers are min and max. */
function boxStatsFromDetails(rows) {
  const byTrial = new Map();
  for (const row of rows) {
    const trial = String(row.trial);
    const seed = String(row.seed);
    if (!byTrial.has(trial)) byTrial.set(trial, new Map());
    const seeds = byTrial.get(trial);
    if (!seeds.has(seed)) seeds.set(seed, metricBucket());
    const bucket = seeds.get(seed);
    for (const [key] of METRICS) {
      const n = Number(row[key]);
      if (Number.isFinite(n)) bucket[key].push(n);
    }
  }
  const out = new Map();
  for (const [trial, seeds] of byTrial) {
    const means = metricBucket();
    for (const bucket of seeds.values()) {
      for (const [key] of METRICS) {
        if (!bucket[key].length) continue;
        means[key].push(bucket[key].reduce((sum, value) => sum + value, 0) / bucket[key].length);
      }
    }
    const stats = {};
    for (const [key] of METRICS) {
      stats[key] = atLeastMedian(means[key]);
    }
    out.set(trial, stats);
  }
  return out;
}

function elapsedSpansFromDetails(rows) {
  const out = new Map();
  const byTrial = new Map();
  for (const row of rows) {
    const trial = String(row.trial);
    const seed = String(row.seed);
    const time = Number(row.elapsed_s);
    if (!Number.isFinite(time)) continue;
    if (!byTrial.has(trial)) byTrial.set(trial, new Map());
    const seeds = byTrial.get(trial);
    if (!seeds.has(seed)) seeds.set(seed, []);
    seeds.get(seed).push(time);
  }
  for (const [trial, seeds] of byTrial) {
    const means = [...seeds.values()].map((xs) => xs.reduce((a, b) => a + b, 0) / xs.length);
    if (!means.length) continue;
    out.set(trial, { min: Math.min(...means), max: Math.max(...means) });
  }
  return out;
}

function scoreNode(value, min, max) {
  if (value == null || value === "" || !Number.isFinite(Number(value))) {
    return document.createTextNode(value == null || value === "" ? "–" : String(value));
  }
  const wrap = el("span", { className: "score" });
  wrap.appendChild(document.createTextNode(fmt(value)));
  const lo = Number(min);
  const hi = Number(max);
  if (Number.isFinite(lo) && Number.isFinite(hi) && lo.toFixed(2) !== hi.toFixed(2)) {
    wrap.appendChild(el("span", { className: "spread", text: `${lo.toFixed(2)}–${hi.toFixed(2)}` }));
  }
  return wrap;
}

function fillScore(node, value, min, max) {
  node.replaceChildren(scoreNode(value, min, max));
}

async function loadTrialKpi(summaryPath) {
  if (!summaryPath || !(String(summaryPath).endsWith("summary.csv") || String(summaryPath).endsWith("scores.csv"))) return null;
  const kpiPath = String(summaryPath).replace(/summary\.csv$/, "kpi.csv").replace(/scores\.csv$/, "repeats.csv");
  try {
    const { rows } = await loadCsv(`/${kpiPath}`);
    return rows[0] || null;
  } catch {
    return null;
  }
}

function fmt(value) {
  const n = Number(value);
  return Number.isFinite(n) ? n.toFixed(3) : String(value ?? "");
}

function fmtParam(value, digits) {
  const n = Number(value);
  return Number.isFinite(n) ? n.toFixed(digits) : String(value ?? "");
}

function fmtElapsed(value) {
  if (value == null || value === "") return "–";
  const n = Number(value);
  if (!Number.isFinite(n)) return "–";
  if (n < 10) return `${n.toFixed(2)}s`;
  if (n < 60) return `${n.toFixed(1)}s`;
  const min = Math.floor(n / 60);
  const sec = n - min * 60;
  return `${min}m ${sec.toFixed(0)}s`;
}
