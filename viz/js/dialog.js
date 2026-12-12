import { el } from "./charts.js";

/** Ask whether the run should draw fresh seeds. Resolves to "yes", "no", or null. */
export function askSeedChoice() {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    const finish = (value) => {
      backdrop.remove();
      resolve(value);
    };
    const yesBtn = el("button", { type: "button", className: "primary", text: "Ja" });
    const noBtn = el("button", { type: "button", text: "Nein" });
    const cancelBtn = el("button", { type: "button", text: "Abbrechen" });
    yesBtn.addEventListener("click", () => finish("yes"));
    noBtn.addEventListener("click", () => finish("no"));
    cancelBtn.addEventListener("click", () => finish(null));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(null);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "Neue Zufalls-Seeds?" }),
        el("p", {
          text: "Ja würfelt den Auswertungs-Seed neu, und bei aktiver Suche auch den Search-Seed. Nein behält die eingetragenen Werte.",
        }),
        el("div", { className: "row-actions" }, [yesBtn, noBtn, cancelBtn]),
      ])
    );
    document.body.appendChild(backdrop);
    yesBtn.focus();
  });
}

/** Ask whether a single run should write a scatter. Resolves to "on", "off", or null. */
export function askVizChoice() {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    const finish = (value) => {
      backdrop.remove();
      resolve(value);
    };
    const onBtn = el("button", { type: "button", className: "primary", text: "Mit Visualisierung" });
    const offBtn = el("button", { type: "button", text: "Ohne Visualisierung" });
    const cancelBtn = el("button", { type: "button", text: "Abbrechen" });
    onBtn.addEventListener("click", () => finish("on"));
    offBtn.addEventListener("click", () => finish("off"));
    cancelBtn.addEventListener("click", () => finish(null));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(null);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "Visualisierung?" }),
        el("p", {
          text: "Mit Visualisierung schreibt den Scatter, ohne lässt ihn weg. Eine Suche schreibt keinen Scatter.",
        }),
        el("div", { className: "row-actions" }, [onBtn, offBtn, cancelBtn]),
      ])
    );
    document.body.appendChild(backdrop);
    onBtn.focus();
  });
}

/** Hinweis, der nur bestätigt wird. */
function showNotice(title, text) {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    const finish = () => {
      backdrop.remove();
      resolve();
    };
    const okBtn = el("button", { type: "button", className: "primary", text: "OK" });
    okBtn.addEventListener("click", finish);
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish();
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: title }),
        el("p", { text }),
        el("div", { className: "row-actions" }, [okBtn]),
      ])
    );
    document.body.appendChild(backdrop);
    okBtn.focus();
  });
}

/** Shard-Produkt liegt über dem GitHub-Job-Limit. Die Datei wird nicht geschrieben. */
export function showJobLimit({ jobs, trials, files, repeats, arms, experiments, datasets }) {
  const text =
    `GitHub erlaubt höchstens 256 Jobs. Dieses Szenario hätte ${jobs}: ` +
    `${trials} × ${files} × ${repeats} × ${arms} × ${experiments} × ${datasets} ` +
    "(Trials × Dateien × Wiederholungen × Arme × Läufe × Datensätze). " +
    "Die Shard-Zahlen in der Leiste senken, dann erneut starten.";
  return showNotice("Zu viele Jobs", text);
}

/** Copybare git- und gh-Befehle für den manuellen Actions-Start. */
export function showGithubCommands({ commands, command, name }) {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    const finish = () => {
      backdrop.remove();
      resolve();
    };
    const text = String(commands || command || "").trim();
    const pre = el("pre", { className: "cli", text });
    const copyBtn = el("button", { type: "button", className: "primary", text: "Kopieren" });
    const closeBtn = el("button", { type: "button", text: "Schließen" });
    copyBtn.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(text);
        copyBtn.textContent = "Kopiert";
      } catch {
        const range = document.createRange();
        range.selectNodeContents(pre);
        const sel = window.getSelection();
        sel.removeAllRanges();
        sel.addRange(range);
        copyBtn.textContent = "Markiert";
      }
    });
    closeBtn.addEventListener("click", finish);
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish();
    });
    const title = name ? `Befehle für ${name}` : "GitHub Actions";
    backdrop.appendChild(
      el("div", { className: "modal wide" }, [
        el("h3", { text: title }),
        el("p", {
          text: "Commit und Push selbst ausführen. Liegt die Datei schon auf dem Remote, reicht die letzte Zeile.",
        }),
        pre,
        el("div", { className: "row-actions" }, [copyBtn, closeBtn]),
      ])
    );
    document.body.appendChild(backdrop);
    copyBtn.focus();
  });
}

/**
 * Ziel ist belegt. Resolves to "archive", "delete", or null.
 * Archivieren behält den bisherigen Stand, Löschen entfernt ihn.
 */
export function askRestore(label) {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    const finish = (value) => {
      backdrop.remove();
      resolve(value);
    };
    const archiveBtn = el("button", { type: "button", className: "primary", text: "Bisherigen archivieren" });
    const deleteBtn = el("button", { type: "button", className: "danger", text: "Bisherigen löschen" });
    const cancelBtn = el("button", { type: "button", text: "Abbrechen" });
    archiveBtn.addEventListener("click", () => finish("archive"));
    deleteBtn.addEventListener("click", () => finish("delete"));
    cancelBtn.addEventListener("click", () => finish(null));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(null);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "Wiederherstellen" }),
        el("p", {
          text: `Für ${label} liegt schon ein aktiver Stand. Der bisherige Stand kann ins Archiv wandern oder gelöscht werden, bevor der archivierte Stand zurückkommt.`,
        }),
        el("div", { className: "row-actions" }, [archiveBtn, deleteBtn, cancelBtn]),
      ])
    );
    document.body.appendChild(backdrop);
    archiveBtn.focus();
  });
}

/** Ask whether to delete. Resolves to true or false. */
export function askDelete(label) {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    const finish = (value) => {
      backdrop.remove();
      resolve(value);
    };
    const deleteBtn = el("button", { type: "button", className: "danger", text: "Löschen" });
    const cancelBtn = el("button", { type: "button", text: "Abbrechen" });
    deleteBtn.addEventListener("click", () => finish(true));
    cancelBtn.addEventListener("click", () => finish(false));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(false);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "Löschen" }),
        el("p", { text: `${label} wirklich löschen?` }),
        el("div", { className: "row-actions" }, [deleteBtn, cancelBtn]),
      ])
    );
    document.body.appendChild(backdrop);
    cancelBtn.focus();
  });
}

export function askSlotAction(slotLabel) {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    const finish = (value) => {
      backdrop.remove();
      resolve(value);
    };
    const archiveBtn = el("button", { type: "button", className: "primary", text: "Archivieren" });
    const overwriteBtn = el("button", { type: "button", className: "danger", text: "Überschreiben" });
    const cancelBtn = el("button", { type: "button", text: "Abbrechen" });
    archiveBtn.addEventListener("click", () => finish("archive"));
    overwriteBtn.addEventListener("click", () => finish("overwrite"));
    cancelBtn.addEventListener("click", () => finish(null));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(null);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "Aktiver Stand belegt" }),
        el("p", {
          text: `Für ${slotLabel} liegt schon ein Stand unter out/. Archivieren behält ihn unter out/archive/; Überschreiben löscht ihn.`,
        }),
        el("div", { className: "row-actions" }, [archiveBtn, overwriteBtn, cancelBtn]),
      ])
    );
    document.body.appendChild(backdrop);
    archiveBtn.focus();
  });
}
