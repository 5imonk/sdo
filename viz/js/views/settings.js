import { el } from "../charts.js";

export function unmount() {}

export async function mount(root) {
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("h2", { text: "Pfade" }),
      el("div", { className: "meta", text: "Datenkatalog und Berichtsordner für diese Oberfläche." }),
    ])
  );
  const res = await fetch("/api/settings");
  if (!res.ok) throw new Error(await res.text());
  const current = await res.json();
  const dataInput = el("input", { type: "text", className: "path-input", value: current.data_dir || "" });
  const outInput = el("input", { type: "text", className: "path-input", value: current.out_dir || "" });
  const note = el("div", { className: "meta" });
  const save = el("button", { type: "button", className: "primary", text: "Speichern" });
  save.addEventListener("click", async () => {
    note.textContent = "";
    note.className = "meta";
    const response = await fetch("/api/settings", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ data_dir: dataInput.value.trim(), out_dir: outInput.value.trim() }),
    });
    const body = await response.json().catch(() => ({}));
    if (!response.ok) {
      note.className = "msg warn";
      note.textContent = body.error || "Speichern fehlgeschlagen.";
      return;
    }
    dataInput.value = body.data_dir || dataInput.value;
    outInput.value = body.out_dir || outInput.value;
    note.textContent = "Gespeichert.";
  });
  root.appendChild(
    el("div", { className: "panel stack" }, [
      el("div", { className: "control" }, [el("label", { text: "Daten" }), dataInput]),
      el("div", { className: "control" }, [el("label", { text: "Berichte" }), outInput]),
      el("div", { className: "row-actions" }, [save]),
      note,
    ])
  );
}
