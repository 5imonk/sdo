// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { el } from "./charts.js";
import { paramLabel } from "./help.js";
import { editorSections, fieldActive } from "./params.js";

export function parameterLine(params, fields) {
  const bits = [];
  for (const field of fields) {
    const spec = params.specs?.[field.key];
    let value = spec?.value ?? params[field.key];
    if (field.kind === "bool") value = params[field.key] === true || params[field.key] === "true" ? "on" : "off";
    if (value == null || value === "") continue;
    bits.push(`${field.label}=${value}`);
  }
  return bits.join(" · ") || "Parameters";
}

function currentValue(params, field) {
  if (field.kind === "bool") {
    return params[field.key] === true || params[field.key] === "true" ? "on" : "off";
  }
  if (field.kind === "choice") return String(params[field.key] ?? field.options?.[0]?.[0] ?? "");
  const spec = params.specs?.[field.key];
  return String(spec?.value ?? params[field.key] ?? "");
}

function isSearched(params, field, searching) {
  return searching && !!params.specs?.[field.key]?.include;
}

function radioRow(name, options, current, disabled, onChange) {
  const wrap = el("div", { className: "radio-row", role: "radiogroup" });
  for (const [value, label] of options) {
    const input = el("input", { type: "radio", name, value });
    input.checked = value === current;
    input.disabled = disabled;
    input.addEventListener("change", () => {
      if (input.checked) onChange(value);
    });
    wrap.appendChild(el("label", { className: "radio" }, [input, label]));
  }
  return wrap;
}

export function openParamEditor({ title, mode, algorithm, sections, params, onApply }) {
  const overlay = el("div", { className: "param-editor-overlay" });
  const dialog = el("div", { className: "param-editor", role: "dialog", "aria-modal": "true" });
  dialog.appendChild(el("h3", { text: title || "Parameters" }));
  const body = el("div", { className: "param-editor-body" });
  const widgets = [];
  const readOnly = mode === "read-only";
  const searching = mode === "search";
  const draft = {
    ...params,
    specs: params.specs,
  };
  const groups = sections || editorSections(algorithm || params.algorithm || "sdostream-c");

  function paintState() {
    for (const widget of widgets) {
      const searched = isSearched(params, widget.field, searching);
      const active = fieldActive({ ...draft, algorithm: algorithm || params.algorithm }, widget.field.key);
      const blocked = readOnly || searched || !active;
      widget.row.classList.toggle("is-redundant", !active || searched);
      widget.reason.textContent = searched
        ? "Search dimension. Change it on the add list."
        : !active
          ? widget.field.depends_on
            ? `Stored, but redundant: ${widget.field.depends_on}.`
            : "Stored, but redundant for the current switches."
          : "";
      if (widget.input) widget.input.disabled = blocked;
      if (widget.radios) {
        for (const input of widget.radios.querySelectorAll("input")) input.disabled = blocked;
      }
    }
  }

  for (const section of groups) {
    const block = el("div", { className: "param-editor-section" }, [el("h4", { text: section.title })]);
    const pack = el("div", { className: "controls pack" });
    for (const field of section.fields) {
      const reason = el("div", { className: "meta param-reason" });
      const row = el("div", { className: "control param-editor-field", "data-field": field.key });
      row.appendChild(paramLabel(field.label, field.flag || field.label));
      if (field.kind === "bool") {
        const radios = radioRow(
          `edit-${algorithm || "algo"}-${field.key}`,
          [
            ["on", "on"],
            ["off", "off"],
          ],
          currentValue(draft, field),
          readOnly,
          (value) => {
            draft[field.key] = value === "on";
            paintState();
          }
        );
        row.append(radios, reason);
        widgets.push({ field, radios, reason, row });
      } else if (field.kind === "choice") {
        const radios = radioRow(
          `edit-${algorithm || "algo"}-${field.key}`,
          field.options,
          currentValue(draft, field),
          readOnly,
          (value) => {
            draft[field.key] = value;
            paintState();
          }
        );
        row.append(radios, reason);
        widgets.push({ field, radios, reason, row });
      } else {
        const input = el("input", { type: "text", value: currentValue(draft, field) });
        input.disabled = readOnly;
        input.addEventListener("input", () => {
          draft[field.key] = input.value.trim();
          if (field.key === "zeta") paintState();
        });
        row.append(input, reason);
        widgets.push({ field, input, reason, row });
      }
      pack.appendChild(row);
    }
    block.appendChild(pack);
    body.appendChild(block);
  }
  paintState();

  const apply = el("button", { type: "button", className: "primary", text: readOnly ? "Close" : "Apply" });
  const cancel = el("button", { type: "button", text: "Cancel" });
  dialog.append(body, el("div", { className: "row-actions" }, readOnly ? [apply] : [cancel, apply]));
  overlay.appendChild(dialog);
  const opener = document.activeElement;
  document.body.appendChild(overlay);
  const first = dialog.querySelector("input, button, select, textarea") || apply;
  first.focus();

  function close() {
    document.removeEventListener("keydown", onKey);
    overlay.remove();
    if (opener && typeof opener.focus === "function") opener.focus();
  }
  function onKey(event) {
    if (event.key === "Escape") close();
  }
  document.addEventListener("keydown", onKey);
  cancel.addEventListener("click", close);
  overlay.addEventListener("click", (event) => {
    if (event.target === overlay) close();
  });
  apply.addEventListener("click", () => {
    if (!readOnly) {
      for (const widget of widgets) {
        const searched = isSearched(params, widget.field, searching);
        if (searched) continue;
        if (widget.field.kind === "bool") {
          const on = widget.radios.querySelector("input:checked")?.value === "on";
          params[widget.field.key] = on;
        } else if (widget.field.kind === "choice") {
          params[widget.field.key] = widget.radios.querySelector("input:checked")?.value || currentValue(params, widget.field);
        } else {
          const value = widget.input.value.trim();
          const spec = params.specs?.[widget.field.key];
          if (spec) spec.value = value;
          params[widget.field.key] = value;
        }
      }
      onApply?.(params);
    }
    close();
  });
}
