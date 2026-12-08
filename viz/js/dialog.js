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

/** Entwurf speichern, Workflow starten, oder abbrechen. */
export function askGithubAction() {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    const finish = (value) => {
      backdrop.remove();
      resolve(value);
    };
    const draftBtn = el("button", { type: "button", text: "Entwurf speichern" });
    const runBtn = el("button", { type: "button", className: "primary", text: "Auf GitHub starten" });
    const cancelBtn = el("button", { type: "button", text: "Abbrechen" });
    draftBtn.addEventListener("click", () => finish("draft"));
    runBtn.addEventListener("click", () => finish("dispatch"));
    cancelBtn.addEventListener("click", () => finish(null));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(null);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "GitHub Actions" }),
        el("p", {
          text: "Entwurf schreibt das Szenario und den gh-Befehl, ohne einen Lauf zu starten. Auf GitHub starten schickt das Szenario, sobald es committet und gepusht ist.",
        }),
        el("div", { className: "row-actions" }, [draftBtn, runBtn, cancelBtn]),
      ])
    );
    document.body.appendChild(backdrop);
    runBtn.focus();
  });
}

/** Ask archive / overwrite / cancel for an occupied slot. Resolves to "archive", "overwrite", or null. */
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
