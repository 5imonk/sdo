import { el } from "../charts.js";
import { VIZ_MODES, viewTitle } from "../modes.js";
import { paramLine } from "../params.js";
import { reportFilterBar } from "../report-path.js";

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
      el("div", { className: "title-stack" }, [
        viewTitle("Visualization", VIZ_MODES, "viz"),
        el("div", { className: "meta", text: "Scatter of the visualization run, excluding runtime" }),
      ]),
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
        text: "No scatter yet. Visualize a trial under Reports.",
      })
    );
    return;
  }

  const picker = reportFilterBar(el, playable.map((item) => item.report), { reportLabel: "Report" });
  const reportSelect = picker.reportSelect;
  const trialSelect = el("select", { className: "kpi-select" });
  root.appendChild(el("div", { className: "controls" }, [picker.bar]));

  const stats = el("div", { className: "stats" });
  const statNodes = {};
  function statGroup(title, items, share) {
    const values = el("div", { className: "group-stats" });
    for (const [key, label] of items) {
      const value = el("div", { className: "value", text: "–" });
      statNodes[key] = value;
      values.appendChild(el("div", { className: "stat" }, [el("div", { className: "label", text: label }), value]));
    }
    const group = el("div", { className: "stat-group" }, [
      el("div", { className: "group-label", text: title }),
      values,
    ]);
    group.style.setProperty("--share", String(share));
    return group;
  }
  stats.append(
    statGroup("Cluster / Label", [
      ["ari", "ARI"],
      ["nmi", "NMI"],
      ["purity", "Purity"],
      ["ts", "TS"],
    ], 5),
    el("div", { className: "stat-group", style: "--share: 4" }, [
      el("div", { className: "group-label", text: "Run" }),
      el("div", { className: "group-stats" }, [
        el("div", { className: "stat" }, [el("div", { className: "label", text: "Trial" }), trialSelect]),
      ]),
    ]),
    statGroup("Outlier", [
      ["roc", "ROC AUC"],
      ["ap", "AP"],
    ], 3)
  );
  root.appendChild(stats);

  const frame = el("iframe", { className: "viz-frame", title: "Scatter", sandbox: "allow-scripts" });
  const params = el("div", { className: "viz-params" });
  root.append(frame, params);

  function visiblePlayable() {
    const ids = new Set([...reportSelect.options].map((opt) => opt.value).filter(Boolean));
    return playable.filter((item) => ids.has(item.report.id));
  }

  function fillReports(preferred) {
    picker.fill(
      playable.map((item) => item.report),
      preferred ?? reportSelect.value
    );
  }

  function currentItem() {
    return visiblePlayable().find((row) => row.report.id === reportSelect.value) || visiblePlayable()[0];
  }

  function fillTrials(reportId) {
    trialSelect.replaceChildren();
    const item = visiblePlayable().find((row) => row.report.id === reportId) || visiblePlayable()[0];
    for (const trial of item?.trials || []) {
      trialSelect.appendChild(el("option", { value: String(trial.trial), text: `Trial ${trial.trial}` }));
    }
  }

  function show() {
    const item = currentItem();
    if (!item) {
      frame.src = "about:blank";
      params.textContent = "";
      return;
    }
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
  picker.onFilter(() => {
    fillReports();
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
  fillReports();
  const picked = visiblePlayable().find((item) => item.report.id === pick?.reportId) || visiblePlayable()[0];
  if (picked) reportSelect.value = picked.report.id;
  fillTrials(picked?.report.id);
  if (pick?.trial && [...trialSelect.options].some((opt) => opt.value === String(pick.trial))) {
    trialSelect.value = String(pick.trial);
  }
  show();
}

function fmt(value) {
  const n = Number(value);
  return Number.isFinite(n) ? n.toFixed(3) : "–";
}

