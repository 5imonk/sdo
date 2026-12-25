# APP.md — What this app can do

Overview for new tasks. Flag tables, defaults, and examples: [README.md](README.md). Working rules: [AGENTS.md](AGENTS.md). Technical semantics (SDOstreamclust, metrics, parameters): the thesis in `../sdo/thesis/thesis.tex`. The library itself lives in `../sdo`, not here.

This document describes the **current state**. When capabilities, run kinds, views, or report artifacts change, update it **in the same session** (see AGENTS.md, "Keep the docs current").

## Purpose

One binary, `sdostream-clust-eval`, evaluates stream clustering and pure outlier detection on numeric ARFF files and writes reports under `out/` (gitignored). The path mirrors the dataset.

The default algorithm is **SDOstream-clust** (path dependency `../sdo`). `--task outlier` starts **SDOstream** without clustering and ranks `outlier-roc-auc` by default. The same CLI can instead score the baselines **DBSTREAM**, **DenStream**, and **CluStream** for clustering (`--baseline`). The app does not train the models as a library and does not change the library API.

Input: `@data` with comma-separated floats, last column = class. A column named `time` or `timestamp` is the clock for SDOstream and SDOstream-clust and is not a feature. Without that column the index is `1 … n`. After load, each remaining feature column is min-max scaled to `[0, 1]`. Class `−1` counts as noise and drops out of ARI, NMI, and purity. Cuts under `external/` come from the data tree (`providers/fetch.py`); the dashboard lists them when that folder exists.

## Three run kinds

The same CLI, distinguished by flags:

1. **Single evaluation** (no `--search` and no `--experiment`). One `--file` or one `--glob` over a family. Fixed hyperparameters. Writes a summary, SVG plots, and optionally the scatter player. `--flat-summary` is the one-shot contract for an external driver: one `--file`, no search, and an extra copy of the aggregated `summary.csv` at `--out-dir/summary.csv`. Nested reports stay under the dataset path.
2. **Hyperparameter search** (`--search grid|random|tpe|de`). Lists and ranges are allowed only here. No SVGs, no prediction CSV, no scatter. Ranking uses `--metric` (default `ari`); for a glob, the mean over the files. `--n-trials` lies in `1..=10000`. A grid stops above 1_000_000 combinations. TPE and DE stop before `--n-trials` once the KPI reaches its upper bound (currently 1 for every ranking metric), and optionally by patience or plateau. With `--n-repeats` above `--repeat-prune-after` (default 2), they skip the remaining repeats of a trial once the optimistic n-repeat KPI cannot beat the current best; `--repeat-prune false` turns that off. A pruned trial keeps a pessimistic KPI: missing seeds are filled with the metric floor. `search.csv` records `repeats_done` and `repeat_pruned`.
3. **Experiment** (`--experiment`). Compares arms (SDO and/or baselines) on one dataset: search budget, seeds, aggregators (including penalized-median, CVaR). `--n-experiments` repeats the validation search and the test with shifted search and model seeds (`run-<r>/` once there is more than one run). Artifacts live in their own experiment folder (`budget.csv`, seed tables), not in the search slot of a single run.

Shell loops: `scripts/run_synthetic.sh` (every family under `synthetic/`) and `scripts/run_example_real.sh` (`example/`, `real/`, and `external/`). Extra flags are forwarded. Outlier cuts under `external/` need `--task outlier`.

## What a run measures and writes

External scores on points whose true class is not `−1`: **ARI**, **NMI**, **purity**, **homogeneity**, **completeness**, **V-measure**, **macro-F1**, **AMI**, plus **temporal silhouette** (can be turned off). **Point-level CMM** uses every point, with noise and unassigned predictions counted wrong and a half-life `--cmm-horizon` (default 1000). **Horizon means** (`h_*`) average the same scores over tumbling blocks of `--horizon` (default 1000); a single run also writes `horizon.csv`. The last `--window` rows still add ARI/NMI/purity only. `--score-offset` drops the first points from these scores; the model still sees them. Outlier ranking adds **precision at the true outlier count** and **TPR at `--outlier-fpr`** (default 0.01) next to ROC-AUC and average precision.

| Artifact | When |
|----------|------|
| `summary.csv`, `summary.md`, `index.html` | Single evaluation |
| `--out-dir/summary.csv` | Single evaluation with `--flat-summary` (copy of the aggregated one-file `summary.csv`) |
| `{stem}_hist.svg`, `_clusters.svg`, `_scores.svg` | Single evaluation |
| `{stem}_predictions.csv` | only `--write-predictions` |
| `{stem}_scatter.html` | a single file, unless `--no-viz` / search |
| `search.csv`, `search_detail.csv`, `search.md`, `search.html`, `winners.csv` | search; stays when a later eval runs. `search.csv` is one row per trial, including `repeats_done` and `repeat_pruned`; `search_detail.csv` is one row per trial × seed × file; `winners.csv` is the best trial of each file |
| `trials/trial-<n>/` or `trials/trial-eN/` | materialized runs; `.active-trial` points at the active slot |
| `validation.csv`, `test.csv`, `budget.csv` | experiment; seed rows include the dashboard KPI columns |

Scatter (SDO observer pipeline only): two canvases (ground truth vs prediction), play/pause, window, observers (active/idle, `hard_label`, `cluster_of`, cutoff ellipse, complementarity). The label table beside the plots keeps the plot height and scrolls. The player stores every feature and lets X/Y pick the two axes; `--viz-x` / `--viz-y` are the opening axes. Parallel runs keep one observer snapshot per chunk. The HTML holds one JSON block per field so a large run still parses in the browser.

## Dashboard

Static dashboard, English, no npm. Server: `python3 scripts/viz_server.py` → `http://127.0.0.1:8766/viz/`. One run at a time. Controls: [DESIGN.md](DESIGN.md). Form state in `out/.form-state.json`, per start mode and per Local/Remote, including the loaded preset name. Named presets of the current Evaluation page live in `out/.presets/<mode>/` and load only on that mode. The preset bar sits under the Evaluation header on Local and on Remote: a Preset select loads the chosen name, and New, Save, and Delete sit beside it. Remote keeps Scenario, Commands, and shards on a separate bar below. Clustering | Outlier sits beside the Evaluation panel heading. Algorithms follows that choice: Outlier offers only sdostream, Clustering every algorithm except sdostream. The other modes are chips in the title row. Pareo is a fifth Evaluation chip: remote only, one file, two objectives, and a Pareo scenario as the artifact.

| View | Task |
|------|------|
| `#trial` | Single evaluation: set flags, start locally, or save a GitHub draft (`gh` commands to copy). Preset select plus New, Save, and Delete for this mode |
| `#random` | Parameter analysis (`--search random`). Preset select plus New, Save, and Delete for this mode |
| `#optimizer` | Hyperparameter search with TPE or DE. Preset select plus New, Save, and Delete for this mode |
| `#experiment` | Start an experiment: validation, test, and arms. Preset select plus New, Save, and Delete for this mode |
| `#pareo` | Pareo study: one ARFF, two objectives with max/min, search space, and study fields. Objectives may be quality KPIs, `elapsed_s`, `ts`, or the hyperparameter columns `target_sampling_rate` and `k`. A hyperparameter objective must also be a search parameter. The scenario declares the shard sampler and threshold, Pareo-owned per-seed trials (`repeat_rows=per_seed`, `{seed}`, `source=pareo`, per-objective aggregation), and optional archive-spread `pareto.epsilon_auto` beside manual epsilon. Remote only. Play writes `../pareo/ci/scenarios/<name>.json` and shows copyable commands for `5imonk/pareo`. No local `cargo run` and no `gh` from the dashboard. Preset select plus New, Save, and Delete for this mode |
| `#results` | Single runs and search trials. The list and the search chart stay sorted by the ranking metric; the star does not clear that sort. Dataset, Algorithm, Mode, and Place (`local` / `remote`) sit on the first filter row. Report sits on the next row under those four filters. The Report field names dataset, algorithm, mode, and local or remote; a CI run id sits under the field. A report with several evaluated files shows a File select to the right of Report: `all files` keeps the mean across the glob for random, grid, and a single evaluation; one file scores that ARFF. The file count sits under File. TPE and DE list one file at a time. KPI blocks and columns are the favorite KPIs and follow Clustering or Outlier. Search rows show `repeats_done`, and `pruned` when remaining repeats were skipped. Archive, restore, or delete a search |
| `#experiments` | KPI table, runtime, and the distribution of trials until the winner. The Experiment select shows the scenario name of a remote run when that name is known, otherwise `exp-<n>`; the CI run id sits under the field. Folder and dataset filter the tables and charts. Repeats of one run stay in the file. Datasets from one start stay one experiment. Archive, restore, or delete an experiment |
| `#searchspace` | `search.csv`: importance, runtime, comparison by dataset or algorithm. Search and Vergleich use the same Dataset, Algorithm, Mode, and Place filters and the same field labels as Runs. A multi-file search shows the same File select as Runs, separately for Search and Vergleich, with the file count under File. Kennzahlen follow the algorithm of the chosen search |
| `#viz` | Scatter player of a finished trial. The Report select uses the same labels and Place filter as Runs. KPI blocks are the favorite KPIs and follow Clustering or Outlier, same as `#results`. |
| `#settings` | Paths for data and reports. KPI favorites are their own section: a star per Clustering KPI (at most 5) and per Outlier KPI (at most 3) |

The navigation has four links: Evaluation, Reports, Visualization, Settings. The hashes above stay as modes of those four surfaces.

A new flag, a new metric, or a new scatter field must hit the CLI, the run, the report, **and** the view that displays the value. The couplings are in [AGENTS.md](AGENTS.md).
