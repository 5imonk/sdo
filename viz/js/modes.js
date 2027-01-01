// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { el } from "./charts.js";

export const EVAL_MODES = [
  ["trial", "Trial"],
  ["random", "Analysis"],
  ["optimizer", "Search"],
  ["experiment", "Experiment"],
  ["pareo", "Pareo"],
];

export const REPORT_MODES = [
  ["results", "Runs"],
  ["experiments", "Experiments"],
  ["searchspace", "Search space"],
  ["pareo-report", "Pareo"],
];

export const VIZ_MODES = [["viz", "Observer"]];

export const SETTINGS_MODES = [
  ["settings", "Workplace"],
  ["settings-defaults", "Defaults"],
  ["settings-display", "Display"],
  ["settings-remote", "Remote"],
  ["settings-catalog", "Catalog"],
];

const SECTION = {
  trial: "trial",
  run: "trial",
  "": "trial",
  random: "trial",
  optimizer: "trial",
  experiment: "trial",
  pareo: "trial",
  results: "results",
  experiments: "results",
  searchspace: "results",
  "pareo-report": "results",
  viz: "viz",
  settings: "settings",
  "settings-defaults": "settings",
  "settings-display": "settings",
  "settings-remote": "settings",
  "settings-catalog": "settings",
};

export function sectionHash(hash) {
  return SECTION[hash] || "trial";
}

export function viewTitle(title, modes, active) {
  const chips = modes.map(([hash, label]) => {
    const btn = el("button", { type: "button", className: "chip place-chip", text: label });
    btn.classList.toggle("on", hash === active);
    btn.addEventListener("click", () => {
      const current = (location.hash || "#trial").replace(/^#/, "");
      if (current === hash) return;
      location.hash = `#${hash}`;
    });
    return btn;
  });
  return el("div", { className: "title-row" }, [
    el("h2", { text: title }),
    el("span", { className: "place-chips" }, chips),
  ]);
}
