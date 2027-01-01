// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { el } from "./charts.js";

let dispatchDialogOpen = false;

function bindModal(backdrop, initial, onCancel) {
  const opener = document.activeElement;
  const onKey = (event) => {
    if (event.key === "Escape") onCancel();
  };
  document.addEventListener("keydown", onKey);
  document.body.appendChild(backdrop);
  if (initial && typeof initial.focus === "function") initial.focus();
  return () => {
    document.removeEventListener("keydown", onKey);
    backdrop.remove();
    if (opener && typeof opener.focus === "function") opener.focus();
  };
}

/** Confirm a GitHub workflow dispatch. Resolves to true only after Start workflow. */
export function askWorkflowDispatch({ workflow, scenario, detail }) {
  if (dispatchDialogOpen) return Promise.resolve(false);
  dispatchDialogOpen = true;
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    let settled = false;
    let closeModal = () => {};
    const finish = (value) => {
      if (settled) return;
      settled = true;
      dispatchDialogOpen = false;
      closeModal();
      resolve(value);
    };
    const startBtn = el("button", { type: "button", className: "primary", text: "Start workflow" });
    const cancelBtn = el("button", { type: "button", text: "Cancel" });
    startBtn.addEventListener("click", () => {
      startBtn.disabled = true;
      cancelBtn.disabled = true;
      finish(true);
    });
    cancelBtn.addEventListener("click", () => finish(false));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(false);
    });
    const name = scenario ? String(scenario) : "this scenario";
    const lines = [
      el("h3", { text: "Start workflow?" }),
      el("p", { text: `Dispatch ${workflow || "the workflow"} for ${name}.` }),
    ];
    if (detail) lines.push(el("p", { text: String(detail) }));
    lines.push(el("div", { className: "row-actions" }, [startBtn, cancelBtn]));
    backdrop.appendChild(el("div", { className: "modal" }, lines));
    closeModal = bindModal(backdrop, cancelBtn, () => finish(false));
  });
}

/** Ask whether the run should draw fresh seeds. Resolves to "yes", "no", or null. */
export function askSeedChoice() {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    let closeModal = () => {};
    const finish = (value) => {
      closeModal();
      resolve(value);
    };
    const yesBtn = el("button", { type: "button", className: "primary", text: "Yes" });
    const noBtn = el("button", { type: "button", text: "No" });
    const cancelBtn = el("button", { type: "button", text: "Cancel" });
    yesBtn.addEventListener("click", () => finish("yes"));
    noBtn.addEventListener("click", () => finish("no"));
    cancelBtn.addEventListener("click", () => finish(null));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(null);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "New random seeds?" }),
        el("p", {
          text: "Yes rolls a new evaluation seed, and the search seed too when a search is active. No keeps the values already filled in.",
        }),
        el("div", { className: "row-actions" }, [yesBtn, noBtn, cancelBtn]),
      ])
    );
    closeModal = bindModal(backdrop, yesBtn, () => finish(null));
  });
}

/** Ask whether a single run should write a scatter. Resolves to "on", "off", or null. */
export function askVizChoice() {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    let closeModal = () => {};
    const finish = (value) => {
      closeModal();
      resolve(value);
    };
    const onBtn = el("button", { type: "button", className: "primary", text: "With visualization" });
    const offBtn = el("button", { type: "button", text: "Without visualization" });
    const cancelBtn = el("button", { type: "button", text: "Cancel" });
    onBtn.addEventListener("click", () => finish("on"));
    offBtn.addEventListener("click", () => finish("off"));
    cancelBtn.addEventListener("click", () => finish(null));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(null);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "Visualization?" }),
        el("p", {
          text: "With visualization writes the scatter; without leaves it out. A search never writes a scatter.",
        }),
        el("div", { className: "row-actions" }, [onBtn, offBtn, cancelBtn]),
      ])
    );
    closeModal = bindModal(backdrop, onBtn, () => finish(null));
  });
}

/** A notice the user only confirms. */
function showNotice(title, text) {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    let closeModal = () => {};
    const finish = () => {
      closeModal();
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
    closeModal = bindModal(backdrop, okBtn, finish);
  });
}

/** The shard product is over the GitHub job limit. The file is not written. */
export function showJobLimit({ jobs, trials, files, repeats, arms, experiments, datasets }) {
  const text =
    `GitHub allows at most 256 jobs. This scenario would be ${jobs}: ` +
    `${trials} × ${files} × ${repeats} × ${arms} × ${experiments} × ${datasets} ` +
    "(trials × files × repeats × arms × runs × datasets). " +
    "Lower the shard counts in the bar, then start again.";
  return showNotice("Too many jobs", text);
}

/** Copyable git and gh commands for a manual Actions start. */
export function showGithubCommands({ commands, command, name, notes, blocks, hint }) {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    let closeModal = () => {};
    const finish = () => {
      closeModal();
      resolve();
    };
    const sections = Array.isArray(blocks) && blocks.length
      ? blocks
      : [{ title: "", text: String(commands || command || "").trim() }];
    const text = sections
      .map((block) => String(block.text || "").trim())
      .filter(Boolean)
      .join("\n\n");
    const copyBtn = el("button", { type: "button", className: "primary", text: "Copy" });
    const closeBtn = el("button", { type: "button", text: "Close" });
    const pres = sections.map((block) => {
      const wrap = [];
      if (block.title) wrap.push(el("p", { className: "meta", text: block.title }));
      wrap.push(el("pre", { className: "cli", text: String(block.text || "").trim() }));
      return wrap;
    }).flat();
    copyBtn.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(text);
        copyBtn.textContent = "Copied";
      } catch {
        const first = backdrop.querySelector("pre.cli");
        if (first) {
          const range = document.createRange();
          range.selectNodeContents(first);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
        }
        copyBtn.textContent = "Selected";
      }
    });
    closeBtn.addEventListener("click", finish);
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish();
    });
    const title = name ? `Commands for ${name}` : "GitHub Actions";
    const children = [
      el("h3", { text: title }),
      el("p", {
        text: hint || "Commit and push yourself. If the file is already on the remote, the last line is enough.",
      }),
    ];
    if (Array.isArray(notes)) {
      for (const note of notes) {
        if (note) children.push(el("p", { text: String(note) }));
      }
    }
    children.push(...pres, el("div", { className: "row-actions" }, [copyBtn, closeBtn]));
    backdrop.appendChild(el("div", { className: "modal wide" }, children));
    closeModal = bindModal(backdrop, copyBtn, finish);
  });
}

/**
 * The target is occupied. Resolves to "archive", "delete", or null.
 * Archive keeps the current state; delete removes it.
 */
export function askRestore(label) {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    let closeModal = () => {};
    const finish = (value) => {
      closeModal();
      resolve(value);
    };
    const archiveBtn = el("button", { type: "button", className: "primary", text: "Archive current" });
    const deleteBtn = el("button", { type: "button", className: "danger", text: "Delete current" });
    const cancelBtn = el("button", { type: "button", text: "Cancel" });
    archiveBtn.addEventListener("click", () => finish("archive"));
    deleteBtn.addEventListener("click", () => finish("delete"));
    cancelBtn.addEventListener("click", () => finish(null));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(null);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "Restore" }),
        el("p", {
          text: `${label} already has an active state. The current state can move to the archive or be deleted before the archived state comes back.`,
        }),
        el("div", { className: "row-actions" }, [archiveBtn, deleteBtn, cancelBtn]),
      ])
    );
    closeModal = bindModal(backdrop, archiveBtn, () => finish(null));
  });
}

/** Ask for a preset name. Resolves to the name, or null when cancelled. */
export function askPresetName() {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    let closeModal = () => {};
    const finish = (value) => {
      closeModal();
      resolve(value);
    };
    const input = el("input", { type: "text" });
    const saveBtn = el("button", { type: "button", className: "primary", text: "Save" });
    const cancelBtn = el("button", { type: "button", text: "Cancel" });
    const submit = () => finish(input.value);
    saveBtn.addEventListener("click", submit);
    cancelBtn.addEventListener("click", () => finish(null));
    input.addEventListener("keydown", (event) => {
      if (event.key === "Enter") {
        event.preventDefault();
        submit();
      }
    });
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(null);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "Save preset" }),
        el("p", {
          text: "Name this parameterization. Letters, digits, dot, underscore, hyphen.",
        }),
        input,
        el("div", { className: "row-actions" }, [saveBtn, cancelBtn]),
      ])
    );
    closeModal = bindModal(backdrop, input, () => finish(null));
  });
}

/** Ask whether to overwrite a named preset. Resolves to true or false. */
export function askOverwrite(label) {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    let closeModal = () => {};
    const finish = (value) => {
      closeModal();
      resolve(value);
    };
    const overwriteBtn = el("button", { type: "button", className: "danger", text: "Overwrite" });
    const cancelBtn = el("button", { type: "button", text: "Cancel" });
    overwriteBtn.addEventListener("click", () => finish(true));
    cancelBtn.addEventListener("click", () => finish(false));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(false);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "Overwrite" }),
        el("p", { text: `${label} already exists. Overwrite it with the current form?` }),
        el("div", { className: "row-actions" }, [overwriteBtn, cancelBtn]),
      ])
    );
    closeModal = bindModal(backdrop, cancelBtn, () => finish(false));
  });
}

/** Ask whether to delete. Resolves to true or false. */
export function askDelete(label) {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    let closeModal = () => {};
    const finish = (value) => {
      closeModal();
      resolve(value);
    };
    const deleteBtn = el("button", { type: "button", className: "danger", text: "Delete" });
    const cancelBtn = el("button", { type: "button", text: "Cancel" });
    deleteBtn.addEventListener("click", () => finish(true));
    cancelBtn.addEventListener("click", () => finish(false));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(false);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "Delete" }),
        el("p", { text: `Delete ${label}?` }),
        el("div", { className: "row-actions" }, [deleteBtn, cancelBtn]),
      ])
    );
    closeModal = bindModal(backdrop, cancelBtn, () => finish(false));
  });
}

export function askSlotAction(slotLabel) {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    let closeModal = () => {};
    const finish = (value) => {
      closeModal();
      resolve(value);
    };
    const archiveBtn = el("button", { type: "button", className: "primary", text: "Archive" });
    const overwriteBtn = el("button", { type: "button", className: "danger", text: "Overwrite" });
    const cancelBtn = el("button", { type: "button", text: "Cancel" });
    archiveBtn.addEventListener("click", () => finish("archive"));
    overwriteBtn.addEventListener("click", () => finish("overwrite"));
    cancelBtn.addEventListener("click", () => finish(null));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(null);
    });
    backdrop.appendChild(
      el("div", { className: "modal" }, [
        el("h3", { text: "Active state is occupied" }),
        el("p", {
          text: `${slotLabel} already has a state under out/. Archive keeps it under out/archive/; overwrite deletes it.`,
        }),
        el("div", { className: "row-actions" }, [archiveBtn, overwriteBtn, cancelBtn]),
      ])
    );
    closeModal = bindModal(backdrop, archiveBtn, () => finish(null));
  });
}

/** Pick a directory via the local server listing. Resolves to a path or null. */
export function pickDirectory(start) {
  return new Promise((resolve) => {
    const backdrop = el("div", { className: "modal-backdrop" });
    let closeModal = () => {};
    const finish = (value) => {
      closeModal();
      resolve(value);
    };
    const current = el("div", { className: "path-current" });
    const list = el("div", { className: "dir-list" });
    const note = el("div", { className: "meta" });
    const upBtn = el("button", { type: "button", text: "Up" });
    const useBtn = el("button", { type: "button", className: "primary", text: "Use this folder" });
    const cancelBtn = el("button", { type: "button", text: "Cancel" });
    let shown = "";
    async function load(path) {
      note.textContent = "";
      const query = path ? `?path=${encodeURIComponent(path)}` : "";
      const res = await fetch(`/api/browse${query}`);
      const body = await res.json().catch(() => ({}));
      if (!res.ok) {
        note.textContent = body.error || "Cannot list this folder.";
        return;
      }
      shown = body.path || "";
      current.textContent = shown;
      upBtn.disabled = !body.parent;
      upBtn.onclick = () => load(body.parent);
      list.replaceChildren();
      for (const dir of body.dirs || []) {
        const row = el("button", { type: "button", className: "dir-row", text: dir.name });
        row.addEventListener("click", () => load(dir.path));
        list.appendChild(row);
      }
      if (!(body.dirs || []).length) {
        list.appendChild(el("div", { className: "meta", text: "No subfolders." }));
      }
    }
    useBtn.addEventListener("click", () => finish(shown || null));
    cancelBtn.addEventListener("click", () => finish(null));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) finish(null);
    });
    backdrop.appendChild(
      el("div", { className: "modal wide" }, [
        el("h3", { text: "Choose folder" }),
        current,
        el("div", { className: "row-actions" }, [upBtn]),
        list,
        note,
        el("div", { className: "row-actions" }, [useBtn, cancelBtn]),
      ])
    );
    closeModal = bindModal(backdrop, useBtn, () => finish(null));
    load(start || "");
  });
}
