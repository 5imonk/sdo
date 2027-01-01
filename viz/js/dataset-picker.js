// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { el } from "./charts.js";

const GROUP_ORDER = ["real", "synthetic", "example", "external"];

export function mountDatasetPicker(host, { targets, selected, multiple, onChange }) {
  const chosen = selected instanceof Set ? selected : new Set(selected || []);
  const wrap = el("div", { className: "dataset-picker" });
  const summary = el("button", {
    type: "button",
    className: "dataset-picker-summary",
    "aria-expanded": "false",
    "aria-haspopup": "listbox",
  });
  const panel = el("div", { className: "dataset-picker-panel" });
  const filter = el("input", {
    type: "search",
    placeholder: "Filter",
    className: "dataset-picker-filter",
    "aria-label": "Filter datasets",
  });
  const list = el("div", { className: "dataset-picker-list" });
  panel.append(filter, list);
  panel.hidden = true;
  wrap.append(summary, panel);
  host.appendChild(wrap);

  const groups = new Map();
  for (const target of targets) {
    const top = String(target.id || "").split("/")[0] || "other";
    if (!groups.has(top)) groups.set(top, []);
    groups.get(top).push(target);
  }
  const ordered = [
    ...GROUP_ORDER.filter((name) => groups.has(name)),
    ...[...groups.keys()].filter((name) => !GROUP_ORDER.includes(name)),
  ];

  function labelOf() {
    const ids = [...chosen];
    if (!ids.length) return multiple ? "Choose datasets" : "Choose a file";
    if (ids.length === 1) return ids[0];
    return `${ids.length} datasets`;
  }

  function paintSummary() {
    summary.textContent = labelOf();
  }

  function emit() {
    paintSummary();
    onChange([...chosen]);
  }

  function paintList() {
    const needle = filter.value.trim().toLowerCase();
    list.replaceChildren();
    for (const name of ordered) {
      const members = groups.get(name).filter((target) => {
        if (!needle) return true;
        return String(target.label || target.id).toLowerCase().includes(needle);
      });
      if (!members.length) continue;
      const open = members.some((target) => chosen.has(target.id));
      const details = el("details", { className: "dataset-picker-group" });
      if (open || needle) details.open = true;
      details.appendChild(el("summary", { text: name }));
      if (multiple) {
        const all = el("input", { type: "checkbox" });
        all.checked = members.every((target) => chosen.has(target.id));
        all.addEventListener("change", () => {
          for (const target of members) {
            if (all.checked) chosen.add(target.id);
            else chosen.delete(target.id);
          }
          paintList();
          emit();
        });
        details.appendChild(el("label", { className: "col-all" }, [all, "All"]));
      }
      const families = new Map();
      for (const target of members) {
        const parts = String(target.id || "").split("/");
        const family = parts.length >= 2 ? parts[1].replace(/\.arff$/, "") : "";
        if (!families.has(family)) families.set(family, []);
        families.get(family).push(target);
      }
      for (const [family, rows] of families) {
        const host = family
          ? el("details", { className: "dataset-picker-family" })
          : details;
        if (family) {
          if (rows.some((target) => chosen.has(target.id)) || needle) host.open = true;
          host.appendChild(el("summary", { text: family }));
        }
        for (const target of rows) {
          const input = el("input", {
            type: multiple ? "checkbox" : "radio",
            name: multiple ? undefined : "dataset-picker",
            value: target.id,
          });
          input.checked = chosen.has(target.id);
          input.addEventListener("change", () => {
            if (multiple) {
              if (input.checked) chosen.add(target.id);
              else chosen.delete(target.id);
            } else if (input.checked) {
              chosen.clear();
              chosen.add(target.id);
            }
            emit();
          });
          const short = String(target.label || target.id).startsWith(`${name}/`)
            ? String(target.label || target.id).slice(name.length + 1)
            : target.label || target.id;
          const extra = target.n_files != null ? ` (${target.n_files})` : "";
          host.appendChild(el("label", {}, [input, short + extra]));
        }
        if (family) details.appendChild(host);
      }
      list.appendChild(details);
    }
  }

  function setOpen(open) {
    panel.hidden = !open;
    summary.setAttribute("aria-expanded", open ? "true" : "false");
    if (open) filter.focus();
    else summary.focus();
  }

  summary.addEventListener("click", () => {
    setOpen(panel.hidden);
  });
  filter.addEventListener("input", paintList);
  wrap.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !panel.hidden) {
      event.preventDefault();
      setOpen(false);
    }
  });
  document.addEventListener("pointerdown", (event) => {
    if (!wrap.isConnected) return;
    if (!panel.hidden && !wrap.contains(event.target)) setOpen(false);
  });
  paintSummary();
  paintList();

  return {
    setSelected(ids) {
      chosen.clear();
      for (const id of ids || []) chosen.add(id);
      paintSummary();
      paintList();
    },
    selected() {
      return [...chosen];
    },
  };
}
