import { destroyChart, el, lineChart, scatterChart } from "../charts.js";
import { loadCsv } from "../csv.js";
import { REPORT_MODES, viewTitle } from "../modes.js";

let hvChart = null;
let frontChart = null;

export function unmount() {
  destroyChart(hvChart);
  destroyChart(frontChart);
  hvChart = null;
  frontChart = null;
}

export async function mount(root) {
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("div", { className: "title-stack" }, [
        viewTitle("Reports", REPORT_MODES, "pareo-report"),
        el("div", { className: "meta", text: "Hypervolume, front, archive, stop, and regions of one study." }),
      ]),
    ])
  );
  const res = await fetch("/api/pareo-studies");
  if (!res.ok) {
    root.appendChild(el("div", { className: "msg warn", text: "No pulled Pareo study." }));
    return;
  }
  const body = await res.json();
  const studies = body.studies || [];
  if (!studies.length) {
    root.appendChild(el("div", { className: "msg warn", text: "No pulled Pareo study." }));
    return;
  }
  const select = el("select");
  for (const study of studies) {
    select.appendChild(el("option", { value: study.id, text: study.id }));
  }
  root.appendChild(el("div", { className: "controls" }, [el("div", { className: "control" }, [el("label", { text: "Study" }), select])]));
  const hvCanvas = el("canvas");
  const frontCanvas = el("canvas");
  const archiveHost = el("div", { className: "table-wrap" });
  const regionHost = el("div", { className: "table-wrap" });
  const stopNote = el("div", { className: "meta" });
  root.append(
    el("div", { className: "chart-wrap" }, [el("h3", { text: "Hypervolume" }), el("div", { className: "plot" }, [hvCanvas])]),
    el("div", { className: "chart-wrap" }, [el("h3", { text: "Front" }), el("div", { className: "plot" }, [frontCanvas])]),
    stopNote,
    el("h3", { text: "Archive" }),
    archiveHost,
    el("h3", { text: "Regions" }),
    regionHost
  );

  async function show() {
    destroyChart(hvChart);
    destroyChart(frontChart);
    const study = studies.find((item) => item.id === select.value) || studies[0];
    const hv = study.hv ? await loadCsv(`/${study.hv}`).catch(() => ({ rows: [] })) : { rows: [] };
    const front = study.front ? await loadCsv(`/${study.front}`).catch(() => ({ rows: [] })) : { rows: [] };
    const archive = study.archive ? await loadCsv(`/${study.archive}`).catch(() => ({ rows: [] })) : { rows: [] };
    const regions = study.regions ? await loadCsv(`/${study.regions}`).catch(() => ({ rows: [] })) : { rows: [] };
    hvChart = lineChart(hvCanvas.getContext("2d"), {
      labels: hv.rows.map((row, i) => row.round || String(i + 1)),
      datasets: [{ label: "HV", data: hv.rows.map((row) => Number(row.hv ?? row.hypervolume)) }],
      yTitle: "Hypervolume",
      xTitle: "Round",
    });
    const xs = Object.keys(front.rows[0] || {}).filter((key) => key !== "trial" && key !== "run_id");
    const xKey = xs[0];
    const yKey = xs[1];
    frontChart = scatterChart(frontCanvas.getContext("2d"), {
      datasets: [
        {
          label: "Front",
          data: front.rows.map((row) => ({ x: Number(row[xKey]), y: Number(row[yKey]), run_id: row.run_id })),
        },
      ],
      xTitle: xKey || "objective 1",
      yTitle: yKey || "objective 2",
      ySuggestedMax: null,
    });
    const failed = archive.rows.filter((row) => String(row.status || "").toLowerCase().includes("fail")).length;
    const timed = archive.rows.filter((row) => String(row.status || "").toLowerCase().includes("timeout")).length;
    stopNote.textContent = `Stop: ${study.stop || "–"} · fail ${failed} · timeout ${timed}`;
    archiveHost.replaceChildren(table(archive.rows, ["trial", "run_id", "status"]));
    regionHost.replaceChildren(table(regions.rows, Object.keys(regions.rows[0] || { round: "", region: "" })));
    let chosen = front.rows[0] || null;
    const take = el("button", { type: "button", text: "Use selected front point as trial values" });
    take.addEventListener("click", () => {
      if (!chosen) return;
      sessionStorage.setItem("sdo-front-preset", JSON.stringify(chosen));
      location.hash = "#trial";
    });
    if (front.rows.length) {
      const pick = el("select");
      front.rows.forEach((row, index) => {
        pick.appendChild(el("option", { value: String(index), text: `Front point ${index + 1}` }));
      });
      pick.addEventListener("change", () => {
        chosen = front.rows[Number(pick.value)] || front.rows[0];
      });
      regionHost.appendChild(pick);
    }
    regionHost.appendChild(take);
  }
  select.addEventListener("change", show);
  await show();
}

function table(rows, keys) {
  const head = el("tr", {}, keys.map((key) => el("th", { text: key })));
  const body = rows.slice(0, 200).map((row) =>
    el(
      "tr",
      {},
      keys.map((key) => {
        const cell = el("td", { text: row[key] ?? "" });
        if (key === "run_id" && row[key]) {
          const link = el("a", { href: "#results", text: row[key] });
          link.addEventListener("click", () => {
            sessionStorage.setItem("sdo-open-report", row[key]);
          });
          cell.replaceChildren(link);
        }
        return cell;
      })
    )
  );
  return el("table", {}, [el("thead", {}, [head]), el("tbody", {}, body)]);
}
