// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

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
      trials: report.trials || [],
    }))
    .filter((item) => item.trials.length);

  if (!playable.length) {
    root.appendChild(
      el("div", {
        className: "msg warn",
        text: "No finished trial yet. Start a run under Evaluation.",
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
  const fileSelect = el("select");
  const fileWrap = el("div", { className: "control file-select", hidden: true }, [
    el("label", { text: "File" }),
    fileSelect,
  ]);
  picker.reportPick.appendChild(fileWrap);
  const emptyNote = el("div", { className: "msg warn", hidden: true, text: "This trial has no scatter file." });
  root.appendChild(el("div", { className: "controls" }, [picker.bar]));
  root.appendChild(emptyNote);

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

  let showSeq = 0;

  async function trialScores(trial) {
    if (!trial?.summary) return trial;
    try {
      const rows = (await loadCsv(`/${trial.summary}`)).rows;
      if (!rows.length) return trial;
      fillFiles(rows);
      const wanted = fileWrap.hidden ? "" : fileSelect.value;
      const row = wanted ? rows.find((item) => String(item.file) === wanted) || rows[0] : rows[0];
      return { ...trial, ...row };
    } catch {
      return trial;
    }
  }

  function fillFiles(rows) {
    const files = [...new Set(rows.map((row) => String(row.file || "")).filter(Boolean))];
    const previous = fileSelect.value;
    fileSelect.replaceChildren();
    for (const file of files) fileSelect.appendChild(el("option", { value: file, text: file }));
    if (files.includes(previous)) fileSelect.value = previous;
    fileWrap.hidden = files.length <= 1;
  }

  async function show() {
    const seq = ++showSeq;
    const item = currentItem();
    if (!item) {
      frame.src = "about:blank";
      params.textContent = "";
      return;
    }
    const trial = item.trials.find((row) => String(row.trial) === trialSelect.value) || item.trials[0];
    if (trial) trialSelect.value = String(trial.trial);
    layoutFor(item.report, trial);
    const scores = await trialScores(trial);
    if (seq !== showSeq) return;
    for (const [key, node] of Object.entries(statNodes)) {
      node.textContent = fmt(metricValue(scores, key));
    }
    params.textContent = paramLine(trial, item.report.replay, "   ");
    const scatter = trial?.scatters?.[0];
    emptyNote.hidden = Boolean(scatter);
    frame.hidden = !scatter;
    frame.src = scatter ? `/${scatter}` : "about:blank";
    rememberViz(item.report.id, trial?.trial ?? "");
  }

  reportSelect.addEventListener("change", () => {
    fillTrials(reportSelect.value);
    void show();
  });
  picker.onFilter(() => {
    fillReports();
    fillTrials(reportSelect.value);
    void show();
  });
  trialSelect.addEventListener("change", () => {
    void show();
  });
  fileSelect.addEventListener("change", () => {
    void show();
  });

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
  void show();
}

function firstFilled(...values) {
  for (const value of values) {
    if (value != null && value !== "") return value;
  }
  return null;
}

function metricValue(row, name) {
  if (!row) return null;
  return firstFilled(row[`kpi_${name}`], row[`median_${name}`], row[`mean_${name}`], row[name]);
}

function fmt(value) {
  if (value == null || value === "") return "–";
  const n = Number(value);
  return Number.isFinite(n) ? n.toFixed(3) : "–";
}

