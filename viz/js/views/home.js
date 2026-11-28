import { el, readGuide } from "../charts.js";

const LINKS = [
  {
    id: "phases",
    title: "Phasen",
    file: "out/phase_profile.tsv",
    cmd: "./scripts/run_phase_profile.sh",
  },
  {
    id: "criterion",
    title: "Criterion",
    file: "out/criterion_summary.csv",
    cmd: "python3 scripts/summarize_criterion.py",
  },
  {
    id: "rknn",
    title: "RkNN Replace",
    file: "out/rknn_replace.csv",
    cmd: "./scripts/run_rknn_report.sh",
  },
];

export async function mount(root) {
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("h2", { text: "sdo-benches Hub" }),
      el("div", { className: "meta", text: "Standalone · Dateien aus out/" }),
    ])
  );

  root.appendChild(
    el("div", { className: "msg info" }, [
      "Server aus Repo-Root: ",
      el("code", { text: "python3 -m http.server 8765" }),
      " → ",
      el("code", { text: "http://localhost:8765/viz/" }),
    ])
  );

  root.appendChild(
    readGuide("Was hier liegt", [
      {
        html: "<strong>Phasen</strong> — Instant-Anteile von <code>learn</code> (Query, Density, Requery, ClustFit, …). Der All-Live-kNN-Graph steckt in Sample/Replace und Density, nicht in einer eigenen Phase.",
      },
      {
        html: "<strong>Criterion</strong> — Mittelwerte aus <code>target/criterion</code>. Die volle Matrix ist der langsame Lauf (<code>./scripts/run_matrix.sh</code>).",
      },
      {
        html: "<strong>RkNN Replace</strong> — ein Replace (Affected-Set über den materialisierten Graphen) gegen vollen Forward-kNN-Refresh. <span class=\"better\">Niedriger = schneller</span>.",
      },
    ])
  );

  const list = el("div", { className: "stats" });
  for (const item of LINKS) {
    const card = el("a", { className: "stat", href: `#${item.id}` });
    card.appendChild(el("div", { className: "label", text: item.title }));
    card.appendChild(el("div", { className: "value", text: "→" }));
    card.appendChild(el("div", { className: "label", text: item.file }));
    list.appendChild(card);
  }
  root.appendChild(list);

  const cmds = el("div", { className: "table-wrap" });
  const table = el("table", { className: "data" });
  table.appendChild(
    el("thead", {}, [
      el("tr", {}, [el("th", { text: "View" }), el("th", { text: "Erzeugen" })]),
    ])
  );
  const tbody = el("tbody");
  for (const item of LINKS) {
    tbody.appendChild(
      el("tr", {}, [
        el("td", { text: item.title }),
        el("td", {}, [el("code", { text: item.cmd })]),
      ])
    );
  }
  table.appendChild(tbody);
  cmds.appendChild(table);
  root.appendChild(cmds);
}
