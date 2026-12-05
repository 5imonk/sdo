import { el } from "../charts.js";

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
  for (const [key, label] of [
    ["ari", "ARI"],
    ["nmi", "NMI"],
    ["purity", "Purity"],
  ]) {
    const value = el("div", { className: "value", text: "–" });
    statNodes[key] = value;
    stats.appendChild(el("div", { className: "stat" }, [el("div", { className: "label", text: label }), value]));
  }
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
    params.textContent = paramLine(trial, item.report.replay);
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
  return Number.isFinite(n) ? n.toFixed(4) : "–";
}

const PARAM_KEYS = [
  ["k", "k"],
  ["x", "x"],
  ["t", "t"],
  ["chi", "chi"],
  ["zeta", "zeta"],
  ["rho", "rho"],
  ["target_sampling_rate", "rate"],
  ["neutral_ratio", "neutral"],
  ["max_weight", "max_w"],
  ["e", "e"],
  ["chi_buffer", "buffer"],
  ["outlier_score", "score"],
  ["outlier_ref_ratio", "ref_r"],
  ["outlier_ref_prob", "ref_p"],
  ["absolute_outlier_agg", "abs"],
  ["relative_outlier_agg", "rel"],
  ["label_outliers", "labels"],
  ["weight_labels_by_fit", "fit"],
  ["batch_mode", "batch"],
  ["chunk_size", "chunk"],
  ["weighted_sampling", "w_samp"],
  ["weighted_observe", "w_obs"],
  ["sample_repair", "repair"],
  ["ratio_agg", "ratio"],
  ["reverse_warmup", "rev_warm"],
  ["viz_seed", "viz_seed"],
  ["window", "window"],
  ["score_offset", "score_offset"],
];

function paramLine(trial, replay) {
  const source = { ...(replay || {}), ...(trial || {}) };
  const bits = [];
  for (const [key, label] of PARAM_KEYS) {
    const val = source[key];
    if (val == null || val === "") continue;
    bits.push(`${label}=${val}`);
  }
  return bits.join("   ");
}
