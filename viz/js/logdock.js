import { el } from "./charts.js";

let dock = null;

export function mountLogDock(parent) {
  if (dock) dock.remove();
  const status = el("div", { className: "log-status", text: "Kein Lauf aktiv." });
  const protocol = el("pre", { className: "terminal", text: "" });
  const details = el("details", { className: "log-details" }, [
    el("summary", { text: "Protokoll" }),
    protocol,
  ]);
  dock = el("section", { className: "panel log-dock" }, [status, details]);
  parent.appendChild(dock);
  let wasRunning = false;
  return {
    setStatus(text, kind = "info") {
      status.className = `log-status ${kind}`;
      status.textContent = text;
    },
    setLog(text) {
      protocol.textContent = text || "";
      protocol.scrollTop = protocol.scrollHeight;
    },
    noteRunning(running) {
      if (running && !wasRunning) details.open = true;
      wasRunning = Boolean(running);
    },
  };
}

export function unmountLogDock() {
  if (dock) dock.remove();
  dock = null;
}
