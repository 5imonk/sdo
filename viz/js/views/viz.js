import { el } from "../charts.js";
import { paramLine } from "../params.js";

const PICK_KEY = "sdo-viz-pick";

export function unmount() {}

export function rememberViz(reportId, trial) {
  try {
    sessionStorage.setItem(PICK_KEY, JSON.stringify({ reportId, trial: String(trial) }));
  } catch {
    /* ignore quota / private mode */
  }
}

export async function mount(root) {
  root.classList.add("viz-page");
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("h2", { text: "Visualisierung" }),
      el("div", { className: "meta", text: "Scatter des Visualisierungslaufs, ohne Laufzeit" }),
    ])
  );

  const res = await fetch("/api/reports");
  if (!res.ok) throw new Error(await res.text());
  const reports = (await res.json()).reports || [];
  const playable = reports
    .map((report) => ({
      report,
      trials: (report.trials || []).filter((row) => (row.scatters || []).length),
    }))
    .filter((item) => item.trials.length);

  if (!playable.length) {
    root.appendChild(
      el("div", {
        className: "msg warn",
        text: "Noch kein Scatter. Unter Berichte einen Trial visualisieren.",
      })
    );
    return;
  }

  const controls = el("div", { className: "controls" });
  const reportSelect = el("select");
  const trialSelect = el("select");
  for (const item of playable) {
    const label = item.report.archived ? `${item.report.id} (Archiv)` : item.report.id;
    reportSelect.appendChild(el("option", { value: item.report.id, text: label }));
  }
  controls.append(
    el("div", { className: "control report-select" }, [el("label", { text: "Bericht" }), reportSelect]),
    el("div", { className: "control" }, [el("label", { text: "Trial" }), trialSelect])
  );
  root.appendChild(controls);

  const stats = el("div", { className: "stats" });
  const statNodes = {};
  function statGroup(title, items) {
    const values = el("div", { className: "group-stats" });
    for (const [key, label] of items) {
      const value = el("div", { className: "value", text: "–" });
      statNodes[key] = value;
      values.appendChild(el("div", { className: "stat" }, [el("div", { className: "label", text: label }), value]));
    }
    return el("div", { className: "stat-group" }, [
      el("div", { className: "group-label", text: title }),
      values,
    ]);
  }
  stats.append(
    statGroup("Cluster / Label", [
      ["ari", "ARI"],
      ["nmi", "NMI"],
      ["purity", "Purity"],
      ["ts", "TS"],
    ]),
    statGroup("Outlier", [
      ["roc", "ROC AUC"],
      ["ap", "AP"],
    ])
  );
  root.appendChild(stats);

  const frame = el("iframe", { className: "viz-frame", title: "Scatter" });
  const params = el("div", { className: "viz-params" });
  root.append(frame, params);

  function currentItem() {
    return playable.find((row) => row.report.id === reportSelect.value) || playable[0];
  }

  function fillTrials(reportId) {
    trialSelect.replaceChildren();
    const item = playable.find((row) => row.report.id === reportId) || playable[0];
    for (const trial of item.trials) {
      trialSelect.appendChild(el("option", { value: String(trial.trial), text: `Trial ${trial.trial}` }));
    }
  }

  function show() {
    const item = currentItem();
    const trial = item.trials.find((row) => String(row.trial) === trialSelect.value) || item.trials[0];
    if (trial) trialSelect.value = String(trial.trial);
    statNodes.ari.textContent = fmt(trial?.mean_ari);
    statNodes.nmi.textContent = fmt(trial?.mean_nmi);
    statNodes.purity.textContent = fmt(trial?.mean_purity);
    statNodes.ts.textContent = fmt(trial?.mean_ts ?? trial?.median_ts);
    statNodes.roc.textContent = fmt(trial?.mean_outlier_roc_auc ?? trial?.median_outlier_roc_auc);
    statNodes.ap.textContent = fmt(trial?.mean_outlier_ap ?? trial?.median_outlier_ap);
    params.textContent = paramLine(trial, item.report.replay, "   ");
    const scatter = trial?.scatters?.[0];
    frame.src = scatter ? `/${scatter}` : "about:blank";
    rememberViz(item.report.id, trial?.trial ?? "");
  }

  reportSelect.addEventListener("change", () => {
    fillTrials(reportSelect.value);
    show();
  });
  trialSelect.addEventListener("change", show);

  let pick = null;
  try {
    pick = JSON.parse(sessionStorage.getItem(PICK_KEY) || "null");
  } catch {
    pick = null;
  }
  const picked = playable.find((item) => item.report.id === pick?.reportId) || playable[0];
  reportSelect.value = picked.report.id;
  fillTrials(picked.report.id);
  if (pick?.trial && [...trialSelect.options].some((opt) => opt.value === String(pick.trial))) {
    trialSelect.value = String(pick.trial);
  }
  show();
}

function fmt(value) {
  const n = Number(value);
  return Number.isFinite(n) ? n.toFixed(3) : "–";
}

