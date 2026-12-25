# SDOstream-clust evaluation

Rust CLI that evaluates [`SdoStreamClust`](https://github.com/5imonk/sdo) on ARFF stream datasets and writes a static report (tables + SVG plots). This orphan branch contains **only** the eval tooling; the library lives in the main `sdo` tree (GitHub or a local sibling checkout).

Datasets live **outside** this tree (default `../data` next to `sdo-eval/`). Generated reports go under `out/` (gitignored), **mirroring the dataset path**.

Example: `--out-dir out --glob 'synthetic/sequential_clean/*.arff'` writes to  
`out/synthetic/sequential_clean/` (`index.html`, `summary.csv`, SVGs).

`--file example/concept_drift.arff` writes to  
`out/example/concept_drift/` (path plus filename without `.arff`).

## Dependency on SDO

Default in [`Cargo.toml`](Cargo.toml): local path `../sdo/crates/sdostream-clust` (e.g. this worktree next to the library checkout).

To use GitHub instead, swap the dependency:

```toml
sdostream-clust = { git = "https://github.com/5imonk/sdo.git", branch = "main" }
```

The library ref must include `learn_with_observer_scatter` / `observer_scatter_snapshot`.

`sdo` depends on the sibling checkout `../mtree` (`path` in the sdo workspace, currently **2.1.2** with Live and Active RkNN graphs and batched queries). This tree does not pin or patch `mtree` itself.

## Build & run

From this tree root:

```bash
cargo run --release -- --help
```

`--release` is recommended: incremental streaming on ~10k rows takes a few seconds in release, much longer in debug.

### Smoke (one file)

If you omit `--file` and `--glob`, the default is  
`synthetic/sequential_clean/sequentialdata_clean_1.arff` under `--data-dir`.

```bash
cargo run --release -- \
  --data-dir ../data \
  --out-dir out
```

### One file

`--file` is relative to `--data-dir`, or an absolute path.

```bash
cargo run --release -- \
  --data-dir ../data \
  --out-dir out \
  --file synthetic/moving_clean/movingdata_clean_1.arff
```

### A family (glob)

`--glob` is relative to `--data-dir`. Do not pass `--file` and `--glob` together. An I/O error on a match stops the run; an empty match is also an error.

```bash
cargo run --release -- \
  --data-dir ../data \
  --out-dir out \
  --glob 'synthetic/sequential_clean/*.arff'
```

### All synthetic families

[`scripts/run_synthetic.sh`](scripts/run_synthetic.sh) loops over every immediate subdirectory of `../data/synthetic/` and runs `--glob 'synthetic/<folder>/*.arff'` with `--no-viz`. Reports land in `out/synthetic/<folder>/`. Override paths with `DATA_DIR` / `OUT_DIR`. Extra flags are passed through (use the binary with `--viz` if you need scatter).

```bash
./scripts/run_synthetic.sh
DATA_DIR=/path/to/data OUT_DIR=out ./scripts/run_synthetic.sh --k 80 --t 200
```

This can take a while (eight families × ~20 ARFFs).

### Example, real, and external datasets

[`scripts/run_example_real.sh`](scripts/run_example_real.sh) covers `../data/example`, `../data/real`, and `../data/external`. Loose `.arff` files are run with `--file` (report under `out/<dir>/<stem>/`). Immediate subfolders with ARFFs use `--glob`, same as synthetic. Cuts under `external/` are built by `python3 providers/fetch.py` in the data tree; they are not in git. SKAB, GECCO, and SMD need `--task outlier`.

```bash
./scripts/run_example_real.sh
./scripts/run_example_real.sh --k 80 --t 200
```

`WEIGHTED_SAMPLING=0` passes `--weighted-sampling false`. `WEIGHTED_OBSERVE=1` passes `--weighted-observe true`. Flags after the script still override.

```bash
WEIGHTED_SAMPLING=0 ./scripts/run_example_real.sh
./scripts/run_example_real.sh --weighted-sampling false --k 80
./scripts/run_example_real.sh --weighted-observe true --k 80
```

The algorithmic runtime comparison of SDOstreamclust against CluStream, DenStream, and DBSTREAM is in [RUNTIME.md](RUNTIME.md).

## Dashboard

[`viz/`](viz/) is a small dashboard in the same style as the mtree-experiment hub (vanilla JS, Chart.js, no npm). A stdlib server starts one evaluation at a time and serves the reports under `out/`.

```bash
python3 scripts/viz_server.py
# Browser: http://127.0.0.1:8766/viz/
```

The navigation has four pages: Evaluation, Reports, Visualization, and Settings. `#trial`, `#random`, `#optimizer`, `#experiment`, and `#pareo` are modes of Evaluation, chosen with chips beside the title. `#results`, `#experiments`, and `#searchspace` are modes of Reports. Visualization has one mode, Observer. Settings has one mode, Paths. KPI favorites are a separate section: star up to five Clustering KPIs and three Outlier KPIs. Reports and Visualization show those favorites. Evaluation chooses **Local** or **Remote** to the left of play and stop. Clustering or Outlier is a chip beside the Evaluation heading. Algorithms is a panel after Datasets: Outlier offers only sdostream, Clustering every algorithm except sdostream. A search computes only the ranking KPI during each trial and the other KPIs after the group finishes. Remote shows the scenario name and shard counts; the start control stays the play button and, with Remote selected, writes a draft and shows copyable CLI commands. Shard counts are capped by the number of files, trials, repeats, experiment arms, or experiment repetitions. Experiment repetitions default to one shard each, capped at 60. A search ranks each file on its own: `winners.csv` is the best trial per file, and `search.csv` is one row per trial. TPE and DE with `--glob` add a `file` column because each file has its own trial numbers. TPE and DE propose the next point from that file's score. The validation search in an experiment does the same, and the test phase scores each file with its own winner. The best search trial is written to `.active-trial`.

Local starts `cargo run --release` as before. GitHub Actions writes `ci/scenarios/<name>.json`. The play button asks whether to draw fresh seeds, then stores the form state and shows copyable `git add` / `commit` / `push` plus `gh workflow run eval.yml` for the current branch. **Commands** shows the same snippet without rewriting the file. The preset bar under the Evaluation header saves and loads the form on Local and on Remote. Remote keeps Scenario, Commands, and shards on the bar below. Shard counts split files, repeats, experiment arms, and experiment repetitions (`--n-experiments`). If that product times the number of datasets exceeds 256, play shows a warning and does not write the scenario file. Trial shards apply to random and grid only, as every k-th draw of one `--search-seed`. TPE and DE keep the trial loop and the repeat seeds on one runner per file, because the next proposal needs the full trial score.

The workflow is [`.github/workflows/eval.yml`](.github/workflows/eval.yml). [`.github/workflows/dashboard-tests.yml`](.github/workflows/dashboard-tests.yml) runs the dashboard Python tests and JavaScript syntax checks on pushes and pull requests. The eval workflow checks out this repo, `sdo`, `mtree`, and the private dataset repo [`sdo-data`](https://github.com/5imonk/sdo-data) (the local folder stays `../data`). When the scenario names `external/…`, each shard runs `python3 providers/fetch.py` with only the providers those paths need (`skab` for `external/skab/*.arff`) in that checkout before the eval binary. A fine-grained PAT in the Actions secret `DATA_TOKEN` needs read access to those private repos. Each shard stops itself after 330 minutes, writes `shard.json` with `status` `ok`, `timeout`, or `error`, and uploads that tree even when the eval exits non-zero. The merge job still runs after a failed shard and records missing or incomplete shard ids in `parallel.json`. It does not run when the workflow is cancelled. Finished runs come back with `scripts/pull_ci.sh <run-id>` into `out/remote/<run-id>/`. The merge writes the scenario name into that tree. The dashboard shows `CI <run_id>` under the Report or Experiment select. A remote experiment appears under that scenario name when it is known.

`#pareo` is remote only. It takes one `--file` from the dataset catalog, two objective columns with `max` or `min` (`objectives[0]` is the tie-break preference; default `h_ami` max and `elapsed_s` min). Objectives may be quality KPIs, `elapsed_s`, `ts`, or the hyperparameter columns `target_sampling_rate` and `k` from `summary.csv`. Choosing `k` or `rate` sets sense `min`. A hyperparameter objective must also be a search parameter; otherwise play rejects the scenario. The form also takes a search space of fixed, list, or range rows, and the study fields. A log chip on a float range writes `log_range`; on an integer range it writes `log_int`; default `log_base` is 2. `--compute-ts` stays false unless an objective needs `ts`. Play writes a Pareo v2 one-shot scenario to the sibling checkout `../pareo/ci/scenarios/<name>.json`: `__EVAL_BINARY__`, `--data-dir __DATA_DIR__`, `--flat-summary`, `--no-viz`, `--seed {seed}`, `--n-repeats 1`, `repeat_rows=per_seed`, `repeat_aggregation.source=pareo`, and no `eval.invocation`. The study seed is the start of the common seed block (`eval.seed_base`); n-repeats is the number of seed subprocesses per trial (`eval.n_repeats`). Quality objectives aggregate by penalized median with parameter 0.0 and `elapsed_s` by mean, matching the old summary semantics. Fixed hyperparameters sit in `space.specs` as `role: fixed`. The scenario writes `sampler` (`lhs` default, or `sobol`, `nsga2`, `auto`) and `sampler_threshold` (default 32). Optional `pareto.epsilon_auto` calibrates epsilon from archive spread with defaults factor 0.25 and min-trials 5; manual `pareto.epsilon` stays the fallback. The Commands dialog starts the Auto-Chain with round 0: GitHub Actions dispatches the next round after a successful merge until `stop_recommended` is true. Each round stays its own workflow run with a parallel shard matrix. A manual resume after an abort uses `round_index` and `prior_workflow_run_id`; a single round adds `-f auto_chain=false`. Switching a study from a legacy `source=eval` archive needs a new `scenario_slug` or a new `out/`, because `eval_identity` changes. Results still come back with `scripts/pull_ci.sh` from [`5imonk/pareo`](https://github.com/5imonk/pareo). Play only writes the scenario file. A remote scenario with `external/…` needs `python3 providers/fetch.py` in the local data tree first, so that cut exists for the catalog. The Pareo workflow `pareo-round.yml` fetches the same cuts in CI. The dashboard does not call `gh` and does not fetch. A missing Pareo checkout is an error; the file is not written under `sdo-eval/ci`.

`#trial` sets the eval flags and starts `cargo run --release` when the place is local. A local start forwards `--sample-repair` and `--initial-points` from the form. `#random` fixes the draw to random (uniform or Sobol). `#optimizer` offers TPE and DE. The Stop group holds patience, plateau, and repeat-prune: prune is on by default and skips leftover KPI repeats of a weak trial after `repeat-prune-after` seeds. An experiment toggle on those two pages compares arms and then shows the same optimizer choice. Several datasets in one start share `experiments/exp-<n>/`. `--n-experiments` (default 1) repeats the validation search and the test step; repetition `r` uses `--search-seed + r` and model seeds from `--seed + r * --n-repeats`, and with more than one repetition each copy is `run-<r>/` under the dataset. Random and TPE use a core of `k`, `x`, `t`, `chi`, `zeta`, `rho`, `rate` (fixed or a range) and optional `neutral`, `max w`, `e` under More; float ranges can be log-scaled. `--score-offset` drops the first points from ARI / NMI / purity on every run. Scatter defaults to **on** for a single file and **off** when a target has multiple ARFFs (override with the checkbox / `--viz` / `--no-viz`). The form remembers each start mode separately for Local and Remote in `out/.form-state.json` (gitignored `out/`): parameters, datasets, scenario name, and shard counts. Switching Clustering | Outliers on the same page keeps the other task's parameters. Each Evaluation mode can also save a named preset of the current page (parameters, Clustering/Outlier memory, datasets; Remote also scenario and shards) under `out/.presets/<mode>/`. The Preset select lists only presets of that mode and loads the chosen one, including Local or Remote as saved. After a load the name stays in the select. Save writes that name after an overwrite confirmation; if no name is loaded, a dialog asks for it. New clears only the loaded name and leaves the form, so the next Save asks for a new name. Delete removes the loaded preset after confirmation. The session file `out/.form-state.json` still restores the last visit, including the loaded preset name. `#settings` stores the data and report directories in `.dashboard.json`. The path fields are full width, and Browse lists folders through the local server.

**Outliers** (`--task outlier`) runs SDOstream without clustering. The same four start pages hide χ, ζ, `e`, and the cluster baselines. The ranking default becomes `outlier-roc-auc` (`outlier-ap` is the other choice). Reports land under `sdostream/` for a search and keep `task` and `algorithm` on `summary.csv`. Cluster scores stay empty. The scatter colors the score and marks ground-truth `−1`; it has no observers. Later score baselines register like the cluster baselines, under the outlier task.

`#searchspace` reads `search.csv` / `search_detail.csv`. Dataset, Algorithm, Mode, and Place (`local` / `remote`) filter Search and Vergleich. Those fields name dataset, algorithm, mode, and local or remote. A search with several evaluated files shows a File select to the right of Search (and of Vergleich): random and grid keep `all files` as the mean across the glob, TPE and DE list one file at a time. The file count sits under File. Kennzahlen in Evaluation follow the algorithm of the chosen search. A second search is drawn in the same chart only when the section allows it: score distribution and parameter-versus-score share a chart for the same dataset, importance and the correlation views share one when the algorithm matches, and runtime-versus-parameter shares one for the same dataset. Continuous parameters are bucketed for the runtime table on the search scale (log when that parameter is in `log-scale`). Parameter importance is ordinary least squares on the top score fraction, drawn as horizontal bars scaled so the largest `|β|` in each series is 1. `#experiments` keeps score KPIs on their own aggregator; runtime is a second box plot and median table and is not passed through penalized-median, CVaR, or the score number format. A third section shows how many trials each file's search took to find its winner (`trials_to_best` on `validation.csv`): a box plot and a median with spread, one series per arm. Runs of the same file stay in that file. Older validations without the column contribute one search per run, labeled by the optimizer. Tables and charts group by the dataset path and can be filtered by folder or dataset. A one-line summary states the search, the trial budget, the stop, the validation split, and the repeat count. The start command sits in a collapsed block at the bottom. Datasets from one start stay one experiment. Searches and experiments can be archived or deleted from the report picker.

Each report folder keeps **search** artifacts at the root (`search.*`) and **all full eval runs** under `trials/`: single runs as `trials/trial-e1`, … and search materializations as `trials/trial-<n>/`. `.active-trial` points at the active id (`e3` or `59`). New single runs append the next `eN` (no archive dialog). Overwriting a search archives or removes `search.*` and numeric `trial-<n>` folders but keeps `trial-e*`. `#results` lists single runs above the search table, sorted by the ranking metric; choosing a column keeps that sort, and the star does not clear it. The Report select in `#results`, `#searchspace`, and Visualization names dataset, algorithm, mode, and local or remote; a CI run id sits under the field. Place filters local and remote like Dataset, Algorithm, and Mode. `#experiments` shows the remote scenario name when it is known. On `#results`, Report sits on the row under Dataset, Algorithm, Mode, and Place. A report with several evaluated files shows a File select to the right of Report in `#results` and `#searchspace`, with the file count under File. Random, grid, and a single evaluation keep the same trial on every file; `all files` is the mean across the glob, and one file scores that ARFF from `search_detail.csv` or `summary.csv`. A TPE or DE search with `--glob` writes one trial series per file; those views then show one file at a time. The KPI blocks, the charts, and the columns are the favorite KPIs of that task: an sdostream report has no clustering block. Visualization uses the same favorite KPI blocks and the same Clustering or Outlier visibility. The star activates a finished trial folder (or runs it into `trials/`).

## Expected data

Numeric ARFF: `@data` then comma-separated floats, **last column = class**. A column named `time` or `timestamp` is the clock passed to SDOstream and SDOstream-clust; it is not a feature and is not min-max scaled. Without that column, timestamps are `1, 2, …, n`. With `--reverse-warmup` and no clock, the reversed pass uses `1 … n` and the forward pass continues at `n+1 … 2n`. With a clock, the reverse pass mirrors the same gaps and the forward pass continues after the warmup. After load, each remaining feature column is min-max scaled to `[0, 1]` (constant columns become `0.5`) so points sit in the same box as the random unit-square observer init. Source ARFF files are not rewritten. `T` and `--target-sampling-rate` use the unit of that clock (seconds when the cut stores seconds).

Typical layout under `--data-dir`:

- `synthetic/{moving,nonstat,sequential}_{clean,normal}/*.arff`
- `example/`, `real/`
- `external/` after `python3 providers/fetch.py` in the data tree (`covertype`, `insects`, `sensor`, Munich, SKAB, Rialto, Powersupply, GECCO, SMD)
- `*_normal`: class `-1` is treated as **noise** and dropped from ARI / NMI / purity (`n_noise_true` in the summary).
- `*_clean`: no noise labels.

## Reports (`--out-dir`)

Plots and summaries are stored under `--out-dir` plus a path derived from the inputs. Open **`index.html`** in that folder.

- `--file file/path/filename.arff` → `--out-dir/file/path/filename/`
- `--glob 'file/path/*.arff'` → `--out-dir/file/path/` (one folder for the family)

| File | Content |
|------|---------|
| `index.html` | Summary table plus per-dataset plots and scatter player |
| `summary.csv` | One row per ARFF, including hyperparameters (`target_sampling_rate`, `neutral_ratio`, `max_weight`, `batch_mode`, …). `--flat-summary` also copies this file to `--out-dir/summary.csv` |
| `summary.md` | Same metrics as a Markdown table plus hyperparameter header |
| `{stem}_hist.svg` | Histogram of predicted cluster labels |
| `{stem}_clusters.svg` | Cumulative unique predicted labels vs. stream index |
| `{stem}_scores.svg` | Outlier score over the stream (subsampled) |
| `{stem}_predictions.csv` | Only with `--write-predictions`: `index,y_true,y_pred,score` |
| `{stem}_scatter.html` | Stream scatter: ground truth vs predicted, all feature axes, one JSON block per field (skipped with `--no-viz`, multi-file default, or `--search`) |
| `trials/trial-<n>/` | Optional per-trial eval under an active search (GUI **Lauf starten**) |

### Metrics

Computed on points with **true class ≠ −1**:

| Column | Meaning |
|--------|---------|
| `ari` | Adjusted Rand Index (sklearn-style) |
| `nmi` | Normalized mutual information (arithmetic mean of entropies) |
| `purity` | Majority-class fraction per predicted cluster |
| `homogeneity`, `completeness`, `v_measure` | sklearn-style. V-measure is the harmonic mean and the rankable one (`--metric v-measure`) |
| `macro_f1` | Macro-F1 after mapping each predicted cluster to its majority true class |
| `ami` | Adjusted mutual information, arithmetic normalisation (`--metric ami`) |
| `cmm` | Point-level Cluster Mapping Measure. Weight halves every `--cmm-horizon` points (default 1000; `0` is uniform). Noise and unassigned predictions are never correct. This is not the micro-cluster CMM from MOA |
| `h_*` | Mean of the same scores over tumbling blocks of `--horizon` points (default 1000; `0` is one block). A short remainder is kept from two points. `horizon.csv` on a single run or a materialized trial lists each block |
| `ts` | Temporal Silhouette of the predicted labels (internal; unassigned points dropped). Window `--ts-window` (100), neighbors `--ts-neighbors` (1000), arrival weight `--ts-sigma` (1). Skip with `--compute-ts false` (then `--metric ts` is invalid outside an experiment). In an experiment, validation computes TS only when the validation metric is `ts`; the test step uses `--compute-ts` |
| `n_eval` | Points used after dropping true noise |
| `n_pred_clusters` / `n_true_clusters` | Unique labels on those points |
| `n_unassigned` | Predicted `UNASSIGNED_LABEL` (−1) from the model |
| `window_*` | ARI, NMI, and purity on the **last `--window` rows** (default 1000; `--window 0` disables) |
| `outlier_p_at_k` | Precision among the top `k` scores, `k` = number of finite noise labels |
| `outlier_tpr_at_fpr` | Highest true-positive rate whose false-positive rate is ≤ `--outlier-fpr` (default 0.01) |

High purity with low ARI usually means over-clustering (many predicted IDs inside each true class).

## Hyperparameters

Defaults match a first clustering pass, not a paper grid search.

| Flag | Default | Role |
|------|---------|------|
| `--k` | 100 | Observer count |
| `--x` | 5 | Neighbours for fit / score / labelling |
| `--t` | 250 | Memory length `T` (fading), in the stream clock: row index, or the `time`/`timestamp` column when the file has one |
| `--chi` | 0.15 | Graph cutoff `χ`: proportion of `k` in `(0, 1]` (resolved as `max(3, ⌊χ·k⌋)`), or absolute integer rank `≥ 3` |
| `--zeta` | 0.5 | Mix `ζ`: `final = ζ · graph_cutoff + (1 − ζ) · median` of the χ-neighbor graph cutoffs |
| `--rho` | 0.1 | Idle-observer fraction |
| `--e` | 3 | Minimum DFS component size for a cluster |
| `--seed` | 0 | RNG (init + sampling) |
| `--target-sampling-rate` | 0.2 | Target samples per time unit |
| `--neutral-ratio` | 1.0 | Sampling density ratio `r` where `w(p) = 1` |
| `--max-weight` | 2.0 | Sampling asymptotic max weight (`w(p) → max_weight`) |
| `--observe-neutral-ratio` | 1.0 | Observe density ratio `r` where `w(o) = 1` |
| `--observe-max-weight` | 2.0 | Observe asymptotic max weight (`w(o) → max_weight`) |
| `--ratio-agg` | `geometric-mean` | Sampling aggregation of neighbor ratios `d / cutoff_x` into `r`: `max`, `min`, `mean`, `median`, `geometric-mean` |
| `--observe-ratio-agg` | `geometric-mean` | Observe aggregation of neighbor ratios `d / cutoff_x` into `r` (same set) |
| `--batch-mode` | `parallel` | Or `incremental` (evaluation and `--search`) |
| `--chunk-size` | 16 | Used with `--batch-mode parallel` |
| `--window` | 1000 | Trailing window for extra metrics **and** the scatter player (last-N points; `--window 0` shows all) |
| `--write-predictions` | off | Per-point CSV |
| `--viz-x` / `--viz-y` | 0 / 1 | Opening feature axes of the scatter player. The player can switch axes afterwards. With one feature, y is the stream index |
| `--no-viz` | off | Skip `{stem}_scatter.html` |
| `--viz` | off | Force scatter when multiple files would default to `--no-viz` |
| `--overwrite` | off | Replace the active search slot (search mode) |
| `--archive` | off | Move the search slot under `out/archive/…` before writing |
| `--trial-out <id>` | next `eN` | Write eval under `trials/trial-<id>/` (`12` or `e3`); sets `.active-trial` |
| `--flat-summary` | off | Also copy the aggregated `summary.csv` to `--out-dir/summary.csv`. Single evaluation of one `--file` only |
| `--weighted-sampling` | `true` | Complementarity weight `w(p)` on sample keys (`true` or `false`) |
| `--weighted-observe` | `false` | Complementarity weight `w(o)` on observe hits (`true` or `false`) |
| `--sample-repair` | `full` | Mid-batch `w(p)` repair: `full`, `candidate`, or `frozen` |
| `--initial-points` | unset | ARFF; the first `k` rows are the initial observers (random counts). A `time` or `timestamp` column sets `t0`, otherwise `t0 = 0`. Coordinates use the eval file's unit-box |
| `--reverse-warmup` | off | Same model: learn the stream reversed first, then forward. ARI/NMI/purity, SVGs, and `predictions.csv` use **forward only**. Scatter embeds both passes; **show warmup** is off by default. Without a clock the reverse pass uses `1 … n` and the forward pass continues at `n+1 … 2n`. With `time` or `timestamp` the reverse pass mirrors those gaps and the forward clock continues after the warmup |

Example: exact incremental learn + predictions dump:

```bash
cargo run --release -- \
  --data-dir ../data \
  --out-dir out \
  --file synthetic/sequential_clean/sequentialdata_clean_1.arff \
  --batch-mode incremental \
  --write-predictions
```

Default `parallel` snapshots queries per chunk; scores/labels can differ from exact stream semantics. `incremental` is one point = one mini-batch.

The scatter player is two canvases (ground truth vs predicted) with Play / Pause, batch step `«` `»` (size = `--chunk-size` in parallel mode, else `1`), fast jump `««` `»»` (5× batch), a speed selector (`0.25×`–`4×`), a stream slider, and **X** / **Y** selects for the two feature axes. Labels use colour plus a cycling marker shape (circle, square, triangle, diamond, plus, ×); noise / unassigned (`-1`) is grey ×. On the **predicted** canvas, stream points are small; **active observers** are large filled circles with a dark outline, **idle observers** are large hollow circles (colour = `hard_label` by default). **colour observers by cluster_of** recolors observers (and the count table) by `cluster_of`; a dark cross marks observers whose `cluster_of` differs from `hard_label`. **show cutoff** (two feature axes only) draws each active observer's final cutoff as an ellipse in data coordinates. Clicking an observer draws that ellipse darker and thicker, even when **show cutoff** is off. Hover an observer for a tooltip; click to pin details in the sidebar (`observer_index`, active/idle, `hard_label`, `cluster_of`, final cutoff, complementarity `r`/`w`, faded `observations`, `obs/age`, raw and normalized L_ω — no coordinates). Stream points are not interactive. Drag to pan, mouse wheel to zoom, Shift+drag to brush-zoom; **Reset view** restores the full bounds. Escape clears the selection (or cancels an in-progress brush). A table beside the canvases lists active/idle observer counts per label at the current slider time. The box stays as tall as the plots and scrolls when more labels appear, so the controls below do not jump. By default it shows the last `--window` points so concept drift stays visible; tick **show all points** to accumulate. The file stores every feature of the stream and of the observers. `--viz-x` and `--viz-y` (defaults 0 and 1) only choose the opening axes. Parallel runs keep one observer snapshot per chunk.

Observer fields: **`hard_label`** is the argmax of historical cluster mass \(L_\omega\) (default colour); **`cluster_of`** is the current DFS-component semantic label after the last fit (may be missing for idle / unassigned observers). **cutoff** is the final radius \(\zeta\cdot\mathrm{graph\_cutoff}+(1-\zeta)\cdot\mathrm{median}\) of the χ-neighbor graph cutoffs used for DFS edges (`None` if idle). **compl r** is the observe-curve aggregation (`--observe-ratio-agg`, default geometric mean) of \(d/\mathrm{cutoff}_x\) over density neighbors (argument of `tanh`); **compl w** is the observe complementarity weight \(w(o)\). **observations** is the faded fit count from the tree; **obs/age** is that count over faded theoretical age (replacement ratio). **Lω** / **Lω̂** are the raw and normalized cluster-observation history.

```bash
cargo run --release -- \
  --data-dir ../data \
  --out-dir out \
  --file example/concept_drift.arff
```

Then open `out/example/concept_drift/index.html` or `concept_drift_scatter.html`.

## One-shot for an external driver

A one-shot run is one invocation, one parameterization, no `--search`, and no `--experiment`. `--n-repeats` only repeats seeds inside that one run. Nested reports stay under `--out-dir/<dataset>/trials/trial-eN/`. `--flat-summary` additionally copies the aggregated `summary.csv` to `--out-dir/summary.csv`, so a driver can read `{out_dir}/summary.csv` without the dataset path.

`--metric` is irrelevant for that reader: it names two columns in `summary.csv`, for example `h_ami` and `h_ari`, or `h_ami` and `elapsed_s`. With `--n-repeats` above 1 the file still has one data row. Quality columns are the median across seeds; `elapsed_s` is the mean. `--repeat-agg` does not rewrite those cells. A driver that trusts this aggregation (`source=eval`) must treat `sense: min` as outside its own sense-aware reducers. `n/a` is not a finite KPI (`ts` is `n/a` when `--compute-ts false`). `--glob` is not part of this contract: `summary.csv` then has one row per ARFF.

When the driver starts the binary with cwd = trial directory, pass an absolute `--data-dir`. `--out-dir {out_dir}` is the trial directory.

Smoke:

```bash
cargo run --release -- \
  --data-dir ../data \
  --out-dir /tmp/sdo-pareo-smoke \
  --file example/smoke1/basedata_clean_1.arff \
  --k 20 --x 3 --t 200 --seed 0 --n-repeats 2 \
  --no-viz --compute-ts false --flat-summary
```

That writes `/tmp/sdo-pareo-smoke/summary.csv` with a header and one data row, and keeps the nested report under `/tmp/sdo-pareo-smoke/example/smoke1/basedata_clean_1/trials/trial-e1/`.

## Hyperparameter search

`--search grid`, `--search random`, or `--search tpe` over `--file` (one ARFF) or `--glob` (a folder/family). No SVGs and no `--write-predictions`. Ranking uses `--metric` (default `ari`; `--task outlier` defaults to `outlier-roc-auc`). Further values: `nmi`, `purity`, `v-measure`, `macro-f1`, `ami`, `cmm`, `ts`, the horizon means `h-ari`, `h-nmi`, `h-purity`, `h-v-measure`, `h-macro-f1`, `h-ami`, `h-cmm`, and the outlier scores `outlier-ap`, `outlier-p-at-k`, `outlier-tpr-at-fpr`, `h-outlier-roc-auc`, `h-outlier-ap`, `h-outlier-p-at-k`, `h-outlier-tpr-at-fpr`. With `--glob` the rank is the **mean** across files (`std` and `n_files` in the CSV).

Without `--search`, `--k` / `--x` / `--t` / `--chi` / `--zeta` / `--rho` / `--target-sampling-rate` / `--neutral-ratio` / `--max-weight` / `--observe-neutral-ratio` / `--observe-max-weight` / `--e` must be a single value. Lists or ranges require `--search`. `--ratio-agg`, `--observe-ratio-agg`, `--weighted-sampling`, `--weighted-observe`, `--sample-repair`, and `--initial-points` are global meta switches (not searched). `--neutral-ratio` and `--max-weight` are the sampling curve; `--observe-neutral-ratio` and `--observe-max-weight` are the observe curve. Each path follows its own flags. `--score-offset` (default `0`) drops that many leading points from ARI / NMI / purity for a normal run and for search; the model still sees them. `--window` stays a separate last-N column. Prefer **relative** `--chi` in `(0, 1]` when searching so χ scales with `k`.

| Spec | Example | Grid | Random | TPE |
|------|---------|------|--------|-----|
| Fixed | `--k 100` | that value | that value | that value |
| List | `--k 50,100` | cartesian product | uniform from the set | categorical |
| Range `lo:hi` | `--k 50:200` | error | inclusive uniform | continuous / int (TPE) |
| Log range | `--t 50:5000 --log-scale t` | error | uniform in `ln` | `FloatParam::log_scale` (TPE) |

`--log-scale` takes a comma list of float parameters that are `lo:hi` ranges with `lo > 0`: `t`, `chi`, `zeta`, `rho`, `target-sampling-rate`, `neutral-ratio`, `max-weight`, `observe-neutral-ratio`, `observe-max-weight`. Integer `k`, `x`, and `e` stay linear.

`tpe` uses multivariate Tree-structured Parzen Estimators ([`optimizer`](https://crates.io/crates/optimizer)) and **maximizes** `--metric`. `de` is differential evolution. After suggesting `k`, `x` is capped to `≤ k`. Invalid combos are skipped (grid), redrawn (random, up to 100 attempts per trial), or failed-and-retried without counting toward the budget (TPE and DE). `--seed` is the model RNG; `--search-seed` (default `0`) seeds random draws / the sampler. `--n-trials` is required for `random`, `tpe`, and `de`, and forbidden for `grid`. It is the maximum number of completed trials and must lie in `1..=10000`. `--search grid` stops when the Cartesian product exceeds 1_000_000 combinations.

TPE and DE can stop earlier. The same flags apply to a standalone search and to the validation search inside `--experiment`. Patience and plateau do not run during the TPE startup (`--tpe-startup`) or the first DE generation (`--de-population`).

- A completed trial at the KPI ceiling stops immediately, including during that burn-in. The ceiling is a property of `--metric` (currently `1` for every ranking metric). A score within `1e-9` of it counts as the ceiling. Repeat aggregation cannot exceed it.
- `--stop-patience N` stops after `N` completed trials with no new best. `--stop-min-delta D` (default `0`) is the gain that counts as an improvement: `score > best + D`.
- `--stop-plateau-window W` and `--stop-plateau-rel R` stop when `(best_now - best_W_ago) / max(|best_W_ago|, 1e-8) < R`. `R = 0.01` is a 1% relative gain. The two flags are set together.
- `--repeat-prune` (default `true`) skips the remaining `--n-repeats` of a TPE or DE trial once at least `--repeat-prune-after` seeds (default `2`) have run and the optimistic bound of `--metric` after `--repeat-agg` cannot beat the current best of that file. `--repeat-prune false` runs every seed. The bound uses the ranking-metric ceiling `1` and a floor (`-1` for ARI, AMI, and TS, otherwise `0`). Missing seeds of a pruned trial are filled with that floor before the same aggregator, so the stored KPI cannot steal the best. `search.csv` adds `repeats_done` and `repeat_pruned`. `search.md` and `search.html` show the same count, with `pruned` when leftover seeds were skipped. `search_detail.csv` keeps only the seeds that ran. The rule is idle while `--n-repeats` is not above `--repeat-prune-after`.

The rule that fires first ends the run, and never after more than `--n-trials` trials. `search.md` records `trials-done`, the stop reason (`budget`, `patience`, `plateau`, or `ceiling`), and the policy. An experiment's `budget.csv` keeps `n_trials` as that maximum and adds `trials_done` (the most trials any one file completed) plus the same stop columns. `validation.csv` and `test.csv` carry the same score columns as `search_detail.csv` (including `v_measure`, `cmm`, horizon means, and outlier P@k / TPR). `validation.csv` adds `trials_to_best`, the trial at which that file's winner was found. One repetition keeps that file next to the arms; further repetitions each get `run-<r>/budget.csv`.

Output under the usual report root (`search.html`, `search.csv`, `search_detail.csv`, `search.md`). Search does not write `index.html`, so a later evaluation in the same folder does not replace the search page. `search.csv` is one row per trial (best first); TPE and DE with `--glob` add a `file` column because each file has its own trial numbers. `#results` then shows one file at a time. Random and grid keep one trial row for the glob; `#results` can still score one file from `search_detail.csv`. `search_detail.csv` is one row per trial × seed × dataset. File paths that contain a comma, quote, or newline are quoted. `winners.csv` is one row per file: the trial with the best `--metric` after the same repeat aggregator as the search. Both include `target_sampling_rate`, `neutral_ratio`, `max_weight`, `observe_neutral_ratio`, `observe_max_weight`, and `e`; Markdown/HTML show the rate as `rate` and the observe curve as `neutral_o` / `max_w_o`. Evaluation summaries (`summary.csv` / `summary.md` / `index.html`) record the same hyperparameters plus `batch_mode`, `weighted_sampling`, `weighted_observe`, `ratio_agg`, `observe_ratio_agg`, and `reverse_warmup`. `--batch-mode` / `--chunk-size` / `--score-offset` / `--ratio-agg` / `--observe-ratio-agg` / `--reverse-warmup` apply to search as well as a single evaluation. The report headers name `score-offset`.

Grid:

```bash
cargo run --release -- \
  --data-dir ../data --out-dir out \
  --glob 'synthetic/sequential_clean/*.arff' \
  --search grid --k 50,100 --x 3,5 --t 100,250 --chi 0.1,0.15,0.2 --zeta 0.3,0.5
```

Random:

```bash
cargo run --release -- \
  --data-dir ../data --out-dir out \
  --file synthetic/sequential_clean/sequentialdata_clean_1.arff \
  --search random --n-trials 40 --search-seed 1 \
  --k 50:200 --x 3:10 --t 50:500 --chi 0.05:0.3 --zeta 0.1:0.9 --rho 0.05:0.3 \
  --neutral-ratio 0.5:2 --max-weight 1.5:4
```

TPE (same specs as random):

```bash
cargo run --release -- \
  --data-dir ../data --out-dir out \
  --file synthetic/sequential_clean/sequentialdata_clean_1.arff \
  --search tpe --n-trials 40 --search-seed 1 \
  --k 50:200 --x 3:10 --t 50:500 --chi 0.05:0.3 --zeta 0.1:0.9 --rho 0.05:0.3 \
  --neutral-ratio 0.5:2 --max-weight 1.5:4
```

[`scripts/run_synthetic.sh`](scripts/run_synthetic.sh) forwards extra flags, including `--search`.

## Source

- CLI: [`src/`](src/)
- Library: path `../sdo` or `git = "https://github.com/5imonk/sdo.git"`
