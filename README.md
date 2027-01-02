# SDOstream-clust evaluation

Rust CLI that evaluates [`SdoStreamClust`](https://github.com/5imonk/sdo) on ARFF stream datasets and writes a static report (tables + SVG plots). This orphan branch contains **only** the eval tooling; the library lives in the main `sdo` tree (GitHub or a local sibling checkout).

This page describes the current binary. The target contract, including KPI definitions and UI pictures, is [docs/README.md](docs/README.md).

Datasets live **outside** this tree (default `../data` next to `sdo-eval/`). Generated reports go under `out/` (gitignored). A single evaluation writes `out/runs/<run-id>/`. A search writes `out/searches/<search-id>/`. An experiment writes `out/experiments/<experiment-id>/`.

`--print-schema` prints the parameter schema the dashboard reads. `--report-id` reuses one catalog id, including across CI shards.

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

[`scripts/run_synthetic.sh`](scripts/run_synthetic.sh) loops over every immediate subdirectory of `../data/synthetic/` and runs `--glob 'synthetic/<folder>/*.arff'` with `--no-viz`. Each start writes a catalog id under `out/runs/` or `out/searches/`. Override paths with `DATA_DIR` / `OUT_DIR`. Extra flags are passed through (use the binary with `--viz` if you need scatter).

```bash
./scripts/run_synthetic.sh
DATA_DIR=/path/to/data OUT_DIR=out ./scripts/run_synthetic.sh --k 80 --t 200
```

This can take a while (eight families × ~20 ARFFs).

### Example, real, and external datasets

[`scripts/run_example_real.sh`](scripts/run_example_real.sh) covers `../data/example`, `../data/real`, and `../data/external`. Loose `.arff` files are run with `--file`. Immediate subfolders with ARFFs use `--glob`, same as synthetic. Each start writes a catalog id. Cuts under `external/` are built by `python3 providers/fetch.py` in the data tree; they are not in git. SKAB, GECCO including the ffill cut, SMD, PSM, SMAP, MSL, and CalIt2 including the calendar cut need `--task outlier`.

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

The navigation has four pages: Evaluation, Reports, Visualization, and Settings. Under those links the nav shows the copyright, `LGPL-3.0-only`, and a link to `/LICENSE`. `#trial`, `#random`, `#optimizer`, `#experiment`, and `#pareo` are modes of Evaluation, chosen with chips beside the title. `#results`, `#experiments`, `#searchspace`, and `#pareo-report` are modes of Reports. Visualization has one mode, Observer. Settings chips are Workplace, Defaults, Display, Remote, and Catalog. `#settings` opens Workplace. KPI favorites sit on Display: star up to five Clustering KPIs and three Outlier KPIs. Reports and Visualization show those favorites. Evaluation chooses **Local** or **Remote** to the left of play and stop. Clustering or Outlier is a chip beside the Evaluation heading. Algorithms is a panel after Datasets: Outlier offers only sdostream, Clustering every algorithm except sdostream. DatasetPicker is collapsed until opened. ParamEditor holds the fixed algorithm values and switches, grouped by topic. A searched dimension stays grey there. Search, analysis, and Pareo use the add list; a new search starts with the core offer. Remove keeps that dimension fixed until it is added again. Experiment shows one ParamEditor and one add list per algorithm, plus the factor list. `#optimizer` offers TPE, DE, and Grid. A search computes only the ranking KPI during each trial and the other KPIs after the group finishes. Remote shows the scenario name and shard counts; the start control stays the play button and, with Remote selected, writes a draft. Without a token, Commands stays copy-paste. With a token and the dispatch switch, play asks for confirmation and may call `gh` only after the scenario file is on the remote branch. A second play click while that start is running is ignored. Shard counts are capped by the number of files, trials, repeats, experiment arms, or experiment repetitions. Experiment repetitions default to one shard each, capped at 60. A search ranks the mean across the chosen files, for Grid, Random, TPE, and DE. A trial is invalid if any chosen file fails. `winners.csv` is still the best trial per file. The best search trial is written to `.active-trial`.

Local starts `cargo run --release` as before. A remote start writes `ci/scenarios/<name>.json` in this checkout. The play button asks whether to draw fresh seeds, then stores the form state. Without dispatch it shows copyable `git add` / `commit` / `push` plus `gh workflow run eval.yml --ref eval/standalone` for the current branch. Dispatch refuses the start when that file is missing on the remote or differs from the local copy. **Commands** shows the same snippet without rewriting the file. The Run bar under the Evaluation header saves and loads the run configuration on Local and on Remote. The Algorithm bar in the Parameters panel saves and loads the fixed values of that algorithm. Remote keeps Scenario, Commands, and shards on the bar below the Run bar. Shard counts split files, repeats, experiment arms, and experiment repetitions (`--n-experiments`). If that product times the number of datasets exceeds 256, play shows a warning and does not write the scenario file. Trial shards apply to random and grid only, as every k-th draw of one `--search-seed`. TPE and DE keep the trial loop and the repeat seeds on one runner, because the next proposal needs the full trial score across the chosen files.

The workflow is [`.github/workflows/eval.yml`](.github/workflows/eval.yml). Dispatch it with `--ref eval/standalone`. `main` only registers the workflow name. [`.github/workflows/dashboard-tests.yml`](.github/workflows/dashboard-tests.yml) runs the dashboard Python tests, the CI prepare and matrix smokes, and JavaScript syntax checks on pushes and pull requests. The eval workflow checks out this repo, `sdo`, `mtree`, and the private dataset repo [`sdo-data`](https://github.com/5imonk/sdo-data) (the local folder stays `../data`). A missing `ci/scenarios/<name>.json` on the dispatch ref fails `prepare` with a clear error. `prepare` builds only the job matrix. `prepare-data` checks out `sdo-data` once, maps each `external/…` path through `providers/manifest.toml` of that checkout, expands `--file`, `--glob`, and folder targets, and when the scenario names `external/…` fetches only the providers those paths need (`skab` for `external/skab/*.arff`). It then checks that the ARFF files exist and uploads the cuts as `eval-data-<data_sha>`. Each shard checks out `sdo-data` again, downloads that artifact when needed, and does not fetch providers itself. A fine-grained PAT in the Actions secret `DATA_TOKEN` needs read access to those private repos. Each shard stops itself after 330 minutes, writes `shard.json` with `status` `ok`, `timeout`, or `error`, and uploads that tree even when the eval exits non-zero. The merge job still runs after a failed shard and records missing or incomplete shard ids in `parallel.json`. It does not run when the workflow is cancelled. Finished runs come back with `scripts/pull_ci.sh <run-id>` into the catalog with place `remote`. The merge writes the scenario name into that tree. The dashboard shows `CI <run_id>` under the Report or Experiment select. A remote experiment appears under that scenario name when it is known.

`#pareo` is remote only. It takes one `--file` from the dataset catalog, two objective columns with `max` or `min` (`objectives[0]` is the tie-break preference; default `h_ami` max and `elapsed_s` min). Objectives may be quality KPIs, `elapsed_s`, `ts`, or the hyperparameter columns `target_sampling_rate` and `k` from `summary.csv`. Choosing `k` or `rate` sets sense `min`. A hyperparameter objective must also be a search parameter; otherwise play rejects the scenario. The add list holds the search space. Ranges need `lo < hi`. A log chip on a float range writes `log_range`; on an integer range it writes `log_int`; default `log_base` is 2. `--compute-ts` stays false unless an objective needs `ts`. Play writes a Pareo v2 one-shot scenario to the sibling checkout `../pareo/ci/scenarios/<name>.json`: `__EVAL_BINARY__`, `--data-dir __DATA_DIR__`, `--flat-summary`, `--no-viz`, `--seed {seed}`, `--n-repeats 1`, `repeat_rows=per_seed`, `repeat_aggregation.source=pareo`, trial switches in `eval.args` including `weighted-observe`, and no `eval.invocation`. The study seed is the start of the common seed block (`eval.seed_base`); n-repeats is the number of seed subprocesses per trial (`eval.n_repeats`). Quality objectives aggregate by penalized median with parameter 0.0 and `elapsed_s` by mean. Fixed hyperparameters sit in `space.specs` as `role: fixed`. The scenario writes `sampler` (`lhs` default, or `sobol`, `nsga2`, `auto`) and `sampler_threshold` (default 32). Optional `pareto.epsilon_auto` calibrates epsilon from archive spread with defaults factor 0.25 and min-trials 5; manual `pareto.epsilon` stays the fallback. The Commands dialog starts the Auto-Chain with round 0: GitHub Actions dispatches the next round after a successful merge until `stop_recommended` is true. Each round stays its own workflow run with a parallel shard matrix. A manual resume after an abort uses `round_index` and `prior_workflow_run_id`; a single round adds `-f auto_chain=false`. Switching a study from a legacy `source=eval` archive needs a new `scenario_slug` or a new `out/`, because `eval_identity` changes. Results come back with `scripts/pull_pareo.sh <run-id>` in this checkout, from [`5imonk/pareo`](https://github.com/5imonk/pareo). The pull writes `out/pareo/<run-id>/` and Reports, Pareo reads that folder. The pull is the lean study state (`trials.csv`, `shard_meta.json`, `global/*`, and `round-<k>/` CSV/JSON); seed reports under `trial-<t>/seed-<s>/` stay on the runner. A remote scenario with `external/…` needs `python3 providers/fetch.py` in the local data tree first, so that cut exists for the catalog. The Pareo workflow `pareo-round.yml` fetches the same cuts in CI. Without a token, play only writes the scenario file. Play checks the scenario name, the file, and the objectives before a dispatch dialog. With a token and dispatch on, play asks before it starts round 0. Commands does not dispatch. A missing Pareo checkout is an error; the file is not written under `sdo-eval/ci`. `#pareo-report` reads a pulled study.

`#trial` sets the eval flags and starts `cargo run --release` when the place is local. A local start forwards `--sample-repair`, `--initial-points`, `--horizon`, `--cmm-horizon`, and `--outlier-fpr` from the form. The same flags go into a remote scenario. `#random` fixes the draw to random (uniform or Sobol). `#optimizer` offers TPE, DE, and Grid. Grid hides `n-trials` and runs the product of the lists. A log chip on an integer or float range writes `--log-scale`. Ranges need `lo < hi`. A new range starts from the catalog range or the default search range, not from `lo == hi`. The Stop group holds patience, plateau, and repeat-prune: prune is on by default and skips leftover KPI repeats of a weak trial after `repeat-prune-after` seeds. Experiment is its own Evaluation chip. Several datasets in one start share `out/experiments/<experiment-id>/`. `--n-experiments` (default 1) repeats the validation search and the test step; repetition `r` uses `--search-seed + r` and model seeds from `--seed + r * --n-repeats`, and with more than one repetition each copy is `run-<r>/` under the experiment. `--score-offset` drops the first points from every task score. Scatter defaults to **on** for a single file and **off** when a target has multiple ARFFs (override with the checkbox / `--viz` / `--no-viz`). A page without stored form state starts from the Settings seed, repeats, place, and default ranking metric. The form remembers each start mode separately for Local and Remote in `out/.form-state.json` (gitignored `out/`): parameters, datasets, scenario name, and shard counts. Switching Clustering | Outliers on the same page keeps the other task's parameters. Each Evaluation mode can save a named **run** configuration of the current page (place, datasets, protocol, search space, optimizer or study fields, Clustering/Outlier memory of those run fields; Remote also scenario and shards) under `out/.presets/run/<mode>/`. The Run select lists only run configurations of that mode. Loading a run configuration may switch Local or Remote as saved and leaves the fixed algorithm values. Each algorithm can save a named **algorithm** configuration of the fixed ParamEditor values and switches under `out/.presets/algo/<algorithm>/`. The Algorithm select in that algorithm's Parameters panel lists those configurations on every Evaluation page that shows the algorithm, including Trial after a search or a Pareo study. Experiment shows one such bar in each selected algorithm's Parameters panel. Loading an algorithm configuration sets the matching task and algorithm and does not change place, datasets, protocol, or search space. After a load the name stays in the matching select. Save writes that name after an overwrite confirmation; if no name is loaded, a dialog asks for it. New clears only the loaded name and leaves the form, so the next Save asks for a new name. Delete removes the loaded configuration after confirmation. Older mixed files under `out/.presets/<mode>/` still load from the Run select and split into the run part and the algorithm part. The session file `out/.form-state.json` still restores the last visit, including the loaded run and algorithm names. Settings stores paths, the Pareo checkout, run defaults, KPI favorites, the search and arm catalog, the GitHub token, and the dispatch switch in `.dashboard.json` (mode `0600`). Each chip saves its own fields. Reports opens Horizon or the score charts from the Display chart default. The data path must exist. The report path is created if missing. A filled Pareo checkout must be a directory, and a filled eval binary must be a file. Empty Pareo checkout and eval binary keep `../pareo` and `cargo run --release`. Save without a new token keeps the stored token. GET returns `token_set`, not the token. The path fields are full width, and Browse lists folders through the local server. The log dock sits at the bottom: drag the height, keep the scroll, copy, clear, download.

**Outliers** (`--task outlier`) runs SDOstream without clustering. The same start pages hide χ, ζ, `e`, CMM half-life, and the cluster baselines. Window stays visible because the outlier window scores use it. The ranking default becomes `outlier-roc-auc` (`outlier-ap` is the other choice). Reports keep `task` and `algorithm` on `summary.csv`. Cluster scores stay empty. Visualization colors the score and marks ground-truth `−1`; it has no observers. Later score baselines register like the cluster baselines, under the outlier task.

`#results` answers how good this run was. The report list shows searches and designated single runs, not the materialized trials of a search. A search keeps a foldable trial list; the star sets the active trial. Open Visualization of a trial without scatter replays the stored hyperparameters of that trial. The KPI strip shows Cluster / Label, Run, and Outlier when SDOstream-clust scored outliers. `#searchspace` reads the trial table and `search_detail.csv`, shares one mask for KPI, aggregator, top fraction, and max rate, and draws a two-parameter scatter instead of parallel coordinates. A clustering search that scored outliers can analyze an outlier favorite as the KPI. Dataset, Algorithm, Task, and Place (`local` / `remote`) filter the catalog. The horizon chart follows one chosen KPI. Archive, restore, and delete work on searches and designated single runs. Append trials stays on a random search. A search with several evaluated files shows a File select: `all files` is the mean across the glob. `#experiments` keeps score KPIs on their own aggregator; the box plot and the table both follow that aggregator. Runtime is a second box plot and median table. The KPI list follows the experiment task. `#pareo-report` shows hypervolume, the exact archive front, the study ε-front, archive, stop, and regions. The front-point select sits under the front. The archive table folds. A front point fills Trial from `params_json` as the sdostream-c algorithm configuration. Place, datasets, protocol, and seeds stay on the Trial form. A trial opens its run id only when that folder still holds `run.json`. A GitHub pull has no seed reports, so a CI trial stays on the study view.

A run lives under `out/runs/<run-id>/` with `run.json`, `scores.csv`, `repeats.csv`, and `horizon.csv`. A search lives under `out/searches/<search-id>/`. Materialized trials point at run ids. The catalog lists searches and designated single runs. Remote pulls enter the same catalog with place `remote`; the merge writes one trial row per parameterization. The star on a search trial sets `.active-trial`. KPI favorites keep their own stars on Settings, Display.

## Expected data

Numeric ARFF: `@data` then comma-separated floats, **last column = class**. A column named `time` or `timestamp` is the clock passed to SDOstream and SDOstream-clust; it is not a feature and is not min-max scaled. Without that column, timestamps are `1, 2, …, n`. With `--reverse-warmup` and no clock, the reversed pass uses `1 … n` and the forward pass continues at `n+1 … 2n`. With a clock, the reverse pass mirrors the same gaps and the forward pass continues after the warmup. After load, each remaining feature column is min-max scaled to `[0, 1]` (constant columns become `0.5`) so points sit in the same box as the random unit-square observer init. Source ARFF files are not rewritten. `T` and `--target-sampling-rate` use the unit of that clock (seconds when the cut stores seconds).

Typical layout under `--data-dir`:

- `synthetic/{moving,nonstat,sequential}_{clean,normal}/*.arff`
- `example/`, `real/`
- `external/` after `python3 providers/fetch.py` in the data tree (`covertype` and `covertype_cluster`, `insects`, `sensor` and `sensor_clean`, Munich and the hour-cycle cut, SKAB, Rialto, Powersupply, GECCO and the ffill cut, SMD, PSM, SMAP, MSL, CalIt2 and the calendar cut)
- `*_normal`: class `-1` is treated as **noise** and dropped from ARI / NMI / purity (`n_noise_true` in the summary).
- `*_clean`: no noise labels.

## Reports (`--out-dir`)

A single evaluation writes `out/runs/<run-id>/`. A search writes `out/searches/<search-id>/` and materializes each trial as `out/runs/<search-id>-<trial>/`. An experiment writes `out/experiments/<experiment-id>/`; each arm points at a search run and a test run. Open **`index.html`** in the run folder.

| File | Content |
|------|---------|
| `run.json`, `scores.csv`, `repeats.csv`, `horizon.csv` | Catalog files of one run |
| `index.html` | Summary table plus per-dataset plots and scatter player |
| `summary.csv` | One row per ARFF, including hyperparameters (`target_sampling_rate`, `neutral_ratio`, `max_weight`, `batch_mode`, …). `--flat-summary` also copies this file to `--out-dir/summary.csv` |
| `summary.md` | Same metrics as a Markdown table plus hyperparameter header |
| `{stem}_hist.svg` | Histogram of predicted cluster labels |
| `{stem}_clusters.svg` | Cumulative unique predicted labels vs. stream index |
| `{stem}_scores.svg` | Outlier score over the stream (subsampled) |
| `{stem}_predictions.csv` | Clustering with `--write-predictions`: `index,y_true,y_pred,score`. An outlier run writes `index,y_true,score` for the reports |
| `{stem}_scatter.html` | Stream scatter: ground truth vs predicted, all feature axes, one JSON block per field (skipped with `--no-viz`, multi-file default, or `--search`) |
| `search.json`, `trials.csv` | Search catalog; each trial names a run id |

### Metrics

Definitions, point sets, rankability, and score parameters: [docs/kpis/clustering.md](docs/kpis/clustering.md) and [docs/kpis/outlier.md](docs/kpis/outlier.md). Repeat and ratio operators: [docs/aggregation.md](docs/aggregation.md).

Current columns: `ari`, `nmi`, `purity`, `homogeneity`, `completeness`, `v_measure`, `macro_f1`, `ami`, `cmm`, `ts`, the matching `h_*` means, `n_eval`, `n_pred_clusters`, `n_true_clusters`, `n_unassigned`, `window_ari`, `window_nmi`, `window_purity`, `window_v_measure`, `window_macro_f1`, `window_ami`, `window_cmm`, `window_ts`, `outlier_roc_auc`, `outlier_ap`, `outlier_p_at_k`, `outlier_tpr_at_fpr`, the `h_outlier_*` means, and the outlier window columns. A single run writes `horizon.csv`. The report tables show the `--repeat-agg` figure.

The last `--window` rows of the scored suffix write the task scores, including `window_v_measure` and the outlier window columns. The one-shot `summary.csv` follows `--repeat-agg`.

## Hyperparameters

Parameter meaning, dependencies, and the baseline fields: [docs/algorithms/](docs/algorithms/sdostream-c.md). Defaults match a first clustering pass, not a paper grid search.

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
| `--ratio-agg` | `geometric-mean` | Sampling aggregation of neighbor ratios. Operators: [docs/aggregation.md](docs/aggregation.md) |
| `--observe-ratio-agg` | `geometric-mean` | Observe aggregation of neighbor ratios. Same operators |
| `--batch-mode` | `parallel` | Or `incremental` (evaluation and `--search`) |
| `--chunk-size` | 16 | Used with `--batch-mode parallel` |
| `--window` | 1000 | Trailing window for extra metrics **and** the scatter player (last-N points; `--window 0` shows all) |
| `--horizon` | 1000 | Tumbling block length for every horizon mean (`h-*`). `0` scores the whole slice as one block |
| `--cmm-horizon` | 1000 | Half-life, in points, of the point-level CMM. `0` gives every point the same weight |
| `--outlier-fpr` | 0.01 | False-positive rate at which TPR@FPR is read |
| `--write-predictions` | off | Per-point CSV. An outlier run writes the score stream even without this flag |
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

The scatter player is two canvases (ground truth vs predicted) with Play / Stop, batch step `«` `»` (size = `--chunk-size` in parallel mode, else `1`), fast jump `««` `»»` (5× batch), a speed selector (`0.25×`–`4×`), a stream slider, and **X** / **Y** selects for the two feature axes. Newly written scatter files name those controls. The Visualization parameter line shows `horizon` as the block length. An outlier run uses the same film: predicted points are colored by score, and a cross marks ground-truth `−1`. There are no observers. Labels use colour plus a cycling marker shape (circle, square, triangle, diamond, plus, ×); noise / unassigned (`-1`) is grey ×. On the **predicted** canvas of a clustering run, stream points are small; **active observers** are large filled circles with a dark outline, **idle observers** are large hollow circles (colour = `hard_label` by default). **colour observers by cluster_of** recolors observers (and the count table) by `cluster_of`; a dark cross marks observers whose `cluster_of` differs from `hard_label`. **show cutoff** (two feature axes only) draws each active observer's final cutoff as an ellipse in data coordinates. Clicking an observer draws that ellipse darker and thicker, even when **show cutoff** is off. Hover an observer for a tooltip; click to pin details in the sidebar (`observer_index`, active/idle, `hard_label`, `cluster_of`, final cutoff, complementarity `r`/`w`, faded `observations`, `obs/age`, raw and normalized L_ω — no coordinates). Stream points are not interactive. Drag to pan, mouse wheel to zoom, Shift+drag to brush-zoom; **Reset view** restores the full bounds. Escape clears the selection (or cancels an in-progress brush). A table beside the canvases lists active/idle observer counts per label at the current slider time. The box stays as tall as the plots and scrolls when more labels appear, so the controls below do not jump. By default it shows the last `--window` points so concept drift stays visible; tick **show all points** to accumulate. The file stores every feature of the stream and of the observers. `--viz-x` and `--viz-y` (defaults 0 and 1) only choose the opening axes. Parallel runs keep one observer snapshot per chunk.

Observer fields: **`hard_label`** is the argmax of historical cluster mass \(L_\omega\) (default colour); **`cluster_of`** is the current DFS-component semantic label after the last fit (may be missing for idle / unassigned observers). **cutoff** is the final radius \(\zeta\cdot\mathrm{graph\_cutoff}+(1-\zeta)\cdot\mathrm{median}\) of the χ-neighbor graph cutoffs used for DFS edges (`None` if idle). **compl r** is the observe-curve aggregation (`--observe-ratio-agg`, default geometric mean) of \(d/\mathrm{cutoff}_x\) over density neighbors (argument of `tanh`); **compl w** is the observe complementarity weight \(w(o)\). **observations** is the faded fit count from the tree; **obs/age** is that count over faded theoretical age (replacement ratio). **Lω** / **Lω̂** are the raw and normalized cluster-observation history.

```bash
cargo run --release -- \
  --data-dir ../data \
  --out-dir out \
  --file example/concept_drift.arff
```

Then open the printed `out/runs/<run-id>/index.html`.

## One-shot for an external driver

A one-shot run is one invocation, one parameterization, no `--search`, and no `--experiment`. `--n-repeats` only repeats seeds inside that one run. The nested report stays under `--out-dir/runs/<run-id>/`. `--flat-summary` additionally copies the aggregated `summary.csv` to `--out-dir/summary.csv`, so a driver can read `{out_dir}/summary.csv` without the run id.

`--metric` is irrelevant for that reader: it names two columns in `summary.csv`, for example `h_ami` and `h_ari`, or `h_ami` and `elapsed_s`. With `--n-repeats` above 1 the file still has one data row. Quality columns and `elapsed_s` follow `--repeat-agg`; see [docs/protocol.md](docs/protocol.md). A driver that trusts this aggregation (`source=eval`) must treat `sense: min` as outside its own sense-aware reducers. `n/a` is not a finite KPI (`ts` is `n/a` when `--compute-ts false`). `--glob` is not part of this contract: `summary.csv` then has one row per ARFF.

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

That writes `/tmp/sdo-pareo-smoke/summary.csv` with a header and one data row, and keeps the nested report under `/tmp/sdo-pareo-smoke/runs/<run-id>/`.

## Hyperparameter search

`--search grid`, `--search random`, or `--search tpe` over `--file` (one ARFF) or `--glob` (a folder/family). No SVGs and no `--write-predictions`. Ranking uses `--metric` (default `ari`; `--task outlier` defaults to `outlier-roc-auc`). Further values: `nmi`, `purity`, `v-measure`, `macro-f1`, `ami`, `cmm`, `ts`, the horizon means `h-ari`, `h-nmi`, `h-purity`, `h-v-measure`, `h-macro-f1`, `h-ami`, `h-cmm`, and the outlier scores `outlier-ap`, `outlier-p-at-k`, `outlier-tpr-at-fpr`, `h-outlier-roc-auc`, `h-outlier-ap`, `h-outlier-p-at-k`, `h-outlier-tpr-at-fpr`. With `--glob` the rank is the **mean** across files (`std` and `n_files` in the CSV).

Without `--search`, `--k` / `--x` / `--t` / `--chi` / `--zeta` / `--rho` / `--target-sampling-rate` / `--neutral-ratio` / `--max-weight` / `--observe-neutral-ratio` / `--observe-max-weight` / `--e` must be a single value. Lists or ranges require `--search`. `--ratio-agg`, `--observe-ratio-agg`, `--weighted-sampling`, `--weighted-observe`, `--sample-repair`, and `--initial-points` are global meta switches (not searched). `--neutral-ratio` and `--max-weight` are the sampling curve; `--observe-neutral-ratio` and `--observe-max-weight` are the observe curve. Each path follows its own flags. `--score-offset` (default `0`) drops that many leading points from ARI / NMI / purity for a normal run and for search; the model still sees them. `--window` stays a separate last-N column. Prefer **relative** `--chi` in `(0, 1]` when searching so χ scales with `k`.

| Spec | Example | Grid | Random | TPE |
|------|---------|------|--------|-----|
| Fixed | `--k 100` | that value | that value | that value |
| List | `--k 50,100` | cartesian product | uniform from the set | categorical |
| Range `lo:hi` | `--k 50:200` | error | inclusive uniform | continuous / int (TPE) |
| Log range | `--t 50:5000 --log-scale t` | error | uniform in `ln` | `FloatParam::log_scale` (TPE) |
| Integer log range | `--k 20:200 --log-scale k` | error | log-uniform, then rounded | `IntParam::log_scale` (TPE, DE, Sobol) |

`--log-scale` takes a comma list of `lo:hi` ranges. Floats need `lo > 0`: `t`, `chi`, `zeta`, `rho`, `target-sampling-rate`, `neutral-ratio`, `max-weight`, `observe-neutral-ratio`, `observe-max-weight`, `outlier-ref-ratio`, and baseline floats. Integers need `lo >= 1`: `k`, `x`, `e`, and baseline integers. Random, Sobol, TPE, and DE draw log-uniform and round integers onto the allowed values. Grid stays a list.

`tpe` uses multivariate Tree-structured Parzen Estimators ([`optimizer`](https://crates.io/crates/optimizer)) and **maximizes** `--metric`. `de` is differential evolution. After suggesting `k`, `x` is capped to `≤ k`. Invalid combos are skipped (grid), redrawn (random, up to 100 attempts per trial), or failed-and-retried without counting toward the budget (TPE and DE). `--seed` is the model RNG; `--search-seed` (default `0`) seeds random draws / the sampler. `--n-trials` is required for `random`, `tpe`, and `de`, and forbidden for `grid`. It is the maximum number of completed trials and must lie in `1..=10000`. `--search grid` stops when the Cartesian product exceeds 1_000_000 combinations.

TPE and DE can stop earlier. The same flags apply to a standalone search and to the validation search inside `--experiment`. Patience and plateau do not run during the TPE startup (`--tpe-startup`) or the first DE generation (`--de-population`).

- A completed trial at the KPI ceiling stops immediately, including during that burn-in. The ceiling is a property of `--metric` (currently `1` for every ranking metric). A score within `1e-9` of it counts as the ceiling. Repeat aggregation cannot exceed it.
- `--stop-patience N` stops after `N` completed trials with no new best. `--stop-min-delta D` (default `0`) is the gain that counts as an improvement: `score > best + D`.
- `--stop-plateau-window W` and `--stop-plateau-rel R` stop when `(best_now - best_W_ago) / max(|best_W_ago|, 1e-8) < R`. `R = 0.01` is a 1% relative gain. The two flags are set together.
- `--repeat-prune` (default `true`) skips the remaining `--n-repeats` of a TPE or DE trial once at least `--repeat-prune-after` seeds (default `2`) have run and the optimistic bound of `--metric` after `--repeat-agg` cannot beat the current best of that file. `--repeat-prune false` runs every seed. The bound uses the ranking-metric ceiling `1` and a floor (`-1` for ARI, AMI, and TS, otherwise `0`). Missing seeds of a pruned trial are filled with that floor before the same aggregator, so the stored KPI cannot steal the best. `search.csv` adds `repeats_done` and `repeat_pruned`. `search.md` and `search.html` show the same count, with `pruned` when leftover seeds were skipped. `search_detail.csv` keeps only the seeds that ran. The rule is idle while `--n-repeats` is not above `--repeat-prune-after`.

The rule that fires first ends the run, and never after more than `--n-trials` trials. `search.md` records `trials-done`, the stop reason (`budget`, `patience`, `plateau`, or `ceiling`), and the policy. An experiment's `budget.csv` keeps `n_trials` as that maximum and adds `trials_done` (the most trials any one file completed) plus the same stop columns. `validation.csv` and `test.csv` carry the same score columns as `search_detail.csv` (including `v_measure`, `cmm`, horizon means, and outlier P@k / TPR). `validation.csv` adds `trials_to_best`, the trial at which that file's winner was found. One repetition keeps that file next to the arms; further repetitions each get `run-<r>/budget.csv`.

Output under `out/searches/<search-id>/` (`search.json`, `trials.csv`, `search.html`, `search.csv`, `search_detail.csv`, `search.md`). Search does not write `index.html`. `search.csv` is one row per trial (best first). The rank is the mean across the chosen files. `#results` can still score one file from `search_detail.csv`. `search_detail.csv` is one row per trial × seed × dataset. File paths that contain a comma, quote, or newline are quoted. `winners.csv` is one row per file: the trial with the best `--metric` after the same repeat aggregator as the search. Both include `target_sampling_rate`, `neutral_ratio`, `max_weight`, `observe_neutral_ratio`, `observe_max_weight`, and `e`; Markdown/HTML show the rate as `rate` and the observe curve as `neutral_o` / `max_w_o`. Evaluation summaries (`summary.csv` / `summary.md` / `index.html`) record the same hyperparameters plus `batch_mode`, `weighted_sampling`, `weighted_observe`, `ratio_agg`, `observe_ratio_agg`, and `reverse_warmup`. `--batch-mode` / `--chunk-size` / `--score-offset` / `--ratio-agg` / `--observe-ratio-agg` / `--reverse-warmup` apply to search as well as a single evaluation. The report headers name `score-offset` and the protocol.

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

## License

This tree is free software under the GNU Lesser General Public License, version 3 only (`LGPL-3.0-only`). The license text is [LICENSE](LICENSE). The GNU General Public License version 3, which the LGPL incorporates, is [COPYING](COPYING). Copyright and origin are in [NOTICE](NOTICE).

The library crates in [`5imonk/sdo`](https://github.com/5imonk/sdo) and [`mtree`](https://github.com/5imonk/mtree) use the same license. `mtree` grew out of the dSalmon M-Tree ([CN-TU/dSalmon](https://github.com/CN-TU/dSalmon), LGPL-3.0). There is no warranty.

## Source

- CLI: [`src/`](src/)
- Library: path `../sdo` or `git = "https://github.com/5imonk/sdo.git"`
