import { loadCsv, uniqueSorted } from "../csv.js";
import {
  barChart,
  dataTable,
  destroyChart,
  el,
  fileProtocolHint,
  missingCsv,
  readGuide,
  selectControl,
} from "../charts.js";

const PATH = "../out/criterion_summary.csv";
const HINT =
  "cargo bench --bench stream --bench clust --bench batch --bench rknn && python3 scripts/summarize_criterion.py";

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

  const groups = uniqueSorted(rows, "group");
  let group = groups.includes("sdostream_k_rate") ? "sdostream_k_rate" : groups[0];
  let chart;

  const header = el("div", { className: "view-header" }, [
    el("h2", { text: "Criterion" }),
    el("div", { className: "meta", text: PATH }),
  ]);
  const guide = readGuide("Wie lesen?", [
    {
      html: "Mittelwert (Point Estimate) je Fall. <span class=\"better\">Niedriger = schneller</span>.",
    },
    {
      html: "Die Datei ist der letzte lokale Dump von <code>target/criterion</code>. Ohne neuen <code>cargo bench</code> bleiben das die Zahlen des letzten Matrix-Laufs.",
    },
    {
      html: "<code>learn</code> und <code>fit</code> enthalten seit mtree 2.1 die Graph-Maintenance (<code>k_max = x</code>, Active-RkNN nur im Clustering).",
    },
  ]);
  const controls = el("div", { className: "controls" });
  const wrap = el("div", { className: "chart-wrap" });
  wrap.appendChild(el("h3", { text: "mean" }));
  const box = el("div", { className: "chart-box" });
  const canvas = el("canvas");
  box.appendChild(canvas);
  wrap.appendChild(box);
  const tableHost = el("div");

  function render() {
    destroyChart(chart);
    const slice = rows
      .filter((r) => r.group === group)
      .slice()
      .sort((a, b) => String(a.case).localeCompare(String(b.case)));
    const ms = slice.map((r) => Number(r.mean_ns) / 1e6);
    chart = barChart(canvas.getContext("2d"), {
      labels: slice.map((r) => String(r.case)),
      yTitle: "ms",
      datasets: [{ label: "mean", data: ms }],
    });
    tableHost.innerHTML = "";
    tableHost.appendChild(
      dataTable(
        [
          { label: "case", cell: (r) => String(r.case) },
          {
            label: "mean",
            num: true,
            cell: (r) => formatNs(Number(r.mean_ns)),
          },
        ],
        slice
      )
    );
  }

  controls.appendChild(
    selectControl("Gruppe", groups, group, (v) => {
      group = v;
      render();
    })
  );

  root.append(header, guide, controls, wrap, tableHost);
  render();
}

function formatNs(ns) {
  if (ns >= 1e9) return (ns / 1e9).toFixed(3) + " s";
  if (ns >= 1e6) return (ns / 1e6).toFixed(2) + " ms";
  return (ns / 1e3).toFixed(1) + " µs";
}
