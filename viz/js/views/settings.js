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
  const pathNote = el("div", { className: "meta" });
  const save = el("button", { type: "button", className: "primary", text: "Save" });
  save.addEventListener("click", async () => {
    pathNote.textContent = "";
    pathNote.className = "meta";
    const response = await postSettings({
      data_dir: dataInput.value.trim(),
      out_dir: outInput.value.trim(),
      kpi_favorites: favoritePayload(),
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
}

function postSettings(body) {
  return fetch("/api/settings", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}
