import { barChart, boxChart, destroyChart, el } from "../charts.js";
import { paramLine } from "../params.js";
import { rememberViz } from "./viz.js";
import { loadCsv } from "../csv.js";
import { mountLogDock, unmountLogDock } from "../logdock.js";

let chart = null;
let searchChart = null;
let searchView = "box";
let searchMetric = "ari";
let activeView = "box";
let activePlot = null;
let searchPlot = null;
let pollTimer = null;
let logDock = null;

const PAGE_SIZE = 40;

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
  "e",
  "outlier_ref_ratio",
  "chi_buffer",
];

export async function mount(root) {
  unmount();
  destroyChart(chart);
  destroyChart(searchChart);
  chart = null;
  searchChart = null;

  root.appendChild(
    el("div", { className: "view-header" }, [
      el("h2", { text: "Berichte" }),
      el("div", { className: "meta", text: "Volläufe unter trials/; Suche unter search.csv" }),
    ])
  );

  const [res, dataRes] = await Promise.all([fetch("/api/reports"), fetch("/api/datasets")]);
  if (!res.ok) throw new Error(await res.text());
  if (!dataRes.ok) throw new Error(await dataRes.text());
  let reports = (await res.json()).reports;
  const targets = (await dataRes.json()).targets || [];
  if (!reports.length) {
    root.appendChild(
      el("div", {
        className: "msg warn",
        text: "Keine Berichte unter out/. Zuerst einen Lauf starten.",
      })
    );
    return;
  }

  const controls = el("div", { className: "controls" });
  const select = el("select");
  for (const report of reports) {
    const label = report.archived ? `${report.id} (Archiv)` : report.id;
    select.appendChild(el("option", { value: report.id, text: label }));
  }
  const linkHost = el("div", { className: "report-links" });
  controls.append(
    el("div", { className: "control report-select" }, [el("label", { text: "Bericht" }), select]),
    linkHost
  );
  root.appendChild(controls);

  const stats = el("div", { className: "stats" });
  const statNodes = {};
  for (const [key, label] of [
    ["ari", "ARI"],
    ["nmi", "NMI"],
    ["purity", "Purity"],
    ["elapsed", "Laufzeit"],
    ["trial", "Trial"],
  ]) {
    const value = el("div", { className: "value", text: "–" });
    statNodes[key] = value;
    stats.appendChild(el("div", { className: "stat" }, [el("div", { className: "label", text: label }), value]));
  }
  root.appendChild(stats);

  const canvas = el("canvas");
  const activeBarBtn = el("button", { type: "button", className: "chart-toggle", text: "Balken" });
  const activeBoxBtn = el("button", { type: "button", className: "chart-toggle", text: "Boxplot" });
  const chartWrap = el("div", { className: "chart-wrap" }, [
    el("div", { className: "chart-head" }, [
      el("h3", { text: "Aktiver Lauf — ARI / NMI / Purity" }),
      el("div", { className: "chart-toggle-row" }, [activeBarBtn, activeBoxBtn]),
    ]),
    el("div", { className: "plot" }, [canvas]),
  ]);
  root.appendChild(chartWrap);
  const fileTable = el("div", { className: "table-wrap" });
  fileTable.hidden = true;
  root.appendChild(fileTable);

  const einzelHost = el("div", { className: "table-wrap" });
  root.appendChild(einzelHost);

  const searchCanvas = el("canvas");
  const searchBarBtn = el("button", { type: "button", className: "chart-toggle", text: "Balken" });
  const searchBoxBtn = el("button", { type: "button", className: "chart-toggle", text: "Boxplot" });
  const searchMetricBtns = ["ari", "nmi", "purity"].map((key) => {
    const btn = el("button", { type: "button", className: "chart-toggle", text: key.toUpperCase() });
    btn.dataset.metric = key;
    return btn;
  });
  const searchWrap = el("div", { className: "chart-wrap" }, [
    el("div", { className: "chart-head" }, [
      el("h3", { text: "Suche" }),
      el("div", { className: "chart-toggle-row" }, [
        el("div", { className: "chart-toggle-group" }, searchMetricBtns),
        el("div", { className: "chart-toggle-group" }, [searchBarBtn, searchBoxBtn]),
      ]),
    ]),
    el("div", { className: "plot" }, [searchCanvas]),
  ]);
  root.appendChild(searchWrap);
  const searchTable = el("div", { className: "table-wrap" });
  root.appendChild(searchTable);

  root.appendChild(el("h3", { text: "Kommando" }));
  const preview = el("pre", { className: "terminal", text: "Noch kein Lauf aus dieser Ansicht." });
  root.appendChild(preview);
  logDock = mountLogDock(root);

  let vizBusy = false;
  let savedRunSeq = null;
  let trialIndex = new Map();

  function paintActive() {
    destroyChart(chart);
    chart = null;
    activeBarBtn.classList.toggle("active", activeView === "bar");
    activeBoxBtn.classList.toggle("active", activeView === "box");
    if (!activePlot) return;
    const ctx = canvas.getContext("2d");
    if (activeView === "box") {
      chart = boxChart(ctx, { labels: activePlot.labels, datasets: activePlot.boxes, yTitle: "Score" });
    } else {
      chart = barChart(ctx, { labels: activePlot.labels, datasets: activePlot.bars, yTitle: "Score" });
    }
  }
  activeBarBtn.addEventListener("click", () => {
    activeView = "bar";
    paintActive();
  });
  activeBoxBtn.addEventListener("click", () => {
    activeView = "box";
    paintActive();
  });

  function elapsedForDisplay(_rowOrReport, elapsed) {
    if (elapsed == null || elapsed === "") return null;
    const n = Number(elapsed);
    return Number.isFinite(n) ? n : null;
  }

  function paintSearch() {
    destroyChart(searchChart);
    searchChart = null;
    searchBarBtn.classList.toggle("active", searchView === "bar");
    searchBoxBtn.classList.toggle("active", searchView === "box");
    for (const btn of searchMetricBtns) btn.classList.toggle("active", btn.dataset.metric === searchMetric);
    if (!searchPlot) return;
    const ctx = searchCanvas.getContext("2d");
    const bars = searchPlot.bars.filter((ds) => ds.key === searchMetric);
    const boxes = searchPlot.boxes.filter((ds) => ds.key === searchMetric);
    if (searchView === "box") {
      searchChart = boxChart(ctx, { labels: searchPlot.labels, datasets: boxes, yTitle: "Score" });
    } else {
      searchChart = barChart(ctx, { labels: searchPlot.labels, datasets: bars, yTitle: "Score" });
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
      searchMetric = btn.dataset.metric;
      paintSearch();
    });
  }

  function setKpis({ ari, nmi, purity, elapsed, elapsedMin, elapsedMax, trial, spans, vizSeed }) {
    const span = spans || {};
    fillScore(statNodes.ari, ari, span.ari?.min, span.ari?.max);
    fillScore(statNodes.nmi, nmi, span.nmi?.min, span.nmi?.max);
    fillScore(statNodes.purity, purity, span.purity?.min, span.purity?.max);
    const showElapsed = elapsed != null && Number.isFinite(Number(elapsed));
    if (showElapsed) {
      statNodes.elapsed.replaceChildren(elapsedNode(elapsed, elapsedMin, elapsedMax));
      statNodes.elapsed.parentElement.title = "";
    } else {
      statNodes.elapsed.textContent = "";
      statNodes.elapsed.parentElement.title = "";
    }
    const trialText = trial == null || trial === "" ? "–" : String(trial);
    statNodes.trial.replaceChildren(document.createTextNode(trialText));
    if (vizSeed != null && vizSeed !== "") {
      statNodes.trial.appendChild(el("span", { className: "spread", text: `viz ${vizSeed}` }));
    }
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

  async function show(id) {
    const report = reports.find((r) => r.id === id) || reports[0];
    indexTrials(report);
    fillReportLinks(linkHost, report, null);
    loadReportLog(report.id);

    const hasActive = Boolean(report.summary);
    const einzelRows = (report.trials || []).filter((row) => row.kind === "einzel");
    const hasSearch = Boolean(report.search);
    stats.hidden = !(hasActive || einzelRows.length || hasSearch);
    chartWrap.hidden = !hasActive;
    fileTable.hidden = true;
    fileTable.replaceChildren();
    searchWrap.hidden = !hasSearch;
    searchTable.hidden = !hasSearch;
    destroyChart(chart);
    destroyChart(searchChart);
    chart = null;
    searchChart = null;
    searchPlot = null;
    activePlot = null;
    clearKpis();

    if (hasActive) {
      const { rows } = await loadCsv(`/${report.summary}`);
      renderSummaryFileScores(fileTable, rows);
      const labels = rows.map((row) => stem(String(row.file || "")));
      activePlot = scorePlot(
        labels,
        ["ari", "nmi", "purity"].map((name) => rows.map((row) => Number(row[name]))),
        ["ari", "nmi", "purity"].map(() => rows.map(() => null))
      );
      paintActive();
      const fileCount = rows.length;
      fillReportLinks(linkHost, report, fileCount);
      const kpi = await loadTrialKpi(report.summary);
      const vizOnly = kpi && Number(kpi.n_repeats) === 0;
      if (kpi && !vizOnly) {
        setKpis({
          ari: kpi.median_ari,
          nmi: kpi.median_nmi,
          purity: kpi.median_purity,
          spans: {
            ari: { min: kpi.min_ari, max: kpi.max_ari },
            nmi: { min: kpi.min_nmi, max: kpi.max_nmi },
            purity: { min: kpi.min_purity, max: kpi.max_purity },
          },
          elapsed: kpi.elapsed_s,
          elapsedMin: kpi.elapsed_min,
          elapsedMax: kpi.elapsed_max,
          trial: report.active_trial,
          vizSeed: kpi.viz_seed,
        });
      } else if (!vizOnly) {
        const mean = (key) =>
          rows.length ? rows.reduce((sum, row) => sum + Number(row[key] || 0), 0) / rows.length : 0;
        const elapsedVals = rows
          .map((row) => Number(row.elapsed_s))
          .filter((n) => Number.isFinite(n));
        setKpis({
          ari: mean("ari"),
          nmi: mean("nmi"),
          purity: mean("purity"),
          elapsed: elapsedVals.length
            ? elapsedVals.reduce((a, b) => a + b, 0) / elapsedVals.length
            : null,
          elapsedMin: elapsedVals.length ? Math.min(...elapsedVals) : null,
          elapsedMax: elapsedVals.length ? Math.max(...elapsedVals) : null,
          trial: report.active_trial,
        });
      }
    }

    einzelHost.hidden = einzelRows.length === 0;
    einzelHost.replaceChildren(einzelRows.length ? pagedTrials(einzelRows, report, { kind: "einzel" }) : []);

    if (hasSearch) {
      const { rows } = await loadCsv(`/${report.search}`);
      const labels = rows.map((row) => String(row.trial));
      const scoreOf = (row, medianKey, meanKey) => {
        const median = row[medianKey];
        return Number(median != null && median !== "" ? median : row[meanKey]);
      };
      const detailRows = await loadSearchDetail(report.search);
      const boxes = boxStatsFromDetails(detailRows);
      searchPlot = {
        labels,
        bars: [
          { key: "ari", label: "Median ARI", data: rows.map((row) => scoreOf(row, "median_ari", "mean_ari")), color: "#5b9fd4" },
          { key: "nmi", label: "Median NMI", data: rows.map((row) => scoreOf(row, "median_nmi", "mean_nmi")), color: "#5cad7a" },
          { key: "purity", label: "Median Purity", data: rows.map((row) => scoreOf(row, "median_purity", "mean_purity")), color: "#d4a05b" },
        ],
        boxes: ["ari", "nmi", "purity"].map((name, index) => ({
          key: name,
          label: name.toUpperCase(),
          color: ["#5b9fd4", "#5cad7a", "#d4a05b"][index],
          data: rows.map((row) => {
            const stat = boxes.get(String(row.trial))?.[name];
            return stat ? stat.max : scoreOf(row, `median_${name}`, `mean_${name}`);
          }),
          box: rows.map((row) => boxes.get(String(row.trial))?.[name] || null),
        })),
      };
      paintSearch();
      const fileBuckets = bucketsForTrial(detailRows, report.active_trial);
      if (!hasActive) renderFileScores(fileTable, fileBuckets);
      if (fileBuckets.size) {
        if (!hasActive) {
          const files = [...fileBuckets.keys()];
          activePlot = scorePlot(
            files.map((file) => stem(file)),
            ["ari", "nmi", "purity"].map((name) => files.map((file) => medianOf(fileBuckets.get(file)[name]))),
            ["ari", "nmi", "purity"].map((name) => files.map((file) => fiveNumber(fileBuckets.get(file)[name])))
          );
          chartWrap.hidden = false;
          paintActive();
          fillReportLinks(linkHost, report, files.length);
        } else if (activePlot) {
          const byStem = new Map([...fileBuckets.entries()].map(([file, bucket]) => [stem(file), bucket]));
          activePlot = scorePlot(
            activePlot.labels,
            activePlot.bars.map((ds) => ds.data),
            ["ari", "nmi", "purity"].map((name) =>
              activePlot.labels.map((label) => fiveNumber(byStem.get(label)?.[name] || []))
            )
          );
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
        "median_ari",
        "min_ari",
        "max_ari",
        "median_nmi",
        "min_nmi",
        "max_nmi",
        "median_purity",
        "min_purity",
        "max_purity",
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
      const elapsedByTrial = await loadSearchElapsedSpans(report.search);
      for (const row of merged) {
        const span = elapsedByTrial.get(String(row.trial));
        if (!span) continue;
        row.elapsed_min = span.min;
        row.elapsed_max = span.max;
      }
      searchTable.replaceChildren(pagedTrials(merged, report, { kind: "search" }));
      if (report.active_trial) {
        const active = merged.find((row) => String(row.trial) === String(report.active_trial));
        if (active) {
          const ari = metricValue(active, "ari");
          const nmi = metricValue(active, "nmi");
          const purity = metricValue(active, "purity");
          const folderKpi = active.summary ? await loadTrialKpi(active.summary) : null;
          if (!report.summary && active.n_files != null && active.n_files !== "") {
            fillReportLinks(linkHost, report, Number(active.n_files));
          }
          setKpis({
            ari: ari.value,
            nmi: nmi.value,
            purity: purity.value,
            spans: { ari, nmi, purity },
            elapsed: elapsedForDisplay(active, active.elapsed_s),
            elapsedMin: active.elapsed_min,
            elapsedMax: active.elapsed_max,
            trial: active.trial,
            vizSeed: folderKpi?.viz_seed || active.viz_seed,
          });
        }
      }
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
      title: active ? "Aktiver Lauf" : "Als aktiven Lauf setzen",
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
      className: "linkish danger",
      title: "Trial-Ordner löschen",
      text: "Löschen",
    });
    btn.addEventListener("click", async () => {
      if (vizBusy) return;
      if (!window.confirm(`Trial ${row.trial} wirklich löschen?`)) return;
      vizBusy = true;
      try {
        const resDel = await fetch("/api/trial/delete", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ report_id: report.id, trial: String(row.trial) }),
        });
        const body = await resDel.json().catch(() => ({}));
        if (!resDel.ok) {
          say(body.error || "Löschen fehlgeschlagen.", "warn");
          return;
        }
        reports = await reloadReports(select, reports, select.value);
        await say(`Trial ${row.trial} gelöscht.`);
        await show(select.value);
      } finally {
        vizBusy = false;
      }
    });
    return btn;
  }

  function runCell(report, row) {
    if (report.archived) return el("span", { className: "missing", text: "Archiv" });
    const host = el("div", { className: "row-actions" });
    const viz = trialRecord(row.trial);
    const btn = el("button", {
      type: "button",
      className: "icon-btn",
      title: "Visualisieren",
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
    host.append(btn, deleteCell(report, row));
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

  function runTable(rows, report, { kind }) {
    const table = el("table", { className: "data" });
    const head = el("tr");
    const cols = [
      ["", "star"],
      ["", "toggle"],
      ["trial", "num"],
      ["k", "num"],
      ["x", "num"],
      ["t", "num"],
      ["chi", "num"],
      ["zeta", "num"],
      ["rho", "num"],
      ["rate", "num"],
      ["ARI", "num"],
      ["NMI", "num"],
      ["purity", "num"],
      ["Zeit", "num"],
      ["Viz", "run"],
    ];
    for (const [label, cls] of cols) {
      head.appendChild(el("th", { className: cls, text: label }));
    }
    table.appendChild(el("thead", {}, [head]));
    const body = el("tbody");
    const colSpan = cols.length;
    for (const row of rows) {
      const ari = metricValue(row, "ari");
      const nmi = metricValue(row, "nmi");
      const purity = metricValue(row, "purity");
      const detail = detailRow(row, report, colSpan);
      const toggle = el("button", {
        type: "button",
        className: "row-toggle",
        title: "Parameter",
        text: "▸",
      });
      const tr = el("tr", {}, [
        el("td", { className: "star" }, [starCell(report, row)]),
        el("td", { className: "toggle" }, [toggle]),
        el("td", { className: "num", text: String(row.trial) }),
        el("td", { className: "num", text: String(row.k ?? "") }),
        el("td", { className: "num", text: String(row.x ?? "") }),
        el("td", { className: "num", text: fmt(row.t) }),
        el("td", { className: "num", text: fmt(row.chi) }),
        el("td", { className: "num", text: fmt(row.zeta) }),
        el("td", { className: "num", text: fmt(row.rho) }),
        el("td", { className: "num", text: fmt(row.target_sampling_rate) }),
        el("td", { className: "num" }, [scoreNode(ari.value, ari.min, ari.max)]),
        el("td", { className: "num" }, [scoreNode(nmi.value, nmi.min, nmi.max)]),
        el("td", { className: "num" }, [scoreNode(purity.value, purity.min, purity.max)]),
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
    const pages = Math.max(1, Math.ceil(rows.length / PAGE_SIZE));
    function render() {
      const start = page * PAGE_SIZE;
      const slice = rows.slice(start, start + PAGE_SIZE);
      const parts = [runTable(slice, report, opts)];
      if (rows.length > PAGE_SIZE) {
        const prev = el("button", { type: "button", text: "zurück" });
        const next = el("button", { type: "button", text: "weiter" });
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
      reports = await reloadReports(select, reports, select.value);
      await say(`Trial ${row.trial} ist jetzt der aktive Lauf.`);
      await show(select.value);
    } finally {
      vizBusy = false;
    }
  }

  async function visualize(report, row, { activate }) {
    if (vizBusy) return;
    const targetId = targetIdFor(report.id, targets);
    const target = targets.find((item) => item.id === targetId);
    if (!target) {
      say("Kein Datensatz zu diesem Bericht.", "warn");
      return;
    }
    vizBusy = true;
    say(`Trial ${row.trial} läuft …`);
    try {
      reports = await reloadReports(select, reports, select.value);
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
      reports = await reloadReports(select, reports, select.value);
      await say(
        activate
          ? `Trial ${row.trial} ist jetzt der aktive Lauf.`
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

  select.addEventListener("change", () => {
    persistResultsReport(select.value);
    show(select.value).catch((err) => {
      preview.textContent = String(err);
    });
  });
  const remembered = await loadResultsReport();
  const preferred =
    (remembered && reports.find((report) => report.id === remembered)) ||
    reports.find((report) => !report.archived) ||
    reports[0];
  select.value = preferred.id;
  await show(select.value);

  fetch("/api/run")
    .then((r) => (r.ok ? r.json() : null))
    .then((body) => {
      if (body && (body.running || body.commands?.length || body.log)) applyRunStatus(body);
      if (body?.running) startPolling();
    })
    .catch(() => {});
}

function fillReportLinks(host, report, fileCount) {
  const links = [
    fileLink(report.index, "index.html", "kein aktiver index.html"),
    fileLink(report.search_html, "search.html", "kein search.html"),
  ];
  const scatters = report.scatters || [];
  if (!scatters.length) links.push(el("span", { className: "missing", text: "kein Scatter" }));
  for (const path of scatters) {
    links.push(el("a", { href: `/${path}`, text: path.split("/").pop() || path, target: "_blank" }));
  }
  if (report.archived) links.unshift(el("span", { className: "missing", text: "Archiv" }));
  const n = Number(fileCount);
  if (Number.isFinite(n)) {
    links.unshift(el("span", { className: "missing", text: n === 1 ? "1 Datei" : `${n} Dateien` }));
  }
  host.replaceChildren(...links);
}

function fileLink(path, ready, missing) {
  if (!path) return el("span", { className: "missing", text: missing });
  return el("a", { href: `/${path}`, text: ready, target: "_blank" });
}

function targetIdFor(reportId, targets) {
  const base = String(reportId).replace(/^archive\//, "").replace(/\/(eval|search)\/[^/]+$/, "");
  const ids = new Set(targets.map((item) => item.id));
  if (ids.has(base)) return base;
  if (ids.has(`${base}.arff`)) return `${base}.arff`;
  return null;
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
      value: String(row[key] ?? fallback[key] ?? ""),
      lo: "",
      hi: "",
      log: false,
    };
  }
  return {
    targets: [targetId],
    search: "off",
    out_dir: "out",
    seed: String(meta.seed ?? "0"),
    n_repeats: "1",
    viz_only: true,
    window: String(meta.window ?? "1000"),
    score_offset: String(meta.score_offset ?? "0"),
    chunk_size: String(meta.chunk_size ?? "16"),
    batch_mode: meta.batch_mode || "parallel",
    ratio_agg: meta.ratio_agg || "geometric-mean",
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
    overwrite: false,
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
    if (body.stopped) return { ok: false, message: "Lauf abgebrochen." };
    if (body.exit_code === 0) return { ok: true };
    return { ok: false, message: `Lauf beendet (Exit ${body.exit_code}).` };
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

async function reloadReports(select, previous, preferId) {
  const res = await fetch("/api/reports");
  if (!res.ok) return previous;
  const next = (await res.json()).reports;
  const keep = next.some((item) => item.id === preferId) ? preferId : select.value;
  select.replaceChildren();
  for (const report of next) {
    const label = report.archived ? `${report.id} (Archiv)` : report.id;
    select.appendChild(el("option", { value: report.id, text: label }));
  }
  if (keep) select.value = keep;
  return next;
}

function stem(file) {
  const base = file.split("/").pop() || file;
  return base.replace(/\.arff$/, "");
}

function metricValue(row, name) {
  const median = row[`median_${name}`];
  const mean = row[`mean_${name}`];
  const plain = row[name];
  const value = median != null && median !== "" ? median : mean != null && mean !== "" ? mean : plain;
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

const METRIC_COLORS = { ari: "#5b9fd4", nmi: "#5cad7a", purity: "#d4a05b" };

function scorePlot(labels, samples, stats) {
  const names = ["ari", "nmi", "purity"];
  return {
    labels,
    bars: names.map((name, index) => ({
      label: name.toUpperCase(),
      color: METRIC_COLORS[name],
      data: samples[index],
    })),
    boxes: names.map((name, index) => ({
      label: name.toUpperCase(),
      color: METRIC_COLORS[name],
      data: labels.map((_, point) => {
        const stat = stats[index][point];
        const sample = samples[index][point];
        return stat ? stat.max : sample;
      }),
      box: stats[index],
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
      byFile.set(file, { ari: [], nmi: [], purity: [], outlier_roc_auc: [], outlier_ap: [] });
    }
    const bucket = byFile.get(file);
    for (const key of ["ari", "nmi", "purity", "outlier_roc_auc", "outlier_ap"]) {
      const n = Number(row[key]);
      if (Number.isFinite(n)) bucket[key].push(n);
    }
  }
  return byFile;
}

function renderSummaryFileScores(host, rows) {
  const buckets = new Map();
  for (const row of rows) {
    const file = String(row.file || "");
    buckets.set(file, {
      outlier_roc_auc: finiteList(row.outlier_roc_auc),
      outlier_ap: finiteList(row.outlier_ap),
    });
  }
  renderFileScores(host, buckets);
}

function finiteList(value) {
  const n = Number(value);
  return Number.isFinite(n) ? [n] : [];
}

function renderFileScores(host, fileBuckets) {
  if (!fileBuckets.size) {
    host.hidden = true;
    host.replaceChildren();
    return;
  }
  host.hidden = false;
  const table = el("table", { className: "data" });
  const head = el("tr");
  for (const [label, cls] of [
    ["Datei", ""],
    ["ROC AUC", "num"],
    ["AP", "num"],
  ]) {
    head.appendChild(el("th", { className: cls, text: label }));
  }
  table.appendChild(el("thead", {}, [head]));
  const body = el("tbody");
  for (const [file, bucket] of fileBuckets) {
    body.appendChild(
      el("tr", {}, [
        el("td", { text: stem(file) }),
        el("td", { className: "num" }, [scoreNode(medianOf(bucket.outlier_roc_auc), null, null)]),
        el("td", { className: "num" }, [scoreNode(medianOf(bucket.outlier_ap), null, null)]),
      ])
    );
  }
  table.appendChild(body);
  host.replaceChildren(table);
}

function medianOf(values) {
  if (!values.length) return null;
  const xs = values.slice().sort((a, b) => a - b);
  const mid = Math.floor(xs.length / 2);
  return xs.length % 2 ? xs[mid] : (xs[mid - 1] + xs[mid]) / 2;
}

async function loadSearchDetail(searchPath) {
  if (!searchPath) return [];
  const detailPath = String(searchPath).replace(/search\.csv$/, "search_detail.csv");
  try {
    return (await loadCsv(`/${detailPath}`)).rows;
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

function fiveNumber(values) {
  if (values.length < 2) return null;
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
    if (!seeds.has(seed)) seeds.set(seed, { ari: [], nmi: [], purity: [] });
    const bucket = seeds.get(seed);
    for (const key of ["ari", "nmi", "purity"]) {
      const n = Number(row[key]);
      if (Number.isFinite(n)) bucket[key].push(n);
    }
  }
  const out = new Map();
  for (const [trial, seeds] of byTrial) {
    const means = { ari: [], nmi: [], purity: [] };
    for (const bucket of seeds.values()) {
      for (const key of ["ari", "nmi", "purity"]) {
        if (!bucket[key].length) continue;
        means[key].push(bucket[key].reduce((sum, value) => sum + value, 0) / bucket[key].length);
      }
    }
    out.set(trial, {
      ari: fiveNumber(means.ari),
      nmi: fiveNumber(means.nmi),
      purity: fiveNumber(means.purity),
    });
  }
  return out;
}

async function loadSearchElapsedSpans(searchPath) {
  const out = new Map();
  if (!searchPath) return out;
  const detailPath = String(searchPath).replace(/search\.csv$/, "search_detail.csv");
  let rows = [];
  try {
    rows = (await loadCsv(`/${detailPath}`)).rows;
  } catch {
    return out;
  }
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
  if (Number.isFinite(lo) && Number.isFinite(hi) && lo.toFixed(4) !== hi.toFixed(4)) {
    wrap.appendChild(el("span", { className: "spread", text: `${lo.toFixed(4)}–${hi.toFixed(4)}` }));
  }
  return wrap;
}

function fillScore(node, value, min, max) {
  node.replaceChildren(scoreNode(value, min, max));
}

async function loadTrialKpi(summaryPath) {
  if (!summaryPath || !String(summaryPath).endsWith("summary.csv")) return null;
  const kpiPath = String(summaryPath).replace(/summary\.csv$/, "kpi.csv");
  try {
    const { rows } = await loadCsv(`/${kpiPath}`);
    return rows[0] || null;
  } catch {
    return null;
  }
}

function fmt(value) {
  const n = Number(value);
  return Number.isFinite(n) ? n.toFixed(4) : String(value ?? "");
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
