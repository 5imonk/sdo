// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { mount as run, unmount as unmountRun } from "./views/run.js";
import { mount as pareo, unmount as unmountPareo } from "./views/pareo.js";
import { mount as results, unmount as unmountResults } from "./views/results.js";
import { mount as viz, unmount as unmountViz } from "./views/viz.js";
import { mount as experiments, unmount as unmountExperiments } from "./views/experiments.js";
import { mount as searchspace, unmount as unmountSearchspace } from "./views/searchspace.js";
import { mount as settings, unmount as unmountSettings } from "./views/settings.js";
import { mount as pareoReport, unmount as unmountPareoReport } from "./views/pareo-report.js";
import { sectionHash } from "./modes.js";
import { loadSchema } from "./schema.js";
import { DEFAULTS, setSchema } from "./params.js";
import { applySchemaDefaults } from "./schema.js";

const ROUTES = {
  "": runPage("trial"),
  run: runPage("trial"),
  trial: runPage("trial"),
  random: runPage("random"),
  optimizer: runPage("optimizer"),
  experiment: runPage("experiment"),
  pareo,
  results,
  viz,
  searchspace,
  experiments,
  settings,
  "pareo-report": pareoReport,
};

function runPage(mode) {
  return (root) => run(root, mode);
}

const root = document.getElementById("view");
const navLinks = [...document.querySelectorAll("nav a.nav-link")];

async function render() {
  unmountRun();
  unmountPareo();
  unmountResults();
  unmountViz();
  unmountExperiments();
  unmountSearchspace();
  unmountSettings();
  unmountPareoReport();
  let hash = (location.hash || "#trial").replace(/^#/, "");
  if (hash === "run" || hash === "") hash = "trial";
  const mount = ROUTES[hash] || ROUTES.trial;
  root.innerHTML = "";
  navLinks.forEach((a) => {
    const id = (a.getAttribute("href") || "").replace(/^#/, "");
    a.classList.toggle("active", id === sectionHash(hash));
  });
  try {
    await mount(root);
  } catch (err) {
    root.innerHTML = "";
    const pre = document.createElement("div");
    pre.className = "msg warn";
    pre.textContent = String(err && err.stack ? err.stack : err);
    root.appendChild(pre);
  }
}

window.addEventListener("hashchange", render);
loadSchema()
  .then((schema) => {
    setSchema(schema);
    applySchemaDefaults(DEFAULTS, schema);
  })
  .catch(() => {})
  .finally(() => render());
