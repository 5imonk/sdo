// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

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

export function lineChart(ctx, { labels, datasets, yTitle, xTitle, ySuggestedMax = 1 }) {
  const scale = { xTitle, suggestedMin: 0 };
  if (ySuggestedMax !== null) scale.suggestedMax = ySuggestedMax;
  return finishChart(new Chart(ctx, {
    type: "line",
    data: {
      labels,
      datasets: datasets.map((ds, i) => ({
        label: ds.label,
        data: ds.data,
        borderColor: ds.color || colorAt(i),
        backgroundColor: ds.color || colorAt(i),
        pointRadius: 3,
        tension: 0.15,
        spanGaps: false,
      })),
    },
    options: chartOptions(yTitle, scale),
  }));
}

export function colorAt(i) {
  return COLORS[i % COLORS.length];
}

export function destroyChart(chart) {
  if (!chart) return;
  chart.$legend?.remove();
  chart.destroy();
}

export function barChart(ctx, { labels, datasets, yTitle, suggestedMin = 0, suggestedMax = 1, horizontal = false }) {
  const options = chartOptions(horizontal ? undefined : yTitle, { suggestedMin, suggestedMax });
  if (horizontal) {
    options.indexAxis = "y";
    const value = options.scales.y;
    options.scales.y = options.scales.x;
    options.scales.x = value;
    options.scales.x.title = { display: !!yTitle, text: yTitle, color: "#8b9aab" };
    options.scales.y.ticks.maxRotation = 0;
  }
  return finishChart(new Chart(ctx, {
    type: "bar",
    data: {
      labels,
      datasets: datasets.map((ds, i) => ({
        backgroundColor: ds.color || colorAt(i),
        borderRadius: 4,
        ...ds,
      })),
    },
    options,
  }));
}

/** Seconds as ms / s / min, picked from the magnitude. */
export function formatDuration(seconds) {
  if (!Number.isFinite(seconds)) return "–";
  const abs = Math.abs(seconds);
  if (abs < 1) return `${Math.round(seconds * 1000)} ms`;
  if (abs < 60) return `${seconds.toFixed(abs < 10 ? 2 : 1)} s`;
  const minutes = seconds / 60;
  return `${minutes.toFixed(Math.abs(minutes) < 10 ? 2 : 1)} min`;
}

/** Log axis when the positive span covers at least one order of magnitude. */
export function spanWantsLog(values) {
  const pos = values.filter((v) => Number.isFinite(v) && v > 0);
  if (pos.length < 2) return false;
  return Math.max(...pos) >= 10 * Math.min(...pos);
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
export function boxChart(ctx, { labels, datasets, yTitle, yLog = false, formatValue, ySuggestedMax = 1 }) {
  const base = chartOptions(yTitle, {
    suggestedMin: yLog ? undefined : 0,
    suggestedMax: yLog || ySuggestedMax == null ? undefined : ySuggestedMax,
  });
  if (yLog) base.scales.y.type = "logarithmic";
  const fmt = formatValue || ((v) => (Number.isFinite(v) ? v.toFixed(4) : "–"));
  return finishChart(new Chart(ctx, {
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
      ...base,
      plugins: {
        ...base.plugins,
        legend: { display: false },
        tooltip: {
          callbacks: {
            label(item) {
              const stat = item.dataset.box?.[item.dataIndex];
              const name = item.dataset.label || "";
              if (!stat) {
                const y = item.parsed?.y;
                return Number.isFinite(y) ? `${name}: ${fmt(y)}` : name;
              }
              return `${name}: Median ${fmt(stat.median)} · Q1 ${fmt(stat.q1)} · Q3 ${fmt(stat.q3)} · ${fmt(stat.min)}–${fmt(stat.max)}`;
            },
          },
        },
      },
    },
  }));
}

function chartOptions(yTitle, opts = {}) {
  const suggestedMin = Object.prototype.hasOwnProperty.call(opts, "suggestedMin") ? opts.suggestedMin : 0;
  const suggestedMax = Object.prototype.hasOwnProperty.call(opts, "suggestedMax") ? opts.suggestedMax : 1;
  const { xTitle } = opts;
  const y = {
    title: { display: !!yTitle, text: yTitle, color: "#8b9aab" },
    ticks: { color: "#8b9aab" },
    grid: { color: "#2a3542" },
  };
  if (suggestedMin !== undefined) y.suggestedMin = suggestedMin;
  if (suggestedMax !== undefined) y.suggestedMax = suggestedMax;
  return {
    responsive: true,
    maintainAspectRatio: false,
    plugins: {
      legend: { display: false },
    },
    scales: {
      x: {
        title: { display: !!xTitle, text: xTitle, color: "#8b9aab" },
        ticks: { color: "#8b9aab", maxRotation: 0, minRotation: 0, autoSkip: true },
        grid: { display: false },
      },
      y,
    },
  };
}

/** Bar histogram. `labels` are bin centers (formatted), `datasets[].data` are counts. */
export function histogramChart(ctx, { labels, datasets, yTitle = "Anzahl", xTitle }) {
  const options = chartOptions(yTitle, { suggestedMin: 0, suggestedMax: undefined, xTitle });
  options.scales.y.beginAtZero = true;
  options.scales.y.ticks = { color: "#8b9aab", precision: 0 };
  return finishChart(new Chart(ctx, {
    type: "bar",
    data: {
      labels,
      datasets: datasets.map((ds, i) => ({
        backgroundColor: ds.color || colorAt(i),
        borderRadius: 2,
        barPercentage: 1,
        categoryPercentage: 0.95,
        ...ds,
      })),
    },
    options,
  }));
}

/** Scatter of {x,y} points. Optional log x via `xLog`. */
export function scatterChart(ctx, { datasets, xTitle, yTitle, xLog = false, yLog = false, ySuggestedMax = 1 }) {
  return finishChart(new Chart(ctx, {
    type: "scatter",
    data: {
      datasets: datasets.map((ds, i) => ({
        showLine: false,
        pointRadius: 3,
        pointHoverRadius: 5,
        backgroundColor: ds.color || colorAt(i),
        borderColor: ds.color || colorAt(i),
        ...ds,
      })),
    },
    options: {
      responsive: true,
      maintainAspectRatio: false,
      plugins: {
        legend: { display: false },
      },
      scales: {
        x: {
          type: xLog ? "logarithmic" : "linear",
          title: { display: !!xTitle, text: xTitle, color: "#8b9aab" },
          ticks: { color: "#8b9aab" },
          grid: { color: "#2a3542" },
        },
        y: {
          type: yLog ? "logarithmic" : "linear",
          title: { display: !!yTitle, text: yTitle, color: "#8b9aab" },
          ticks: { color: "#8b9aab" },
          grid: { color: "#2a3542" },
          ...(yLog ? {} : { suggestedMin: 0, ...(ySuggestedMax != null ? { suggestedMax: ySuggestedMax } : {}) }),
        },
      },
    },
  }));
}

function shortenLabel(text) {
  const value = String(text || "");
  return value.length > 24 ? `${value.slice(0, 22)}…` : value;
}

function legendColor(ds, index) {
  return ds.borderColor || ds.backgroundColor || ds.color || colorAt(index);
}

function paintLegend(chart, host, expanded) {
  host.replaceChildren();
  const datasets = chart.data?.datasets || [];
  const shown = expanded ? datasets : datasets.slice(0, 4);
  shown.forEach((ds, index) => {
    const btn = el("button", { type: "button", className: "chart-legend-item", title: ds.label || "" });
    const swatch = el("span", { className: "chart-legend-swatch" });
    const color = legendColor(ds, index);
    swatch.style.background = Array.isArray(color) ? color[0] : color;
    btn.append(swatch, document.createTextNode(shortenLabel(ds.label || `Series ${index + 1}`)));
    if (!chart.isDatasetVisible(index)) btn.classList.add("off");
    btn.addEventListener("click", () => {
      chart.setDatasetVisibility(index, !chart.isDatasetVisible(index));
      chart.update();
    });
    host.appendChild(btn);
  });
  if (!expanded && datasets.length > 4) {
    const more = el("button", {
      type: "button",
      className: "chart-legend-more",
      text: `+${datasets.length - 4}`,
    });
    more.addEventListener("click", () => paintLegend(chart, host, true));
    host.appendChild(more);
  }
}

function finishChart(chart) {
  if (!chart) return chart;
  const canvas = chart.canvas;
  const plot = canvas.closest(".plot") || canvas.parentElement;
  if (!plot) return chart;
  let host = plot.nextElementSibling;
  if (!host || !host.classList.contains("chart-legend")) {
    host = el("div", { className: "chart-legend" });
    plot.after(host);
  }
  chart.$legend = host;
  const datasets = chart.data?.datasets || [];
  host.hidden = datasets.length <= 1 && !datasets[0]?.label;
  paintLegend(chart, host, false);
  return chart;
}

/** Correlation heatmap as an HTML table. `matrix` is square; values in [-1,1]. */
export function heatmapTable({ keys, matrix, labels }) {
  const table = el("table", { className: "heatmap-table" });
  const head = el("thead");
  const headRow = el("tr");
  headRow.appendChild(el("th", { text: "" }));
  for (const key of keys) {
    headRow.appendChild(el("th", { text: labels?.[key] || key }));
  }
  head.appendChild(headRow);
  table.appendChild(head);
  const body = el("tbody");
  for (let i = 0; i < keys.length; i++) {
    const tr = el("tr");
    tr.appendChild(el("th", { text: labels?.[keys[i]] || keys[i] }));
    for (let j = 0; j < keys.length; j++) {
      const v = matrix[i][j];
      const td = el("td", {
        className: "heatmap-cell",
        text: Number.isFinite(v) ? v.toFixed(2) : "–",
        title: Number.isFinite(v) ? v.toFixed(4) : "",
      });
      if (Number.isFinite(v)) {
        td.style.background = corrColor(v);
        td.style.color = Math.abs(v) > 0.55 ? "#0f1419" : "#e7ecf1";
      }
      tr.appendChild(td);
    }
    body.appendChild(tr);
  }
  table.appendChild(body);
  return table;
}

function corrColor(r) {
  const t = Math.max(-1, Math.min(1, r));
  if (t >= 0) {
    const a = t;
    return `rgba(91, 173, 122, ${0.15 + 0.75 * a})`;
  }
  const a = -t;
  return `rgba(199, 92, 92, ${0.15 + 0.75 * a})`;
}

/**
 * Parallel coordinates on a canvas.
 * `axes`: [{ key, label, log? }]
 * `rows`: [{ values: {key:number}, score }]
 */
export function parallelCoordsChart(canvas, { axes, rows, scoreExtent }) {
  const ctx = canvas.getContext("2d");
  const dpr = window.devicePixelRatio || 1;
  const cssW = canvas.clientWidth || 640;
  const cssH = canvas.clientHeight || 320;
  canvas.width = Math.floor(cssW * dpr);
  canvas.height = Math.floor(cssH * dpr);
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, cssW, cssH);

  if (!axes.length || !rows.length) return;

  const padL = 36;
  const padR = 16;
  const padT = 18;
  const padB = 36;
  const plotW = cssW - padL - padR;
  const plotH = cssH - padT - padB;
  const ranges = axes.map((axis) => {
    const xs = rows.map((r) => r.values[axis.key]).filter(Number.isFinite);
    let lo = xs.length ? Math.min(...xs) : 0;
    let hi = xs.length ? Math.max(...xs) : 1;
    if (axis.log) {
      lo = Math.max(lo, 1e-9);
      hi = Math.max(hi, lo * 1.01);
    } else if (lo === hi) {
      lo -= 0.05;
      hi += 0.05;
    }
    return { lo, hi };
  });

  const [sLo, sHi] = scoreExtent || extent(rows.map((r) => r.score));
  const xAt = (i) => padL + (axes.length === 1 ? plotW / 2 : (plotW * i) / (axes.length - 1));
  const yAt = (i, v) => {
    const { lo, hi } = ranges[i];
    let t;
    if (axes[i].log) {
      const a = Math.log(Math.max(v, lo));
      const b = Math.log(lo);
      const c = Math.log(hi);
      t = c === b ? 0.5 : (a - b) / (c - b);
    } else {
      t = (v - lo) / (hi - lo);
    }
    return padT + plotH * (1 - Math.max(0, Math.min(1, t)));
  };

  const ranked = rows
    .filter((r) => Number.isFinite(r.score))
    .slice()
    .sort((a, b) => a.score - b.score);

  for (const row of ranked) {
    const alpha = 0.12 + 0.55 * norm(row.score, sLo, sHi);
    ctx.beginPath();
    ctx.strokeStyle = `rgba(91, 159, 212, ${alpha})`;
    ctx.lineWidth = 1;
    let started = false;
    for (let i = 0; i < axes.length; i++) {
      const v = row.values[axes[i].key];
      if (!Number.isFinite(v)) {
        started = false;
        continue;
      }
      const x = xAt(i);
      const y = yAt(i, v);
      if (!started) {
        ctx.moveTo(x, y);
        started = true;
      } else ctx.lineTo(x, y);
    }
    ctx.stroke();
  }

  ctx.strokeStyle = "#8b9aab";
  ctx.fillStyle = "#8b9aab";
  ctx.lineWidth = 1;
  ctx.font = "11px IBM Plex Sans, Segoe UI, sans-serif";
  ctx.textAlign = "center";
  for (let i = 0; i < axes.length; i++) {
    const x = xAt(i);
    ctx.beginPath();
    ctx.moveTo(x, padT);
    ctx.lineTo(x, padT + plotH);
    ctx.stroke();
    ctx.fillText(axes[i].label || axes[i].key, x, cssH - 12);
    ctx.textAlign = "right";
    ctx.fillText(fmtAxis(ranges[i].hi), x - 4, padT + 10);
    ctx.fillText(fmtAxis(ranges[i].lo), x - 4, padT + plotH);
    ctx.textAlign = "center";
  }
}

function extent(xs) {
  const finite = xs.filter(Number.isFinite);
  if (!finite.length) return [0, 1];
  const lo = Math.min(...finite);
  const hi = Math.max(...finite);
  return lo === hi ? [lo - 0.05, hi + 0.05] : [lo, hi];
}

function norm(v, lo, hi) {
  if (!Number.isFinite(v)) return 0;
  if (hi <= lo) return 0.5;
  return Math.max(0, Math.min(1, (v - lo) / (hi - lo)));
}

function fmtAxis(v) {
  if (!Number.isFinite(v)) return "";
  const nearest = Math.round(v);
  if (Math.abs(v - nearest) <= 1e-6 * Math.max(1, Math.abs(v))) return String(nearest);
  if (Math.abs(v) < 1) return v.toFixed(3);
  if (Math.abs(v) >= 1000) return v.toPrecision(3);
  return v.toFixed(2);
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
