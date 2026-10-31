use anyhow::{bail, Context, Result};
use sdostream_clust::ObserverScatterPoint;
use std::fs;
use std::path::Path;

/// Write a self-contained HTML scatter player (ground truth vs predicted over stream time).
///
/// With one feature, the y-axis is the stream index. With two or more features, `--viz-x` /
/// `--viz-y` select columns (0-based).
pub fn write_scatter_html(
    path: &Path,
    title: &str,
    features: &[f64],
    n_features: usize,
    y_true: &[i64],
    y_pred: &[i64],
    x_idx: usize,
    y_idx: usize,
    window: usize,
    // Stream rows per model update (`chunk_size` in parallel, `1` in incremental).
    step: usize,
    // Leading reverse-warmup rows in this stream (`0` if none).
    warmup_n: usize,
    observer_frames: Option<&[Vec<ObserverScatterPoint>]>,
) -> Result<()> {
    let n = y_true.len();
    if n_features == 0 {
        bail!("scatter viz needs at least one feature");
    }
    if warmup_n > n {
        bail!("warmup_n {warmup_n} > stream length {n}");
    }
    if features.len() != n * n_features {
        bail!(
            "feature buffer length {} does not match n_rows {} × n_features {}",
            features.len(),
            n,
            n_features
        );
    }
    if y_pred.len() != n {
        bail!("y_pred length {} != n_rows {n}", y_pred.len());
    }
    if x_idx >= n_features {
        bail!("--viz-x {x_idx} is out of range (n_features={n_features})");
    }
    let y_is_time = n_features == 1;
    if !y_is_time && y_idx >= n_features {
        bail!("--viz-y {y_idx} is out of range (n_features={n_features})");
    }

    let mut xs = Vec::with_capacity(n);
    let mut ys = Vec::with_capacity(n);
    for i in 0..n {
        let base = i * n_features;
        xs.push(features[base + x_idx]);
        if y_is_time {
            ys.push(i as f64);
        } else {
            ys.push(features[base + y_idx]);
        }
    }

    let step = step.max(1);
    let fast_step = step.saturating_mul(5).max(step);

    let mut json = String::with_capacity(n * 24);
    json.push_str("{\"n\":");
    json.push_str(&n.to_string());
    json.push_str(",\"window\":");
    json.push_str(&window.to_string());
    json.push_str(",\"step\":");
    json.push_str(&step.to_string());
    json.push_str(",\"fast_step\":");
    json.push_str(&fast_step.to_string());
    json.push_str(",\"x_idx\":");
    json.push_str(&x_idx.to_string());
    json.push_str(",\"y_idx\":");
    json.push_str(&if y_is_time {
        "null".to_string()
    } else {
        y_idx.to_string()
    });
    json.push_str(",\"y_is_time\":");
    json.push_str(if y_is_time { "true" } else { "false" });
    json.push_str(",\"warmup_n\":");
    json.push_str(&warmup_n.to_string());
    json.push_str(",\"x\":");
    write_f64_array(&mut json, &xs);
    json.push_str(",\"y\":");
    write_f64_array(&mut json, &ys);
    json.push_str(",\"y_true\":");
    write_i64_array(&mut json, y_true);
    json.push_str(",\"y_pred\":");
    write_i64_array(&mut json, y_pred);

    let mut obs_k = 0usize;
    let mut obs_x = Vec::new();
    let mut obs_y = Vec::new();
    let mut obs_active = Vec::new();
    let mut obs_label = Vec::new();
    let mut obs_index = Vec::new();
    let mut obs_cluster = Vec::new();
    let mut obs_r = Vec::new();
    let mut obs_compl = Vec::new();
    let mut obs_cutoff = Vec::new();
    let mut obs_observations = Vec::new();
    let mut obs_norm_obs = Vec::new();
    let mut obs_cluster_hist = Vec::new();
    let mut obs_cluster_hist_norm = Vec::new();
    if let Some(frames) = observer_frames {
        if frames.len() != n {
            bail!(
                "observer frames {} != n_rows {n}",
                frames.len()
            );
        }
        obs_k = frames.first().map(|f| f.len()).unwrap_or(0);
        let cap = n * obs_k;
        obs_x.reserve(cap);
        obs_y.reserve(cap);
        obs_active.reserve(cap);
        obs_label.reserve(cap);
        obs_index.reserve(cap);
        obs_cluster.reserve(cap);
        obs_r.reserve(cap);
        obs_compl.reserve(cap);
        obs_cutoff.reserve(cap);
        obs_observations.reserve(cap);
        obs_norm_obs.reserve(cap);
        obs_cluster_hist.reserve(cap);
        obs_cluster_hist_norm.reserve(cap);
        for (i, frame) in frames.iter().enumerate() {
            if frame.len() != obs_k {
                bail!(
                    "observer frame {i} has {} observers, expected {obs_k}",
                    frame.len()
                );
            }
            for p in frame {
                obs_x.push(p.x);
                // 1-D: align observers to stream index (important with reverse warmup concat).
                obs_y.push(if y_is_time { i as f64 } else { p.y });
                obs_active.push(i64::from(p.active));
                obs_label.push(p.hard_label);
                obs_index.push(p.observer_index as i64);
                obs_cluster.push(p.cluster_of);
                obs_r.push(p.complementarity_ratio);
                obs_compl.push(p.complementarity_weight);
                obs_cutoff.push(p.final_cutoff);
                obs_observations.push(p.observations);
                obs_norm_obs.push(p.normalized_observations);
                obs_cluster_hist.push(p.cluster_observations.clone());
                obs_cluster_hist_norm.push(p.normalized_cluster_observations.clone());
            }
        }
    }
    json.push_str(",\"obs_k\":");
    json.push_str(&obs_k.to_string());
    json.push_str(",\"obs_x\":");
    write_f64_array(&mut json, &obs_x);
    json.push_str(",\"obs_y\":");
    write_f64_array(&mut json, &obs_y);
    json.push_str(",\"obs_active\":");
    write_i64_array(&mut json, &obs_active);
    json.push_str(",\"obs_label\":");
    write_i64_array(&mut json, &obs_label);
    json.push_str(",\"obs_index\":");
    write_i64_array(&mut json, &obs_index);
    json.push_str(",\"obs_cluster\":");
    write_opt_i64_array(&mut json, &obs_cluster);
    json.push_str(",\"obs_r\":");
    write_opt_f64_array(&mut json, &obs_r);
    json.push_str(",\"obs_compl\":");
    write_f64_array(&mut json, &obs_compl);
    json.push_str(",\"obs_cutoff\":");
    write_opt_f64_array(&mut json, &obs_cutoff);
    json.push_str(",\"obs_observations\":");
    write_f64_array(&mut json, &obs_observations);
    json.push_str(",\"obs_norm_obs\":");
    write_opt_f64_array(&mut json, &obs_norm_obs);
    json.push_str(",\"obs_cluster_hist\":");
    write_pair_list_array(&mut json, &obs_cluster_hist);
    json.push_str(",\"obs_cluster_hist_norm\":");
    write_pair_list_array(&mut json, &obs_cluster_hist_norm);
    json.push('}');

    let html = format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title_esc} — scatter</title>
<style>
body {{ font-family: sans-serif; margin: 1rem; color: #222; }}
h1 {{ font-size: 1.1rem; margin: 0 0 0.6rem; }}
.main {{ display: flex; gap: 1rem; flex-wrap: wrap; align-items: flex-start; }}
.plots {{ flex: 1 1 640px; min-width: 280px; }}
.row {{ display: flex; gap: 1rem; flex-wrap: wrap; }}
.panel {{ flex: 1 1 320px; min-width: 280px; position: relative; }}
.panel h2 {{ font-size: 0.95rem; margin: 0 0 0.35rem; font-weight: 600; }}
.canvas-wrap {{ position: relative; }}
canvas {{ display: block; width: 100%; height: auto; background: #fafafa; border: 1px solid #ccc; cursor: crosshair; touch-action: none; }}
.sidebar {{ flex: 0 1 260px; min-width: 220px; border: 1px solid #ddd; padding: 0.7rem 0.85rem; background: #fafafa; font-size: 0.85rem; }}
.sidebar h2 {{ font-size: 0.95rem; margin: 0 0 0.5rem; }}
.sidebar dl {{ margin: 0; display: grid; grid-template-columns: auto 1fr; gap: 0.25rem 0.6rem; }}
.sidebar dt {{ color: #666; }}
.sidebar dd {{ margin: 0; font-variant-numeric: tabular-nums; }}
.sidebar .empty {{ color: #888; }}
.sidebar .missing {{ color: #a40; margin-top: 0.5rem; }}
.controls {{ margin: 0.8rem 0; display: flex; flex-wrap: wrap; gap: 0.6rem 1rem; align-items: center; }}
.controls input[type="range"] {{ flex: 1 1 200px; min-width: 120px; }}
.controls select {{ padding: 0.25rem 0.4rem; }}
button {{ padding: 0.3rem 0.7rem; }}
.meta {{ color: #555; font-size: 0.85rem; }}
.legend {{ font-size: 0.8rem; color: #444; margin-top: 0.6rem; }}
.legend table {{ border-collapse: collapse; }}
.legend th, .legend td {{ border: 1px solid #ddd; padding: 0.15rem 0.45rem; text-align: right; }}
.legend th:first-child, .legend td:first-child {{ text-align: left; }}
.legend .swatch {{ display: inline-block; width: 0.7rem; height: 0.7rem; border-radius: 50%; margin-right: 0.3rem; vertical-align: middle; border: 1px solid #333; }}
.hint {{ color: #666; font-size: 0.8rem; margin: 0.2rem 0 0.6rem; }}
#tooltip {{
  display: none; position: fixed; z-index: 20; pointer-events: none;
  background: rgba(30,30,30,0.92); color: #fff; font-size: 0.78rem;
  padding: 0.4rem 0.55rem; border-radius: 4px; max-width: 240px;
  box-shadow: 0 2px 8px rgba(0,0,0,0.25); line-height: 1.35;
}}
#tooltip strong {{ display: block; margin-bottom: 0.15rem; }}
.brush {{
  position: absolute; border: 1px solid rgba(30,90,180,0.9);
  background: rgba(60,120,220,0.15); pointer-events: none; display: none;
}}
</style>
</head>
<body>
<h1>{title_esc}</h1>
<p class="meta" id="axes"></p>
<div class="main">
  <div class="plots">
    <div class="row">
      <div class="panel"><h2>Ground truth</h2>
        <div class="canvas-wrap">
          <canvas id="gt" width="640" height="480"></canvas>
          <div class="brush"></div>
        </div>
      </div>
      <div class="panel"><h2>Predicted</h2>
        <div class="canvas-wrap">
          <canvas id="pred" width="640" height="480"></canvas>
          <div class="brush"></div>
        </div>
      </div>
    </div>
  </div>
  <aside class="sidebar" id="detail">
    <h2>Observer detail</h2>
    <p class="empty" id="detail-empty">Click an observer on the predicted canvas.</p>
    <dl id="detail-body" style="display:none"></dl>
    <p class="missing" id="detail-missing" style="display:none"></p>
  </aside>
</div>
<div class="controls">
  <button type="button" id="fastback" title="Jump back by 5× batch">««</button>
  <button type="button" id="stepback" title="Jump back by one batch">«</button>
  <button type="button" id="play">Play</button>
  <button type="button" id="stepfwd" title="Jump forward by one batch">»</button>
  <button type="button" id="fastfwd" title="Jump forward by 5× batch">»»</button>
  <label>speed
    <select id="speed">
      <option value="0.25">0.25×</option>
      <option value="0.5">0.5×</option>
      <option value="1" selected>1×</option>
      <option value="2">2×</option>
      <option value="4">4×</option>
    </select>
  </label>
  <input type="range" id="slider" min="0" max="0" value="0" step="1">
  <span id="tlabel">0 / 0</span>
  <label><input type="checkbox" id="all"> show all points</label>
  <label><input type="checkbox" id="clusterof"> colour observers by cluster_of</label>
  <label id="cutoff-label" style="display:none"><input type="checkbox" id="cutoff"> show cutoff</label>
  <label id="warmup-label" style="display:none"><input type="checkbox" id="showwarmup"> show warmup</label>
  <button type="button" id="resetview">Reset view</button>
</div>
<p class="hint">Predicted: small dots = stream points; large filled = active observers; large hollow = idle. Colour defaults to hard_label; <em>colour observers by cluster_of</em> switches observer colour (a cross marks where cluster_of ≠ hard_label). <em>show cutoff</em> draws the final cutoff radius (two feature axes only); a clicked observer keeps a darker, thicker ellipse even when that box is off. Hover observers for a tooltip; click for the sidebar. « / » step by batch size (model update); «« / »» jump 5× that. Drag to pan, wheel to zoom, Shift+drag to brush-zoom. Escape clears selection / brush. With reverse warmup, uncheck <em>show warmup</em> (default) to scrub only the forward eval pass.</p>
<div class="legend" id="obscounts"></div>
<div id="tooltip"></div>
<script type="application/json" id="data">{json}</script>
<script>
(function () {{
  const D = JSON.parse(document.getElementById("data").textContent);
  const n = D.n;
  const warmupN = D.warmup_n || 0;
  const win = D.window > 0 ? D.window : n;
  const step = Math.max(1, D.step || 1);
  const fastStep = Math.max(step, D.fast_step || step * 5);
  const gt = document.getElementById("gt");
  const pred = document.getElementById("pred");
  const slider = document.getElementById("slider");
  const playBtn = document.getElementById("play");
  const stepBack = document.getElementById("stepback");
  const stepFwd = document.getElementById("stepfwd");
  const fastBack = document.getElementById("fastback");
  const fastFwd = document.getElementById("fastfwd");
  const speedSel = document.getElementById("speed");
  const tlabel = document.getElementById("tlabel");
  const allBox = document.getElementById("all");
  const clusterOfBox = document.getElementById("clusterof");
  const cutoffBox = document.getElementById("cutoff");
  const cutoffLabel = document.getElementById("cutoff-label");
  const showWarmupBox = document.getElementById("showwarmup");
  const warmupLabel = document.getElementById("warmup-label");
  const resetBtn = document.getElementById("resetview");
  const tooltip = document.getElementById("tooltip");
  const detailEmpty = document.getElementById("detail-empty");
  const detailBody = document.getElementById("detail-body");
  const detailMissing = document.getElementById("detail-missing");
  if (warmupN > 0) warmupLabel.style.display = "";
  if (!D.y_is_time) cutoffLabel.style.display = "";
  function showWarmup() {{ return warmupN > 0 && showWarmupBox.checked; }}
  function tMin() {{ return showWarmup() ? 0 : warmupN; }}
  function tMax() {{ return Math.max(tMin(), n - 1); }}
  function visibleLen() {{ return Math.max(0, tMax() - tMin() + 1); }}
  function syncSliderRange() {{
    const lo = tMin(), hi = tMax();
    slider.min = String(lo);
    slider.max = String(Math.max(lo, hi));
  }}
  syncSliderRange();
  slider.value = String(tMax());
  stepBack.title = "Jump back by one batch (" + step + ")";
  stepFwd.title = "Jump forward by one batch (" + step + ")";
  fastBack.title = "Jump back by 5× batch (" + fastStep + ")";
  fastFwd.title = "Jump forward by 5× batch (" + fastStep + ")";

  const yAxis = D.y_is_time ? "time (index)" : ("feature " + D.y_idx);
  const axesEl = document.getElementById("axes");
  function setAxesMeta(zoomed) {{
    axesEl.textContent =
      "x: feature " + D.x_idx + " · y: " + yAxis +
      " · step: " + step + " · fast: " + fastStep +
      (D.window > 0 ? " · default window: last " + D.window + " points" : "") +
      (warmupN > 0 ? (showWarmup() ? " · warmup shown" : " · warmup hidden") : "") +
      (zoomed ? " · zoomed" : "");
  }}
  setAxesMeta(false);

  const ok = D.obs_k || 0;
  function computeBounds(fromIdx) {{
    let xmin = Infinity, xmax = -Infinity, ymin = Infinity, ymax = -Infinity;
    for (let i = fromIdx; i < n; i++) {{
      const x = D.x[i], y = D.y[i];
      if (x < xmin) xmin = x; if (x > xmax) xmax = x;
      if (y < ymin) ymin = y; if (y > ymax) ymax = y;
    }}
    if (ok > 0) {{
      for (let i = fromIdx; i < n; i++) {{
        const base = i * ok;
        for (let j = 0; j < ok; j++) {{
          const x = D.obs_x[base + j], y = D.obs_y[base + j];
          if (x == null || y == null) continue;
          if (x < xmin) xmin = x; if (x > xmax) xmax = x;
          if (y < ymin) ymin = y; if (y > ymax) ymax = y;
        }}
      }}
    }}
    if (!(xmax > xmin)) {{ xmax = xmin + 1; xmin -= 1; }}
    if (!(ymax > ymin)) {{ ymax = ymin + 1; ymin -= 1; }}
    const padx = (xmax - xmin) * 0.05, pady = (ymax - ymin) * 0.05;
    return {{ xmin: xmin - padx, xmax: xmax + padx, ymin: ymin - pady, ymax: ymax + pady }};
  }}
  let dataBounds = computeBounds(tMin());
  let view = {{ xmin: dataBounds.xmin, xmax: dataBounds.xmax, ymin: dataBounds.ymin, ymax: dataBounds.ymax }};

  function viewIsZoomed() {{
    return view.xmin !== dataBounds.xmin || view.xmax !== dataBounds.xmax ||
      view.ymin !== dataBounds.ymin || view.ymax !== dataBounds.ymax;
  }}

  function colorFor(label) {{
    if (label === -1) return "rgba(140,140,140,0.7)";
    let h = Math.imul(label | 0, 2654435761) >>> 0;
    const hue = h % 360;
    h = Math.imul(h ^ (h >>> 16), 2246822519) >>> 0;
    const sat = 55 + (h % 30);
    const light = 42 + ((h >>> 8) % 16);
    return "hsla(" + hue + "," + sat + "%," + light + "%,0.75)";
  }}

  function shapeFor(label) {{
    if (label === -1) return 5;
    const h = Math.imul(label | 0, 1597334677) >>> 0;
    return h % 6;
  }}

  function marker(ctx, px, py, r, shape, color) {{
    ctx.fillStyle = color;
    ctx.strokeStyle = color;
    ctx.lineWidth = Math.max(1, r * 0.55);
    ctx.lineCap = "round";
    if (shape === 0) {{
      ctx.beginPath();
      ctx.arc(px, py, r, 0, Math.PI * 2);
      ctx.fill();
    }} else if (shape === 1) {{
      ctx.fillRect(px - r, py - r, r * 2, r * 2);
    }} else if (shape === 2) {{
      ctx.beginPath();
      ctx.moveTo(px, py - r);
      ctx.lineTo(px + r, py + r);
      ctx.lineTo(px - r, py + r);
      ctx.closePath();
      ctx.fill();
    }} else if (shape === 3) {{
      ctx.beginPath();
      ctx.moveTo(px, py - r);
      ctx.lineTo(px + r, py);
      ctx.lineTo(px, py + r);
      ctx.lineTo(px - r, py);
      ctx.closePath();
      ctx.fill();
    }} else if (shape === 4) {{
      ctx.beginPath();
      ctx.moveTo(px - r, py);
      ctx.lineTo(px + r, py);
      ctx.moveTo(px, py - r);
      ctx.lineTo(px, py + r);
      ctx.stroke();
    }} else {{
      ctx.beginPath();
      ctx.moveTo(px - r, py - r);
      ctx.lineTo(px + r, py + r);
      ctx.moveTo(px + r, py - r);
      ctx.lineTo(px - r, py + r);
      ctx.stroke();
    }}
  }}

  function toPx(canvas, x, y) {{
    const w = canvas.width, h = canvas.height;
    const px = (x - view.xmin) / (view.xmax - view.xmin) * (w - 16) + 8;
    const py = h - ((y - view.ymin) / (view.ymax - view.ymin) * (h - 16) + 8);
    return {{ px: px, py: py }};
  }}

  function fromCanvasEvent(canvas, clientX, clientY) {{
    const rect = canvas.getBoundingClientRect();
    const sx = (clientX - rect.left) / rect.width * canvas.width;
    const sy = (clientY - rect.top) / rect.height * canvas.height;
    const w = canvas.width, h = canvas.height;
    const x = view.xmin + (sx - 8) / (w - 16) * (view.xmax - view.xmin);
    const y = view.ymin + (h - 8 - sy) / (h - 16) * (view.ymax - view.ymin);
    return {{ x: x, y: y, sx: sx, sy: sy, rect: rect }};
  }}

  function fmtNum(v, digits) {{
    if (v == null || !Number.isFinite(v)) return "—";
    return Number(v).toFixed(digits);
  }}

  function fmtLabel(lab) {{
    if (lab == null) return "—";
    return lab === -1 ? "unassigned" : String(lab);
  }}

  function fmtHist(pairs, digits) {{
    if (!pairs || !pairs.length) return "—";
    return pairs.map(function (pw) {{
      return fmtLabel(pw[0]) + ":" + fmtNum(pw[1], digits);
    }}).join(", ");
  }}

  function obsAt(t, j) {{
    const base = t * ok + j;
    return {{
      j: j,
      x: D.obs_x[base],
      y: D.obs_y[base],
      active: D.obs_active[base],
      hard_label: D.obs_label[base],
      observer_index: D.obs_index[base],
      cluster_of: D.obs_cluster[base],
      complementarity_ratio: D.obs_r[base],
      complementarity_weight: D.obs_compl[base],
      final_cutoff: D.obs_cutoff[base],
      observations: D.obs_observations[base],
      normalized_observations: D.obs_norm_obs[base],
      cluster_observations: D.obs_cluster_hist[base],
      normalized_cluster_observations: D.obs_cluster_hist_norm[base]
    }};
  }}

  function findObsByIndex(t, observerIndex) {{
    if (!ok || t < 0) return null;
    const base = t * ok;
    for (let j = 0; j < ok; j++) {{
      if (D.obs_index[base + j] === observerIndex) return obsAt(t, j);
    }}
    return null;
  }}

  function hitTestObserver(canvas, clientX, clientY, t, hitR) {{
    if (!ok || t < 0) return null;
    const p = fromCanvasEvent(canvas, clientX, clientY);
    let best = null, bestD = hitR * hitR;
    for (let j = 0; j < ok; j++) {{
      const o = obsAt(t, j);
      if (o.x == null || o.y == null) continue;
      const q = toPx(canvas, o.x, o.y);
      const dx = q.px - p.sx, dy = q.py - p.sy;
      const d2 = dx * dx + dy * dy;
      if (d2 <= bestD) {{ bestD = d2; best = o; }}
    }}
    return best;
  }}

  function obsFieldsHtml(o) {{
    return "<strong>observer " + o.observer_index + "</strong>" +
      "active: " + (o.active ? "yes" : "no") + "<br>" +
      "hard_label: " + fmtLabel(o.hard_label) + "<br>" +
      "cluster_of: " + fmtLabel(o.cluster_of) + "<br>" +
      "cutoff: " + fmtNum(o.final_cutoff, 4) + "<br>" +
      "compl r: " + fmtNum(o.complementarity_ratio, 4) + "<br>" +
      "compl w: " + fmtNum(o.complementarity_weight, 4) + "<br>" +
      "obs: " + fmtNum(o.observations, 4) + "<br>" +
      "obs/age: " + fmtNum(o.normalized_observations, 4) + "<br>" +
      "Lω: " + fmtHist(o.cluster_observations, 3) + "<br>" +
      "Lω̂: " + fmtHist(o.normalized_cluster_observations, 3);
  }}

  function showTooltip(html, clientX, clientY) {{
    tooltip.innerHTML = html;
    tooltip.style.display = "block";
    const pad = 12;
    let left = clientX + pad, top = clientY + pad;
    const tw = tooltip.offsetWidth || 180, th = tooltip.offsetHeight || 80;
    if (left + tw > window.innerWidth - 8) left = clientX - tw - pad;
    if (top + th > window.innerHeight - 8) top = clientY - th - pad;
    tooltip.style.left = left + "px";
    tooltip.style.top = top + "px";
  }}

  function hideTooltip() {{
    tooltip.style.display = "none";
  }}

  let selectedIndex = null;

  function renderDetail(t) {{
    if (selectedIndex == null) {{
      detailEmpty.style.display = "";
      detailBody.style.display = "none";
      detailMissing.style.display = "none";
      return;
    }}
    detailEmpty.style.display = "none";
    const o = findObsByIndex(t, selectedIndex);
    if (!o) {{
      detailBody.style.display = "none";
      detailMissing.style.display = "";
      detailMissing.textContent = "Observer " + selectedIndex +
        " is not live at this time (replaced).";
      return;
    }}
    detailMissing.style.display = "none";
    detailBody.style.display = "grid";
    detailBody.innerHTML =
      "<dt>index</dt><dd>" + o.observer_index + "</dd>" +
      "<dt>active</dt><dd>" + (o.active ? "yes" : "no") + "</dd>" +
      "<dt>hard_label</dt><dd>" + fmtLabel(o.hard_label) + "</dd>" +
      "<dt>cluster_of</dt><dd>" + fmtLabel(o.cluster_of) + "</dd>" +
      "<dt>cutoff</dt><dd>" + fmtNum(o.final_cutoff, 6) + "</dd>" +
      "<dt>compl r</dt><dd>" + fmtNum(o.complementarity_ratio, 6) + "</dd>" +
      "<dt>compl w</dt><dd>" + fmtNum(o.complementarity_weight, 6) + "</dd>" +
      "<dt>observations</dt><dd>" + fmtNum(o.observations, 6) + "</dd>" +
      "<dt>obs/age</dt><dd>" + fmtNum(o.normalized_observations, 6) + "</dd>" +
      "<dt>Lω</dt><dd>" + fmtHist(o.cluster_observations, 4) + "</dd>" +
      "<dt>Lω̂</dt><dd>" + fmtHist(o.normalized_cluster_observations, 4) + "</dd>";
  }}

  function draw(canvas, labels, t, withObs) {{
    const ctx = canvas.getContext("2d");
    const w = canvas.width, h = canvas.height;
    ctx.clearRect(0, 0, w, h);
    ctx.fillStyle = "#fafafa";
    ctx.fillRect(0, 0, w, h);
    const lo = tMin();
    const showAll = allBox.checked;
    const start = showAll ? lo : Math.max(lo, t + 1 - win);
    const r = Math.max(2.2, Math.min(4.5, 220 / Math.sqrt(Math.max(1, t - start + 1))));
    const rp = r * 0.45;
    for (let i = start; i <= t && i < n; i++) {{
      const p = toPx(canvas, D.x[i], D.y[i]);
      const lab = labels[i];
      marker(ctx, p.px, p.py, withObs ? rp : r, shapeFor(lab), colorFor(lab));
    }}
    const byCluster = withObs && clusterOfBox.checked;
    const showCutoff = withObs && !D.y_is_time && cutoffBox.checked;
    let obsR = Math.max(6, r * 1.8);
    if (withObs && ok > 0 && t >= lo) {{
      const xScale = (w - 16) / (view.xmax - view.xmin);
      const yScale = (h - 16) / (view.ymax - view.ymin);
      for (let j = 0; j < ok; j++) {{
        const o = obsAt(t, j);
        if (o.x == null || o.y == null) continue;
        const p = toPx(canvas, o.x, o.y);
        const lab = byCluster ? (o.cluster_of == null ? -1 : o.cluster_of) : o.hard_label;
        const col = colorFor(lab);
        if (showCutoff && o.active && o.final_cutoff != null && o.final_cutoff > 0) {{
          ctx.beginPath();
          ctx.ellipse(p.px, p.py, o.final_cutoff * xScale, o.final_cutoff * yScale, 0, 0, Math.PI * 2);
          ctx.strokeStyle = col;
          ctx.globalAlpha = 0.45;
          ctx.lineWidth = 1;
          ctx.stroke();
          ctx.globalAlpha = 1;
        }}
        const selected = selectedIndex != null && o.observer_index === selectedIndex;
        ctx.beginPath();
        ctx.arc(p.px, p.py, obsR, 0, Math.PI * 2);
        if (o.active) {{
          ctx.fillStyle = col;
          ctx.fill();
          ctx.lineWidth = selected ? 3 : 2;
          ctx.strokeStyle = selected ? "#000" : "#222";
          ctx.stroke();
        }} else {{
          ctx.lineWidth = selected ? 3 : 2;
          ctx.strokeStyle = selected ? "#000" : col;
          ctx.globalAlpha = 0.85;
          ctx.stroke();
          ctx.globalAlpha = 1;
          if (selected) {{
            ctx.beginPath();
            ctx.arc(p.px, p.py, obsR + 3, 0, Math.PI * 2);
            ctx.strokeStyle = "#000";
            ctx.lineWidth = 1;
            ctx.stroke();
          }}
        }}
        const clusterLab = o.cluster_of == null ? -1 : o.cluster_of;
        if (byCluster && clusterLab !== o.hard_label) {{
          const arm = obsR * 0.55;
          ctx.beginPath();
          ctx.moveTo(p.px - arm, p.py - arm);
          ctx.lineTo(p.px + arm, p.py + arm);
          ctx.moveTo(p.px + arm, p.py - arm);
          ctx.lineTo(p.px - arm, p.py + arm);
          ctx.strokeStyle = "#111";
          ctx.lineWidth = 1.6;
          ctx.stroke();
        }}
      }}
      if (!D.y_is_time && selectedIndex != null) {{
        const o = findObsByIndex(t, selectedIndex);
        if (o && o.active && o.x != null && o.y != null && o.final_cutoff != null && o.final_cutoff > 0) {{
          const p = toPx(canvas, o.x, o.y);
          ctx.beginPath();
          ctx.ellipse(p.px, p.py, o.final_cutoff * xScale, o.final_cutoff * yScale, 0, 0, Math.PI * 2);
          ctx.globalAlpha = 1;
          ctx.strokeStyle = "#111";
          ctx.lineWidth = 2.5;
          ctx.stroke();
        }}
      }}
    }}
    return obsR;
  }}

  function renderCounts(t) {{
    const el = document.getElementById("obscounts");
    if (!ok) {{ el.innerHTML = ""; return; }}
    const counts = new Map();
    let totA = 0, totI = 0;
    const base = t * ok;
    for (let j = 0; j < ok; j++) {{
      const lab = clusterOfBox.checked
        ? (D.obs_cluster[base + j] == null ? -1 : D.obs_cluster[base + j])
        : D.obs_label[base + j];
      const active = D.obs_active[base + j];
      if (!counts.has(lab)) counts.set(lab, {{a:0, i:0}});
      const c = counts.get(lab);
      if (active) {{ c.a++; totA++; }} else {{ c.i++; totI++; }}
    }}
    const labs = Array.from(counts.keys()).sort(function (a, b) {{ return a - b; }});
    let html = "<table><thead><tr><th>label</th><th>active</th><th>idle</th></tr></thead><tbody>";
    for (const lab of labs) {{
      const c = counts.get(lab);
      const name = lab === -1 ? "unassigned" : String(lab);
      html += "<tr><td><span class=\"swatch\" style=\"background:" + colorFor(lab) + "\"></span>" +
        name + "</td><td>" + c.a + "</td><td>" + c.i + "</td></tr>";
    }}
    html += "<tr><td><strong>total</strong></td><td><strong>" + totA + "</strong></td><td><strong>" +
      totI + "</strong></td></tr></tbody></table>";
    el.innerHTML = html;
  }}

  let t = tMax();
  let playing = false;
  let raf = 0;
  let lastTs = 0;
  let acc = 0;
  const baseDurationMs = 12000;
  let lastObsR = 8;

  function speedFactor() {{
    return Number(speedSel.value) || 1;
  }}

  function render() {{
    const lo = tMin(), len = visibleLen();
    if (warmupN > 0 && !showWarmup()) {{
      tlabel.textContent = (len === 0 ? "0 / 0" : (t - lo + 1) + " / " + len + " (forward)");
    }} else {{
      tlabel.textContent = (n === 0 ? "0 / 0" : (t + 1) + " / " + n);
    }}
    slider.value = String(t);
    draw(gt, D.y_true, t, false);
    lastObsR = draw(pred, D.y_pred, t, true);
    renderCounts(t);
    renderDetail(t);
    setAxesMeta(viewIsZoomed());
  }}

  function tick(ts) {{
    if (!playing) return;
    if (lastTs === 0) lastTs = ts;
    const durationMs = baseDurationMs / speedFactor();
    const len = Math.max(1, visibleLen());
    acc += (ts - lastTs) / durationMs * len;
    lastTs = ts;
    const add = Math.floor(acc);
    if (add >= 1) {{
      acc -= add;
      t = Math.min(tMax(), t + add);
      render();
    }}
    if (t >= tMax()) {{
      playing = false;
      playBtn.textContent = "Play";
      lastTs = 0;
      acc = 0;
      return;
    }}
    raf = requestAnimationFrame(tick);
  }}

  function stopPlay() {{
    if (!playing) return;
    playing = false;
    playBtn.textContent = "Play";
    cancelAnimationFrame(raf);
    lastTs = 0;
    acc = 0;
  }}

  playBtn.addEventListener("click", function () {{
    if (playing) {{ stopPlay(); return; }}
    if (t >= tMax()) t = tMin();
    playing = true;
    playBtn.textContent = "Pause";
    lastTs = 0;
    acc = 0;
    raf = requestAnimationFrame(tick);
  }});
  function jumpBy(delta) {{
    stopPlay();
    if (n === 0) return;
    t = Math.max(tMin(), Math.min(tMax(), t + delta));
    render();
  }}
  stepBack.addEventListener("click", function () {{ jumpBy(-step); }});
  stepFwd.addEventListener("click", function () {{ jumpBy(step); }});
  fastBack.addEventListener("click", function () {{ jumpBy(-fastStep); }});
  fastFwd.addEventListener("click", function () {{ jumpBy(fastStep); }});
  slider.addEventListener("input", function () {{
    stopPlay();
    t = Number(slider.value);
    render();
  }});
  allBox.addEventListener("change", render);
  clusterOfBox.addEventListener("change", render);
  cutoffBox.addEventListener("change", render);
  showWarmupBox.addEventListener("change", function () {{
    stopPlay();
    syncSliderRange();
    dataBounds = computeBounds(tMin());
    view = {{ xmin: dataBounds.xmin, xmax: dataBounds.xmax, ymin: dataBounds.ymin, ymax: dataBounds.ymax }};
    t = Math.max(tMin(), Math.min(tMax(), t));
    if (!showWarmup() && t < warmupN) t = tMax();
    render();
  }});
  speedSel.addEventListener("change", function () {{
    if (playing) {{ lastTs = 0; acc = 0; }}
  }});

  // --- viewport: pan / zoom / brush on both canvases; hover/click only on pred ---
  let dragMode = null; // "pan" | "brush" | null
  let dragStart = null;
  let panOrigin = null;
  let moved = false;

  function brushFor(canvas) {{
    return canvas.parentElement.querySelector(".brush");
  }}

  function syncBrush(canvas, x0, y0, x1, y1) {{
    const brushEl = brushFor(canvas);
    const wrap = canvas.parentElement;
    const wrapRect = wrap.getBoundingClientRect();
    const left = Math.min(x0, x1) - wrapRect.left;
    const top = Math.min(y0, y1) - wrapRect.top;
    const w = Math.abs(x1 - x0);
    const h = Math.abs(y1 - y0);
    brushEl.style.display = "block";
    brushEl.style.left = left + "px";
    brushEl.style.top = top + "px";
    brushEl.style.width = w + "px";
    brushEl.style.height = h + "px";
  }}

  function hideBrush() {{
    document.querySelectorAll(".brush").forEach(function (el) {{
      el.style.display = "none";
    }});
  }}

  function applyBrushZoom(canvas, clientX0, clientY0, clientX1, clientY1) {{
    const a = fromCanvasEvent(canvas, clientX0, clientY0);
    const b = fromCanvasEvent(canvas, clientX1, clientY1);
    const nx0 = Math.min(a.x, b.x), nx1 = Math.max(a.x, b.x);
    const ny0 = Math.min(a.y, b.y), ny1 = Math.max(a.y, b.y);
    if (nx1 - nx0 < 1e-12 || ny1 - ny0 < 1e-12) return;
    view = {{ xmin: nx0, xmax: nx1, ymin: ny0, ymax: ny1 }};
  }}

  function onPointerDown(ev, canvas) {{
    if (ev.button !== 0) return;
    stopPlay();
    moved = false;
    dragStart = {{ x: ev.clientX, y: ev.clientY, canvas: canvas }};
    if (ev.shiftKey) {{
      dragMode = "brush";
      syncBrush(canvas, ev.clientX, ev.clientY, ev.clientX, ev.clientY);
    }} else {{
      dragMode = "pan";
      panOrigin = {{
        xmin: view.xmin, xmax: view.xmax, ymin: view.ymin, ymax: view.ymax,
        x: ev.clientX, y: ev.clientY
      }};
    }}
    canvas.setPointerCapture(ev.pointerId);
  }}

  function onPointerMove(ev, canvas) {{
    if (dragMode && dragStart) {{
      const dx = ev.clientX - dragStart.x;
      const dy = ev.clientY - dragStart.y;
      if (Math.abs(dx) + Math.abs(dy) > 3) moved = true;
      if (dragMode === "pan" && panOrigin) {{
        const rect = canvas.getBoundingClientRect();
        const xSpan = panOrigin.xmax - panOrigin.xmin;
        const ySpan = panOrigin.ymax - panOrigin.ymin;
        const ddx = (ev.clientX - panOrigin.x) / rect.width * xSpan;
        const ddy = (ev.clientY - panOrigin.y) / rect.height * ySpan;
        view = {{
          xmin: panOrigin.xmin - ddx,
          xmax: panOrigin.xmax - ddx,
          ymin: panOrigin.ymin + ddy,
          ymax: panOrigin.ymax + ddy
        }};
        render();
      }} else if (dragMode === "brush") {{
        syncBrush(canvas, dragStart.x, dragStart.y, ev.clientX, ev.clientY);
      }}
      return;
    }}
    if (canvas !== pred) return;
    const hit = hitTestObserver(pred, ev.clientX, ev.clientY, t, lastObsR + 2);
    if (hit) {{
      showTooltip(obsFieldsHtml(hit), ev.clientX, ev.clientY);
      pred.style.cursor = "pointer";
    }} else {{
      hideTooltip();
      pred.style.cursor = "crosshair";
    }}
  }}

  function onPointerUp(ev, canvas) {{
    if (!dragMode || !dragStart) return;
    const mode = dragMode;
    const start = dragStart;
    dragMode = null;
    dragStart = null;
    panOrigin = null;
    hideBrush();
    if (mode === "brush" && moved) {{
      applyBrushZoom(canvas, start.x, start.y, ev.clientX, ev.clientY);
      render();
      return;
    }}
    if (mode === "pan" && moved) return;
    if (canvas === pred) {{
      const hit = hitTestObserver(pred, ev.clientX, ev.clientY, t, lastObsR + 2);
      selectedIndex = hit ? hit.observer_index : null;
      render();
    }}
  }}

  function onWheel(ev, canvas) {{
    ev.preventDefault();
    const p = fromCanvasEvent(canvas, ev.clientX, ev.clientY);
    const factor = ev.deltaY < 0 ? 0.85 : 1 / 0.85;
    const zx = p.x, zy = p.y;
    view = {{
      xmin: zx - (zx - view.xmin) * factor,
      xmax: zx + (view.xmax - zx) * factor,
      ymin: zy - (zy - view.ymin) * factor,
      ymax: zy + (view.ymax - zy) * factor
    }};
    render();
  }}

  [gt, pred].forEach(function (canvas) {{
    canvas.addEventListener("pointerdown", function (ev) {{ onPointerDown(ev, canvas); }});
    canvas.addEventListener("pointermove", function (ev) {{ onPointerMove(ev, canvas); }});
    canvas.addEventListener("pointerup", function (ev) {{ onPointerUp(ev, canvas); }});
    canvas.addEventListener("pointercancel", function (ev) {{
      dragMode = null; dragStart = null; panOrigin = null; hideBrush();
    }});
    canvas.addEventListener("wheel", function (ev) {{ onWheel(ev, canvas); }}, {{ passive: false }});
  }});
  pred.addEventListener("pointerleave", function () {{
    if (!dragMode) hideTooltip();
  }});

  resetBtn.addEventListener("click", function () {{
    view = {{
      xmin: dataBounds.xmin, xmax: dataBounds.xmax,
      ymin: dataBounds.ymin, ymax: dataBounds.ymax
    }};
    render();
  }});

  document.addEventListener("keydown", function (ev) {{
    if (ev.key === "Escape") {{
      if (dragMode === "brush") {{
        dragMode = null; dragStart = null; hideBrush();
        return;
      }}
      if (selectedIndex != null) {{
        selectedIndex = null;
        render();
      }}
    }}
  }});

  render();
}})();
</script>
</body>
</html>
"##,
        title_esc = escape_html(title),
        json = json,
    );

    fs::write(path, html).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

fn write_f64_array(out: &mut String, v: &[f64]) {
    out.push('[');
    for (i, x) in v.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if x.is_finite() {
            let s = format!("{x:.6}");
            out.push_str(s.trim_end_matches('0').trim_end_matches('.'));
        } else {
            out.push_str("null");
        }
    }
    out.push(']');
}

fn write_opt_f64_array(out: &mut String, v: &[Option<f64>]) {
    out.push('[');
    for (i, x) in v.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        match x {
            Some(v) if v.is_finite() => {
                let s = format!("{v:.6}");
                out.push_str(s.trim_end_matches('0').trim_end_matches('.'));
            }
            _ => out.push_str("null"),
        }
    }
    out.push(']');
}

fn write_i64_array(out: &mut String, v: &[i64]) {
    out.push('[');
    for (i, x) in v.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&x.to_string());
    }
    out.push(']');
}

fn write_opt_i64_array(out: &mut String, v: &[Option<i64>]) {
    out.push('[');
    for (i, x) in v.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        match x {
            Some(v) => out.push_str(&v.to_string()),
            None => out.push_str("null"),
        }
    }
    out.push(']');
}

fn write_pair_list_array(out: &mut String, v: &[Vec<(i64, f64)>]) {
    out.push('[');
    for (i, pairs) in v.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('[');
        for (j, &(lab, w)) in pairs.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push('[');
            out.push_str(&lab.to_string());
            out.push(',');
            if w.is_finite() {
                let s = format!("{w:.6}");
                out.push_str(s.trim_end_matches('0').trim_end_matches('.'));
            } else {
                out.push_str("null");
            }
            out.push(']');
        }
        out.push(']');
    }
    out.push(']');
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
