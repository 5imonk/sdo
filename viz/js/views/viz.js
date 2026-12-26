import { el } from "../charts.js";
import { loadCsv } from "../csv.js";
import { favoriteEntries, loadFavorites } from "../kpis.js";
import { VIZ_MODES, viewTitle } from "../modes.js";
import { paramLine } from "../params.js";
import { classifyReport, reportFilterBar } from "../report-path.js";

const PICK_KEY = "sdo-viz-pick";

export function unmount() {}

export function rememberViz(reportId, trial) {
  try {
    sessionStorage.setItem(PICK_KEY, JSON.stringify({ reportId, trial: String(trial) }));
  } catch {
    /* ignore quota / private mode */
  }
}

export async function mount(root) {
  root.classList.add("viz-page");
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("div", { className: "title-stack" }, [
        viewTitle("Visualization", VIZ_MODES, "viz"),
        el("div", { className: "meta", text: "Scatter of the visualization run, excluding runtime" }),
      ]),
    ])
  );

  const res = await fetch("/api/reports");
  if (!res.ok) throw new Error(await res.text());
  const reports = (await res.json()).reports || [];
  const playable = reports
    .map((report) => ({
      report,
      trials: (report.trials || []).filter(
        (row) => (row.scatters || []).length || classifyReport(report).algorithm === "sdostream" || report.task === "outlier"
      ),
    }))
    .filter((item) => item.trials.length);

  if (!playable.length) {
    root.appendChild(
      el("div", {
        className: "msg warn",
        text: "No scatter yet. Visualize a trial under Reports.",
      })
    );
    return;
  }

  const favorites = await loadFavorites();
  const clusterFavorites = favoriteEntries(favorites, "sdostream-c");
  const outlierFavorites = favoriteEntries(favorites, "sdostream");

  const picker = reportFilterBar(el, playable.map((item) => item.report), { reportLabel: "Report" });
  const reportSelect = picker.reportSelect;
  const trialSelect = el("select", { className: "kpi-select" });
  root.appendChild(el("div", { className: "controls" }, [picker.bar]));

  const stats = el("div", { className: "stats" });
  const statNodes = {};
  function statGroup(title) {
    const values = el("div", { className: "group-stats" });
    const group = el("div", { className: "stat-group" }, [
      el("div", { className: "group-label", text: title }),
      values,
    ]);
    group.style.setProperty("--share", "1");
    return group;
  }
  const clusterGroup = statGroup("Cluster / Label");
  const outlierGroup = statGroup("Outlier");
  stats.append(
    clusterGroup,
    el("div", { className: "stat-group", style: "--share: 4" }, [
      el("div", { className: "group-label", text: "Run" }),
      el("div", { className: "group-stats" }, [
        el("div", { className: "stat" }, [el("div", { className: "label", text: "Trial" }), trialSelect]),
      ]),
    ]),
    outlierGroup
  );
  root.appendChild(stats);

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

  function isOutlierReport(report, trial) {
    if (classifyReport(report).algorithm === "sdostream") return true;
    const algorithm = trial?.algorithm || report.replay?.algorithm;
    return algorithm === "sdostream" || trial?.task === "outlier";
  }

  function outlierScoresOn(report, trial) {
    if (isOutlierReport(report, trial)) return true;
    const flag = trial?.label_outliers ?? report.replay?.label_outliers;
    return flag !== false && flag !== "false";
  }

  function layoutFor(report, trial) {
    const clusterOn = Boolean(report) && !isOutlierReport(report, trial);
    const outlierOn = Boolean(report) && outlierScoresOn(report, trial);
    fillGroup(clusterGroup, clusterOn ? clusterFavorites : []);
    fillGroup(outlierGroup, outlierOn ? outlierFavorites : []);
  }

  const frame = el("iframe", { className: "viz-frame", title: "Scatter", sandbox: "allow-scripts" });
  const params = el("div", { className: "viz-params" });
  root.append(frame, params);

  function visiblePlayable() {
    const ids = new Set([...reportSelect.options].map((opt) => opt.value).filter(Boolean));
    return playable.filter((item) => ids.has(item.report.id));
  }

  function fillReports(preferred) {
    picker.fill(
      playable.map((item) => item.report),
      preferred ?? reportSelect.value
    );
  }

  function currentItem() {
    return visiblePlayable().find((row) => row.report.id === reportSelect.value) || visiblePlayable()[0];
  }

  function fillTrials(reportId) {
    trialSelect.replaceChildren();
    const item = visiblePlayable().find((row) => row.report.id === reportId) || visiblePlayable()[0];
    for (const trial of item?.trials || []) {
      trialSelect.appendChild(el("option", { value: String(trial.trial), text: `Trial ${trial.trial}` }));
    }
  }

  function show() {
    const item = currentItem();
    if (!item) {
      frame.src = "about:blank";
      params.textContent = "";
      return;
    }
    const trial = item.trials.find((row) => String(row.trial) === trialSelect.value) || item.trials[0];
    if (trial) trialSelect.value = String(trial.trial);
    layoutFor(item.report, trial);
    for (const [key, node] of Object.entries(statNodes)) {
      node.textContent = fmt(metricValue(trial, key));
    }
    params.textContent = paramLine(trial, item.report.replay, "   ");
    const scatter = trial?.scatters?.[0];
    if (isOutlierReport(item.report, trial) && !scatter) {
      frame.hidden = true;
      paintOutlierView(params, trial, item.report);
    } else {
      frame.hidden = false;
      frame.src = scatter ? `/${scatter}` : "about:blank";
    }
    rememberViz(item.report.id, trial?.trial ?? "");
  }

  reportSelect.addEventListener("change", () => {
    fillTrials(reportSelect.value);
    show();
  });
  picker.onFilter(() => {
    fillReports();
    fillTrials(reportSelect.value);
    show();
  });
  trialSelect.addEventListener("change", show);

  let pick = null;
  try {
    pick = JSON.parse(sessionStorage.getItem(PICK_KEY) || "null");
  } catch {
    pick = null;
  }
  fillReports();
  const picked = visiblePlayable().find((item) => item.report.id === pick?.reportId) || visiblePlayable()[0];
  if (picked) reportSelect.value = picked.report.id;
  fillTrials(picked?.report.id);
  if (pick?.trial && [...trialSelect.options].some((opt) => opt.value === String(pick.trial))) {
    trialSelect.value = String(pick.trial);
  }
  show();
}

function firstFilled(...values) {
  for (const value of values) {
    if (value != null && value !== "") return value;
  }
  return null;
}

function metricValue(row, name) {
  if (!row) return null;
  return firstFilled(row[`median_${name}`], row[`mean_${name}`], row[`kpi_${name}`], row[name]);
}

function fmt(value) {
  if (value == null || value === "") return "–";
  const n = Number(value);
  return Number.isFinite(n) ? n.toFixed(3) : "–";
}

async function paintOutlierView(host, trial, report) {
  host.replaceChildren(
    el("div", { className: "meta", text: "Outlier run: score, label, and threshold. No observer canvas." })
  );
  const summaryPath = trial?.summary || report.summary;
  if (!summaryPath) {
    host.appendChild(
      el("div", {
        className: "meta",
        text: `ROC-AUC ${fmt(metricValue(trial, "outlier_roc_auc"))} · AP ${fmt(metricValue(trial, "outlier_ap"))}`,
      })
    );
    return;
  }
  try {
    const summary = await loadCsv(`/${summaryPath}`);
    const row = summary.rows[0] || {};
    const horizonPath = String(summaryPath).replace(/(?:summary|scores)\.csv$/, "horizon.csv");
    let horizon = { rows: [] };
    try {
      horizon = await loadCsv(`/${horizonPath}`);
    } catch {
      /* optional */
    }
    host.append(
      el("div", {
        className: "meta",
        text: `ROC-AUC ${fmt(row.outlier_roc_auc)} · AP ${fmt(row.outlier_ap)} · threshold FPR ${fmt(row.outlier_fpr ?? report.replay?.outlier_fpr)}`,
      }),
      el("div", {
        className: "meta",
        text: `true outliers ${row.n_noise_true ?? "–"} · unassigned ${row.n_unassigned ?? "–"}`,
      })
    );
    const predictionPath = (report.predictions || [])[0];
    if (predictionPath) {
      try {
        const points = await loadCsv(`/${predictionPath}`);
        const table = el("table");
        table.appendChild(
          el("tr", {}, ["index", "score", "label", "threshold"].map((key) => el("th", { text: key })))
        );
        const threshold = row.outlier_fpr ?? report.replay?.outlier_fpr ?? "";
        for (const item of points.rows.slice(0, 80)) {
          table.appendChild(
            el("tr", {}, [
              el("td", { text: item.index ?? "" }),
              el("td", { text: fmt(item.score) }),
              el("td", { text: item.y_pred ?? item.y_true ?? item.label ?? "" }),
              el("td", { text: String(threshold) }),
            ])
          );
        }
        host.appendChild(el("div", { className: "table-wrap" }, [table]));
      } catch {
        /* optional stream */
      }
    }
    if (horizon.rows.length) {
      const table = el("table");
      table.appendChild(
        el("tr", {}, ["block", "outlier_roc_auc", "outlier_ap"].map((key) => el("th", { text: key })))
      );
      for (const item of horizon.rows.slice(0, 40)) {
        table.appendChild(
          el("tr", {}, [
            el("td", { text: item.end ?? item.block ?? item.t ?? "" }),
            el("td", { text: fmt(item.outlier_roc_auc) }),
            el("td", { text: fmt(item.outlier_ap) }),
          ])
        );
      }
      host.appendChild(el("div", { className: "table-wrap" }, [table]));
    }
  } catch (err) {
    host.appendChild(el("div", { className: "msg warn", text: String(err) }));
  }
}

