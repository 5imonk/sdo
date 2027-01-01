// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { HELP } from "./params.js";

let paramTip = null;

export function bindHelp(node, keyOrText) {
  const text = HELP[keyOrText] || (typeof keyOrText === "string" && !HELP[keyOrText] && keyOrText.length > 24 ? keyOrText : "");
  if (!text) return node;
  const show = () => {
    if (!paramTip) {
      paramTip = document.createElement("div");
      paramTip.className = "param-tip";
      paramTip.setAttribute("role", "tooltip");
      document.body.appendChild(paramTip);
    }
    paramTip.textContent = text;
    paramTip.hidden = false;
    const rect = node.getBoundingClientRect();
    const width = 260;
    const left = Math.max(8, Math.min(rect.left, window.innerWidth - width - 8));
    paramTip.style.width = `${width}px`;
    paramTip.style.left = `${left}px`;
    paramTip.style.top = `${rect.bottom + 6}px`;
  };
  const hide = () => {
    if (paramTip) paramTip.hidden = true;
  };
  node.addEventListener("mouseenter", show);
  node.addEventListener("mouseleave", hide);
  node.addEventListener("focus", show);
  node.addEventListener("blur", hide);
  return node;
}

export function paramLabel(text, helpKey, attrs = {}) {
  const label = document.createElement("label");
  for (const [key, value] of Object.entries(attrs)) {
    if (key === "className") label.className = value;
    else if (value != null) label.setAttribute(key, value);
  }
  label.textContent = text;
  label.tabIndex = 0;
  return bindHelp(label, helpKey);
}

export function hideHelp() {
  if (paramTip) paramTip.hidden = true;
}
