import { el } from "../charts.js";
import { pickDirectory } from "../dialog.js";
import { SETTINGS_MODES, viewTitle } from "../modes.js";

export function unmount() {}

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
        el("div", { className: "meta", text: "Data catalog and report folder for this dashboard." }),
      ]),
    ])
  );
  const res = await fetch("/api/settings");
  if (!res.ok) throw new Error(await res.text());
  const current = await res.json();
  const dataInput = el("input", { type: "text", className: "path-input", value: current.data_dir || "" });
  const outInput = el("input", { type: "text", className: "path-input", value: current.out_dir || "" });
  const note = el("div", { className: "meta" });
  const save = el("button", { type: "button", className: "primary", text: "Save" });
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
      note.textContent = body.error || "Save failed.";
      return;
    }
    dataInput.value = body.data_dir || dataInput.value;
    outInput.value = body.out_dir || outInput.value;
    note.textContent = "Saved.";
  });
  root.appendChild(
    el("div", { className: "panel stack" }, [
      pathRow("Data", dataInput),
      pathRow("Reports", outInput),
      el("div", { className: "row-actions" }, [save]),
      note,
    ])
  );
}
