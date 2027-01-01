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
import { setLogDockWanted } from "./logdock.js";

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
  settings: settingsPage("settings"),
  "settings-defaults": settingsPage("settings-defaults"),
  "settings-display": settingsPage("settings-display"),
  "settings-remote": settingsPage("settings-remote"),
  "settings-catalog": settingsPage("settings-catalog"),
  "pareo-report": pareoReport,
};

function settingsPage(mode) {
  return (root) => settings(root, mode);
}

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
  const loading = document.createElement("div");
  loading.className = "msg";
  loading.textContent = "Loading…";
  root.appendChild(loading);
  try {
    await mount(root);
    if (loading.isConnected) loading.remove();
  } catch (err) {
    root.innerHTML = "";
    const pre = document.createElement("div");
    pre.className = "msg warn";
    const offline = err instanceof TypeError || /failed to fetch|networkerror|load failed/i.test(String(err));
    pre.textContent = offline
      ? "The local server did not answer."
      : String(err && err.message ? err.message : err);
    root.appendChild(pre);
  }
}

window.addEventListener("hashchange", render);
Promise.all([
  loadSchema()
    .then((schema) => {
      setSchema(schema);
      applySchemaDefaults(DEFAULTS, schema);
    })
    .catch(() => {}),
  fetch("/api/settings")
    .then((res) => (res.ok ? res.json() : {}))
    .then((body) => setLogDockWanted(body.log_dock !== false))
    .catch(() => {}),
]).finally(() => render());
