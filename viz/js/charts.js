/** Chart.js helpers shared by views. */

const COLORS = [
  "#5b9fd4",
  "#5cad7a",
  "#d4a05b",
  "#c75c8a",
  "#8b7bd4",
  "#5bc4c4",
  "#c75c5c",
  "#7ab0c7",
  "#a0c75c",
  "#d47a5b",
];

export function colorAt(i) {
  return COLORS[i % COLORS.length];
}

export function destroyChart(chart) {
  if (chart) chart.destroy();
}

export function barChart(ctx, { labels, datasets, yTitle }) {
  return new Chart(ctx, {
    type: "bar",
    data: {
      labels,
      datasets: datasets.map((ds, i) => ({
        backgroundColor: ds.color || colorAt(i),
        borderRadius: 4,
        ...ds,
      })),
    },
    options: {
      responsive: true,
      maintainAspectRatio: false,
      plugins: {
        legend: { labels: { color: "#c5d0db" } },
      },
      scales: {
        x: {
          ticks: { color: "#8b9aab", maxRotation: 45, minRotation: 0 },
          grid: { display: false },
        },
        y: {
          title: { display: !!yTitle, text: yTitle, color: "#8b9aab" },
          ticks: { color: "#8b9aab" },
          grid: { color: "#2a3542" },
          suggestedMin: 0,
          suggestedMax: 1,
        },
      },
    },
  });
}

export function el(tag, attrs = {}, children = []) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === "className") node.className = v;
    else if (k === "text") node.textContent = v;
    else if (k.startsWith("on") && typeof v === "function") {
      node.addEventListener(k.slice(2).toLowerCase(), v);
    } else if (v !== null && v !== undefined) node.setAttribute(k, v);
  }
  for (const c of [].concat(children)) {
    if (c == null) continue;
    node.appendChild(typeof c === "string" ? document.createTextNode(c) : c);
  }
  return node;
}
