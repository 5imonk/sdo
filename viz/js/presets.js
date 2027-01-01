// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { el } from "./charts.js";
import { paramLabel } from "./help.js";
import { iconButton } from "./icons.js";

export const PRESET_NAME = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;

export function configBar(label, helpKey, idSuffix = "") {
  const id = idSuffix ? `preset-${helpKey}-${idSuffix}` : `preset-${helpKey}`;
  const pick = el("select", { id });
  pick.appendChild(el("option", { value: "", text: "—" }));
  const neu = iconButton("plus", { title: "New" });
  const save = iconButton("save", { title: "Save" });
  const remove = iconButton("trash", { title: "Delete", danger: true });
  const bar = el("div", { className: "controls pack" }, [
    el("div", { className: "control" }, [
      paramLabel(label, helpKey, { for: id }),
      el("div", { className: "preset-tools" }, [
        pick,
        el("div", { className: "icon-quiet-row" }, [neu, save, remove]),
      ]),
    ]),
  ]);
  return { bar, pick, neu, save, remove };
}

export function fillPick(pick, names, loaded) {
  pick.replaceChildren(el("option", { value: "", text: "—" }));
  for (const name of names) pick.appendChild(el("option", { value: name, text: name }));
  pick.value = loaded && names.includes(loaded) ? loaded : "";
}

export async function listRunPresets(page) {
  const res = await fetch(`/api/presets?kind=run&page=${encodeURIComponent(page)}`);
  if (!res.ok) return [];
  const body = await res.json();
  return Array.isArray(body.presets) ? body.presets.filter((name) => typeof name === "string") : [];
}

export async function listAlgoPresets(algorithm) {
  const res = await fetch(`/api/presets?kind=algo&algorithm=${encodeURIComponent(algorithm)}`);
  if (!res.ok) return [];
  const body = await res.json();
  return Array.isArray(body.presets) ? body.presets.filter((name) => typeof name === "string") : [];
}

export async function readRunPreset(page, name) {
  const res = await fetch(`/api/presets/run/${encodeURIComponent(page)}/${encodeURIComponent(name)}`);
  const doc = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(doc.error || `Preset missing (HTTP ${res.status}).`);
  return doc;
}

export async function readAlgoPreset(algorithm, name) {
  const res = await fetch(`/api/presets/algo/${encodeURIComponent(algorithm)}/${encodeURIComponent(name)}`);
  const doc = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(doc.error || `Preset missing (HTTP ${res.status}).`);
  return doc;
}

export async function writePreset(payload) {
  const res = await fetch("/api/presets", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(payload),
  });
  const body = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(body.error || `Preset save failed (HTTP ${res.status}).`);
  return body;
}

export async function deletePreset(payload) {
  const res = await fetch("/api/presets/delete", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(payload),
  });
  const body = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(body.error || `Preset delete failed (HTTP ${res.status}).`);
  return body;
}
