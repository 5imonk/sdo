import { el } from "../charts.js";
import {
  DEFAULTS,
  NUMBER_FIELDS,
  PRESET_NOV8,
  commandsFor,
  formatCommand,
} from "../params.js";

let pollTimer = 0;

export function unmount() {
  window.clearInterval(pollTimer);
  pollTimer = 0;
}

export async function mount(root) {
  window.clearInterval(pollTimer);
  const catalog = await fetch("/api/datasets").then(async (res) => {
    if (!res.ok) throw new Error(await res.text());
    return res.json();
  });

  const state = {
    params: { ...DEFAULTS },
    selected: new Set(),
    running: false,
  };

  root.appendChild(
    el("div", { className: "view-header" }, [
      el("h2", { text: "Lauf" }),
      el("div", { className: "meta", text: catalog.data_dir }),
    ])
  );

  const status = el("div", { className: "msg info", text: "Kein Lauf aktiv." });
  root.appendChild(status);

  const actions = el("div", { className: "row-actions" });
  const presetBtn = el("button", { type: "button", text: "Stand 8. Nov." });
  const allBtn = el("button", { type: "button", text: "Alle Datensätze" });
  const noneBtn = el("button", { type: "button", text: "Keine" });
  const startBtn = el("button", { type: "button", className: "primary", text: "Start" });
  const stopBtn = el("button", { type: "button", className: "danger", text: "Stop", disabled: "disabled" });
  actions.append(presetBtn, allBtn, noneBtn, startBtn, stopBtn);
  root.appendChild(actions);

  const datasetPanel = el("div", { className: "panel" }, [el("h3", { text: "Datensätze" })]);
  const grid = el("div", { className: "check-grid" });
  const boxes = [];
  for (const target of catalog.targets) {
    const input = el("input", { type: "checkbox", value: target.id });
    input.addEventListener("change", () => {
      if (input.checked) state.selected.add(target.id);
      else state.selected.delete(target.id);
      refreshPreview();
    });
    boxes.push({ target, input });
    grid.appendChild(
      el("label", {}, [
        input,
        `${target.label}`,
        el("span", { className: "n", text: ` (${target.n_files})` }),
      ])
    );
  }
  datasetPanel.appendChild(grid);
  root.appendChild(datasetPanel);

  const form = el("div", { className: "controls" });
  const inputs = {};
  for (const [key, label] of NUMBER_FIELDS) {
    const input = el("input", { type: "text", value: state.params[key], id: `f-${key}` });
    input.addEventListener("input", () => {
      state.params[key] = input.value.trim();
      refreshPreview();
    });
    inputs[key] = input;
    form.appendChild(el("div", { className: "control" }, [el("label", { text: label, for: `f-${key}` }), input]));
  }
  const batch = el("select", { id: "f-batch" });
  for (const mode of ["parallel", "incremental"]) {
    batch.appendChild(el("option", { value: mode, text: mode }));
  }
  batch.value = state.params.batch_mode;
  batch.addEventListener("change", () => {
    state.params.batch_mode = batch.value;
    refreshPreview();
  });
  inputs.batch_mode = batch;
  form.appendChild(el("div", { className: "control" }, [el("label", { text: "batch", for: "f-batch" }), batch]));
  root.appendChild(form);

  const flagBox = el("div", { className: "panel flags" });
  const flagInputs = {};
  for (const [key, label] of [
    ["no_weighted_sampling", "Sampling aus"],
    ["weighted_observe", "Observe gewichtet"],
    ["no_importance_weighted", "beides aus"],
    ["reverse_warmup", "Reverse-Warmup"],
    ["no_viz", "kein Scatter"],
  ]) {
    const input = el("input", { type: "checkbox" });
    input.checked = state.params[key];
    input.addEventListener("change", () => {
      state.params[key] = input.checked;
      refreshPreview();
    });
    flagInputs[key] = input;
    flagBox.appendChild(el("label", {}, [input, label]));
  }
  root.appendChild(flagBox);

  root.appendChild(el("h3", { text: "Kommando" }));
  const preview = el("pre", { className: "terminal" });
  root.appendChild(preview);
  root.appendChild(el("h3", { text: "Protokoll" }));
  const log = el("pre", { className: "terminal", text: "" });
  root.appendChild(log);

  function selectedTargets() {
    return catalog.targets.filter((t) => state.selected.has(t.id));
  }

  function refreshPreview() {
    const targets = selectedTargets();
    if (targets.length === 0) {
      preview.textContent = "Keine Datensätze gewählt.";
      return;
    }
    const cmds = commandsFor(targets, state.params, catalog.data_dir);
    preview.textContent = cmds.map(formatCommand).join("\n");
  }

  function applyParams(next) {
    state.params = { ...next };
    for (const [key] of NUMBER_FIELDS) inputs[key].value = state.params[key];
    inputs.batch_mode.value = state.params.batch_mode;
    for (const key of Object.keys(flagInputs)) flagInputs[key].checked = state.params[key];
    refreshPreview();
  }

  function setSelection(ids) {
    state.selected = new Set(ids);
    for (const box of boxes) box.input.checked = state.selected.has(box.target.id);
    refreshPreview();
  }

  presetBtn.addEventListener("click", () => {
    applyParams(PRESET_NOV8);
    setSelection(catalog.targets.map((t) => t.id));
  });
  allBtn.addEventListener("click", () => setSelection(catalog.targets.map((t) => t.id)));
  noneBtn.addEventListener("click", () => setSelection([]));

  function setBusy(running) {
    state.running = running;
    startBtn.disabled = running;
    stopBtn.disabled = !running;
    presetBtn.disabled = running;
  }

  async function refreshStatus() {
    const res = await fetch("/api/run");
    if (!res.ok) return;
    const body = await res.json();
    setBusy(body.running);
    if (!body.running && !body.commands.length) {
      status.className = "msg info";
      status.textContent = "Kein Lauf aktiv.";
    } else if (body.running) {
      status.className = "msg info";
      status.textContent = `Läuft: Ziel ${body.target_index + 1} von ${body.n_targets}.`;
    } else if (body.stopped) {
      status.className = "msg warn";
      status.textContent = "Lauf abgebrochen.";
    } else if (body.exit_code === 0) {
      status.className = "msg info";
      status.textContent = "Lauf fertig (Exit 0). Berichte unter Ergebnisse.";
    } else {
      status.className = "msg warn";
      status.textContent = `Lauf beendet (Exit ${body.exit_code}).`;
    }
    log.textContent = body.log || "";
    log.scrollTop = log.scrollHeight;
    if (body.running && body.commands.length) {
      preview.textContent = body.commands.join("\n");
    }
  }

  startBtn.addEventListener("click", async () => {
    const targets = [...state.selected];
    if (targets.length === 0) {
      status.className = "msg warn";
      status.textContent = "Mindestens einen Datensatz wählen.";
      return;
    }
    const res = await fetch("/api/run", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ targets, ...state.params }),
    });
    const body = await res.json().catch(() => ({}));
    if (!res.ok) {
      status.className = "msg warn";
      status.textContent = body.error || `Start fehlgeschlagen (HTTP ${res.status}).`;
      return;
    }
    if (body.commands) preview.textContent = body.commands.join("\n");
    await refreshStatus();
  });

  stopBtn.addEventListener("click", async () => {
    await fetch("/api/run/stop", { method: "POST" });
    await refreshStatus();
  });

  refreshPreview();
  await refreshStatus();
  pollTimer = window.setInterval(() => {
    refreshStatus().catch(() => {});
  }, 1000);
}
