import { barChart, destroyChart, el } from "../charts.js";
import { loadCsv } from "../csv.js";

let chart = null;
let searchChart = null;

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
];

const DETAIL_KEYS = [
  ["neutral_ratio", "neutral"],
  ["max_weight", "max_w"],
  ["e", "e"],
  ["batch_mode", "batch"],
  ["chunk_size", "chunk"],
  ["weighted_sampling", "w_samp"],
  ["weighted_observe", "w_obs"],
  ["ratio_agg", "ratio"],
  ["reverse_warmup", "rev_warm"],
];

export async function mount(root) {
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
  const status = el("div", { className: "msg info", text: "" });
  status.hidden = true;
  root.appendChild(status);

  const stats = el("div", { className: "stats" });
  const statNodes = {};
  for (const [key, label] of [
    ["files", "Dateien"],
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
  const chartWrap = el("div", { className: "chart-wrap" }, [
    el("h3", { text: "Aktiver Lauf — ARI / NMI / Purity" }),
    canvas,
  ]);
  root.appendChild(chartWrap);
  const tableHost = el("div", { className: "table-wrap" });
  root.appendChild(tableHost);

  const einzelHost = el("div", { className: "table-wrap" });
  root.appendChild(el("h3", { className: "section-title", text: "Einzellläufe" }));
  root.appendChild(einzelHost);

  const searchCanvas = el("canvas");
  const searchWrap = el("div", { className: "chart-wrap" }, [
    el("h3", { text: "Suche" }),
    searchCanvas,
  ]);
  root.appendChild(searchWrap);
  const searchTable = el("div", { className: "table-wrap" });
  root.appendChild(searchTable);

  root.appendChild(el("h3", { text: "Kommando" }));
  const preview = el("pre", { className: "terminal", text: "Noch kein Lauf aus dieser Ansicht." });
  root.appendChild(preview);
  root.appendChild(el("h3", { text: "Protokoll" }));
  const log = el("pre", { className: "terminal", text: "" });
  root.appendChild(log);

  let vizBusy = false;
  let pollTimer = null;
  let trialIndex = new Map();

  function hasScatter(rowOrReport) {
    const scatters = rowOrReport?.scatters;
    return Array.isArray(scatters) && scatters.length > 0;
  }

  /**
   * Laufzeit anzeigen:
   * - Suche: immer (Messung ohne Scatter)
   * - Einzellauf/Materialisierung: nur wenn kein Scatter-Artefakt
   */
  function elapsedForDisplay(rowOrReport, elapsed) {
    if (rowOrReport?.kind !== "search" && hasScatter(rowOrReport)) return null;
    if (elapsed == null || elapsed === "") return null;
    const n = Number(elapsed);
    return Number.isFinite(n) ? n : null;
  }

  function setKpis({ files, ari, nmi, purity, elapsed, trial, withScatter }) {
    statNodes.files.textContent = files == null ? "–" : String(files);
    statNodes.ari.textContent = ari == null ? "–" : Number(ari).toFixed(4);
    statNodes.nmi.textContent = nmi == null ? "–" : Number(nmi).toFixed(4);
    statNodes.purity.textContent = purity == null ? "–" : Number(purity).toFixed(4);
    const showElapsed = !withScatter && elapsed != null;
    statNodes.elapsed.textContent = showElapsed ? fmtElapsed(elapsed) : "";
    statNodes.elapsed.parentElement.title = withScatter
      ? "Laufzeit nur ohne Scatter aussagekräftig"
      : "";
    statNodes.trial.textContent = trial == null || trial === "" ? "–" : String(trial);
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
    fillReportLinks(linkHost, report);

    const hasActive = Boolean(report.summary);
    const einzelRows = (report.trials || []).filter((row) => row.kind === "einzel");
    const hasSearch = Boolean(report.search);
    stats.hidden = !(hasActive || einzelRows.length || hasSearch);
    chartWrap.hidden = !hasActive;
    tableHost.hidden = !hasActive;
    searchWrap.hidden = !hasSearch;
    searchTable.hidden = !hasSearch;
    destroyChart(chart);
    destroyChart(searchChart);
    chart = null;
    searchChart = null;
    clearKpis();

    if (hasActive) {
      const { rows } = await loadCsv(`/${report.summary}`);
      const labels = rows.map((row) => stem(String(row.file || "")));
      chart = barChart(canvas.getContext("2d"), {
        labels,
        yTitle: "Score",
        datasets: [
          { label: "ARI", data: rows.map((row) => Number(row.ari)), color: "#5b9fd4" },
          { label: "NMI", data: rows.map((row) => Number(row.nmi)), color: "#5cad7a" },
          { label: "Purity", data: rows.map((row) => Number(row.purity)), color: "#d4a05b" },
        ],
      });
      const withScatter = hasScatter(report);
      tableHost.replaceChildren(evalTable(rows, { showElapsed: !withScatter }));
      const mean = (key) =>
        rows.length ? rows.reduce((sum, row) => sum + Number(row[key] || 0), 0) / rows.length : 0;
      const elapsedVals = rows
        .map((row) => Number(row.elapsed_s))
        .filter((n) => Number.isFinite(n));
      setKpis({
        files: rows.length,
        ari: mean("ari"),
        nmi: mean("nmi"),
        purity: mean("purity"),
        elapsed: withScatter || !elapsedVals.length ? null : elapsedVals.reduce((a, b) => a + b, 0),
        trial: report.active_trial,
        withScatter,
      });
    }

    einzelHost.replaceChildren(
      einzelRows.length
        ? runTable(einzelRows, report, { kind: "einzel" })
        : el("div", { className: "msg info", text: "Keine Einzellläufe unter trials/trial-e*." })
    );

    if (hasSearch) {
      const { rows } = await loadCsv(`/${report.search}`);
      const labels = rows.map((row) => String(row.trial));
      searchChart = barChart(searchCanvas.getContext("2d"), {
        labels,
        yTitle: "Score",
        datasets: [
          { label: "mean ARI", data: rows.map((row) => Number(row.mean_ari)), color: "#5b9fd4" },
          { label: "mean NMI", data: rows.map((row) => Number(row.mean_nmi)), color: "#5cad7a" },
          { label: "mean Purity", data: rows.map((row) => Number(row.mean_purity)), color: "#d4a05b" },
        ],
      });
      const merged = rows.map((row) => {
        const folder = trialRecord(row.trial);
        if (!folder) return { ...row, kind: "search" };
        return {
          ...row,
          ...folder,
          trial: row.trial,
          kind: "search",
          // Behalte Search-Zeit (ohne Scatter), nicht die langsamere Materialisierungs-Zeit.
          elapsed_s: row.elapsed_s,
        };
      });
      searchTable.replaceChildren(runTable(merged, report, { kind: "search" }));
      if (!hasActive && report.active_trial) {
        const active = merged.find((row) => String(row.trial) === String(report.active_trial));
        if (active) {
          const withScatter = hasScatter(active);
          setKpis({
            files: active.n_files,
            ari: active.mean_ari,
            nmi: active.mean_nmi,
            purity: active.mean_purity,
            elapsed: elapsedForDisplay(active, active.elapsed_s),
            trial: active.trial,
            withScatter,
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
    const hasFolder = Boolean(trialRecord(row.trial)?.summary);
    const btn = el("button", {
      type: "button",
      className: `star-btn${active ? " active" : ""}`,
      title: active
        ? "Aktiver Lauf"
        : hasFolder
          ? "Als aktiven Lauf setzen"
          : "Mit Scatter starten und als aktiv setzen",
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
          status.hidden = false;
          status.className = "msg warn";
          status.textContent = body.error || "Löschen fehlgeschlagen.";
          return;
        }
        reports = await reloadReports(select, reports, select.value);
        status.hidden = false;
        status.className = "msg info";
        status.textContent = `Trial ${row.trial} gelöscht.`;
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
    if (viz?.index || (viz?.scatters && viz.scatters.length)) {
      host.appendChild(openVizLink(viz));
    } else if (row.kind === "search") {
      const link = el("a", { href: "#", text: "Scatter" });
      link.title = "Trial mit Scatter materialisieren (setzt nicht den aktiven Lauf)";
      link.addEventListener("click", (event) => {
        event.preventDefault();
        if (vizBusy) return;
        link.textContent = "läuft …";
        visualize(report, row, { activate: false }).finally(() => {
          /* refreshed in visualize */
        });
      });
      host.appendChild(link);
    }
    host.appendChild(deleteCell(report, row));
    return host;
  }

  function toggleDetail(tr, detailTr) {
    const open = !detailTr.hidden;
    detailTr.hidden = open;
    tr.classList.toggle("expanded", !open);
  }

  function detailRow(row, report, colSpan) {
    const bits = [];
    for (const [key, label] of DETAIL_KEYS) {
      const val = row[key];
      if (val == null || val === "") continue;
      bits.push(`${label}=${val}`);
    }
    const meta = report.replay || {};
    for (const [key, label] of [
      ["seed", "seed"],
      ["window", "window"],
      ["score_offset", "score_offset"],
    ]) {
      if (meta[key] != null && meta[key] !== "") bits.push(`${label}=${meta[key]}`);
    }
    const tr = el("tr", { className: "trial-detail" });
    tr.hidden = true;
    tr.appendChild(
      el("td", {
        colSpan,
        className: "detail",
        text: bits.length ? bits.join(" · ") : "Keine Zusatzparameter.",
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
      ["Lauf", "run"],
    ];
    for (const [label, cls] of cols) {
      head.appendChild(el("th", { className: cls, text: label }));
    }
    table.appendChild(el("thead", {}, [head]));
    const body = el("tbody");
    const colSpan = cols.length;
    for (const row of rows) {
      const ari = row.mean_ari ?? row.ari;
      const nmi = row.mean_nmi ?? row.nmi;
      const purity = row.mean_purity ?? row.purity;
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
        el("td", { className: "num", text: fmt(ari) }),
        el("td", { className: "num", text: fmt(nmi) }),
        el("td", { className: "num", text: fmt(purity) }),
        el("td", {
          className: "num",
          text: (() => {
            const v = elapsedForDisplay(row, row.elapsed_s);
            return v == null ? "" : fmtElapsed(v);
          })(),
          title:
            row.kind !== "search" && hasScatter(row)
              ? "Laufzeit nur ohne Scatter aussagekräftig"
              : "",
        }),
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

  function stopPolling() {
    if (pollTimer != null) {
      window.clearInterval(pollTimer);
      pollTimer = null;
    }
  }

  function applyRunStatus(body) {
    if (body.commands && body.commands.length) {
      preview.textContent = body.commands.join("\n");
    }
    log.textContent = body.log || "";
    log.scrollTop = log.scrollHeight;
  }

  function startPolling() {
    stopPolling();
    pollTimer = window.setInterval(() => {
      fetch("/api/run")
        .then((r) => (r.ok ? r.json() : null))
        .then((body) => {
          if (body) applyRunStatus(body);
        })
        .catch(() => {});
    }, 1000);
  }

  async function activateTrial(report, row) {
    const folder = trialRecord(row.trial);
    if (folder?.summary) {
      vizBusy = true;
      status.hidden = false;
      status.className = "msg info";
      status.textContent = `Trial ${row.trial} wird aktiv …`;
      try {
        const mark = await fetch("/api/active-trial", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ report_id: report.id, trial: String(row.trial) }),
        });
        const errBody = await mark.json().catch(() => ({}));
        if (!mark.ok) {
          status.className = "msg warn";
          status.textContent = errBody.error || "Aktiv setzen fehlgeschlagen.";
          return;
        }
        reports = await reloadReports(select, reports, select.value);
        status.textContent = `Trial ${row.trial} ist jetzt der aktive Lauf.`;
        await show(select.value);
      } finally {
        vizBusy = false;
      }
      return;
    }
    await visualize(report, row, { activate: true });
  }

  async function visualize(report, row, { activate }) {
    if (vizBusy) return;
    const targetId = targetIdFor(report.id, targets);
    const target = targets.find((item) => item.id === targetId);
    if (!target) {
      status.hidden = false;
      status.className = "msg warn";
      status.textContent = "Kein Datensatz zu diesem Bericht.";
      return;
    }
    vizBusy = true;
    status.hidden = false;
    status.className = "msg info";
    status.textContent = `Trial ${row.trial} läuft …`;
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
        status.className = "msg warn";
        status.textContent = payload.error || `Start fehlgeschlagen (HTTP ${resRun.status}).`;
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
        status.className = "msg warn";
        status.textContent = done.message;
        await show(select.value);
        return;
      }
      reports = await reloadReports(select, reports, select.value);
      status.className = "msg info";
      status.textContent = activate
        ? `Trial ${row.trial} ist jetzt der aktive Lauf.`
        : `Trial ${row.trial} (Scatter) ist fertig.`;
      await show(select.value);
    } catch (err) {
      status.className = "msg warn";
      status.textContent = String(err);
      stopPolling();
      await show(select.value);
    } finally {
      vizBusy = false;
    }
  }

  select.addEventListener("change", () => {
    persistResultsReport(select.value);
    show(select.value).catch((err) => {
      tableHost.replaceChildren(el("div", { className: "msg warn", text: String(err) }));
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

function fillReportLinks(host, report) {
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
  if (report.active_trial) {
    links.unshift(el("span", { className: "missing", text: `aktiv: ${report.active_trial}` }));
  }
  host.replaceChildren(...links);
}

function fileLink(path, ready, missing) {
  if (!path) return el("span", { className: "missing", text: missing });
  return el("a", { href: `/${path}`, text: ready, target: "_blank" });
}

function openVizLink(viz) {
  if (viz.scatters && viz.scatters.length === 1) {
    return el("a", { href: `/${viz.scatters[0]}`, text: "Scatter", target: "_blank" });
  }
  if (viz.index) return el("a", { href: `/${viz.index}`, text: "Bericht", target: "_blank" });
  if (viz.scatters && viz.scatters.length) {
    return el("a", { href: `/${viz.scatters[0]}`, text: "Scatter", target: "_blank" });
  }
  return el("span", { className: "missing", text: "fertig" });
}

function evalTable(rows, { showElapsed } = { showElapsed: false }) {
  const table = el("table", { className: "data" });
  const head = el("tr");
  for (const [label, cls] of [
    ["file", ""],
    ["ari", "num"],
    ["nmi", "num"],
    ["purity", "num"],
    ["clusters", "num"],
    ["Zeit", "num"],
  ]) {
    head.appendChild(el("th", { className: cls, text: label }));
  }
  table.appendChild(el("thead", {}, [head]));
  const body = el("tbody");
  for (const row of rows) {
    const elapsedText =
      showElapsed && row.elapsed_s != null && row.elapsed_s !== ""
        ? fmtElapsed(row.elapsed_s)
        : "";
    body.appendChild(
      el("tr", {}, [
        el("td", { text: stem(String(row.file || "")) }),
        el("td", { className: "num", text: fmt(row.ari) }),
        el("td", { className: "num", text: fmt(row.nmi) }),
        el("td", { className: "num", text: fmt(row.purity) }),
        el("td", { className: "num", text: `${row.n_pred_clusters}/${row.n_true_clusters}` }),
        el("td", { className: "num", text: elapsedText }),
      ])
    );
  }
  table.appendChild(body);
  return table;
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
  for (const key of HP_KEYS) {
    specs[key] = {
      include: true,
      mode: "fixed",
      value: key === "e" ? String(row.e ?? "3") : String(row[key] ?? ""),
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
    window: String(meta.window ?? "1000"),
    score_offset: String(meta.score_offset ?? "0"),
    chunk_size: String(meta.chunk_size ?? "16"),
    batch_mode: meta.batch_mode || "parallel",
    ratio_agg: meta.ratio_agg || "geometric-mean",
    n_trials: "1",
    search_seed: "0",
    metric: "ari",
    specs,
    no_weighted_sampling: !sampling,
    weighted_observe: observe,
    no_importance_weighted: !sampling && !observe,
    reverse_warmup: meta.reverse_warmup === true,
    no_viz: false,
    viz: false,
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
