import { el } from "./charts.js";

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
