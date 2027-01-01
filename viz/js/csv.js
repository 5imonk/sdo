// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

/** Minimal CSV helpers for report dashboards. */

export function parseCsv(text) {
  const lines = text
    .trim()
    .split(/\r?\n/)
    .filter((l) => l.length > 0);
  if (lines.length === 0) return { headers: [], rows: [] };
  const headers = splitCsvLine(lines[0]);
  const rows = lines.slice(1).map((line) => {
    const cells = splitCsvLine(line);
    const obj = {};
    headers.forEach((h, i) => {
      obj[h] = coerce(cells[i] ?? "");
    });
    return obj;
  });
  return { headers, rows };
}

function splitCsvLine(line) {
  const cells = [];
  let cur = "";
  let quoted = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (quoted) {
      if (ch === '"') {
        if (line[i + 1] === '"') {
          cur += '"';
          i += 1;
        } else {
          quoted = false;
        }
      } else {
        cur += ch;
      }
    } else if (ch === '"') {
      quoted = true;
    } else if (ch === ",") {
      cells.push(cur);
      cur = "";
    } else {
      cur += ch;
    }
  }
  cells.push(cur);
  return cells;
}

function coerce(v) {
  if (v === "") return v;
  const t = v.trim();
  if (/^-?\d+(\.\d+)?([eE][-+]?\d+)?$/.test(t)) {
    const n = Number(t);
    if (Number.isFinite(n)) return n;
  }
  return v;
}

/** `search_detail.csv` sits next to the trial table, whether that table is `search.csv` or `trials.csv`. */
export function searchDetailPath(searchPath) {
  const text = String(searchPath || "").replace(/\\/g, "/");
  if (!text) return "";
  const slash = text.lastIndexOf("/");
  const dir = slash >= 0 ? text.slice(0, slash + 1) : "";
  return `${dir}search_detail.csv`;
}

export async function loadCsv(path, signal) {
  const res = await fetch(path, signal ? { signal } : undefined);
  if (!res.ok) {
    const err = new Error(`CSV missing: ${path} (HTTP ${res.status})`);
    err.status = res.status;
    throw err;
  }
  return parseCsv(await res.text());
}
