import { eyeToggle } from "./icons.js";

const ALGORITHMS = new Set(["sdo", "dbstream", "denstream", "clustream"]);
const MODES = new Set(["random", "tpe", "de", "grid"]);
const ARCHIVE_KEY = "sdo-show-archive";

export function classifyReport(id) {
  const parts = String(id || "")
    .split("/")
    .filter(Boolean);
  for (let i = 0; i < parts.length - 1; i += 1) {
    if (ALGORITHMS.has(parts[i]) && MODES.has(parts[i + 1])) {
      const dataset = parts
        .slice(0, i)
        .filter((part) => part !== "archive")
        .join("/");
      return { dataset, algorithm: parts[i], mode: parts[i + 1] };
    }
  }
  return {
    dataset: parts.filter((part) => part !== "archive" && part !== "search").join("/"),
    algorithm: "",
    mode: "",
  };
}

export function matchesReport(id, filter) {
  const info = classifyReport(id);
  if (filter.dataset && filter.dataset !== "all" && info.dataset !== filter.dataset) return false;
  if (filter.algorithm && filter.algorithm !== "all" && info.algorithm !== filter.algorithm) return false;
  if (filter.mode === "random") return info.mode === "random";
  if (filter.mode === "optimizer") return info.mode === "tpe" || info.mode === "de";
  return true;
}

function control(el, label, node, className = "") {
  return el("div", { className: className ? `control ${className}` : "control" }, [
    el("label", { text: label }),
    node,
  ]);
}

function optionList(el, select, pairs) {
  for (const [value, text] of pairs) {
    select.appendChild(el("option", { value, text }));
  }
}

/** Datensatz, Algorithmus, Modus, Bericht und der Archiv-Schalter. */
export function reportFilterBar(el, reports, { reportLabel = "Bericht", stored = {}, allowNone = false } = {}) {
  const datasetSelect = el("select");
  const algorithmSelect = el("select");
  const modeSelect = el("select");
  const reportSelect = el("select");
  const archiveBox = eyeToggle("Archiv anzeigen", sessionStorage.getItem(ARCHIVE_KEY) === "1");

  const datasets = [...new Set(reports.map((report) => classifyReport(report.id).dataset))].sort();
  const algorithms = [
    ...new Set(reports.map((report) => classifyReport(report.id).algorithm).filter(Boolean)),
  ].sort();
  optionList(el, datasetSelect, [["all", "alle"], ...datasets.map((dataset) => [dataset, dataset || "(ohne Datensatz)"])]);
  optionList(el, algorithmSelect, [["all", "alle"], ...algorithms.map((algorithm) => [algorithm, algorithm])]);
  optionList(el, modeSelect, [
    ["all", "alle"],
    ["random", "random"],
    ["optimizer", "optimizer"],
  ]);
  datasetSelect.value = datasets.includes(stored.dataset) ? stored.dataset : "all";
  algorithmSelect.value = algorithms.includes(stored.algorithm) ? stored.algorithm : "all";
  modeSelect.value = ["all", "random", "optimizer"].includes(stored.mode) ? stored.mode : "all";

  const headTools = el("span", { className: "icon-quiet-row" }, [archiveBox]);
  const reportField = el("div", { className: "control report-select" }, [
    el("div", { className: "report-field-head" }, [
      el("label", { text: reportLabel }),
      headTools,
    ]),
    reportSelect,
  ]);
  const bar = el("div", { className: "filter-group" }, [
    control(el, "Datensatz", datasetSelect),
    control(el, "Algorithmus", algorithmSelect),
    control(el, "Modus", modeSelect),
    reportField,
  ]);

  function values() {
    return {
      dataset: datasetSelect.value,
      algorithm: algorithmSelect.value,
      mode: modeSelect.value,
    };
  }

  function fill(list, preferredId) {
    const filter = values();
    const visible = list.filter(
      (report) => (archiveBox.checked || !report.archived) && matchesReport(report.id, filter)
    );
    reportSelect.replaceChildren();
    if (allowNone) reportSelect.appendChild(el("option", { value: "", text: "keine" }));
    for (const report of visible) {
      const origin = report.source === "remote" ? `CI ${report.run_id}` : "lokal";
      const label = report.archived ? `${origin} · ${report.id} (Archiv)` : `${origin} · ${report.id}`;
      reportSelect.appendChild(el("option", { value: report.id, text: label }));
    }
    if (!visible.length && !allowNone) {
      reportSelect.appendChild(el("option", { value: "", text: "kein Bericht" }));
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
    return id;
  }

  function onFilter(handler) {
    for (const node of [datasetSelect, algorithmSelect, modeSelect, archiveBox]) {
      node.addEventListener("change", () => {
        if (node === archiveBox) sessionStorage.setItem(ARCHIVE_KEY, archiveBox.checked ? "1" : "0");
        handler();
      });
    }
  }

  return { bar, reportSelect, fill, values, onFilter, archiveBox, headTools };
}
