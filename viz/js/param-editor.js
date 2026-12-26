import { el } from "./charts.js";
import { fieldActive } from "./params.js";

export function parameterLine(params, fields) {
  const bits = [];
  for (const field of fields) {
    const spec = params.specs?.[field.key];
    const value = spec?.value ?? params[field.key];
    if (value == null || value === "") continue;
    bits.push(`${field.label}=${value}`);
  }
  return bits.join(" · ") || "Parameters";
}

export function openParamEditor({ title, mode, fields, params, onApply }) {
  const overlay = el("div", { className: "param-editor-overlay" });
  const dialog = el("div", { className: "param-editor", role: "dialog", "aria-modal": "true" });
  dialog.appendChild(el("h3", { text: title || "Parameters" }));
  const body = el("div", { className: "param-editor-body" });
  const widgets = [];
  const readOnly = mode === "read-only";
  const bulk = mode === "bulk";
  const bulkValue = el("input", { type: "text", placeholder: "Bulk value" });
  if (bulk) body.appendChild(el("div", { className: "param-editor-row" }, [el("label", { text: "Bulk" }), bulkValue]));
  for (const field of fields) {
    const spec = params.specs?.[field.key] || { value: params[field.key] ?? "" };
    const input = el("input", { type: "text", value: spec.value ?? "" });
    input.disabled = readOnly;
    const pick = el("input", { type: "checkbox" });
    pick.hidden = !bulk;
    const reason = el("div", { className: "meta param-reason" });
    const row = el("div", { className: "param-editor-row", "data-field": field.key }, [
      bulk ? pick : el("label", { text: field.label }),
      bulk ? el("label", { text: field.label }) : input,
      bulk ? input : reason,
      bulk ? reason : "",
    ].filter(Boolean));
    const active = fieldActive(params, field.key);
    if (!active) {
      row.classList.add("is-redundant");
      input.disabled = true;
      reason.textContent = field.depends_on
        ? `Stored, but redundant: ${field.depends_on}.`
        : "Stored, but redundant for the current switches.";
    }
    if (mode === "search" && spec.include) {
      const lo = el("input", { type: "text", value: spec.lo || "", placeholder: "from" });
      const hi = el("input", { type: "text", value: spec.hi || "", placeholder: "to" });
      const list = el("input", { type: "text", value: spec.list || "", placeholder: "list" });
      lo.disabled = readOnly;
      hi.disabled = readOnly;
      list.disabled = readOnly;
      row.append(lo, hi, list);
      widgets.push({ field, input, lo, hi, list, pick });
    } else {
      widgets.push({ field, input, pick });
    }
    body.appendChild(row);
  }
  const apply = el("button", { type: "button", className: "primary", text: readOnly ? "Close" : "Apply" });
  const cancel = el("button", { type: "button", text: "Cancel" });
  dialog.append(body, el("div", { className: "row-actions" }, readOnly ? [apply] : [cancel, apply]));
  overlay.appendChild(dialog);
  document.body.appendChild(overlay);

  function close() {
    overlay.remove();
  }
  cancel.addEventListener("click", close);
  overlay.addEventListener("click", (event) => {
    if (event.target === overlay) close();
  });
  apply.addEventListener("click", () => {
    if (!readOnly) {
      if (bulk) {
        for (const widget of widgets) {
          if (widget.pick?.checked) widget.input.value = bulkValue.value.trim();
        }
      }
      for (const widget of widgets) {
        const spec = params.specs?.[widget.field.key];
        if (spec) {
          spec.value = widget.input.value.trim();
          if (widget.lo) spec.lo = widget.lo.value.trim();
          if (widget.hi) spec.hi = widget.hi.value.trim();
          if (widget.list) spec.list = widget.list.value.trim();
        }
        params[widget.field.key] = widget.input.value.trim();
      }
      onApply?.(params);
    }
    close();
  });
}
