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
    options: chartOptions(yTitle),
  });
}

const boxDraw = {
  id: "boxDraw",
  afterDatasetsDraw(chart) {
    const { ctx } = chart;
    const yScale = chart.scales.y;
    chart.data.datasets.forEach((ds, datasetIndex) => {
      if (!ds.box) return;
      const meta = chart.getDatasetMeta(datasetIndex);
      meta.data.forEach((bar, index) => {
        const stat = ds.box[index];
        if (!stat) return;
        const x = bar.x;
        const half = Math.max(5, (bar.width || 12) * 0.42);
        const y = (value) => yScale.getPixelForValue(value);
        const top = y(stat.q3);
        const bottom = y(stat.q1);
        const color = ds.color || "#5b9fd4";
        ctx.save();
        ctx.strokeStyle = color;
        ctx.fillStyle = color;
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.moveTo(x, y(stat.min));
        ctx.lineTo(x, y(stat.max));
        ctx.moveTo(x - half * 0.55, y(stat.min));
        ctx.lineTo(x + half * 0.55, y(stat.min));
        ctx.moveTo(x - half * 0.55, y(stat.max));
        ctx.lineTo(x + half * 0.55, y(stat.max));
        ctx.stroke();
        ctx.globalAlpha = 0.45;
        ctx.fillRect(x - half, Math.min(top, bottom), half * 2, Math.max(1, Math.abs(bottom - top)));
        ctx.globalAlpha = 1;
        ctx.strokeRect(x - half, Math.min(top, bottom), half * 2, Math.max(1, Math.abs(bottom - top)));
        ctx.beginPath();
        ctx.moveTo(x - half, y(stat.median));
        ctx.lineTo(x + half, y(stat.median));
        ctx.stroke();
        ctx.restore();
      });
    });
  },
};

/** Grouped box plots. `box` entries are `{min, q1, median, q3, max}` or null (plain bar). */
export function boxChart(ctx, { labels, datasets, yTitle }) {
  return new Chart(ctx, {
    type: "bar",
    plugins: [boxDraw],
    data: {
      labels,
      datasets: datasets.map((ds) => ({
        label: ds.label,
        data: ds.data,
        box: ds.box,
        color: ds.color,
        backgroundColor: ds.box.map((point) => (point ? "transparent" : ds.color)),
        borderRadius: 4,
      })),
    },
    options: {
      ...chartOptions(yTitle),
      plugins: {
        ...chartOptions(yTitle).plugins,
        legend: {
          labels: {
            color: "#c5d0db",
            generateLabels(chart) {
              return chart.data.datasets.map((ds, index) => ({
                text: ds.label,
                fillStyle: ds.color,
                strokeStyle: ds.color,
                fontColor: "#c5d0db",
                lineWidth: 0,
                hidden: !chart.isDatasetVisible(index),
                datasetIndex: index,
              }));
            },
          },
        },
        tooltip: {
          callbacks: {
            label(item) {
              const stat = item.dataset.box?.[item.dataIndex];
              const name = item.dataset.label || "";
              if (!stat) {
                const y = item.parsed?.y;
                return Number.isFinite(y) ? `${name}: ${y.toFixed(4)}` : name;
              }
              return `${name}: Median ${stat.median.toFixed(4)} · Q1 ${stat.q1.toFixed(4)} · Q3 ${stat.q3.toFixed(4)} · ${stat.min.toFixed(4)}–${stat.max.toFixed(4)}`;
            },
          },
        },
      },
    },
  });
}

function chartOptions(yTitle) {
  return {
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
  };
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
