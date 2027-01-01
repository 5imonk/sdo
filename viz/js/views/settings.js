// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { el } from "../charts.js";
import { pickDirectory } from "../dialog.js";
import { bindHelp, paramLabel } from "../help.js";
import { setLogDockWanted } from "../logdock.js";
import {
  CLUSTER_FAVORITE_CAP,
  KPI_CATALOG,
  OUTLIER_FAVORITE_CAP,
  clearFavoriteCache,
  normalizeFavorites,
} from "../kpis.js";
import { SETTINGS_MODES, viewTitle } from "../modes.js";
import { ARM_FIELDS, editorSections } from "../params.js";

export function unmount() {}

const STAR =
  '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 2.6l2.7 5.5 6.1.9-4.4 4.3 1 6.1L12 16.5 6.6 19.4l1-6.1L3.2 9l6.1-.9z"/></svg>';

const ARM_FLAGS = new Set(ARM_FIELDS.map((field) => String(field.key).replaceAll("_", "-")));

const MODE_META = {
  settings: "Data catalog, report folder, Pareo checkout, and eval binary.",
  "settings-defaults": "Ranking, seed, repeats, and place for a fresh Evaluation form.",
  "settings-display": "Chart default, log dock, archive, and the KPIs shown on reports and visualization.",
  "settings-remote": "GitHub repositories, default branch, token, and dispatch.",
  "settings-catalog": "Which parameters an algorithm offers for search or as an arm.",
};

function pathRow(label, helpKey, input) {
  const browse = el("button", { type: "button", text: "Browse" });
  browse.addEventListener("click", async () => {
    const picked = await pickDirectory(input.value.trim());
    if (picked) input.value = picked;
  });
  return el("div", { className: "path-row" }, [paramLabel(label, helpKey), input, browse]);
}

function fieldTopic(algorithm, name) {
  for (const section of editorSections(algorithm)) {
    if (section.fields.some((field) => (field.flag || field.label) === name)) return section.title;
  }
  return algorithm;
}

function knownMode(mode) {
  return SETTINGS_MODES.some(([hash]) => hash === mode) ? mode : "settings";
}

export async function mount(root, mode = "settings") {
  const active = knownMode(mode);
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("div", { className: "title-stack" }, [
        viewTitle("Settings", SETTINGS_MODES, active),
        el("div", { className: "meta", text: MODE_META[active] }),
      ]),
    ])
  );
  const res = await fetch("/api/settings");
  if (!res.ok) throw new Error(await res.text());
  const current = await res.json();
  const stored = {
    data_dir: current.data_dir || "",
    out_dir: current.out_dir || "",
  };
  if (active === "settings") renderWorkplace(root, current, stored);
  else if (active === "settings-defaults") renderDefaults(root, current, stored);
  else if (active === "settings-display") renderDisplay(root, current, stored);
  else if (active === "settings-remote") renderRemote(root, current, stored);
  else await renderCatalog(root, current, stored);
}

function saveBar(note) {
  const save = el("button", { type: "button", className: "primary", text: "Save" });
  return { save, row: el("div", { className: "row-actions" }, [save]), note };
}

async function postAndNote(note, body, onOk) {
  note.textContent = "";
  note.className = "meta";
  const response = await postSettings(body);
  const payload = await response.json().catch(() => ({}));
  if (!response.ok) {
    note.className = "msg warn";
    note.textContent = payload.error || "Save failed.";
    return null;
  }
  if (onOk) onOk(payload);
  note.textContent = "Saved.";
  return payload;
}

function renderWorkplace(root, current, stored) {
  const dataInput = el("input", { type: "text", className: "path-input", value: stored.data_dir });
  const outInput = el("input", { type: "text", className: "path-input", value: stored.out_dir });
  const pareoInput = el("input", { type: "text", className: "path-input", value: current.pareo_root || "" });
  const binaryInput = el("input", { type: "text", className: "path-input", value: current.eval_binary || "" });
  const note = el("div", { className: "meta" });
  const { save, row } = saveBar(note);
  save.addEventListener("click", async () => {
    await postAndNote(
      note,
      {
        data_dir: dataInput.value.trim(),
        out_dir: outInput.value.trim(),
        pareo_root: pareoInput.value.trim(),
        eval_binary: binaryInput.value.trim(),
      },
      (body) => {
        stored.data_dir = body.data_dir || dataInput.value;
        stored.out_dir = body.out_dir || outInput.value;
        dataInput.value = stored.data_dir;
        outInput.value = stored.out_dir;
        pareoInput.value = body.pareo_root || "";
        binaryInput.value = body.eval_binary || "";
      }
    );
  });
  root.appendChild(
    el("div", { className: "panel stack" }, [
      pathRow("Data", "settings-data", dataInput),
      pathRow("Reports", "settings-reports", outInput),
      pathRow("Pareo", "settings-pareo", pareoInput),
      pathRow("Eval binary", "settings-binary", binaryInput),
      row,
      note,
    ])
  );
}

function renderDefaults(root, current, stored) {
  const metricCluster = el("input", { type: "text", value: current.default_metric_cluster || "ari" });
  const metricOutlier = el("input", { type: "text", value: current.default_metric_outlier || "outlier-roc-auc" });
  const seedDefault = el("input", { type: "text", value: current.seed || "0" });
  const repeatsDefault = el("input", { type: "text", value: current.n_repeats || "1" });
  const placeDefault = el("input", { type: "text", value: current.place || "local" });
  const note = el("div", { className: "meta" });
  const { save, row } = saveBar(note);
  save.addEventListener("click", async () => {
    await postAndNote(note, {
      data_dir: stored.data_dir,
      out_dir: stored.out_dir,
      default_metric_cluster: metricCluster.value.trim(),
      default_metric_outlier: metricOutlier.value.trim(),
      seed: seedDefault.value.trim(),
      n_repeats: repeatsDefault.value.trim(),
      place: placeDefault.value.trim(),
    });
  });
  root.appendChild(
    el("div", { className: "panel stack" }, [
      el("div", { className: "control" }, [paramLabel("Default ranking, clustering", "settings-metric-cluster"), metricCluster]),
      el("div", { className: "control" }, [paramLabel("Default ranking, outlier", "settings-metric-outlier"), metricOutlier]),
      el("div", { className: "control" }, [paramLabel("Default seed", "settings-seed"), seedDefault]),
      el("div", { className: "control" }, [paramLabel("Default repeats", "settings-repeats"), repeatsDefault]),
      el("div", { className: "control" }, [paramLabel("Default place", "settings-place"), placeDefault]),
      row,
      note,
    ])
  );
}

function renderDisplay(root, current, stored) {
  const chartDefault = el("input", { type: "text", value: current.chart_default || "horizon" });
  const logDockBox = el("input", { type: "checkbox" });
  logDockBox.checked = current.log_dock !== false;
  const archiveBox = el("input", { type: "checkbox" });
  archiveBox.checked = current.archive_default === true;
  const note = el("div", { className: "meta" });
  const { save, row } = saveBar(note);
  const logDockLabel = el("label", { className: "radio" }, [logDockBox, "Log dock"]);
  bindHelp(logDockLabel, "settings-log-dock");
  const archiveLabel = el("label", { className: "radio" }, [archiveBox, "Show archive by default"]);
  bindHelp(archiveLabel, "settings-archive");
  save.addEventListener("click", async () => {
    await postAndNote(
      note,
      {
        data_dir: stored.data_dir,
        out_dir: stored.out_dir,
        chart_default: chartDefault.value.trim(),
        log_dock: logDockBox.checked,
        archive_default: archiveBox.checked,
      },
      (body) => setLogDockWanted(body.log_dock !== false)
    );
  });
  root.appendChild(
    el("div", { className: "panel stack" }, [
      el("div", { className: "control" }, [paramLabel("Chart default", "settings-chart"), chartDefault]),
      logDockLabel,
      archiveLabel,
      row,
      note,
    ])
  );
  renderFavorites(root, current, stored);
}

function renderFavorites(root, current, stored) {
  const picked = normalizeFavorites(current.kpi_favorites);
  const stars = [];
  const favoriteNote = el("div", { className: "meta" });

  function favoritePayload() {
    const kpi_favorites = { "sdostream-c": [], sdostream: [] };
    for (const star of stars) {
      if (star.on) kpi_favorites[star.family].push(star.key);
    }
    return kpi_favorites;
  }

  function paint() {
    for (const star of stars) {
      const count = stars.filter((item) => item.family === star.family && item.on).length;
      star.button.classList.toggle("on", star.on);
      star.button.setAttribute("aria-pressed", star.on ? "true" : "false");
      star.button.disabled = !star.on && count >= star.cap;
    }
  }

  function applyFavorites(raw) {
    const next = normalizeFavorites(raw);
    for (const star of stars) star.on = next[star.family].includes(star.key);
    paint();
  }

  let saveChain = Promise.resolve(true);

  function persistFavorites() {
    const job = saveChain.then(async () => {
      favoriteNote.textContent = "";
      favoriteNote.className = "meta";
      const sent = favoritePayload();
      const response = await postSettings({
        data_dir: stored.data_dir,
        out_dir: stored.out_dir,
        kpi_favorites: sent,
      });
      const body = await response.json().catch(() => ({}));
      if (!response.ok) {
        favoriteNote.className = "msg warn";
        favoriteNote.textContent = body.error || "Save failed.";
        return false;
      }
      if (JSON.stringify(sent) === JSON.stringify(favoritePayload())) applyFavorites(body.kpi_favorites);
      clearFavoriteCache();
      return true;
    });
    saveChain = job.then(
      () => true,
      () => true
    );
    return job;
  }

  function favoriteGroup(title, family, cap) {
    const rows = [];
    for (const item of KPI_CATALOG.filter((entry) => entry.family === family)) {
      const button = el("button", {
        type: "button",
        className: "star",
        title: `Favorite ${item.label}`,
        "aria-label": `Favorite ${item.label}`,
      });
      button.innerHTML = STAR;
      const star = {
        family,
        key: item.key,
        cap,
        title,
        on: picked[family].includes(item.key),
        button,
      };
      button.addEventListener("click", async () => {
        const count = stars.filter((item) => item.family === family && item.on).length;
        if (star.on && count <= 1) {
          favoriteNote.textContent = `${title} keeps at least one.`;
          return;
        }
        if (!star.on && count >= cap) {
          favoriteNote.textContent = `${title} keeps at most ${cap}.`;
          return;
        }
        const previous = star.on;
        star.on = !star.on;
        paint();
        if (!(await persistFavorites())) {
          star.on = previous;
          paint();
        }
      });
      stars.push(star);
      const label = item.rank ? item.label : `${item.label} (list)`;
      rows.push(el("div", { className: "favorite-row" }, [button, el("span", { className: "name", text: label })]));
    }
    return el("div", { className: "stack" }, [
      el("div", { className: "meta", text: `${title} — at most ${cap}` }),
      el("div", { className: "favorite-list" }, rows),
    ]);
  }

  const clustering = favoriteGroup("Clustering", "sdostream-c", CLUSTER_FAVORITE_CAP);
  const outlier = favoriteGroup("Outlier", "sdostream", OUTLIER_FAVORITE_CAP);
  paint();
  root.appendChild(
    el("div", { className: "panel stack" }, [
      el("h3", { text: "KPI favorites" }),
      clustering,
      outlier,
      favoriteNote,
    ])
  );
}

function renderRemote(root, current, stored) {
  const remoteRepos = el("input", { type: "text", value: (current.remote_repos || ["5imonk/sdo"]).join(", ") });
  const defaultBranch = el("input", { type: "text", value: current.default_branch || "eval/standalone" });
  const tokenInput = el("input", {
    type: "password",
    className: "path-input",
    value: "",
    placeholder: current.token_set ? "Token is set" : "Paste a GitHub token",
  });
  const dispatchBox = el("input", { type: "checkbox" });
  dispatchBox.checked = current.dispatch === true;
  const clearToken = el("button", { type: "button", text: "Clear token" });
  const note = el("div", { className: "meta" });
  const { save, row } = saveBar(note);
  const dispatchLabel = el("label", { className: "radio" }, [dispatchBox, "Dispatch workflows"]);
  bindHelp(dispatchLabel, "settings-dispatch");
  save.addEventListener("click", async () => {
    const body = {
      data_dir: stored.data_dir,
      out_dir: stored.out_dir,
      remote_repos: remoteRepos.value.split(",").map((item) => item.trim()).filter(Boolean),
      default_branch: defaultBranch.value.trim(),
      dispatch: dispatchBox.checked,
    };
    if (tokenInput.value.trim()) body.github_token = tokenInput.value.trim();
    await postAndNote(note, body, (payload) => {
      tokenInput.value = "";
      tokenInput.placeholder = payload.token_set ? "Token is set" : "Paste a GitHub token";
    });
  });
  clearToken.addEventListener("click", async () => {
    tokenInput.value = "";
    const response = await postSettings({
      data_dir: stored.data_dir,
      out_dir: stored.out_dir,
      github_token: "",
      dispatch: false,
    });
    if (!response.ok) {
      const payload = await response.json().catch(() => ({}));
      note.className = "msg warn";
      note.textContent = payload.error || "Save failed.";
      return;
    }
    dispatchBox.checked = false;
    tokenInput.placeholder = "Paste a GitHub token";
    note.className = "meta";
    note.textContent = "Token cleared.";
  });
  root.appendChild(
    el("div", { className: "panel stack" }, [
      el("h3", { text: "Target" }),
      el("div", { className: "control" }, [paramLabel("Remote repos", "settings-remote-repos"), remoteRepos]),
      el("div", { className: "control" }, [paramLabel("Default branch", "settings-branch"), defaultBranch]),
    ])
  );
  root.appendChild(
    el("div", { className: "panel stack" }, [
      el("h3", { text: "Access" }),
      el("div", { className: "path-row" }, [paramLabel("Token", "settings-token"), tokenInput, clearToken]),
      dispatchLabel,
      el("div", { className: "meta" }, [
        el("a", { href: "/docs/remote-setup.md", text: "Remote setup" }),
      ]),
      row,
      note,
    ])
  );
}

async function renderCatalog(root, current, stored) {
  const schemaRes = await fetch("/api/schema");
  const schema = schemaRes.ok ? await schemaRes.json() : { algorithms: [] };
  const catalogNote = el("div", { className: "meta" });
  const catalogHost = el("div", { className: "stack catalog-host" });
  const storedCatalog = current.catalog && typeof current.catalog === "object" ? current.catalog : {};

  function writeCatalog(key, patch) {
    storedCatalog[key] = { ...(storedCatalog[key] || {}), ...patch };
  }

  for (const algo of schema.algorithms || []) {
    const block = el("details", { className: "panel stack catalog-algo", open: "" }, [
      el("summary", { text: algo.name }),
    ]);
    const groups = new Map();
    for (const field of algo.fields || []) {
      const topic = fieldTopic(algo.name, field.name);
      if (!groups.has(topic)) groups.set(topic, []);
      groups.get(topic).push(field);
    }
    const core = new Set(algo.core_offer || []);
    for (const [topic, fields] of groups) {
      const group = el("div", { className: "stack catalog-topic" }, [el("h4", { text: topic })]);
      for (const field of fields) {
        const key = `${algo.name}:${field.name}`;
        const stored = storedCatalog[key] || {};
        const searchOn = stored.search ?? field.searchable;
        const armOn =
          stored.arm ??
          ARM_FLAGS.has(field.name);
        const range = el("input", {
          type: "text",
          value: stored.range || "",
          placeholder: "lo:hi or list",
        });
        const searchChip = el("button", { type: "button", className: "chip", text: "Search" });
        const armChip = el("button", { type: "button", className: "chip", text: "Arm" });
        searchChip.hidden = !field.searchable;
        armChip.hidden = !ARM_FLAGS.has(field.name);
        searchChip.classList.toggle("on", !!searchOn && field.searchable);
        armChip.classList.toggle("on", !!armOn && ARM_FLAGS.has(field.name));
        bindHelp(searchChip, "settings-search");
        bindHelp(armChip, "settings-arm");
        const rangeWrap = el("div", { className: "control catalog-range" }, [
          paramLabel("range", "settings-range"),
          range,
        ]);
        const paintOffer = () => {
          rangeWrap.hidden = !field.searchable || !searchChip.classList.contains("on");
        };
        paintOffer();
        searchChip.addEventListener("click", () => {
          searchChip.classList.toggle("on");
          writeCatalog(key, {
            search: searchChip.classList.contains("on"),
            arm: armChip.classList.contains("on"),
            range: range.value.trim(),
          });
          paintOffer();
        });
        armChip.addEventListener("click", () => {
          armChip.classList.toggle("on");
          writeCatalog(key, {
            search: searchChip.classList.contains("on"),
            arm: armChip.classList.contains("on"),
            range: range.value.trim(),
          });
        });
        range.addEventListener("input", () => {
          writeCatalog(key, {
            search: searchChip.classList.contains("on"),
            arm: armChip.classList.contains("on"),
            range: range.value.trim(),
          });
        });
        const name = paramLabel(field.name, field.name);
        const row = el("div", { className: `catalog-row${core.has(field.name) || field.core ? " catalog-core" : ""}` }, [
          name,
          el("div", { className: "catalog-offers" }, [searchChip, armChip]),
          rangeWrap,
        ]);
        group.appendChild(row);
      }
      block.appendChild(group);
    }
    catalogHost.appendChild(block);
  }
  const saveCatalog = el("button", { type: "button", text: "Save catalog" });
  saveCatalog.addEventListener("click", async () => {
    catalogNote.textContent = "";
    catalogNote.className = "meta";
    const response = await postSettings({
      data_dir: stored.data_dir,
      out_dir: stored.out_dir,
      param_catalog: storedCatalog,
    });
    catalogNote.textContent = response.ok ? "Catalog saved." : "Catalog save failed.";
  });
  root.appendChild(
    el("div", { className: "panel stack" }, [
      el("h3", { text: "Search and arm catalog" }),
      el("div", {
        className: "meta",
        text: "The catalog can only narrow the schema. A fresh install offers the current core.",
      }),
      catalogHost,
      saveCatalog,
      catalogNote,
    ])
  );
}

function postSettings(body) {
  return fetch("/api/settings", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}
