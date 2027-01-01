// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

import { el } from "./charts.js";

let dock = null;
let protocol = null;
let lastLog = "";
let clearedLog = "";
let dockWanted = true;

export function setLogDockWanted(on) {
  dockWanted = on !== false;
}

export function mountLogDock(parent) {
  if (dock) dock.remove();
  if (!dockWanted) {
    return {
      setStatus() {},
      setLog() {},
      noteRunning() {},
    };
  }
  const status = el("div", { className: "log-status", text: "No run active." });
  protocol = el("pre", { className: "terminal", text: lastLog });
  const copy = el("button", { type: "button", text: "Copy" });
  const clear = el("button", { type: "button", text: "Clear" });
  const download = el("button", { type: "button", text: "Download" });
  const resize = el("div", { className: "log-resize", title: "Drag to resize" });
  const details = el("details", { className: "log-details", open: "" }, [
    el("summary", { text: "Log" }),
    el("div", { className: "log-actions" }, [copy, clear, download]),
    protocol,
    resize,
  ]);
  dock = el("section", { className: "panel log-dock" }, [status, details]);
  parent.appendChild(dock);
  let wasRunning = false;
  let height = Number(localStorage.getItem("sdo-log-height") || 180);
  protocol.style.maxHeight = `${height}px`;
  protocol.style.height = `${height}px`;

  copy.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(protocol.textContent || "");
    } catch {
      /* ignore */
    }
  });
  clear.addEventListener("click", () => {
    clearedLog = protocol.textContent || lastLog;
    protocol.textContent = "";
    lastLog = "";
  });
  download.addEventListener("click", () => {
    const blob = new Blob([protocol.textContent || ""], { type: "text/plain" });
    const url = URL.createObjectURL(blob);
    const link = el("a", { href: url, download: "eval.log" });
    link.click();
    URL.revokeObjectURL(url);
  });
  resize.addEventListener("pointerdown", (event) => {
    event.preventDefault();
    const startY = event.clientY;
    const startH = protocol.getBoundingClientRect().height;
    const move = (ev) => {
      height = Math.max(80, startH + (ev.clientY - startY));
      protocol.style.maxHeight = `${height}px`;
      protocol.style.height = `${height}px`;
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      localStorage.setItem("sdo-log-height", String(height));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  });

  return {
    setStatus(text, kind = "info") {
      status.className = `log-status ${kind}`;
      status.textContent = text;
    },
    setLog(text) {
      const next = text || "";
      if (clearedLog && next === clearedLog) {
        protocol.textContent = "";
        lastLog = "";
        return;
      }
      clearedLog = "";
      const atEnd = protocol.scrollHeight - protocol.scrollTop - protocol.clientHeight < 8;
      protocol.textContent = next;
      lastLog = next;
      if (atEnd) protocol.scrollTop = protocol.scrollHeight;
    },
    noteRunning(running) {
      if (running && !wasRunning) details.open = true;
      wasRunning = Boolean(running);
    },
  };
}

export function unmountLogDock() {
  if (protocol) lastLog = protocol.textContent || lastLog;
  clearedLog = "";
  if (dock) dock.remove();
  dock = null;
  protocol = null;
}
