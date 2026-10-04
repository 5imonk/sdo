use anyhow::{bail, Context, Result};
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
    observer_frames: Option<&[Vec<(f64, f64, bool, i64)>]>,
) -> Result<()> {
    let n = y_true.len();
    if n_features == 0 {
        bail!("scatter viz needs at least one feature");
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

    let mut json = String::with_capacity(n * 24);
    json.push_str("{\"n\":");
    json.push_str(&n.to_string());
    json.push_str(",\"window\":");
    json.push_str(&window.to_string());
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
    if let Some(frames) = observer_frames {
        if frames.len() != n {
            bail!(
                "observer frames {} != n_rows {n}",
                frames.len()
            );
        }
        obs_k = frames.first().map(|f| f.len()).unwrap_or(0);
        obs_x.reserve(n * obs_k);
        obs_y.reserve(n * obs_k);
        obs_active.reserve(n * obs_k);
        obs_label.reserve(n * obs_k);
        for (i, frame) in frames.iter().enumerate() {
            if frame.len() != obs_k {
                bail!(
                    "observer frame {i} has {} observers, expected {obs_k}",
                    frame.len()
                );
            }
            for &(x, y, active, lab) in frame {
                obs_x.push(x);
                obs_y.push(y);
                obs_active.push(i64::from(active));
                obs_label.push(lab);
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
.row {{ display: flex; gap: 1rem; flex-wrap: wrap; }}
.panel {{ flex: 1 1 320px; min-width: 280px; }}
.panel h2 {{ font-size: 0.95rem; margin: 0 0 0.35rem; font-weight: 600; }}
canvas {{ display: block; width: 100%; height: auto; background: #fafafa; border: 1px solid #ccc; }}
.controls {{ margin: 0.8rem 0; display: flex; flex-wrap: wrap; gap: 0.6rem 1rem; align-items: center; }}
.controls input[type="range"] {{ flex: 1 1 200px; min-width: 120px; }}
button {{ padding: 0.3rem 0.7rem; }}
.meta {{ color: #555; font-size: 0.85rem; }}
.legend {{ font-size: 0.8rem; color: #444; margin-top: 0.6rem; }}
.legend table {{ border-collapse: collapse; }}
.legend th, .legend td {{ border: 1px solid #ddd; padding: 0.15rem 0.45rem; text-align: right; }}
.legend th:first-child, .legend td:first-child {{ text-align: left; }}
.legend .swatch {{ display: inline-block; width: 0.7rem; height: 0.7rem; border-radius: 50%; margin-right: 0.3rem; vertical-align: middle; border: 1px solid #333; }}
.hint {{ color: #666; font-size: 0.8rem; margin: 0.2rem 0 0.6rem; }}
</style>
</head>
<body>
<h1>{title_esc}</h1>
<p class="meta" id="axes"></p>
<div class="row">
  <div class="panel"><h2>Ground truth</h2><canvas id="gt" width="640" height="480"></canvas></div>
  <div class="panel"><h2>Predicted</h2><canvas id="pred" width="640" height="480"></canvas></div>
</div>
<div class="controls">
  <button type="button" id="play">Play</button>
  <input type="range" id="slider" min="0" max="0" value="0" step="1">
  <span id="tlabel">0 / 0</span>
  <label><input type="checkbox" id="all"> show all points</label>
</div>
<p class="hint">Predicted: small dots = stream points; large filled = active observers; large hollow = idle. Colour = cluster label.</p>
<div class="legend" id="obscounts"></div>
<script type="application/json" id="data">{json}</script>
<script>
(function () {{
  const D = JSON.parse(document.getElementById("data").textContent);
  const n = D.n;
  const win = D.window > 0 ? D.window : n;
  const gt = document.getElementById("gt");
  const pred = document.getElementById("pred");
  const slider = document.getElementById("slider");
  const playBtn = document.getElementById("play");
  const tlabel = document.getElementById("tlabel");
  const allBox = document.getElementById("all");
  slider.max = Math.max(0, n - 1);
  slider.value = n > 0 ? n - 1 : 0;

  const yAxis = D.y_is_time ? "time (index)" : ("feature " + D.y_idx);
  document.getElementById("axes").textContent =
    "x: feature " + D.x_idx + " · y: " + yAxis +
    (D.window > 0 ? " · default window: last " + D.window + " points" : "");

  let xmin = Infinity, xmax = -Infinity, ymin = Infinity, ymax = -Infinity;
  for (let i = 0; i < n; i++) {{
    const x = D.x[i], y = D.y[i];
    if (x < xmin) xmin = x; if (x > xmax) xmax = x;
    if (y < ymin) ymin = y; if (y > ymax) ymax = y;
  }}
  const ok = D.obs_k || 0;
  if (ok > 0) {{
    for (let i = 0; i < D.obs_x.length; i++) {{
      const x = D.obs_x[i], y = D.obs_y[i];
      if (x == null || y == null) continue;
      if (x < xmin) xmin = x; if (x > xmax) xmax = x;
      if (y < ymin) ymin = y; if (y > ymax) ymax = y;
    }}
  }}
  if (!(xmax > xmin)) {{ xmax = xmin + 1; xmin -= 1; }}
  if (!(ymax > ymin)) {{ ymax = ymin + 1; ymin -= 1; }}
  const padx = (xmax - xmin) * 0.05, pady = (ymax - ymin) * 0.05;
  xmin -= padx; xmax += padx; ymin -= pady; ymax += pady;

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

  function draw(canvas, labels, t, withObs) {{
    const ctx = canvas.getContext("2d");
    const w = canvas.width, h = canvas.height;
    ctx.clearRect(0, 0, w, h);
    ctx.fillStyle = "#fafafa";
    ctx.fillRect(0, 0, w, h);
    const showAll = allBox.checked;
    const start = showAll ? 0 : Math.max(0, t + 1 - win);
    const r = Math.max(2.2, Math.min(4.5, 220 / Math.sqrt(Math.max(1, t - start + 1))));
    const rp = r * 0.45;
    for (let i = start; i <= t && i < n; i++) {{
      const px = (D.x[i] - xmin) / (xmax - xmin) * (w - 16) + 8;
      const py = h - ((D.y[i] - ymin) / (ymax - ymin) * (h - 16) + 8);
      const lab = labels[i];
      marker(ctx, px, py, withObs ? rp : r, shapeFor(lab), colorFor(lab));
    }}
    if (withObs && ok > 0 && t >= 0) {{
      const ro = Math.max(6, r * 1.8);
      const base = t * ok;
      for (let j = 0; j < ok; j++) {{
        const x = D.obs_x[base + j], y = D.obs_y[base + j];
        if (x == null || y == null) continue;
        const px = (x - xmin) / (xmax - xmin) * (w - 16) + 8;
        const py = h - ((y - ymin) / (ymax - ymin) * (h - 16) + 8);
        const lab = D.obs_label[base + j];
        const active = D.obs_active[base + j];
        const col = colorFor(lab);
        ctx.beginPath();
        ctx.arc(px, py, ro, 0, Math.PI * 2);
        if (active) {{
          ctx.fillStyle = col;
          ctx.fill();
          ctx.lineWidth = 2;
          ctx.strokeStyle = "#222";
          ctx.stroke();
        }} else {{
          ctx.lineWidth = 2;
          ctx.strokeStyle = col;
          ctx.globalAlpha = 0.85;
          ctx.stroke();
          ctx.globalAlpha = 1;
        }}
      }}
    }}
  }}

  function renderCounts(t) {{
    const el = document.getElementById("obscounts");
    if (!ok) {{ el.innerHTML = ""; return; }}
    const counts = new Map();
    let totA = 0, totI = 0;
    const base = t * ok;
    for (let j = 0; j < ok; j++) {{
      const lab = D.obs_label[base + j];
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

  let t = n > 0 ? n - 1 : 0;
  let playing = false;
  let raf = 0;
  let lastTs = 0;
  let acc = 0;
  const durationMs = 12000;

  function render() {{
    tlabel.textContent = (n === 0 ? "0 / 0" : (t + 1) + " / " + n);
    slider.value = String(t);
    draw(gt, D.y_true, t, false);
    draw(pred, D.y_pred, t, true);
    renderCounts(t);
  }}

  function tick(ts) {{
    if (!playing) return;
    if (lastTs === 0) lastTs = ts;
    acc += (ts - lastTs) / durationMs * n;
    lastTs = ts;
    const add = Math.floor(acc);
    if (add >= 1) {{
      acc -= add;
      t = Math.min(n - 1, t + add);
      render();
    }}
    if (t >= n - 1) {{
      playing = false;
      playBtn.textContent = "Play";
      lastTs = 0;
      acc = 0;
      return;
    }}
    raf = requestAnimationFrame(tick);
  }}

  playBtn.addEventListener("click", function () {{
    if (playing) {{
      playing = false;
      playBtn.textContent = "Play";
      cancelAnimationFrame(raf);
      lastTs = 0;
      return;
    }}
    if (t >= n - 1) t = 0;
    playing = true;
    playBtn.textContent = "Pause";
    lastTs = 0;
    acc = 0;
    raf = requestAnimationFrame(tick);
  }});
  slider.addEventListener("input", function () {{
    t = Number(slider.value);
    render();
  }});
  allBox.addEventListener("change", render);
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

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
