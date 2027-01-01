// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

const NS = "http://www.w3.org/2000/svg";

function svg(children) {
  const node = document.createElementNS(NS, "svg");
  node.setAttribute("viewBox", "0 0 24 24");
  node.setAttribute("fill", "none");
  node.setAttribute("stroke", "currentColor");
  node.setAttribute("stroke-width", "2");
  node.setAttribute("stroke-linecap", "round");
  node.setAttribute("stroke-linejoin", "round");
  node.setAttribute("aria-hidden", "true");
  for (const [tag, attrs] of children) {
    const child = document.createElementNS(NS, tag);
    for (const [key, value] of Object.entries(attrs)) child.setAttribute(key, value);
    node.appendChild(child);
  }
  return node;
}

const SHAPES = {
  archive: [
    ["rect", { width: "20", height: "5", x: "2", y: "3", rx: "1" }],
    ["path", { d: "M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8" }],
    ["path", { d: "M10 12h4" }],
  ],
  restore: [
    ["rect", { width: "20", height: "5", x: "2", y: "3", rx: "1" }],
    ["path", { d: "M4 8v11a2 2 0 0 0 2 2h2" }],
    ["path", { d: "M20 8v11a2 2 0 0 1-2 2h-2" }],
    ["path", { d: "m9 15 3-3 3 3" }],
    ["path", { d: "M12 12v9" }],
  ],
  trash: [
    ["path", { d: "M3 6h18" }],
    ["path", { d: "M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" }],
    ["path", { d: "M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" }],
    ["line", { x1: "10", x2: "10", y1: "11", y2: "17" }],
    ["line", { x1: "14", x2: "14", y1: "11", y2: "17" }],
  ],
  plus: [
    ["line", { x1: "12", x2: "12", y1: "5", y2: "19" }],
    ["line", { x1: "5", x2: "19", y1: "12", y2: "12" }],
  ],
  save: [
    ["path", { d: "M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z" }],
    ["polyline", { points: "17 21 17 13 7 13 7 21" }],
    ["polyline", { points: "7 3 7 8 15 8" }],
  ],
  eye: [
    ["path", { d: "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7Z" }],
    ["circle", { cx: "12", cy: "12", r: "3" }],
  ],
};

export function iconButton(kind, { title, danger = false, gap = false } = {}) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = `icon-quiet${danger ? " danger" : ""}${gap ? " icon-gap" : ""}`;
  button.title = title;
  button.setAttribute("aria-label", title);
  button.appendChild(svg(SHAPES[kind]));
  return button;
}

/** Eye toggle that stores its state on `.checked` and fires `change`. */
export function eyeToggle(title, checked) {
  const button = iconButton("eye", { title });
  button.classList.add("archive-eye");
  button.checked = checked;
  button.classList.toggle("on", checked);
  button.addEventListener("click", () => {
    button.checked = !button.checked;
    button.classList.toggle("on", button.checked);
    button.dispatchEvent(new Event("change"));
  });
  return button;
}
