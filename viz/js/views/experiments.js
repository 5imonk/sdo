import { el } from "../charts.js";
import { loadCsv } from "../csv.js";

export function unmount() {}

export async function mount(root) {
  root.appendChild(
    el("div", { className: "view-header" }, [
      el("h2", { text: "Experimente" }),
      el("div", {
        className: "meta",
        text: "Validation-Suche und Test-KPI je Arm. Der Suchverlauf ist über die Arme gleich.",
      }),
    ])
  );
  const res = await fetch("/api/experiments");
  if (!res.ok) throw new Error(await res.text());
  const items = (await res.json()).experiments || [];
  if (!items.length) {
    root.appendChild(
      el("div", {
        className: "msg warn",
        text: "Keine Experimente unter out/. Im Formular den Modus Experiment starten.",
      })
    );
    return;
  }
  const pick = el("select");
  for (const item of items) {
    pick.appendChild(el("option", { value: item.id, text: item.id }));
  }
  root.appendChild(el("div", { className: "panel" }, [el("label", { text: "Experiment" }), pick]));
  const body = el("div", { className: "stack" });
  root.appendChild(body);

  async function show() {
    body.replaceChildren();
    const item = items.find((row) => row.id === pick.value) || items[0];
    const table = await loadCsv("/" + item.compare);
    body.appendChild(el("h3", { text: "Test" }));
    body.appendChild(csvTable(table.rows));
    for (const arm of item.arms) {
      const block = el("details", { className: "panel", open: "" }, [
        el("summary", { text: arm.name }),
      ]);
      if (arm.test) {
        block.appendChild(csvTable((await loadCsv("/" + arm.test)).rows));
      }
      if (arm.search) {
        const search = await loadCsv("/" + arm.search);
        block.appendChild(el("h3", { text: "Validation (beste Zeilen)" }));
        block.appendChild(csvTable(search.rows.slice(0, 5)));
      }
      body.appendChild(block);
    }
  }
  pick.addEventListener("change", () => {
    show().catch((err) => {
      body.replaceChildren(el("div", { className: "msg warn", text: String(err) }));
    });
  });
  await show();
}

function csvTable(rows) {
  if (!rows.length) return el("p", { text: "Keine Zeilen." });
  const keys = Object.keys(rows[0]);
  const table = el("table", { className: "data" });
  table.appendChild(el("tr", {}, keys.map((key) => el("th", { text: key }))));
  for (const row of rows) {
    table.appendChild(el("tr", {}, keys.map((key) => el("td", { text: row[key] ?? "" }))));
  }
  return el("div", { className: "table-wrap" }, [table]);
}
