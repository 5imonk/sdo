import { barChart, destroyChart, el } from "../charts.js";
import { loadCsv } from "../csv.js";

let chart = null;
let searchChart = null;

export async function mount(root) {
  destroyChart(chart);
  destroyChart(searchChart);
  chart = null;
  searchChart = null;

  root.appendChild(
    el("div", { className: "view-header" }, [
      el("h2", { text: "Ergebnisse" }),
      el("div", { className: "meta", text: "summary.csv und search.csv unter out/" }),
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
    select.appendChild(el("option", { value: report.id, text: report.id }));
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
  for (const key of ["n", "ari", "nmi", "purity"]) {
    const value = el("div", { className: "value", text: "–" });
    statNodes[key] = value;
    stats.appendChild(el("div", { className: "stat" }, [el("div", { className: "label", text: key }), value]));
  }
  root.appendChild(stats);

  const canvas = el("canvas");
  const chartWrap = el("div", { className: "chart-wrap" }, [
    el("h3", { text: "ARI / NMI / Purity" }),
    canvas,
  ]);
  root.appendChild(chartWrap);
  const tableHost = el("div", { className: "table-wrap" });
  root.appendChild(tableHost);

  const searchCanvas = el("canvas");
  const searchWrap = el("div", { className: "chart-wrap" }, [
    el("h3", { text: "Trials" }),
    searchCanvas,
  ]);
  root.appendChild(searchWrap);
  const searchTable = el("div", { className: "table-wrap" });
  root.appendChild(searchTable);

  async function show(id) {
    const report = reports.find((r) => r.id === id) || reports[0];
    fillReportLinks(linkHost, report);

    stats.hidden = !report.summary;
    chartWrap.hidden = !report.summary;
    tableHost.hidden = !report.summary;
    searchWrap.hidden = !report.search;
    searchTable.hidden = !report.search;
    destroyChart(chart);
    destroyChart(searchChart);
    chart = null;
    searchChart = null;

    if (report.summary) {
      const { rows } = await loadCsv(`/${report.summary}`);
      const mean = (key) =>
        rows.length ? rows.reduce((sum, row) => sum + Number(row[key] || 0), 0) / rows.length : 0;
      statNodes.n.textContent = String(rows.length);
      statNodes.ari.textContent = mean("ari").toFixed(4);
      statNodes.nmi.textContent = mean("nmi").toFixed(4);
      statNodes.purity.textContent = mean("purity").toFixed(4);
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
      tableHost.replaceChildren(evalTable(rows));
    }

    if (report.search) {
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
      searchTable.replaceChildren(trialTable(rows, (row) => runCell(report, row)));
    }
  }

  let vizBusy = false;

  function runCell(report, row) {
    const viz = existingViz(report, row, reports, targets);
    if (viz) return openVizLink(viz);
    const link = el("a", { href: "#", text: "Lauf starten" });
    link.addEventListener("click", (event) => {
      event.preventDefault();
      if (vizBusy) return;
      link.textContent = "läuft …";
      link.classList.add("missing");
      link.removeAttribute("href");
      visualize(report, row);
    });
    return link;
  }

  async function visualize(report, row) {
    if (vizBusy) return;
    const targetId = targetIdFor(report.id, targets);
    const target = targets.find((item) => item.id === targetId);
    if (!target) {
      status.hidden = false;
      status.className = "msg warn";
      status.textContent = "Kein Datensatz zu diesem Bericht.";
      await show(select.value);
      return;
    }
    vizBusy = true;
    status.hidden = false;
    status.className = "msg info";
    status.textContent = `Trial ${row.trial} läuft …`;
    try {
      const outDir = `out/${report.id}/viz-trial-${row.trial}`;
      const resRun = await fetch("/api/run", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(replayBody(report, row, targetId, outDir)),
      });
      const body = await resRun.json().catch(() => ({}));
      if (!resRun.ok) {
        status.className = "msg warn";
        status.textContent = body.error || `Start fehlgeschlagen (HTTP ${resRun.status}).`;
        await show(select.value);
        return;
      }
      const done = await waitForRun();
      if (!done.ok) {
        status.className = "msg warn";
        status.textContent = done.message;
        await show(select.value);
        return;
      }
      reports = await reloadReports(select, reports, select.value);
      status.className = "msg info";
      status.textContent = `Trial ${row.trial} ist fertig.`;
      await show(select.value);
    } catch (err) {
      status.className = "msg warn";
      status.textContent = String(err);
      await show(select.value);
    } finally {
      vizBusy = false;
    }
  }

  select.addEventListener("change", () => {
    show(select.value).catch((err) => {
      tableHost.replaceChildren(el("div", { className: "msg warn", text: String(err) }));
    });
  });
  await show(select.value);
}

function fillReportLinks(host, report) {
  const links = [
    fileLink(report.index, "index.html", "kein index.html"),
    fileLink(report.search_html, "search.html", "kein search.html"),
  ];
  const scatters = report.scatters || [];
  if (!scatters.length) links.push(el("span", { className: "missing", text: "kein Scatter" }));
  for (const path of scatters) {
    links.push(el("a", { href: `/${path}`, text: path.split("/").pop() || path, target: "_blank" }));
  }
  host.replaceChildren(...links);
}

function fileLink(path, ready, missing) {
  if (!path) return el("span", { className: "missing", text: missing });
  return el("a", { href: `/${path}`, text: ready, target: "_blank" });
}

function existingViz(report, row, reports, targets) {
  const targetId = targetIdFor(report.id, targets);
  const target = targets.find((item) => item.id === targetId);
  if (!target) return null;
  const id = replayReportId(`out/${report.id}/viz-trial-${row.trial}`, target);
  return reports.find((item) => item.id === id) || null;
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

function evalTable(rows) {
  const table = el("table", { className: "data" });
  const head = el("tr");
  for (const [label, cls] of [
    ["file", ""],
    ["ari", "num"],
    ["nmi", "num"],
    ["purity", "num"],
    ["clusters", "num"],
  ]) {
    head.appendChild(el("th", { className: cls, text: label }));
  }
  table.appendChild(el("thead", {}, [head]));
  const body = el("tbody");
  for (const row of rows) {
    body.appendChild(
      el("tr", {}, [
        el("td", { text: stem(String(row.file || "")) }),
        el("td", { className: "num", text: fmt(row.ari) }),
        el("td", { className: "num", text: fmt(row.nmi) }),
        el("td", { className: "num", text: fmt(row.purity) }),
        el("td", { className: "num", text: `${row.n_pred_clusters}/${row.n_true_clusters}` }),
      ])
    );
  }
  table.appendChild(body);
  return table;
}

function targetIdFor(reportId, targets) {
  const ids = new Set(targets.map((item) => item.id));
  if (ids.has(reportId)) return reportId;
  if (ids.has(`${reportId}.arff`)) return `${reportId}.arff`;
  return null;
}

function replayReportId(outDir, target) {
  const rel = outDir.replace(/^out\//, "");
  if (target.kind === "glob") {
    const dir = String(target.glob).replace(/\/\*\.arff$/, "");
    return `${rel}/${dir}`;
  }
  return `${rel}/${String(target.file).replace(/\.arff$/, "")}`;
}

function replayBody(report, row, targetId, outDir) {
  const meta = report.replay || {};
  const sampling = meta.weighted_sampling !== false;
  const observe = meta.weighted_observe === true;
  const specs = {};
  for (const key of [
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
  ]) {
    specs[key] = {
      include: false,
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
    out_dir: outDir,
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
  };
}

async function waitForRun() {
  for (;;) {
    await new Promise((resolve) => window.setTimeout(resolve, 1000));
    const res = await fetch("/api/run");
    if (!res.ok) return { ok: false, message: "Status nicht lesbar." };
    const body = await res.json();
    if (body.running) continue;
    if (body.stopped) return { ok: false, message: "Lauf abgebrochen." };
    if (body.exit_code === 0) return { ok: true };
    return { ok: false, message: `Lauf beendet (Exit ${body.exit_code}).` };
  }
}

async function reloadReports(select, previous, preferId) {
  const res = await fetch("/api/reports");
  if (!res.ok) return previous;
  const next = (await res.json()).reports;
  const keep = next.some((item) => item.id === preferId) ? preferId : select.value;
  select.replaceChildren();
  for (const report of next) {
    select.appendChild(el("option", { value: report.id, text: report.id }));
  }
  if (keep) select.value = keep;
  return next;
}

function trialTable(rows, cellFor) {
  const table = el("table", { className: "data" });
  const head = el("tr");
  for (const [label, cls] of [
    ["trial", "num"],
    ["k", "num"],
    ["x", "num"],
    ["t", "num"],
    ["chi", "num"],
    ["zeta", "num"],
    ["rho", "num"],
    ["e", "num"],
    ["ARI", "num"],
    ["NMI", "num"],
    ["purity", "num"],
    ["Lauf", "run"],
  ]) {
    head.appendChild(el("th", { className: cls, text: label }));
  }
  table.appendChild(el("thead", {}, [head]));
  const body = el("tbody");
  for (const row of rows) {
    body.appendChild(
      el("tr", {}, [
        el("td", { className: "num", text: String(row.trial) }),
        el("td", { className: "num", text: String(row.k) }),
        el("td", { className: "num", text: String(row.x) }),
        el("td", { className: "num", text: fmt(row.t) }),
        el("td", { className: "num", text: fmt(row.chi) }),
        el("td", { className: "num", text: fmt(row.zeta) }),
        el("td", { className: "num", text: fmt(row.rho) }),
        el("td", { className: "num", text: String(row.e ?? "") }),
        el("td", { className: "num", text: fmt(row.mean_ari) }),
        el("td", { className: "num", text: fmt(row.mean_nmi) }),
        el("td", { className: "num", text: fmt(row.mean_purity) }),
        el("td", { className: "run" }, [cellFor(row)]),
      ])
    );
  }
  table.appendChild(body);
  return table;
}

function stem(file) {
  const base = file.split("/").pop() || file;
  return base.replace(/\.arff$/, "");
}

function fmt(value) {
  const n = Number(value);
  return Number.isFinite(n) ? n.toFixed(4) : String(value ?? "");
}
