import { el } from "../charts.js";
import { pickDirectory } from "../dialog.js";
import {
  CLUSTER_FAVORITE_CAP,
  KPI_CATALOG,
  OUTLIER_FAVORITE_CAP,
  clearFavoriteCache,
  normalizeFavorites,
} from "../kpis.js";
import { SETTINGS_MODES, viewTitle } from "../modes.js";

export function unmount() {}

const STAR =
  '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 2.6l2.7 5.5 6.1.9-4.4 4.3 1 6.1L12 16.5 6.6 19.4l1-6.1L3.2 9l6.1-.9z"/></svg>';

function pathRow(label, input) {
  const browse = el("button", { type: "button", text: "Browse" });
  browse.addEventListener("click", async () => {
    const picked = await pickDirectory(input.value.trim());
    if (picked) input.value = picked;
  });
  return el("div", { className: "path-row" }, [
    el("label", { text: label }),
    input,
    browse,
  ]);
}

export async function mount(root) {
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("div", { className: "title-stack" }, [
        viewTitle("Settings", SETTINGS_MODES, "settings"),
        el("div", { className: "meta", text: "Data catalog, report folder, and the KPIs shown on reports and visualization." }),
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
  const dataInput = el("input", { type: "text", className: "path-input", value: stored.data_dir });
  const outInput = el("input", { type: "text", className: "path-input", value: stored.out_dir });
  const pareoInput = el("input", { type: "text", className: "path-input", value: current.pareo_root || "" });
  const binaryInput = el("input", { type: "text", className: "path-input", value: current.eval_binary || "" });
  const metricCluster = el("input", { type: "text", value: current.default_metric_cluster || "ari" });
  const metricOutlier = el("input", { type: "text", value: current.default_metric_outlier || "outlier-roc-auc" });
  const remoteRepos = el("input", { type: "text", value: (current.remote_repos || ["5imonk/sdo"]).join(", ") });
  const defaultBranch = el("input", { type: "text", value: current.default_branch || "eval/standalone" });
  const chartDefault = el("input", { type: "text", value: current.chart_default || "horizon" });
  const seedDefault = el("input", { type: "text", value: current.seed || "0" });
  const repeatsDefault = el("input", { type: "text", value: current.n_repeats || "1" });
  const placeDefault = el("input", { type: "text", value: current.place || "local" });
  const logDockBox = el("input", { type: "checkbox" });
  logDockBox.checked = current.log_dock !== false;
  const archiveBox = el("input", { type: "checkbox" });
  archiveBox.checked = current.archive_default === true;
  const tokenInput = el("input", {
    type: "password",
    className: "path-input",
    value: "",
    placeholder: current.token_set ? "Token is set" : "Paste a GitHub token",
  });
  const dispatchBox = el("input", { type: "checkbox" });
  dispatchBox.checked = current.dispatch === true;
  const clearToken = el("button", { type: "button", text: "Clear token" });
  const pathNote = el("div", { className: "meta" });
  const save = el("button", { type: "button", className: "primary", text: "Save" });
  save.addEventListener("click", async () => {
    pathNote.textContent = "";
    pathNote.className = "meta";
    const response = await postSettings({
      data_dir: dataInput.value.trim(),
      out_dir: outInput.value.trim(),
      kpi_favorites: favoritePayload(),
      github_token: tokenInput.value.trim() || undefined,
      dispatch: dispatchBox.checked,
      pareo_root: pareoInput.value.trim(),
      eval_binary: binaryInput.value.trim(),
      default_metric_cluster: metricCluster.value.trim(),
      default_metric_outlier: metricOutlier.value.trim(),
      remote_repos: remoteRepos.value.split(",").map((item) => item.trim()).filter(Boolean),
      default_branch: defaultBranch.value.trim(),
      chart_default: chartDefault.value.trim(),
      seed: seedDefault.value.trim(),
      n_repeats: repeatsDefault.value.trim(),
      place: placeDefault.value.trim(),
      log_dock: logDockBox.checked,
      archive_default: archiveBox.checked,
    });
    const body = await response.json().catch(() => ({}));
    if (!response.ok) {
      pathNote.className = "msg warn";
      pathNote.textContent = body.error || "Save failed.";
      return;
    }
    stored.data_dir = body.data_dir || dataInput.value;
    stored.out_dir = body.out_dir || outInput.value;
    dataInput.value = stored.data_dir;
    outInput.value = stored.out_dir;
    applyFavorites(body.kpi_favorites);
    clearFavoriteCache();
    pathNote.textContent = "Saved.";
  });
  root.appendChild(
    el("div", { className: "panel stack" }, [
      pathRow("Data", dataInput),
      pathRow("Reports", outInput),
      pathRow("Pareo", pareoInput),
      pathRow("Eval binary", binaryInput),
      el("div", { className: "control" }, [el("label", { text: "Default ranking, clustering" }), metricCluster]),
      el("div", { className: "control" }, [el("label", { text: "Default ranking, outlier" }), metricOutlier]),
      el("div", { className: "control" }, [el("label", { text: "Remote repos" }), remoteRepos]),
      el("div", { className: "control" }, [el("label", { text: "Default branch" }), defaultBranch]),
      el("div", { className: "control" }, [el("label", { text: "Chart default" }), chartDefault]),
      el("div", { className: "control" }, [el("label", { text: "Default seed" }), seedDefault]),
      el("div", { className: "control" }, [el("label", { text: "Default repeats" }), repeatsDefault]),
      el("div", { className: "control" }, [el("label", { text: "Default place" }), placeDefault]),
      el("label", { className: "radio" }, [logDockBox, "Log dock"]),
      el("label", { className: "radio" }, [archiveBox, "Show archive by default"]),
      el("div", { className: "path-row" }, [el("label", { text: "Token" }), tokenInput, clearToken]),
      el("label", { className: "radio" }, [dispatchBox, "Dispatch workflows"]),
      el("div", { className: "meta" }, [
        el("a", { href: "/docs/remote-setup.md", text: "Remote setup" }),
      ]),
      el("div", { className: "row-actions" }, [save]),
      pathNote,
    ])
  );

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

  const schemaRes = await fetch("/api/schema");
  const schema = schemaRes.ok ? await schemaRes.json() : { algorithms: [] };
  const catalogNote = el("div", { className: "meta" });
  const catalogHost = el("div", { className: "stack" });
  const storedCatalog = current.catalog && typeof current.catalog === "object" ? current.catalog : {};
  for (const algo of schema.algorithms || []) {
    const block = el("div", { className: "stack" }, [el("h4", { text: algo.name })]);
    for (const field of algo.fields || []) {
      const search = el("input", { type: "checkbox" });
      const arm = el("input", { type: "checkbox" });
      const range = el("input", { type: "text", value: storedCatalog[`${algo.name}:${field.name}`]?.range || "" , placeholder: "range or list" });
      const levels = el("input", { type: "text", value: storedCatalog[`${algo.name}:${field.name}`]?.levels || "", placeholder: "levels" });
      const key = `${algo.name}:${field.name}`;
      search.checked = storedCatalog[key]?.search ?? field.searchable;
      arm.checked =
        storedCatalog[key]?.arm ??
        [
          "weighted-sampling",
          "weighted-observe",
          "sample-repair",
          "ratio-agg",
          "observe-ratio-agg",
          "absolute-outlier-agg",
          "relative-outlier-agg",
          "label-outliers",
          "weight-labels-by-fit",
        ].includes(field.name);
      search.disabled = !field.searchable;
      block.appendChild(
        el("label", { className: "radio" }, [search, `${field.name} search`, arm, "arm", range, levels])
      );
      range.addEventListener("input", () => {
        storedCatalog[key] = { ...(storedCatalog[key] || {}), search: search.checked, arm: arm.checked, range: range.value.trim(), levels: levels.value.trim() };
      });
      search.addEventListener("change", () => {
        storedCatalog[key] = { ...(storedCatalog[key] || {}), search: search.checked, arm: arm.checked, range: range.value.trim(), levels: levels.value.trim() };
      });
      arm.addEventListener("change", () => {
        storedCatalog[key] = { ...(storedCatalog[key] || {}), search: search.checked, arm: arm.checked, range: range.value.trim(), levels: levels.value.trim() };
      });
      levels.addEventListener("input", () => {
        storedCatalog[key] = { ...(storedCatalog[key] || {}), search: search.checked, arm: arm.checked, range: range.value.trim(), levels: levels.value.trim() };
      });
    }
    catalogHost.appendChild(block);
  }
  const saveCatalog = el("button", { type: "button", text: "Save catalog" });
  saveCatalog.addEventListener("click", async () => {
    const response = await postSettings({
      data_dir: stored.data_dir,
      out_dir: stored.out_dir,
      kpi_favorites: favoritePayload(),
      param_catalog: storedCatalog,
      dispatch: dispatchBox.checked,
    });
    catalogNote.textContent = response.ok ? "Catalog saved." : "Catalog save failed.";
  });
  clearToken.addEventListener("click", async () => {
    tokenInput.value = "";
    await postSettings({
      data_dir: stored.data_dir,
      out_dir: stored.out_dir,
      github_token: "",
      dispatch: false,
    });
    dispatchBox.checked = false;
    tokenInput.placeholder = "Paste a GitHub token";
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
