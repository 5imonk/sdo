// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use anyhow::{bail, Context, Result};
use sdostream_clust::ObserverScatterPoint;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

/// Write a self-contained HTML scatter player (ground truth vs predicted over stream time).
///
/// Stream features and observer coordinates keep every dimension. `--viz-x` /
/// `--viz-y` are the opening axes; the player can switch them. With one feature,
/// y is the stream index.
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
    // Row → snapshot. `None` means one frame per row (`observer_frames.len() == n`).
    observer_frame_of_row: Option<&[usize]>,
    // Relative (else absolute) score per point. Present only for outlier runs.
    scores: Option<&[f64]>,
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

    let step = step.max(1);
    let fast_step = step.saturating_mul(5).max(step);

    let mut obs_k = 0usize;
    let mut obs_coords = Vec::new();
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
    let mut obs_frame = Vec::new();
    if let Some(frames) = observer_frames {
        obs_frame = match observer_frame_of_row {
            Some(map) => {
                if map.len() != n {
                    bail!("observer frame map {} != n_rows {n}", map.len());
                }
                map.to_vec()
            }
            None => {
                if frames.len() != n {
                    bail!("observer frames {} != n_rows {n}", frames.len());
                }
                (0..n).collect()
            }
        };
        for (i, &fi) in obs_frame.iter().enumerate() {
            if fi >= frames.len() {
                bail!(
                    "observer frame map at row {i} is {fi}, frames {}",
                    frames.len()
                );
            }
        }
        obs_k = frames.first().map(|f| f.len()).unwrap_or(0);
        let cap = frames.len() * obs_k;
        obs_coords.reserve(cap * n_features);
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
        for (fi, frame) in frames.iter().enumerate() {
            if frame.len() != obs_k {
                bail!(
                    "observer frame {fi} has {} observers, expected {obs_k}",
                    frame.len()
                );
            }
            for p in frame {
                if p.coords.len() != n_features {
                    bail!(
                        "observer coords length {} != n_features {n_features}",
                        p.coords.len()
                    );
                }
                obs_coords.extend_from_slice(&p.coords);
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
    if let Some(scores) = scores {
        if scores.len() != n {
            bail!("score length {} != n_rows {n}", scores.len());
        }
    }

    let file = File::create(path).with_context(|| format!("create {}", path.display()))?;
    let mut out = BufWriter::new(file);
    write!(
        out,
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{} — scatter</title>\n",
        escape_html(title)
    )?;
    out.write_all(HTML_HEAD.as_bytes())?;
    out.write_all(HTML_BODY.as_bytes())?;

    write_json_script(&mut out, "meta", |buf| {
        buf.push_str("{\"n\":");
        buf.push_str(&n.to_string());
        buf.push_str(",\"n_features\":");
        buf.push_str(&n_features.to_string());
        buf.push_str(",\"window\":");
        buf.push_str(&window.to_string());
        buf.push_str(",\"step\":");
        buf.push_str(&step.to_string());
        buf.push_str(",\"fast_step\":");
        buf.push_str(&fast_step.to_string());
        buf.push_str(",\"x_idx\":");
        buf.push_str(&x_idx.to_string());
        buf.push_str(",\"y_idx\":");
        if y_is_time {
            buf.push_str("null");
        } else {
            buf.push_str(&y_idx.to_string());
        }
        buf.push_str(",\"y_is_time\":");
        buf.push_str(if y_is_time { "true" } else { "false" });
        buf.push_str(",\"warmup_n\":");
        buf.push_str(&warmup_n.to_string());
        buf.push_str(",\"obs_k\":");
        buf.push_str(&obs_k.to_string());
        buf.push_str(",\"obs_n_frames\":");
        buf.push_str(&(observer_frames.map(|f| f.len()).unwrap_or(0)).to_string());
        if scores.is_some() {
            buf.push_str(",\"task\":\"outlier\"}");
        } else {
            buf.push_str(",\"task\":\"cluster\"}");
        }
        Ok(())
    })?;
    write_json_script(&mut out, "feat", |buf| {
        write_f64_array(buf, features);
        Ok(())
    })?;
    write_json_script(&mut out, "y_true", |buf| {
        write_i64_array(buf, y_true);
        Ok(())
    })?;
    write_json_script(&mut out, "y_pred", |buf| {
        write_i64_array(buf, y_pred);
        Ok(())
    })?;
    if let Some(scores) = scores {
        write_json_script(&mut out, "score", |buf| {
            write_f64_array(buf, scores);
            Ok(())
        })?;
    }
    write_json_script(&mut out, "obs_frame", |buf| {
        write_usize_array(buf, &obs_frame);
        Ok(())
    })?;
    write_json_script(&mut out, "obs_coords", |buf| {
        write_f64_array(buf, &obs_coords);
        Ok(())
    })?;
    write_json_script(&mut out, "obs_active", |buf| {
        write_i64_array(buf, &obs_active);
        Ok(())
    })?;
    write_json_script(&mut out, "obs_label", |buf| {
        write_i64_array(buf, &obs_label);
        Ok(())
    })?;
    write_json_script(&mut out, "obs_index", |buf| {
        write_i64_array(buf, &obs_index);
        Ok(())
    })?;
    write_json_script(&mut out, "obs_cluster", |buf| {
        write_opt_i64_array(buf, &obs_cluster);
        Ok(())
    })?;
    write_json_script(&mut out, "obs_r", |buf| {
        write_opt_f64_array(buf, &obs_r);
        Ok(())
    })?;
    write_json_script(&mut out, "obs_compl", |buf| {
        write_f64_array(buf, &obs_compl);
        Ok(())
    })?;
    write_json_script(&mut out, "obs_cutoff", |buf| {
        write_opt_f64_array(buf, &obs_cutoff);
        Ok(())
    })?;
    write_json_script(&mut out, "obs_observations", |buf| {
        write_f64_array(buf, &obs_observations);
        Ok(())
    })?;
    write_json_script(&mut out, "obs_norm_obs", |buf| {
        write_opt_f64_array(buf, &obs_norm_obs);
        Ok(())
    })?;
    write_json_script(&mut out, "obs_cluster_hist", |buf| {
        write_pair_list_array(buf, &obs_cluster_hist);
        Ok(())
    })?;
    write_json_script(&mut out, "obs_cluster_hist_norm", |buf| {
        write_pair_list_array(buf, &obs_cluster_hist_norm);
        Ok(())
    })?;

    out.write_all(PLAYER_JS.as_bytes())?;
    out.write_all(b"</body>\n</html>\n")?;
    out.flush()
        .with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

fn write_json_script<F>(out: &mut BufWriter<File>, id: &str, fill: F) -> Result<()>
where
    F: FnOnce(&mut String) -> Result<()>,
{
    let mut buf = String::new();
    fill(&mut buf)?;
    write!(out, "<script type=\"application/json\" id=\"{id}\">")?;
    out.write_all(buf.as_bytes())?;
    out.write_all(b"</script>\n")?;
    Ok(())
}

const HTML_HEAD: &str = r#"<style>
:root {
  --bg: #0f1419; --panel: #1a222c; --border: #2a3542; --text: #e7ecf1;
  --muted: #8b9aab; --accent: #5b9fd4;
  --font: "IBM Plex Sans", "Segoe UI", system-ui, sans-serif;
  --mono: "IBM Plex Mono", ui-monospace, monospace;
}
body { font-family: var(--font); margin: 0.6rem 0.85rem 0.85rem; color: var(--text); background: var(--bg); }
.main { display: flex; gap: 0.85rem; align-items: stretch; }
.plots { flex: 1 1 640px; min-width: 0; }
.row { display: flex; gap: 0.85rem; height: 100%; }
.plot-panel { flex: 1 1 280px; min-width: 0; position: relative; display: flex; flex-direction: column; }
.plot-panel h2 { font-size: 0.72rem; margin: 0 0 0.35rem; font-weight: 600; color: var(--muted); text-transform: uppercase; letter-spacing: 0.06em; }
.canvas-wrap { position: relative; flex: 1; }
canvas { display: block; width: 100%; height: auto; background: #12181f; border: 1px solid var(--border); border-radius: 8px; cursor: crosshair; touch-action: none; }
.legend {
  flex: 0 0 220px; align-self: stretch; box-sizing: border-box;
  position: relative; overflow: hidden;
  border: 1px solid var(--border); border-radius: 10px;
  padding: 0.55rem 0.7rem; background: var(--panel); font-size: 0.8rem;
}
.legend #obscounts {
  position: absolute; inset: 0.55rem 0.7rem; overflow: auto;
}
.legend table { border-collapse: collapse; width: 100%; }
.legend th, .legend td { padding: 0.18rem 0.3rem; text-align: right; border-bottom: 1px solid var(--border); }
.legend th { position: sticky; top: 0; background: var(--panel); color: var(--muted); font-weight: 600; font-size: 0.68rem; text-transform: uppercase; letter-spacing: 0.04em; }
.legend th:first-child, .legend td:first-child { text-align: left; }
.legend .swatch { display: inline-block; width: 0.7rem; height: 0.7rem; border-radius: 50%; margin-right: 0.3rem; vertical-align: middle; border: 1px solid #111; }
.controls {
  margin: 0.75rem 0 0.45rem; display: flex; flex-wrap: wrap; gap: 0.65rem 0.85rem; align-items: end;
  background: var(--panel); border: 1px solid var(--border); border-radius: 10px; padding: 0.7rem 0.85rem;
}
.controls .ctl { display: flex; flex-direction: column; gap: 0.2rem; min-width: 0; }
.controls .ctl > span, .controls .ctl > label { font-size: 0.68rem; color: var(--muted); text-transform: uppercase; letter-spacing: 0.05em; }
.controls .check { display: flex; gap: 0.35rem; align-items: center; font-size: 0.82rem; color: var(--text); padding-bottom: 0.3rem; }
.radios { display: flex; gap: 0.55rem; align-items: center; padding-bottom: 0.15rem; }
.radios label { display: flex; gap: 0.25rem; align-items: center; font-size: 0.82rem; text-transform: none; letter-spacing: 0; color: var(--text); }
.transport { display: flex; gap: 0.3rem; align-items: center; }
.controls input[type="range"] { width: 160px; }
.controls select, button {
  background: var(--bg); color: var(--text); border: 1px solid var(--border); border-radius: 6px;
  padding: 0.32rem 0.55rem; font: inherit; cursor: pointer;
}
button.primary { background: var(--accent); color: #0f1419; font-weight: 600; padding: 0.28rem 0.55rem; line-height: 1; }
button.danger { background: #c75c5c; color: #fff; padding: 0.28rem 0.55rem; line-height: 1; }
button:disabled { opacity: 0.45; cursor: not-allowed; }
button:hover:not(:disabled) { border-color: var(--accent); }
.view-params { margin: 0.65rem 0 1.15rem; color: var(--muted); font-size: 0.72rem; }
.view-params summary { cursor: pointer; font-family: var(--mono); font-size: 0.68rem; line-height: 1.45; }
.view-params summary .k { font-family: var(--font); margin-right: 0.35rem; }
.view-params .row { display: flex; gap: 0.85rem; height: auto; margin-top: 0.4rem; }
.view-params label { display: flex; flex-direction: column; gap: 0.15rem; font-size: 0.68rem; text-transform: uppercase; letter-spacing: 0.05em; }
.view-params input { width: 6.5rem; background: var(--bg); color: var(--text); border: 1px solid var(--border); border-radius: 6px; padding: 0.28rem 0.4rem; font: inherit; text-transform: none; }
.hint { color: var(--muted); font-size: 0.68rem; line-height: 1.45; margin: 0; max-width: 70rem; }
.hint p { margin: 0.28rem 0 0; }
#pointdetail {
  display: none; position: fixed; z-index: 30; max-width: 280px;
  background: var(--panel); color: var(--text); border: 1px solid var(--border);
  border-radius: 10px; padding: 0.65rem 0.75rem; font-size: 0.8rem;
  box-shadow: 0 8px 24px rgba(0,0,0,0.35);
}
#pointdetail h2 { font-size: 0.72rem; margin: 0 0 0.4rem; color: var(--muted); text-transform: uppercase; letter-spacing: 0.06em; }
#pointdetail dl { margin: 0; display: grid; grid-template-columns: auto 1fr; gap: 0.18rem 0.55rem; }
#pointdetail dt { color: var(--muted); }
#pointdetail dd { margin: 0; font-family: var(--mono); font-variant-numeric: tabular-nums; }
#pointdetail .missing { color: #e0a15c; margin: 0; }
.brush {
  position: absolute; border: 1px solid rgba(91,159,212,0.95);
  background: rgba(91,159,212,0.18); pointer-events: none; display: none;
}
</style>
</head>
"#;

const HTML_BODY: &str = r#"<body>
<div class="main">
  <div class="plots">
    <div class="row">
      <div class="plot-panel"><h2>Ground truth</h2>
        <div class="canvas-wrap">
          <canvas id="gt" width="640" height="480"></canvas>
          <div class="brush"></div>
        </div>
      </div>
      <div class="plot-panel"><h2>Predicted</h2>
        <div class="canvas-wrap">
          <canvas id="pred" width="640" height="480"></canvas>
          <div class="brush"></div>
        </div>
      </div>
    </div>
  </div>
  <aside class="legend">
    <div id="obscounts"></div>
  </aside>
</div>
<div class="controls">
  <div class="ctl">
    <span>Step</span>
    <div class="transport">
      <button type="button" id="fastback" title="5× batch back" aria-label="5× batch back">««</button>
      <button type="button" id="stepback" title="one batch back" aria-label="one batch back">«</button>
      <button type="button" id="play" class="primary" title="Play" aria-label="Play">▶</button>
      <button type="button" id="stop" class="danger" title="Stop" aria-label="Stop" disabled>■</button>
      <button type="button" id="stepfwd" title="one batch forward" aria-label="one batch forward">»</button>
      <button type="button" id="fastfwd" title="5× batch forward" aria-label="5× batch forward">»»</button>
    </div>
  </div>
  <div class="ctl">
    <label for="speed">Speed</label>
    <select id="speed">
      <option value="0.25">0.25×</option>
      <option value="0.5">0.5×</option>
      <option value="1" selected>1×</option>
      <option value="2">2×</option>
      <option value="4">4×</option>
    </select>
  </div>
  <div class="ctl">
    <label for="slider">Time <span id="tlabel">0 / 0</span></label>
    <input type="range" id="slider" min="0" max="0" value="0" step="1">
  </div>
  <div class="ctl" id="axis-x-ctl">
    <label for="axisx">X</label>
    <select id="axisx"></select>
  </div>
  <div class="ctl" id="axis-y-ctl">
    <label for="axisy">Y</label>
    <select id="axisy"></select>
  </div>
  <div class="ctl">
    <span>All points</span>
    <div class="radios">
      <label><input type="radio" name="all" value="on"> on</label>
      <label><input type="radio" name="all" value="off" checked> off</label>
    </div>
  </div>
  <div class="ctl" id="observer-ctl">
    <span>Observer</span>
    <div class="radios">
      <label><input type="radio" name="observer" value="hist" checked> historic</label>
      <label><input type="radio" name="observer" value="snapshot"> snapshot</label>
    </div>
  </div>
  <div class="ctl" id="cutoff-label" style="display:none">
    <span>Cutoff</span>
    <div class="radios">
      <label><input type="radio" name="cutoff" value="on"> on</label>
      <label><input type="radio" name="cutoff" value="off" checked> off</label>
    </div>
  </div>
  <label class="check" id="warmup-label" style="display:none"><input type="checkbox" id="showwarmup"> Warmup</label>
  <div class="ctl">
    <span>View</span>
    <button type="button" id="resetview" aria-label="Reset">Reset</button>
  </div>
</div>
<details class="view-params">
  <summary><span class="k">Settings:</span><span id="axes"></span></summary>
  <div class="row">
    <label>Window<input id="winsize" type="number" min="1" step="1"></label>
    <label>Step<input id="stepsize" type="number" min="1" step="1"></label>
  </div>
</details>
<div class="hint" id="hint">
  <p>Predicted: small points are the stream, large filled circles are active observers, large hollow circles are idle.</p>
  <p>Historic colors observers by hard_label. Snapshot colors them by cluster_of and draws a cross when the two disagree.</p>
  <p>Cutoff draws the radius, only with two feature axes. The hovered observer keeps a thicker ellipse.</p>
  <p>X and Y pick the two feature axes. Hover opens the detail; a click beside it or Escape closes it. « and » move one batch, «« and »» move five. Drag pans, the wheel zooms, Shift and drag frames the zoom.</p>
</div>
<div id="pointdetail">
  <h2>Point</h2>
  <dl id="detail-body"></dl>
  <p class="missing" id="detail-missing" style="display:none"></p>
</div>
"#;

const PLAYER_JS: &str = r##"<script>
(function () {
  function parseBlock(id) {
    const el = document.getElementById(id);
    if (!el) return undefined;
    return JSON.parse(el.textContent);
  }
  function loadData() {
    const legacy = document.getElementById("data");
    if (legacy) return JSON.parse(legacy.textContent);
    const D = parseBlock("meta") || {};
    D.feat = parseBlock("feat");
    D.y_true = parseBlock("y_true");
    D.y_pred = parseBlock("y_pred");
    D.score = parseBlock("score");
    D.obs_frame = parseBlock("obs_frame");
    D.obs_coords = parseBlock("obs_coords");
    D.obs_active = parseBlock("obs_active");
    D.obs_label = parseBlock("obs_label");
    D.obs_index = parseBlock("obs_index");
    D.obs_cluster = parseBlock("obs_cluster");
    D.obs_r = parseBlock("obs_r");
    D.obs_compl = parseBlock("obs_compl");
    D.obs_cutoff = parseBlock("obs_cutoff");
    D.obs_observations = parseBlock("obs_observations");
    D.obs_norm_obs = parseBlock("obs_norm_obs");
    D.obs_cluster_hist = parseBlock("obs_cluster_hist");
    D.obs_cluster_hist_norm = parseBlock("obs_cluster_hist_norm");
    return D;
  }
  const D = loadData();
  const n = D.n;
  const warmupN = D.warmup_n || 0;
  const nFeat = D.n_features || (D.feat ? Math.round(D.feat.length / Math.max(1, n)) : (D.y_is_time ? 1 : Math.max(D.x_idx || 0, D.y_idx || 0) + 1));
  let win = D.window > 0 ? D.window : n;
  let step = Math.max(1, D.step || 1);
  function fastStep() { return Math.max(step, step * 5); }
  const winInput = document.getElementById("winsize");
  const stepInput = document.getElementById("stepsize");
  winInput.max = String(Math.max(1, n));
  winInput.value = String(Math.min(win, Math.max(1, n)));
  stepInput.value = String(step);
  function readViewParams() {
    const maxWin = Math.max(1, n);
    let nextWin = Math.round(Number(winInput.value));
    if (!Number.isFinite(nextWin)) nextWin = win;
    win = Math.max(1, Math.min(maxWin, nextWin));
    winInput.value = String(win);
    let nextStep = Math.round(Number(stepInput.value));
    if (!Number.isFinite(nextStep)) nextStep = step;
    step = Math.max(1, nextStep);
    stepInput.value = String(step);
    syncJumpTitles();
  }
  const gt = document.getElementById("gt");
  const pred = document.getElementById("pred");
  const slider = document.getElementById("slider");
  const playBtn = document.getElementById("play");
  const stopBtn = document.getElementById("stop");
  const stepBack = document.getElementById("stepback");
  const stepFwd = document.getElementById("stepfwd");
  const fastBack = document.getElementById("fastback");
  const fastFwd = document.getElementById("fastfwd");
  const speedSel = document.getElementById("speed");
  const tlabel = document.getElementById("tlabel");
  const cutoffLabel = document.getElementById("cutoff-label");
  const axisXSel = document.getElementById("axisx");
  const axisYSel = document.getElementById("axisy");
  const axisXCtl = document.getElementById("axis-x-ctl");
  const axisYCtl = document.getElementById("axis-y-ctl");
  function radioIs(name, value) {
    const picked = document.querySelector('input[name="' + name + '"]:checked');
    return !!(picked && picked.value === value);
  }
  const showWarmupBox = document.getElementById("showwarmup");
  const warmupLabel = document.getElementById("warmup-label");
  const resetBtn = document.getElementById("resetview");
  const detailEl = document.getElementById("pointdetail");
  const detailBody = document.getElementById("detail-body");
  const detailMissing = document.getElementById("detail-missing");
  if (warmupN > 0) warmupLabel.style.display = "";
  function showWarmup() { return warmupN > 0 && showWarmupBox.checked; }
  function tMin() { return showWarmup() ? 0 : warmupN; }
  function tMax() { return Math.max(tMin(), n - 1); }
  function visibleLen() { return Math.max(0, tMax() - tMin() + 1); }
  function syncSliderRange() {
    const lo = tMin(), hi = tMax();
    slider.min = String(lo);
    slider.max = String(Math.max(lo, hi));
  }
  syncSliderRange();
  slider.value = String(tMax());
  function syncJumpTitles() {
    stepBack.title = "one step back (" + step + ")";
    stepFwd.title = "one step forward (" + step + ")";
    fastBack.title = "five steps back (" + fastStep() + ")";
    fastFwd.title = "five steps forward (" + fastStep() + ")";
  }
  syncJumpTitles();

  let axisX = D.x_idx || 0;
  let axisY = D.y_idx == null ? 0 : D.y_idx;
  function yIsTime() { return nFeat <= 1; }
  function fillAxisSelect(sel, chosen) {
    sel.replaceChildren();
    if (D.feat) {
      for (let d = 0; d < nFeat; d++) {
        const opt = document.createElement("option");
        opt.value = String(d);
        opt.textContent = "feature " + d;
        sel.appendChild(opt);
      }
    } else {
      const dims = [];
      if (D.x_idx != null) dims.push(D.x_idx);
      if (!D.y_is_time && D.y_idx != null && dims.indexOf(D.y_idx) < 0) dims.push(D.y_idx);
      if (!dims.length) dims.push(0);
      for (const d of dims) {
        const opt = document.createElement("option");
        opt.value = String(d);
        opt.textContent = "feature " + d;
        sel.appendChild(opt);
      }
    }
    sel.value = String(chosen);
    if (sel.value !== String(chosen) && sel.options.length) sel.selectedIndex = 0;
  }
  fillAxisSelect(axisXSel, axisX);
  fillAxisSelect(axisYSel, axisY);
  if (yIsTime()) {
    axisYCtl.style.display = "none";
  } else if (cutoffLabel) {
    cutoffLabel.style.display = "";
  }
  if (nFeat <= 1) axisXCtl.style.display = "";

  function pointCoord(i, dim) {
    if (D.feat) return D.feat[i * nFeat + dim];
    if (dim === (D.x_idx || 0)) return D.x[i];
    if (!D.y_is_time && dim === D.y_idx) return D.y[i];
    return dim === 0 ? D.x[i] : D.y[i];
  }
  function pointX(i) { return pointCoord(i, axisX); }
  function pointY(i) { return yIsTime() ? i : pointCoord(i, axisY); }
  function obsFrame(t) {
    if (D.obs_frame && D.obs_frame.length) return D.obs_frame[t];
    return t;
  }
  function obsSlot(t, j) { return obsFrame(t) * ok + j; }
  function obsCoord(t, j, dim) {
    const slot = obsSlot(t, j);
    if (D.obs_coords) return D.obs_coords[slot * nFeat + dim];
    if (dim === (D.x_idx || 0)) return D.obs_x[slot];
    if (!D.y_is_time && dim === D.y_idx) return D.obs_y[slot];
    return dim === 0 ? D.obs_x[slot] : D.obs_y[slot];
  }
  function obsX(t, j) { return obsCoord(t, j, axisX); }
  function obsY(t, j) { return yIsTime() ? t : obsCoord(t, j, axisY); }

  const axesEl = document.getElementById("axes");
  function setAxesMeta(zoomed) {
    const yAxis = yIsTime() ? "time (index)" : ("feature " + axisY);
    axesEl.textContent =
      "x: feature " + axisX + " · y: " + yAxis +
      " · step: " + step + " · fast: " + fastStep() +
      " · window: last " + win + " points" +
      (warmupN > 0 ? (showWarmup() ? " · warmup shown" : " · warmup hidden") : "") +
      (zoomed ? " · zoomed" : "");
  }
  setAxesMeta(false);

  const ok = D.obs_k || 0;
  function computeBounds(fromIdx) {
    let xmin = Infinity, xmax = -Infinity, ymin = Infinity, ymax = -Infinity;
    for (let i = fromIdx; i < n; i++) {
      const x = pointX(i), y = pointY(i);
      if (x < xmin) xmin = x; if (x > xmax) xmax = x;
      if (y < ymin) ymin = y; if (y > ymax) ymax = y;
    }
    if (ok > 0) {
      const seen = D.obs_frame ? new Set() : null;
      for (let i = fromIdx; i < n; i++) {
        if (seen) {
          const fi = obsFrame(i);
          if (seen.has(fi)) continue;
          seen.add(fi);
        }
        for (let j = 0; j < ok; j++) {
          const x = obsX(i, j), y = obsY(i, j);
          if (x == null || y == null) continue;
          if (x < xmin) xmin = x; if (x > xmax) xmax = x;
          if (y < ymin) ymin = y; if (y > ymax) ymax = y;
        }
      }
    }
    if (!(xmax > xmin)) { xmax = xmin + 1; xmin -= 1; }
    if (!(ymax > ymin)) { ymax = ymin + 1; ymin -= 1; }
    const padx = (xmax - xmin) * 0.05, pady = (ymax - ymin) * 0.05;
    return { xmin: xmin - padx, xmax: xmax + padx, ymin: ymin - pady, ymax: ymax + pady };
  }
  let dataBounds = computeBounds(tMin());
  let view = { xmin: dataBounds.xmin, xmax: dataBounds.xmax, ymin: dataBounds.ymin, ymax: dataBounds.ymax };

  function resetViewToData() {
    dataBounds = computeBounds(tMin());
    view = { xmin: dataBounds.xmin, xmax: dataBounds.xmax, ymin: dataBounds.ymin, ymax: dataBounds.ymax };
  }

  function viewIsZoomed() {
    return view.xmin !== dataBounds.xmin || view.xmax !== dataBounds.xmax ||
      view.ymin !== dataBounds.ymin || view.ymax !== dataBounds.ymax;
  }

  function scoreColor(value) {
    if (value == null || !isFinite(value)) return "rgba(140,140,140,0.45)";
    const t = Math.max(0, Math.min(1, value));
    return "hsla(" + (210 - t * 210) + ",70%,52%,0.85)";
  }

  function colorFor(label) {
    if (label === -1) return "rgba(140,140,140,0.7)";
    let h = Math.imul(label | 0, 2654435761) >>> 0;
    const hue = h % 360;
    h = Math.imul(h ^ (h >>> 16), 2246822519) >>> 0;
    const sat = 55 + (h % 30);
    const light = 42 + ((h >>> 8) % 16);
    return "hsla(" + hue + "," + sat + "%," + light + "%,0.75)";
  }

  function shapeFor(label) {
    if (label === -1) return 5;
    const h = Math.imul(label | 0, 1597334677) >>> 0;
    return h % 6;
  }

  function marker(ctx, px, py, r, shape, color) {
    ctx.fillStyle = color;
    ctx.strokeStyle = color;
    ctx.lineWidth = Math.max(1, r * 0.55);
    ctx.lineCap = "round";
    if (shape === 0) {
      ctx.beginPath();
      ctx.arc(px, py, r, 0, Math.PI * 2);
      ctx.fill();
    } else if (shape === 1) {
      ctx.fillRect(px - r, py - r, r * 2, r * 2);
    } else if (shape === 2) {
      ctx.beginPath();
      ctx.moveTo(px, py - r);
      ctx.lineTo(px + r, py + r);
      ctx.lineTo(px - r, py + r);
      ctx.closePath();
      ctx.fill();
    } else if (shape === 3) {
      ctx.beginPath();
      ctx.moveTo(px, py - r);
      ctx.lineTo(px + r, py);
      ctx.lineTo(px, py + r);
      ctx.lineTo(px - r, py);
      ctx.closePath();
      ctx.fill();
    } else if (shape === 4) {
      ctx.beginPath();
      ctx.moveTo(px - r, py);
      ctx.lineTo(px + r, py);
      ctx.moveTo(px, py - r);
      ctx.lineTo(px, py + r);
      ctx.stroke();
    } else {
      ctx.beginPath();
      ctx.moveTo(px - r, py - r);
      ctx.lineTo(px + r, py + r);
      ctx.moveTo(px + r, py - r);
      ctx.lineTo(px - r, py + r);
      ctx.stroke();
    }
  }

  function toPx(canvas, x, y) {
    const w = canvas.width, h = canvas.height;
    const px = (x - view.xmin) / (view.xmax - view.xmin) * (w - 16) + 8;
    const py = h - ((y - view.ymin) / (view.ymax - view.ymin) * (h - 16) + 8);
    return { px: px, py: py };
  }

  function fromCanvasEvent(canvas, clientX, clientY) {
    const rect = canvas.getBoundingClientRect();
    const sx = (clientX - rect.left) / rect.width * canvas.width;
    const sy = (clientY - rect.top) / rect.height * canvas.height;
    const w = canvas.width, h = canvas.height;
    const x = view.xmin + (sx - 8) / (w - 16) * (view.xmax - view.xmin);
    const y = view.ymin + (h - 8 - sy) / (h - 16) * (view.ymax - view.ymin);
    return { x: x, y: y, sx: sx, sy: sy, rect: rect };
  }

  function fmtNum(v, digits) {
    if (v == null || !Number.isFinite(v)) return "—";
    return Number(v).toFixed(digits);
  }

  function fmtLabel(lab) {
    if (lab == null) return "—";
    return lab === -1 ? "unassigned" : String(lab);
  }

  function fmtHist(pairs, digits) {
    if (!pairs || !pairs.length) return "—";
    return pairs.map(function (pw) {
      return fmtLabel(pw[0]) + ":" + fmtNum(pw[1], digits);
    }).join(", ");
  }

  function obsAt(t, j) {
    const base = obsSlot(t, j);
    return {
      j: j,
      x: obsX(t, j),
      y: obsY(t, j),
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
    };
  }

  function findObsByIndex(t, observerIndex) {
    if (!ok || t < 0) return null;
    for (let j = 0; j < ok; j++) {
      if (D.obs_index[obsSlot(t, j)] === observerIndex) return obsAt(t, j);
    }
    return null;
  }

  function hitTestObserver(canvas, clientX, clientY, t, hitR) {
    if (!ok || t < 0) return null;
    const p = fromCanvasEvent(canvas, clientX, clientY);
    let best = null, bestD = hitR * hitR;
    for (let j = 0; j < ok; j++) {
      const o = obsAt(t, j);
      if (o.x == null || o.y == null) continue;
      const q = toPx(canvas, o.x, o.y);
      const dx = q.px - p.sx, dy = q.py - p.sy;
      const d2 = dx * dx + dy * dy;
      if (d2 <= bestD) { bestD = d2; best = o; }
    }
    return best;
  }

  function placeDetail(clientX, clientY) {
    detailEl.style.display = "block";
    const pad = 14;
    let left = clientX + pad, top = clientY + pad;
    const tw = detailEl.offsetWidth || 220, th = detailEl.offsetHeight || 160;
    if (left + tw > window.innerWidth - 8) left = Math.max(8, clientX - tw - pad);
    if (top + th > window.innerHeight - 8) top = Math.max(8, clientY - th - pad);
    detailEl.style.left = left + "px";
    detailEl.style.top = top + "px";
  }

  function hideDetail() {
    selectedIndex = null;
    detailEl.style.display = "none";
  }

  let selectedIndex = null;

  function renderDetail(t) {
    if (selectedIndex == null) {
      detailEl.style.display = "none";
      return;
    }
    const o = findObsByIndex(t, selectedIndex);
    if (!o) {
      detailBody.style.display = "none";
      detailMissing.style.display = "";
      detailMissing.textContent = "Observer " + selectedIndex +
        " is not live at this time (replaced).";
      return;
    }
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
  }

  function draw(canvas, labels, t, withObs) {
    const ctx = canvas.getContext("2d");
    const w = canvas.width, h = canvas.height;
    ctx.clearRect(0, 0, w, h);
    ctx.fillStyle = "#12181f";
    ctx.fillRect(0, 0, w, h);
    const lo = tMin();
    const showAll = radioIs("all", "on");
    const start = showAll ? lo : Math.max(lo, t + 1 - win);
    const r = Math.max(2.2, Math.min(4.5, 220 / Math.sqrt(Math.max(1, t - start + 1))));
    const rp = r * 0.45;
    for (let i = start; i <= t && i < n; i++) {
      const p = toPx(canvas, pointX(i), pointY(i));
      const lab = labels[i];
      if (withObs && D.task === "outlier") {
        marker(ctx, p.px, p.py, r, 0, scoreColor(D.score[i]));
        if (D.y_true[i] === -1) marker(ctx, p.px, p.py, r + 1.5, 5, "rgba(255,255,255,0.9)");
      } else {
        marker(ctx, p.px, p.py, withObs ? rp : r, shapeFor(lab), colorFor(lab));
      }
    }
    if (D.task === "outlier") {
      const obsCtl = document.getElementById("observer-ctl");
      if (obsCtl) obsCtl.style.display = "none";
      const hint = document.getElementById("hint");
      if (hint) hint.textContent = "Predicted colors the score from blue to red. A cross marks ground-truth −1.";
      return;
    }
    const byCluster = withObs && radioIs("observer", "snapshot");
    const showCutoff = withObs && !yIsTime() && radioIs("cutoff", "on");
    let obsR = Math.max(6, r * 1.8);
    if (withObs && ok > 0 && t >= lo) {
      const xScale = (w - 16) / (view.xmax - view.xmin);
      const yScale = (h - 16) / (view.ymax - view.ymin);
      for (let j = 0; j < ok; j++) {
        const o = obsAt(t, j);
        if (o.x == null || o.y == null) continue;
        const p = toPx(canvas, o.x, o.y);
        const lab = byCluster ? (o.cluster_of == null ? -1 : o.cluster_of) : o.hard_label;
        const col = colorFor(lab);
        if (showCutoff && o.active && o.final_cutoff != null && o.final_cutoff > 0) {
          ctx.beginPath();
          ctx.ellipse(p.px, p.py, o.final_cutoff * xScale, o.final_cutoff * yScale, 0, 0, Math.PI * 2);
          ctx.strokeStyle = col;
          ctx.globalAlpha = 0.45;
          ctx.lineWidth = 1;
          ctx.stroke();
          ctx.globalAlpha = 1;
        }
        const selected = selectedIndex != null && o.observer_index === selectedIndex;
        ctx.beginPath();
        ctx.arc(p.px, p.py, obsR, 0, Math.PI * 2);
        if (o.active) {
          ctx.fillStyle = col;
          ctx.fill();
          ctx.lineWidth = selected ? 3 : 2;
          ctx.strokeStyle = selected ? "#000" : "#222";
          ctx.stroke();
        } else {
          ctx.lineWidth = selected ? 3 : 2;
          ctx.strokeStyle = selected ? "#000" : col;
          ctx.globalAlpha = 0.85;
          ctx.stroke();
          ctx.globalAlpha = 1;
          if (selected) {
            ctx.beginPath();
            ctx.arc(p.px, p.py, obsR + 3, 0, Math.PI * 2);
            ctx.strokeStyle = "#000";
            ctx.lineWidth = 1;
            ctx.stroke();
          }
        }
        const clusterLab = o.cluster_of == null ? -1 : o.cluster_of;
        if (byCluster && clusterLab !== o.hard_label) {
          const arm = obsR * 0.55;
          ctx.beginPath();
          ctx.moveTo(p.px - arm, p.py - arm);
          ctx.lineTo(p.px + arm, p.py + arm);
          ctx.moveTo(p.px + arm, p.py - arm);
          ctx.lineTo(p.px - arm, p.py + arm);
          ctx.strokeStyle = "#111";
          ctx.lineWidth = 1.6;
          ctx.stroke();
        }
      }
      if (!yIsTime() && selectedIndex != null) {
        const o = findObsByIndex(t, selectedIndex);
        if (o && o.active && o.x != null && o.y != null && o.final_cutoff != null && o.final_cutoff > 0) {
          const p = toPx(canvas, o.x, o.y);
          ctx.beginPath();
          ctx.ellipse(p.px, p.py, o.final_cutoff * xScale, o.final_cutoff * yScale, 0, 0, Math.PI * 2);
          ctx.globalAlpha = 1;
          ctx.strokeStyle = "#111";
          ctx.lineWidth = 2.5;
          ctx.stroke();
        }
      }
    }
    return obsR;
  }

  function renderCounts(t) {
    const el = document.getElementById("obscounts");
    if (!ok) { el.innerHTML = ""; return; }
    const counts = new Map();
    let totA = 0, totI = 0;
    for (let j = 0; j < ok; j++) {
      const base = obsSlot(t, j);
      const lab = radioIs("observer", "snapshot")
        ? (D.obs_cluster[base] == null ? -1 : D.obs_cluster[base])
        : D.obs_label[base];
      const active = D.obs_active[base];
      if (!counts.has(lab)) counts.set(lab, {a:0, i:0});
      const c = counts.get(lab);
      if (active) { c.a++; totA++; } else { c.i++; totI++; }
    }
    const labs = Array.from(counts.keys()).sort(function (a, b) { return a - b; });
    let html = "<table><thead><tr><th>label</th><th>active</th><th>idle</th></tr></thead><tbody>";
    for (const lab of labs) {
      const c = counts.get(lab);
      const name = lab === -1 ? "unassigned" : String(lab);
      html += "<tr><td><span class=\"swatch\" style=\"background:" + colorFor(lab) + "\"></span>" +
        name + "</td><td>" + c.a + "</td><td>" + c.i + "</td></tr>";
    }
    html += "<tr><td><strong>total</strong></td><td><strong>" + totA + "</strong></td><td><strong>" +
      totI + "</strong></td></tr></tbody></table>";
    el.innerHTML = html;
  }

  let t = tMax();
  let playing = false;
  let raf = 0;
  let lastTs = 0;
  let acc = 0;
  const baseDurationMs = 12000;
  let lastObsR = 8;

  function speedFactor() {
    return Number(speedSel.value) || 1;
  }

  function render() {
    const lo = tMin(), len = visibleLen();
    if (warmupN > 0 && !showWarmup()) {
      tlabel.textContent = (len === 0 ? "0 / 0" : (t - lo + 1) + " / " + len + " (forward)");
    } else {
      tlabel.textContent = (n === 0 ? "0 / 0" : (t + 1) + " / " + n);
    }
    slider.value = String(t);
    draw(gt, D.y_true, t, false);
    lastObsR = draw(pred, D.y_pred, t, true);
    renderCounts(t);
    renderDetail(t);
    setAxesMeta(viewIsZoomed());
  }

  function tick(ts) {
    if (!playing) return;
    if (lastTs === 0) lastTs = ts;
    const durationMs = baseDurationMs / speedFactor();
    const len = Math.max(1, visibleLen());
    acc += (ts - lastTs) / durationMs * len;
    lastTs = ts;
    const add = Math.floor(acc);
    if (add >= 1) {
      acc -= add;
      t = Math.min(tMax(), t + add);
      render();
    }
    if (t >= tMax()) {
      playing = false;
      syncTransport();
      lastTs = 0;
      acc = 0;
      return;
    }
    raf = requestAnimationFrame(tick);
  }

  function syncTransport() {
    playBtn.disabled = playing;
    stopBtn.disabled = !playing;
  }

  function stopPlay() {
    if (!playing) return;
    playing = false;
    syncTransport();
    cancelAnimationFrame(raf);
    lastTs = 0;
    acc = 0;
  }

  playBtn.addEventListener("click", function () {
    if (playing) return;
    if (t >= tMax()) t = tMin();
    playing = true;
    syncTransport();
    lastTs = 0;
    acc = 0;
    raf = requestAnimationFrame(tick);
  });
  stopBtn.addEventListener("click", stopPlay);
  function jumpBy(delta) {
    stopPlay();
    if (n === 0) return;
    t = Math.max(tMin(), Math.min(tMax(), t + delta));
    render();
  }
  stepBack.addEventListener("click", function () { jumpBy(-step); });
  stepFwd.addEventListener("click", function () { jumpBy(step); });
  fastBack.addEventListener("click", function () { jumpBy(-fastStep()); });
  fastFwd.addEventListener("click", function () { jumpBy(fastStep()); });
  winInput.addEventListener("change", function () { readViewParams(); render(); });
  stepInput.addEventListener("change", function () { readViewParams(); render(); });
  slider.addEventListener("input", function () {
    stopPlay();
    t = Number(slider.value);
    render();
  });
  document.querySelectorAll('input[name="all"], input[name="observer"], input[name="cutoff"]').forEach(function (input) {
    input.addEventListener("change", render);
  });
  function onAxisChange() {
    axisX = Number(axisXSel.value) || 0;
    axisY = Number(axisYSel.value) || 0;
    resetViewToData();
    render();
  }
  axisXSel.addEventListener("change", onAxisChange);
  axisYSel.addEventListener("change", onAxisChange);
  showWarmupBox.addEventListener("change", function () {
    stopPlay();
    syncSliderRange();
    resetViewToData();
    t = Math.max(tMin(), Math.min(tMax(), t));
    if (!showWarmup() && t < warmupN) t = tMax();
    render();
  });
  speedSel.addEventListener("change", function () {
    if (playing) { lastTs = 0; acc = 0; }
  });

  let dragMode = null;
  let dragStart = null;
  let panOrigin = null;
  let moved = false;

  function brushFor(canvas) {
    return canvas.parentElement.querySelector(".brush");
  }

  function syncBrush(canvas, x0, y0, x1, y1) {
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
  }

  function hideBrush() {
    document.querySelectorAll(".brush").forEach(function (el) {
      el.style.display = "none";
    });
  }

  function applyBrushZoom(canvas, clientX0, clientY0, clientX1, clientY1) {
    const a = fromCanvasEvent(canvas, clientX0, clientY0);
    const b = fromCanvasEvent(canvas, clientX1, clientY1);
    const nx0 = Math.min(a.x, b.x), nx1 = Math.max(a.x, b.x);
    const ny0 = Math.min(a.y, b.y), ny1 = Math.max(a.y, b.y);
    if (nx1 - nx0 < 1e-12 || ny1 - ny0 < 1e-12) return;
    view = { xmin: nx0, xmax: nx1, ymin: ny0, ymax: ny1 };
  }

  function onPointerDown(ev, canvas) {
    if (ev.button !== 0) return;
    stopPlay();
    moved = false;
    dragStart = { x: ev.clientX, y: ev.clientY, canvas: canvas };
    if (ev.shiftKey) {
      dragMode = "brush";
      syncBrush(canvas, ev.clientX, ev.clientY, ev.clientX, ev.clientY);
    } else {
      dragMode = "pan";
      panOrigin = {
        xmin: view.xmin, xmax: view.xmax, ymin: view.ymin, ymax: view.ymax,
        x: ev.clientX, y: ev.clientY
      };
    }
    canvas.setPointerCapture(ev.pointerId);
  }

  function onPointerMove(ev, canvas) {
    if (dragMode && dragStart) {
      const dx = ev.clientX - dragStart.x;
      const dy = ev.clientY - dragStart.y;
      if (Math.abs(dx) + Math.abs(dy) > 3) moved = true;
      if (dragMode === "pan" && panOrigin) {
        const rect = canvas.getBoundingClientRect();
        const xSpan = panOrigin.xmax - panOrigin.xmin;
        const ySpan = panOrigin.ymax - panOrigin.ymin;
        const ddx = (ev.clientX - panOrigin.x) / rect.width * xSpan;
        const ddy = (ev.clientY - panOrigin.y) / rect.height * ySpan;
        view = {
          xmin: panOrigin.xmin - ddx,
          xmax: panOrigin.xmax - ddx,
          ymin: panOrigin.ymin + ddy,
          ymax: panOrigin.ymax + ddy
        };
        render();
      } else if (dragMode === "brush") {
        syncBrush(canvas, dragStart.x, dragStart.y, ev.clientX, ev.clientY);
      }
      return;
    }
    if (canvas !== pred) return;
    const hit = hitTestObserver(pred, ev.clientX, ev.clientY, t, lastObsR + 2);
    if (hit) {
      const same = selectedIndex === hit.observer_index && detailEl.style.display === "block";
      selectedIndex = hit.observer_index;
      renderDetail(t);
      if (!same) placeDetail(ev.clientX, ev.clientY);
      pred.style.cursor = "pointer";
    } else {
      pred.style.cursor = "crosshair";
    }
  }

  function onPointerUp(ev, canvas) {
    if (!dragMode || !dragStart) return;
    const mode = dragMode;
    const start = dragStart;
    dragMode = null;
    dragStart = null;
    panOrigin = null;
    hideBrush();
    if (mode === "brush" && moved) {
      applyBrushZoom(canvas, start.x, start.y, ev.clientX, ev.clientY);
      render();
      return;
    }
    if (mode === "pan" && moved) return;
    if (canvas === pred) {
      const hit = hitTestObserver(pred, ev.clientX, ev.clientY, t, lastObsR + 2);
      if (hit) {
        selectedIndex = hit.observer_index;
        render();
        placeDetail(ev.clientX, ev.clientY);
      } else {
        hideDetail();
        render();
      }
    }
  }

  function onWheel(ev, canvas) {
    ev.preventDefault();
    const p = fromCanvasEvent(canvas, ev.clientX, ev.clientY);
    const factor = ev.deltaY < 0 ? 0.85 : 1 / 0.85;
    const zx = p.x, zy = p.y;
    view = {
      xmin: zx - (zx - view.xmin) * factor,
      xmax: zx + (view.xmax - zx) * factor,
      ymin: zy - (zy - view.ymin) * factor,
      ymax: zy + (view.ymax - zy) * factor
    };
    render();
  }

  [gt, pred].forEach(function (canvas) {
    canvas.addEventListener("pointerdown", function (ev) { onPointerDown(ev, canvas); });
    canvas.addEventListener("pointermove", function (ev) { onPointerMove(ev, canvas); });
    canvas.addEventListener("pointerup", function (ev) { onPointerUp(ev, canvas); });
    canvas.addEventListener("pointercancel", function (ev) {
      dragMode = null; dragStart = null; panOrigin = null; hideBrush();
    });
    canvas.addEventListener("wheel", function (ev) { onWheel(ev, canvas); }, { passive: false });
  });
  document.addEventListener("pointerdown", function (ev) {
    if (detailEl.style.display === "none") return;
    if (detailEl.contains(ev.target)) return;
    if (ev.target === pred) return;
    hideDetail();
    render();
  });

  resetBtn.addEventListener("click", function () {
    view = {
      xmin: dataBounds.xmin, xmax: dataBounds.xmax,
      ymin: dataBounds.ymin, ymax: dataBounds.ymax
    };
    render();
  });

  document.addEventListener("keydown", function (ev) {
    if (ev.key === "Escape") {
      if (dragMode === "brush") {
        dragMode = null; dragStart = null; hideBrush();
        return;
      }
      if (selectedIndex != null) {
        hideDetail();
        render();
      }
    }
  });

  render();
})();
</script>
"##;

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

fn write_usize_array(out: &mut String, v: &[usize]) {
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
