// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { destroyChart, el, lineChart, scatterChart } from "../charts.js";
import { loadCsv } from "../csv.js";
import { paramLabel } from "../help.js";
import { REPORT_MODES, viewTitle } from "../modes.js";
import { mountLogDock, unmountLogDock } from "../logdock.js";

let hvChart = null;
let frontChart = null;

export function unmount() {
  destroyChart(hvChart);
  destroyChart(frontChart);
  hvChart = null;
  frontChart = null;
  unmountLogDock();
}

export async function mount(root) {
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("div", { className: "title-stack" }, [
        viewTitle("Reports", REPORT_MODES, "pareo-report"),
        el("div", { className: "meta", text: "Hypervolume, front, archive, stop, and regions of one study." }),
      ]),
    ])
  );
  const res = await fetch("/api/pareo-studies");
  if (!res.ok) throw new Error(await res.text());
  const body = await res.json();
  const studies = body.studies || [];
  if (!studies.length) {
    root.appendChild(
      el("div", {
        className: "msg warn",
        text: "No pulled Pareo study. From the sdo-eval checkout: scripts/pull_pareo.sh <run-id>.",
      })
    );
    mountLogDock(root);
    return;
  }
  const select = el("select");
  for (const study of studies) {
    select.appendChild(el("option", { value: study.id, text: study.label || study.id }));
  }
  root.appendChild(el("div", { className: "controls" }, [el("div", { className: "control report-select" }, [el("label", { text: "Study" }), select])]));
  const hvCanvas = el("canvas");
  const frontCanvas = el("canvas");
  const frontActions = el("div", { className: "stack" });
  const archiveHost = el("div", { className: "table-wrap" });
  const archiveFold = el("details", { className: "panel" }, [
    el("summary", { text: "Archive" }),
    archiveHost,
  ]);
  const regionHost = el("div", { className: "table-wrap" });
  const stopNote = el("div", { className: "meta" });
  const frontNote = el("div", { className: "meta" });
  root.append(
    el("div", { className: "chart-wrap" }, [el("h3", { text: "Hypervolume" }), el("div", { className: "plot" }, [hvCanvas])]),
    el("div", { className: "chart-wrap" }, [
      el("h3", { text: "Front" }),
      frontNote,
      el("div", { className: "plot" }, [frontCanvas]),
      frontActions,
    ]),
    stopNote,
    archiveFold,
    el("h3", { text: "Regions" }),
    regionHost
  );

  async function show() {
    destroyChart(hvChart);
    destroyChart(frontChart);
    const study = studies.find((item) => item.id === select.value) || studies[0];
    const hvRows = Array.isArray(study.hv_history) ? study.hv_history : [];
    const front = study.front ? await loadCsv(`/${study.front}`).catch(() => ({ rows: [], headers: [] })) : { rows: [], headers: [] };
    const archive = study.archive ? await loadCsv(`/${study.archive}`).catch(() => ({ rows: [], headers: [] })) : { rows: [], headers: [] };
    const regions = study.regions ? await loadCsv(`/${study.regions}`).catch(() => ({ rows: [], headers: [] })) : { rows: [], headers: [] };
    const trials = study.trials ? await loadCsv(`/${study.trials}`).catch(() => ({ rows: [], headers: [] })) : { rows: [], headers: [] };
    hvChart = lineChart(hvCanvas.getContext("2d"), {
      labels: hvRows.map((row) => String(row.round ?? "")),
      datasets: [{ label: "HV", data: hvRows.map((row) => Number(row.hv)) }],
      yTitle: "Hypervolume",
      xTitle: "Round",
      ySuggestedMax: null,
    });
    const objectives = Array.isArray(study.objectives) && study.objectives.length >= 2
      ? study.objectives
      : (front.headers || []).filter((key) => key !== "run_id" && key !== "status");
    const xKey = objectives[0];
    const yKey = objectives[1];
    const senses = Array.isArray(study.objective_senses) && study.objective_senses.length >= 2
      ? study.objective_senses
      : ["max", "min"];
    const exactRows = exactFront(archive.rows, xKey, yKey, senses);
    const epsHashes = new Set(front.rows.map((row) => String(row.param_hash || "")));
    frontChart = scatterChart(frontCanvas.getContext("2d"), {
      datasets: [
        {
          label: "Exact front",
          data: exactRows.map((row) => ({ x: Number(row[xKey]), y: Number(row[yKey]), run_id: row.run_id })),
          pointRadius: 4,
        },
        {
          label: "ε-front",
          data: front.rows.map((row) => ({ x: Number(row[xKey]), y: Number(row[yKey]), run_id: row.run_id })),
          pointRadius: 7,
        },
      ],
      xTitle: xKey || "objective 1",
      yTitle: yKey || "objective 2",
      ySuggestedMax: null,
    });
    const epsilon = Array.isArray(study.pareto_epsilon) ? study.pareto_epsilon : [0, 0];
    const epsText = `ε ${formatNum(epsilon[0])}, ${formatNum(epsilon[1])}${study.epsilon_auto_active ? " (auto)" : ""}`;
    frontNote.textContent = `Exact front ${exactRows.length} · ε-front ${front.rows.length} · ${epsText}. HV and stop use the ε-front.`;
    const statusRows = trials.rows.length ? trials.rows : archive.rows;
    const failed = statusRows.filter((row) => String(row.status || "").toLowerCase().includes("fail") || String(row.status || "").toLowerCase().includes("error") || String(row.status || "") === "invalid_metric" || String(row.status || "") === "invalid_params").length;
    const timed = statusRows.filter((row) => String(row.status || "").toLowerCase().includes("timeout")).length;
    const nOk = study.n_ok ?? archive.rows.length;
    stopNote.textContent = `Stop: ${study.stop || "–"} · n_ok ${nOk} · fail ${failed} · timeout ${timed}`;
    const archiveKeys = ["run_id", "round_index", "status", xKey, yKey].filter(Boolean);
    const openRuns = study.open_runs && typeof study.open_runs === "object" ? study.open_runs : {};
    archiveFold.querySelector("summary").textContent = archive.rows.length
      ? `Archive · ${archive.rows.length}`
      : "Archive";
    archiveHost.replaceChildren(table(archive.rows, archiveKeys, openRuns));
    if (!Object.keys(openRuns).length) {
      archiveHost.appendChild(
        el("div", {
          className: "meta",
          text: "A GitHub pull has no seed reports. A trial opens Reports, runs only when that folder still holds run.json.",
        })
      );
    }
    regionHost.replaceChildren(table(regions.rows, Object.keys(regions.rows[0] || { round: "", region: "" }), false));
    frontActions.replaceChildren();
    const pickRows = exactRows.length ? exactRows : front.rows;
    let chosen = pickRows[0] || null;
    const take = el("button", { type: "button", text: "Use selected front point as trial values" });
    take.addEventListener("click", () => {
      if (!chosen) return;
      sessionStorage.setItem("sdo-front-preset", JSON.stringify(chosen));
      location.hash = "#trial";
    });
    if (pickRows.length) {
      const pick = el("select");
      pickRows.forEach((row, index) => {
        const mark = epsHashes.has(String(row.param_hash || "")) ? " · ε" : "";
        pick.appendChild(
          el("option", {
            value: String(index),
            text: `Front point ${index + 1}: ${xKey} ${formatNum(row[xKey])}, ${yKey} ${formatNum(row[yKey])}${mark}`,
          })
        );
      });
      pick.addEventListener("change", () => {
        chosen = pickRows[Number(pick.value)] || pickRows[0];
      });
      frontActions.appendChild(
        el("div", { className: "control" }, [paramLabel("Front point", "pareo-front-point"), pick])
      );
    }
    frontActions.appendChild(take);
  }
  select.addEventListener("change", show);
  await show();
  mountLogDock(root);
}

function senseValue(value, sense) {
  const number = Number(value);
  return sense === "min" ? -number : number;
}

function dominates(left, right, xKey, yKey, senses) {
  const lx = senseValue(left[xKey], senses[0]);
  const ly = senseValue(left[yKey], senses[1]);
  const rx = senseValue(right[xKey], senses[0]);
  const ry = senseValue(right[yKey], senses[1]);
  return lx >= rx && ly >= ry && (lx > rx || ly > ry);
}

function exactFront(rows, xKey, yKey, senses) {
  const ok = (rows || []).filter((row) => {
    const status = String(row.status || "ok").toLowerCase();
    return status === "ok" && Number.isFinite(Number(row[xKey])) && Number.isFinite(Number(row[yKey]));
  });
  const front = ok.filter((row, index) => !ok.some((other, otherIndex) => otherIndex !== index && dominates(other, row, xKey, yKey, senses)));
  const xSign = senses[0] === "min" ? 1 : -1;
  const ySign = senses[1] === "min" ? 1 : -1;
  return front.sort((left, right) => {
    const dx = xSign * (Number(left[xKey]) - Number(right[xKey]));
    if (dx) return dx;
    return ySign * (Number(left[yKey]) - Number(right[yKey]));
  });
}

function formatNum(value) {
  const number = Number(value);
  if (!Number.isFinite(number)) return "–";
  return Math.abs(number) >= 1 ? number.toFixed(3) : number.toPrecision(4);
}

function table(rows, keys, openRuns) {
  const head = el("tr", {}, keys.map((key) => el("th", { text: key })));
  const body = rows.slice(0, 200).map((row) =>
    el(
      "tr",
      {},
      keys.map((key) => {
        const cell = el("td", { text: row[key] ?? "" });
        const catalogId = openRuns && row.param_hash ? openRuns[row.param_hash] : "";
        if (catalogId && key === "run_id" && row[key]) {
          const link = el("a", { href: "#results", text: row[key] });
          link.addEventListener("click", () => {
            sessionStorage.setItem("sdo-open-report", catalogId);
          });
          cell.replaceChildren(link);
        }
        return cell;
      })
    )
  );
  return el("table", {}, [el("thead", {}, [head]), el("tbody", {}, body)]);
}
