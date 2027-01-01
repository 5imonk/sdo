// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { el } from "./charts.js";
import { bindHelp } from "./help.js";
import { iconButton } from "./icons.js";
import { fieldActive, fillRange } from "./params.js";

export function mountAddList(host, { fields, params, core, grid, catalog, algorithm, onChange }) {
  const wrap = el("div", { className: "add-list" });
  const rows = el("div", { className: "add-list-rows" });
  const add = el("select");
  const addBtn = iconButton("plus", { title: "Add" });
  add.setAttribute("aria-label", "Add parameter");
  wrap.append(rows, el("div", { className: "row-actions" }, [add, addBtn]));
  host.appendChild(wrap);

  function included() {
    return fields.filter((field) => params.specs?.[field.key]?.include);
  }

  function gridSeed(spec) {
    return [...new Set([spec.list, spec.lo, spec.value, spec.hi].filter(Boolean))].join(", ");
  }

  function paintAdd() {
    add.replaceChildren(el("option", { value: "", text: "Add parameter" }));
    for (const field of fields) {
      if (params.specs?.[field.key]?.include) continue;
      if (!fieldActive(params, field.key)) continue;
      add.appendChild(el("option", { value: field.key, text: field.label }));
    }
  }

  function paint() {
    rows.replaceChildren();
    for (const field of included()) {
      const spec = params.specs[field.key];
      if (!grid && spec.mode !== "list") {
        const flag = field.flag || field.label || String(field.key).replaceAll("_", "-");
        fillRange(spec, field.key, catalog?.[`${algorithm}:${flag}`]?.range);
      }
      if (grid && !spec.list) spec.list = gridSeed(spec);
      const listed = spec.mode === "list" || grid;
      const lo = el("input", {
        type: "text",
        value: spec.lo || "",
        placeholder: "from",
        "aria-label": `${field.label} from`,
      });
      const hi = el("input", {
        type: "text",
        value: spec.hi || "",
        placeholder: "to",
        "aria-label": `${field.label} to`,
      });
      const list = el("input", {
        type: "text",
        value: spec.list || "",
        placeholder: "100, 140",
        "aria-label": `${field.label} list`,
      });
      const log = el("button", { type: "button", className: "chip", text: "log" });
      const listChip = el("button", { type: "button", className: "chip", text: "list" });
      const remove = iconButton("trash", { title: "Remove", danger: true });
      lo.hidden = listed;
      hi.hidden = listed;
      list.hidden = !listed;
      log.hidden = listed || grid;
      log.classList.toggle("on", !!spec.log);
      listChip.classList.toggle("on", listed);
      listChip.hidden = grid;
      const sync = () => {
        spec.lo = lo.value.trim();
        spec.hi = hi.value.trim();
        spec.list = list.value.trim();
        spec.mode = listed || listChip.classList.contains("on") ? "list" : "range";
        spec.include = true;
        onChange?.();
      };
      lo.addEventListener("input", sync);
      hi.addEventListener("input", sync);
      list.addEventListener("input", sync);
      log.addEventListener("click", () => {
        spec.log = !spec.log;
        log.classList.toggle("on", spec.log);
        onChange?.();
      });
      listChip.addEventListener("click", () => {
        spec.mode = spec.mode === "list" ? "range" : "list";
        paint();
        onChange?.();
      });
      remove.addEventListener("click", () => {
        spec.include = false;
        spec.mode = "fixed";
        paint();
        onChange?.();
      });
      const name = el("div", { className: "name", text: field.label, tabindex: "0" });
      bindHelp(name, field.flag);
      rows.appendChild(
        el("div", { className: "spec-row", "data-field": field.key }, [
          name,
          el("div", { className: "spec-controls" }, [lo, hi, list, log, listChip, remove]),
        ])
      );
    }
    paintAdd();
  }

  addBtn.addEventListener("click", () => {
    const key = add.value;
    if (!key || !params.specs[key]) return;
    const spec = params.specs[key];
    spec.include = true;
    spec.mode = grid ? "list" : "range";
    if (!grid) {
      const field = fields.find((item) => item.key === key);
      const flag = field?.flag || field?.label || String(key).replaceAll("_", "-");
      fillRange(spec, key, catalog?.[`${algorithm}:${flag}`]?.range);
    }
    if (grid && !spec.list) spec.list = gridSeed(spec);
    paint();
    onChange?.();
  });

  paint();
  return { paint };
}

export function mountFactorList(host, { fields, params, onChange }) {
  const wrap = el("div", { className: "add-list" });
  const rows = el("div", { className: "add-list-rows" });
  const add = el("select");
  const addBtn = iconButton("plus", { title: "Add" });
  add.setAttribute("aria-label", "Add factor");
  wrap.append(rows, el("div", { className: "row-actions" }, [add, addBtn]));
  host.appendChild(wrap);
  if (!params.arm_flags || typeof params.arm_flags !== "object") params.arm_flags = {};

  function included() {
    return fields.filter((field) => params.arm_flags[field.key]?.on);
  }

  function paintAdd() {
    add.replaceChildren(el("option", { value: "", text: "Add factor" }));
    for (const field of fields) {
      if (params.arm_flags[field.key]?.on) continue;
      add.appendChild(el("option", { value: field.key, text: field.short || field.key }));
    }
  }

  function paint() {
    rows.replaceChildren();
    for (const field of included()) {
      const flag = params.arm_flags[field.key];
      const picks = el("div", { className: "radio-row" });
      const chosen = new Set(flag.values || []);
      for (const [value, label] of field.levels) {
        const box = el("input", { type: "checkbox", value });
        box.checked = chosen.has(value);
        box.addEventListener("change", () => {
          const next = new Set(params.arm_flags[field.key].values || []);
          if (box.checked) next.add(value);
          else next.delete(value);
          params.arm_flags[field.key] = { on: true, values: [...next] };
          onChange?.();
        });
        picks.appendChild(el("label", { className: "radio" }, [box, label]));
      }
      const remove = iconButton("trash", { title: "Remove", danger: true });
      remove.addEventListener("click", () => {
        params.arm_flags[field.key] = { on: false, values: [] };
        paint();
        onChange?.();
      });
      const name = el("div", { className: "name", text: field.short || field.key, tabindex: "0" });
      bindHelp(name, String(field.key).replaceAll("_", "-"));
      rows.appendChild(
        el("div", { className: "spec-row", "data-field": field.key }, [name, picks, remove])
      );
    }
    paintAdd();
  }

  addBtn.addEventListener("click", () => {
    const key = add.value;
    const field = fields.find((item) => item.key === key);
    if (!field) return;
    params.arm_flags[key] = { on: true, values: field.levels.map((level) => level[0]) };
    paint();
    onChange?.();
  });
  paint();
  return { paint };
}
