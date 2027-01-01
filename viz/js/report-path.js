// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { eyeToggle } from "./icons.js";
import { HELP } from "./params.js";

const ALGORITHMS = new Set(["sdo", "sdostream-c", "sdostream", "dbstream", "denstream", "clustream"]);
const MODES = new Set(["random", "tpe", "de", "grid"]);
const ARCHIVE_KEY = "sdo-show-archive";

function splitReportId(id) {
  const parts = String(id || "")
    .split("/")
    .filter(Boolean);
  let archived = false;
  if (parts[0] === "archive") {
    archived = true;
    parts.shift();
  }
  let runId = "";
  if (parts[0] === "remote" && parts[1]) {
    runId = parts[1];
    parts.splice(0, 2);
  }
  return { core: parts.join("/"), runId, archived };
}

export function reportPlace(item) {
  const id = typeof item === "string" ? item : item?.id;
  const parsed = splitReportId(id);
  if ((typeof item === "object" && item?.source === "remote") || parsed.runId) return "remote";
  return "local";
}

export function classifyReport(id) {
  if (id && typeof id === "object") {
    const algorithm = id.algorithm || id.replay?.algorithm || "";
    const task = id.task || id.replay?.task || (algorithm === "sdostream" ? "outlier" : "cluster");
    return {
      dataset: id.dataset || "",
      algorithm,
      mode: id.mode || id.replay?.mode || "",
      task: task === "outlier" ? "outlier" : "cluster",
    };
  }
  const parts = splitReportId(id)
    .core.split("/")
    .filter(Boolean);
  for (let i = 0; i < parts.length - 1; i += 1) {
    if (ALGORITHMS.has(parts[i]) && MODES.has(parts[i + 1])) {
      const dataset = parts
        .slice(0, i)
        .filter((part) => part !== "archive")
        .join("/");
      const algorithm = parts[i] === "sdo" ? "sdostream-c" : parts[i];
      return {
        dataset,
        algorithm,
        mode: parts[i + 1],
        task: algorithm === "sdostream" ? "outlier" : "cluster",
      };
    }
  }
  return {
    dataset: parts.filter((part) => part !== "archive" && part !== "search").join("/"),
    algorithm: "",
    mode: "",
    task: "cluster",
  };
}

export function matchesReport(id, filter) {
  const info = classifyReport(id);
  if (filter.dataset && filter.dataset !== "all" && info.dataset !== filter.dataset) return false;
  if (filter.algorithm && filter.algorithm !== "all" && info.algorithm !== filter.algorithm) return false;
  if (filter.task && filter.task !== "all" && info.task !== filter.task) return false;
  if (filter.mode === "random") return info.mode === "random";
  if (filter.mode === "optimizer") return info.mode === "tpe" || info.mode === "de" || info.mode === "grid";
  const place = typeof id === "object" ? id.place || id.source || "local" : reportPlace(id);
  if (filter.place && filter.place !== "all" && place !== filter.place) return false;
  return true;
}

function shortestUniqueSuffix(value, pool) {
  const parts = String(value || "")
    .split("/")
    .filter(Boolean);
  if (!parts.length) return String(value || "");
  for (let n = 1; n <= parts.length; n += 1) {
    const suffix = parts.slice(-n).join("/");
    const clash = pool.some(
      (other) => other !== value && (other === suffix || other.endsWith(`/${suffix}`))
    );
    if (!clash) return suffix;
  }
  return String(value || "");
}

/** Short option text for each visible id, unique among that list. */
export function shortPathLabels(items) {
  const parsed = items.map((item) => {
    const id = typeof item === "string" ? item : item.id;
    return { id, ...splitReportId(id) };
  });
  const cores = parsed.map((item) => item.core);
  const coreCount = new Map();
  for (const core of cores) coreCount.set(core, (coreCount.get(core) || 0) + 1);
  const labels = new Map();
  for (const item of parsed) {
    const collide = (coreCount.get(item.core) || 0) > 1 || !item.core;
    const value = collide ? item.id.replace(/^archive\//, "") : item.core;
    const pool = collide
      ? parsed.map((row) => row.id.replace(/^archive\//, ""))
      : cores;
    labels.set(item.id, shortestUniqueSuffix(value, pool) || item.id);
  }
  return labels;
}

export function reportIdentity(item) {
  const info = classifyReport(item);
  const bits = [info.dataset || "(no dataset)"];
  if (info.algorithm) bits.push(info.algorithm);
  if (info.mode) bits.push(info.mode);
  else if (!info.algorithm) bits.push("eval");
  bits.push(reportPlace(item));
  return bits.join(" · ");
}

/** Dataset, algorithm, mode, and local/remote for each visible report. */
export function reportChoiceLabels(items) {
  const rows = (items || []).map((item) => {
    const id = typeof item === "string" ? item : item.id;
    return { item: typeof item === "string" ? { id } : item, id, base: reportIdentity(item) };
  });
  const count = new Map();
  for (const row of rows) count.set(row.base, (count.get(row.base) || 0) + 1);
  const labels = new Map();
  for (const row of rows) {
    let label = row.base;
    if ((count.get(row.base) || 0) > 1) {
      const parsed = splitReportId(row.id);
      label = parsed.runId ? `${row.base} · ${parsed.runId}` : `${row.base} · ${row.id}`;
    }
    labels.set(row.id, label);
  }
  return labels;
}

export function originCaption(item, shownLabel) {
  if (!item || !item.id) return "";
  const parsed = splitReportId(item.id);
  const bits = [];
  if (item.source === "remote" || parsed.runId) bits.push(`CI ${item.run_id || parsed.runId}`);
  if (item.archived || parsed.archived) bits.push("archive");
  const shown = String(shownLabel || "");
  if (shown && item.scenario && shown !== item.scenario && shown !== parsed.core) {
    bits.push(item.scenario);
  }
  return bits.join(" · ");
}

export function shortReportLabel(id, items) {
  const labels = reportChoiceLabels(items || [{ id }]);
  return labels.get(id) || reportIdentity(id);
}

export function experimentChoiceLabels(items) {
  const rows = (items || []).map((item) => {
    const id = typeof item === "string" ? item : item.id;
    const scenario = typeof item === "object" ? String(item.scenario || "").trim() : "";
    const base = scenario || shortPathLabels([item]).get(id) || splitReportId(id).core || id;
    return { item: typeof item === "string" ? { id } : item, id, base };
  });
  const count = new Map();
  for (const row of rows) count.set(row.base, (count.get(row.base) || 0) + 1);
  const labels = new Map();
  for (const row of rows) {
    let label = row.base;
    if ((count.get(row.base) || 0) > 1) {
      const parsed = splitReportId(row.id);
      const suffix = parsed.runId || splitReportId(row.id).core.split("/").pop() || row.id;
      label = `${row.base} · ${suffix}`;
    }
    labels.set(row.id, label);
  }
  return labels;
}

function bindHelp(node, key) {
  const text = HELP[key];
  if (!text) return node;
  let tip = document.querySelector(".param-tip");
  const show = () => {
    if (!tip) {
      tip = document.createElement("div");
      tip.className = "param-tip";
      tip.setAttribute("role", "tooltip");
      document.body.appendChild(tip);
    }
    tip.textContent = text;
    tip.hidden = false;
    const rect = node.getBoundingClientRect();
    const width = 260;
    const left = Math.max(8, Math.min(rect.left, window.innerWidth - width - 8));
    tip.style.width = `${width}px`;
    tip.style.left = `${left}px`;
    tip.style.top = `${rect.bottom + 6}px`;
  };
  const hide = () => {
    if (tip) tip.hidden = true;
  };
  node.tabIndex = 0;
  node.addEventListener("mouseenter", show);
  node.addEventListener("mouseleave", hide);
  node.addEventListener("focus", show);
  node.addEventListener("blur", hide);
  return node;
}

function control(el, label, node, className = "", helpKey = "") {
  const lab = el("label", { text: label });
  if (helpKey) bindHelp(lab, helpKey);
  return el("div", { className: className ? `control ${className}` : "control" }, [lab, node]);
}

function optionList(el, select, pairs) {
  for (const [value, text] of pairs) {
    select.appendChild(el("option", { value, text }));
  }
}

/** Dataset, algorithm, task, place, report, and the archive toggle. */
export function reportFilterBar(el, reports, { reportLabel = "Report", stored = {}, allowNone = false } = {}) {
  const datasetSelect = el("select");
  const algorithmSelect = el("select");
  const taskSelect = el("select");
  const placeSelect = el("select");
  const reportSelect = el("select");
  const originNote = el("div", { className: "file-note report-origin" });
  const archiveBox = eyeToggle("Show archive", sessionStorage.getItem(ARCHIVE_KEY) === "1");
  let visibleReports = [];
  let visibleLabels = new Map();

  const datasets = [...new Set(reports.map((report) => classifyReport(report).dataset))].sort();
  const algorithms = [
    ...new Set(reports.map((report) => classifyReport(report).algorithm).filter(Boolean)),
  ].sort();
  optionList(el, datasetSelect, [["all", "all"], ...datasets.map((dataset) => [dataset, dataset || "(no dataset)"])]);
  optionList(el, algorithmSelect, [["all", "all"], ...algorithms.map((algorithm) => [algorithm, algorithm])]);
  optionList(el, taskSelect, [
    ["all", "all"],
    ["cluster", "cluster"],
    ["outlier", "outlier"],
  ]);
  optionList(el, placeSelect, [
    ["all", "all"],
    ["local", "local"],
    ["remote", "remote"],
  ]);
  datasetSelect.value = datasets.includes(stored.dataset) ? stored.dataset : "all";
  algorithmSelect.value = algorithms.includes(stored.algorithm) ? stored.algorithm : "all";
  taskSelect.value = ["all", "cluster", "outlier"].includes(stored.task) ? stored.task : "all";
  placeSelect.value = ["all", "local", "remote"].includes(stored.place) ? stored.place : "all";

  const headTools = el("span", { className: "icon-quiet-row" }, [archiveBox]);
  const reportField = el("div", { className: "control report-select" }, [
    el("div", { className: "report-field-head" }, [
      el("label", { text: reportLabel }),
      headTools,
    ]),
    reportSelect,
    originNote,
  ]);
  const reportPick = el("div", { className: "report-pick" }, [reportField]);
  const bar = el("div", { className: "filter-group" }, [
    control(el, "Dataset", datasetSelect),
    control(el, "Algorithm", algorithmSelect),
    control(el, "Task", taskSelect),
    control(el, "Place", placeSelect, "", "place"),
    reportPick,
  ]);

  function paintOrigin() {
    const report = visibleReports.find((row) => row.id === reportSelect.value);
    originNote.textContent = report ? originCaption(report, visibleLabels.get(report.id)) : "";
    originNote.hidden = !originNote.textContent;
  }

  function values() {
    return {
      dataset: datasetSelect.value,
      algorithm: algorithmSelect.value,
      task: taskSelect.value,
      mode: "all",
      place: placeSelect.value,
    };
  }

  function fill(list, preferredId) {
    const filter = values();
    const visible = list.filter(
      (report) => (archiveBox.checked || !report.archived) && matchesReport(report, filter)
    );
    visibleReports = visible;
    visibleLabels = reportChoiceLabels(visible);
    reportSelect.replaceChildren();
    if (allowNone) reportSelect.appendChild(el("option", { value: "", text: "none" }));
    for (const report of visible) {
      reportSelect.appendChild(
        el("option", { value: report.id, text: visibleLabels.get(report.id) || report.id })
      );
    }
    if (!visible.length && !allowNone) {
      reportSelect.appendChild(el("option", { value: "", text: "no report" }));
      paintOrigin();
      return "";
    }
    const preferNone = allowNone && (preferredId === "" || preferredId == null);
    const id =
      preferNone || !visible.some((report) => report.id === preferredId)
        ? allowNone
          ? ""
          : visible[0].id
        : preferredId;
    reportSelect.value = id;
    paintOrigin();
    return id;
  }

  function onFilter(handler) {
    for (const node of [datasetSelect, algorithmSelect, taskSelect, placeSelect, archiveBox]) {
      node.addEventListener("change", () => {
        if (node === archiveBox) sessionStorage.setItem(ARCHIVE_KEY, archiveBox.checked ? "1" : "0");
        handler();
      });
    }
  }

  reportSelect.addEventListener("change", paintOrigin);

  return { bar, reportSelect, reportPick, fill, values, onFilter, archiveBox, headTools, originNote };
}
