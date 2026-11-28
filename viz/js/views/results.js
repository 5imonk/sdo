import { barChart, destroyChart, el } from "../charts.js";
import { loadCsv } from "../csv.js";

let chart = null;

export async function mount(root) {
  destroyChart(chart);
  chart = null;

  root.appendChild(
    el("div", { className: "view-header" }, [
      el("h2", { text: "Ergebnisse" }),
      el("div", { className: "meta", text: "summary.csv unter out/" }),
    ])
  );

  const res = await fetch("/api/reports");
  if (!res.ok) throw new Error(await res.text());
  const { reports } = await res.json();
  if (!reports.length) {
    root.appendChild(
      el("div", {
        className: "msg warn",
        text: "Keine summary.csv unter out/. Zuerst einen Lauf starten.",
      })
    );
    return;
  }

  const controls = el("div", { className: "controls" });
  const select = el("select");
  for (const report of reports) {
    select.appendChild(el("option", { value: report.id, text: report.id }));
  }
  controls.appendChild(
    el("div", { className: "control" }, [el("label", { text: "Bericht" }), select])
  );
  const link = el("a", { href: "#", text: "index.html", target: "_blank" });
  controls.appendChild(el("div", { className: "control" }, [el("label", { text: "Report" }), link]));
  root.appendChild(controls);

  const stats = el("div", { className: "stats" });
  const statNodes = {};
  for (const key of ["n", "ari", "nmi", "purity"]) {
    const value = el("div", { className: "value", text: "–" });
    statNodes[key] = value;
    stats.appendChild(el("div", { className: "stat" }, [el("div", { className: "label", text: key }), value]));
  }
  root.appendChild(stats);

  const canvas = el("canvas");
  root.appendChild(
    el("div", { className: "chart-wrap" }, [el("h3", { text: "ARI / NMI / Purity" }), canvas])
  );
  const tableHost = el("div", { className: "table-wrap" });
  root.appendChild(tableHost);

  async function show(id) {
    const report = reports.find((r) => r.id === id) || reports[0];
    if (report.index) {
      link.href = `/${report.index}`;
      link.textContent = "index.html";
    } else {
      link.removeAttribute("href");
      link.textContent = "kein index.html";
    }
    const { rows } = await loadCsv(`/${report.summary}`);
    const mean = (key) =>
      rows.length ? rows.reduce((s, row) => s + Number(row[key] || 0), 0) / rows.length : 0;
    statNodes.n.textContent = String(rows.length);
    statNodes.ari.textContent = mean("ari").toFixed(4);
    statNodes.nmi.textContent = mean("nmi").toFixed(4);
    statNodes.purity.textContent = mean("purity").toFixed(4);

    const labels = rows.map((row) => stem(String(row.file || "")));
    destroyChart(chart);
    chart = barChart(canvas.getContext("2d"), {
      labels,
      yTitle: "Score",
      datasets: [
        { label: "ARI", data: rows.map((row) => Number(row.ari)), color: "#5b9fd4" },
        { label: "NMI", data: rows.map((row) => Number(row.nmi)), color: "#5cad7a" },
        { label: "Purity", data: rows.map((row) => Number(row.purity)), color: "#d4a05b" },
      ],
    });

    const table = el("table", { className: "data" });
    const head = el("tr");
    for (const [label, cls] of [
      ["file", ""],
      ["ari", "num"],
      ["nmi", "num"],
      ["purity", "num"],
      ["clusters", "num"],
    ]) {
      head.appendChild(el("th", { className: cls, text: label }));
    }
    table.appendChild(el("thead", {}, [head]));
    const body = el("tbody");
    for (const row of rows) {
      const tr = el("tr");
      tr.appendChild(el("td", { text: stem(String(row.file || "")) }));
      tr.appendChild(el("td", { className: "num", text: fmt(row.ari) }));
      tr.appendChild(el("td", { className: "num", text: fmt(row.nmi) }));
      tr.appendChild(el("td", { className: "num", text: fmt(row.purity) }));
      tr.appendChild(
        el("td", {
          className: "num",
          text: `${row.n_pred_clusters}/${row.n_true_clusters}`,
        })
      );
      body.appendChild(tr);
    }
    table.appendChild(body);
    tableHost.replaceChildren(table);
  }

  select.addEventListener("change", () => {
    show(select.value).catch((err) => {
      tableHost.replaceChildren(el("div", { className: "msg warn", text: String(err) }));
    });
  });
  await show(select.value);
}

function stem(file) {
  const base = file.split("/").pop() || file;
  return base.replace(/\.arff$/, "");
}

function fmt(value) {
  const n = Number(value);
  return Number.isFinite(n) ? n.toFixed(4) : String(value ?? "");
}
