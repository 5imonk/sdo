import { loadCsv, uniqueSorted } from "../csv.js";
import {
  barChart,
  dataTable,
  destroyChart,
  el,
  fileProtocolHint,
  lineChart,
  missingCsv,
  readGuide,
  selectControl,
} from "../charts.js";

const PATH = "../out/phase_profile.tsv";
const HINT = "./scripts/run_phase_profile.sh";

const PHASES = [
  ["query_s", "query"],
  ["density_s", "density"],
  ["sample_s", "sample"],
  ["sort_s", "sort"],
  ["requery_s", "requery"],
  ["observe_s", "observe"],
  ["predict_s", "predict"],
  ["age_s", "age"],
  ["clust_fit_s", "clust_fit"],
];

const X_KEY = {
  k_rate: "k",
  chunk: "chunk",
  chi: "chi",
  dim: "dim",
  x: "x",
};

export async function mount(root) {
  const hint = fileProtocolHint();
  if (hint) root.appendChild(hint);

  let rows;
  try {
    ({ rows } = await loadCsv(PATH));
  } catch {
    root.appendChild(missingCsv(PATH, HINT));
    return;
  }

  const kinds = uniqueSorted(rows, "kind");
  const groups = uniqueSorted(rows, "group");
  let kind = kinds.includes("sdostream") ? "sdostream" : kinds[0];
  let group = groups.includes("k_rate") ? "k_rate" : groups[0];
  let rate = 0.2;
  let kFilter = 200;
  let chartShare;
  let chartTotal;

  const header = el("div", { className: "view-header" }, [
    el("h2", { text: "Phasenprofil" }),
    el("div", { className: "meta", text: PATH }),
  ]);
  const guide = readGuide("Wie lesen?", [
    {
      html: "Mittel über Seeds und Repeats. Gestapelte Balken sind <strong>Anteile der gemessenen Phasen</strong> (Summe 100 %).",
    },
    {
      html: "<strong>total_s</strong> ist die Summe der Phasen-Wandzeit. <span class=\"better\">Niedriger = schneller</span>.",
    },
    {
      html: "Graph-Maintenance (mtree 2.1, <code>k_max = x</code>) liegt in Sample/Replace und im Density-Lookup, nicht in einer eigenen Phase.",
    },
  ]);
  const controls = el("div", { className: "controls" });
  const shareWrap = el("div", { className: "chart-wrap" });
  shareWrap.appendChild(el("h3", { text: "Phasenanteile" }));
  const shareBox = el("div", { className: "chart-box" });
  const shareCanvas = el("canvas");
  shareBox.appendChild(shareCanvas);
  shareWrap.appendChild(shareBox);

  const totalWrap = el("div", { className: "chart-wrap" });
  totalWrap.appendChild(el("h3", { text: "total_s" }));
  const totalBox = el("div", { className: "chart-box" });
  const totalCanvas = el("canvas");
  totalBox.appendChild(totalCanvas);
  totalWrap.appendChild(totalBox);

  const tableHost = el("div");

  function ratesFor(nextKind, nextGroup) {
    return uniqueSorted(
      rows.filter((r) => r.kind === nextKind && r.group === nextGroup),
      "rate",
      true
    );
  }

  function ksFor(nextKind, nextGroup) {
    return uniqueSorted(
      rows.filter((r) => r.kind === nextKind && r.group === nextGroup),
      "k",
      true
    );
  }

  function renderControls() {
    controls.innerHTML = "";
    controls.appendChild(
      selectControl("Kind", kinds, kind, (v) => {
        kind = v;
        if (group === "chi" && ksFor(kind, group).length === 0) {
          group = groups.includes("k_rate") ? "k_rate" : groups[0];
        }
        const rs = ratesFor(kind, group);
        if (rs.length && !rs.includes(rate)) rate = rs.includes(0.2) ? 0.2 : rs[0];
        const ks = ksFor(kind, group);
        if (ks.length && !ks.includes(kFilter)) kFilter = ks.includes(200) ? 200 : ks[0];
        renderControls();
        render();
      })
    );
    controls.appendChild(
      selectControl("Gruppe", groups, group, (v) => {
        group = v;
        if (group === "chi" && ksFor(kind, group).length === 0) {
          const withChi = kinds.find((k) => ksFor(k, group).length > 0);
          if (withChi) kind = withChi;
        }
        const rs = ratesFor(kind, group);
        if (rs.length && !rs.includes(rate)) rate = rs.includes(0.2) ? 0.2 : rs[0];
        const ks = ksFor(kind, group);
        if (ks.length && !ks.includes(kFilter)) kFilter = ks.includes(200) ? 200 : ks[0];
        renderControls();
        render();
      })
    );
    if (group === "k_rate") {
      const rates = ratesFor(kind, group);
      if (rates.length) {
        controls.appendChild(
          selectControl("Rate", rates, rate, (v) => {
            rate = v;
            render();
          })
        );
      }
    }
    if (group === "chi") {
      const ks = ksFor(kind, group);
      if (ks.length) {
        controls.appendChild(
          selectControl("k", ks, kFilter, (v) => {
            kFilter = v;
            render();
          })
        );
      }
    }
  }

  function slice() {
    return rows.filter((r) => {
      if (r.kind !== kind || r.group !== group) return false;
      if (group === "k_rate" && Number(r.rate) !== Number(rate)) return false;
      if (group === "chi" && Number(r.k) !== Number(kFilter)) return false;
      return true;
    });
  }

  function aggregate(list) {
    const xKey = X_KEY[group] || "k";
    const buckets = new Map();
    for (const row of list) {
      const key = row[xKey];
      if (!buckets.has(key)) buckets.set(key, []);
      buckets.get(key).push(row);
    }
    const keys = [...buckets.keys()].sort((a, b) => Number(a) - Number(b));
    return keys.map((key) => {
      const bucket = buckets.get(key);
      const n = bucket.length;
      const mean = (field) => bucket.reduce((s, r) => s + Number(r[field]), 0) / n;
      const rec = { x: key, n, total_s: mean("total_s") };
      let phaseSum = 0;
      for (const [field] of PHASES) {
        rec[field] = mean(field);
        phaseSum += rec[field];
      }
      for (const [field] of PHASES) {
        rec[field + "_pct"] = phaseSum > 0 ? (100 * rec[field]) / phaseSum : 0;
      }
      return rec;
    });
  }

  function render() {
    destroyChart(chartShare);
    destroyChart(chartTotal);
    const agg = aggregate(slice());
    const labels = agg.map((r) => String(r.x));
    const xTitle = X_KEY[group] || "x";
    chartShare = barChart(shareCanvas.getContext("2d"), {
      labels,
      stacked: true,
      xTitle,
      yTitle: "%",
      datasets: PHASES.map(([field, label]) => ({
        label,
        data: agg.map((r) => r[field + "_pct"]),
      })),
    });
    chartTotal = lineChart(totalCanvas.getContext("2d"), {
      labels,
      xTitle,
      yTitle: "s",
      datasets: [{ label: "total_s", data: agg.map((r) => r.total_s) }],
    });
    tableHost.innerHTML = "";
    tableHost.appendChild(
      dataTable(
        [
          { label: xTitle, cell: (r) => String(r.x) },
          { label: "n", num: true, cell: (r) => String(r.n) },
          { label: "total_s", num: true, cell: (r) => r.total_s.toFixed(3) },
          ...PHASES.map(([field, label]) => ({
            label: label + "%",
            num: true,
            cell: (r) => r[field + "_pct"].toFixed(1),
          })),
        ],
        agg
      )
    );
  }

  root.append(header, guide, controls, shareWrap, totalWrap, tableHost);
  renderControls();
  render();
}
