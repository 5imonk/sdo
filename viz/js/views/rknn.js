import { loadCsv, uniqueSorted } from "../csv.js";
import {
  dataTable,
  destroyChart,
  el,
  fileProtocolHint,
  lineChart,
  missingCsv,
  readGuide,
  selectControl,
} from "../charts.js";

const PATH = "../out/rknn_replace.csv";
const HINT = "./scripts/run_rknn_report.sh";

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
  const xs = uniqueSorted(rows, "x", true);
  let kind = kinds.includes("stream") ? "stream" : kinds[0];
  let x = xs.includes(5) ? 5 : xs[0];
  let chartTime;
  let chartStale;

  const header = el("div", { className: "view-header" }, [
    el("h2", { text: "RkNN Replace" }),
    el("div", { className: "meta", text: PATH }),
  ]);
  const guide = readGuide("Wie lesen?", [
    {
      html: "Zeiten in <strong>µs</strong> (Median, 1 Warmup + 5 Runden). <span class=\"better\">Niedriger = schneller</span>. Modellgröße ist <code>k</code>, kein Learn über n=10 000.",
    },
    {
      html: "<strong>replace_us</strong> — ein Replace inklusive Reverse-kNN-Affected-Set und selektiver Cutoff-Invalidierung.",
    },
    {
      html: "<strong>refresh_graph_us</strong> — kalte Cutoffs neu aus dem materialisierten Graphen (Stream: Density über alle Observer; Clust: Active-Graph-χ).",
    },
    {
      html: "<strong>refresh_knn_us</strong> — derselbe Refresh über Forward-<code>knn_from_observer</code> bzw. <code>knn_active_from_observer</code>.",
    },
    {
      html: "<strong>stale_*</strong> — Observer ohne gültigen Cache-Eintrag nach einem Replace (Proxy für das Affected-Set, inklusive neuem Observer).",
    },
  ]);
  const controls = el("div", { className: "controls" });
  const timeWrap = el("div", { className: "chart-wrap" });
  timeWrap.appendChild(el("h3", { text: "µs: replace vs graph refresh vs forward kNN" }));
  const timeBox = el("div", { className: "chart-box" });
  const timeCanvas = el("canvas");
  timeBox.appendChild(timeCanvas);
  timeWrap.appendChild(timeBox);

  const staleWrap = el("div", { className: "chart-wrap" });
  staleWrap.appendChild(el("h3", { text: "Stale cutoffs nach einem Replace" }));
  const staleBox = el("div", { className: "chart-box" });
  const staleCanvas = el("canvas");
  staleBox.appendChild(staleCanvas);
  staleWrap.appendChild(staleBox);
  const tableHost = el("div");

  function render() {
    destroyChart(chartTime);
    destroyChart(chartStale);
    const slice = rows
      .filter((r) => r.kind === kind && Number(r.x) === Number(x))
      .slice()
      .sort((a, b) => Number(a.k) - Number(b.k));
    const labels = slice.map((r) => String(r.k));
    chartTime = lineChart(timeCanvas.getContext("2d"), {
      labels,
      xTitle: "k",
      yTitle: "µs",
      logY: true,
      datasets: [
        { label: "replace_us", data: slice.map((r) => r.replace_us) },
        { label: "refresh_graph_us", data: slice.map((r) => r.refresh_graph_us) },
        { label: "refresh_knn_us", data: slice.map((r) => r.refresh_knn_us) },
      ],
    });
    chartStale = lineChart(staleCanvas.getContext("2d"), {
      labels,
      xTitle: "k",
      yTitle: "Observer",
      datasets: [
        { label: "stale_density", data: slice.map((r) => r.stale_density) },
        { label: "stale_graph", data: slice.map((r) => r.stale_graph) },
      ],
    });
    tableHost.innerHTML = "";
    tableHost.appendChild(
      dataTable(
        [
          { label: "k", num: true, cell: (r) => String(r.k) },
          { label: "x", num: true, cell: (r) => String(r.x) },
          { label: "chi", num: true, cell: (r) => String(r.chi) },
          { label: "replace_us", num: true, cell: (r) => Number(r.replace_us).toFixed(1) },
          {
            label: "refresh_graph_us",
            num: true,
            cell: (r) => Number(r.refresh_graph_us).toFixed(1),
          },
          {
            label: "refresh_knn_us",
            num: true,
            cell: (r) => Number(r.refresh_knn_us).toFixed(1),
          },
          {
            label: "stale_density",
            num: true,
            cell: (r) => String(r.stale_density),
          },
          { label: "stale_graph", num: true, cell: (r) => String(r.stale_graph) },
        ],
        slice
      )
    );
  }

  controls.appendChild(
    selectControl("Kind", kinds, kind, (v) => {
      kind = v;
      render();
    })
  );
  controls.appendChild(
    selectControl("x", xs, x, (v) => {
      x = v;
      render();
    })
  );

  root.append(header, guide, controls, timeWrap, staleWrap, tableHost);
  render();
}
