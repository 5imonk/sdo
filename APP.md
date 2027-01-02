# APP.md — What this app can do

Overview for new tasks. Flag tables, defaults, and examples: [README.md](README.md). Working rules: [AGENTS.md](AGENTS.md). Target contract, KPI definitions, and UI pictures: [docs/README.md](docs/README.md). Technical semantics (SDOstreamclust, metrics, parameters): the thesis in `../sdo/thesis/thesis.tex`. The library itself lives in `../sdo`, not here.

This document describes the **current state**. When capabilities, run kinds, views, or report artifacts change, update it **in the same session** (see AGENTS.md, "Keep the docs current"). The pages under `docs/` are the contract.

## Purpose

One binary, `sdostream-clust-eval`, evaluates stream clustering and pure outlier detection on numeric ARFF files and writes reports under `out/` (gitignored). A run is an id under `out/runs/`, a search under `out/searches/`, and an experiment under `out/experiments/`.

The default algorithm is **SDOstream-clust** (path dependency `../sdo`). `--task outlier` starts **SDOstream** without clustering and ranks `outlier-roc-auc` by default. The same CLI can instead score the baselines **DBSTREAM**, **DenStream**, and **CluStream** for clustering (`--baseline`). The app does not train the models as a library and does not change the library API.

The binary and the dashboard are free software under `LGPL-3.0-only`. See [LICENSE](LICENSE) and [NOTICE](NOTICE).

Input: `@data` with comma-separated floats, last column = class. A column named `time` or `timestamp` is the clock for SDOstream and SDOstream-clust and is not a feature. Without that column the index is `1 … n`. After load, each remaining feature column is min-max scaled to `[0, 1]`. Score point sets and label roles: [docs/protocol.md](docs/protocol.md). Cuts under `external/` come from the data tree (`providers/fetch.py`); the dashboard lists them when that folder exists. Remote CI maps those paths through `providers/manifest.toml` of the checked-out data tree and fetches only the providers the scenario needs.

## Three run kinds

The same CLI, distinguished by flags:

1. **Single evaluation** (no `--search` and no `--experiment`). One `--file` or one `--glob` over a family. Fixed hyperparameters. Writes a summary, SVG plots, and optionally the scatter player. `--flat-summary` is the one-shot contract for an external driver: one `--file`, no search, and an extra copy of the aggregated `summary.csv` at `--out-dir/summary.csv`. The nested run stays under `out/runs/<run-id>/`.
2. **Hyperparameter search** (`--search grid|random|tpe|de`). Lists and ranges are allowed only here. No SVGs, no prediction CSV, no scatter. Ranking uses `--metric` (default `ari`); for a glob, the mean over the files. `--n-trials` lies in `1..=10000`. A grid stops above 1_000_000 combinations. TPE and DE stop before `--n-trials` once the KPI reaches its upper bound (currently 1 for every ranking metric), and optionally by patience or plateau. With `--n-repeats` above `--repeat-prune-after` (default 2), they skip the remaining repeats of a trial once the optimistic n-repeat KPI cannot beat the current best; `--repeat-prune false` turns that off. A pruned trial keeps a pessimistic KPI: missing seeds are filled with the metric floor. `search.csv` records `repeats_done` and `repeat_pruned`.
3. **Experiment** (`--experiment`). Compares arms (SDO and/or baselines) on one dataset: search budget, seeds, and the repeat aggregator from [docs/aggregation.md](docs/aggregation.md). `--n-experiments` repeats the validation search and the test with shifted search and model seeds (`run-<r>/` once there is more than one run). Artifacts live in their own experiment folder (`budget.csv`, seed tables), not in the search slot of a single run.

Shell loops: `scripts/run_synthetic.sh` (every family under `synthetic/`) and `scripts/run_example_real.sh` (`example/`, `real/`, and `external/`). Extra flags are forwarded. Outlier cuts under `external/` need `--task outlier`: SKAB, GECCO including the ffill cut, SMD, PSM, SMAP, MSL, and CalIt2 including the calendar cut.

## What a run measures and writes

Scores, point sets, and score parameters: [docs/kpis/clustering.md](docs/kpis/clustering.md) and [docs/kpis/outlier.md](docs/kpis/outlier.md). Repeat and ratio operators: [docs/aggregation.md](docs/aggregation.md). A single run writes `horizon.csv`. The last `--window` rows of the scored suffix write the task scores. The summary follows `--repeat-agg`.

| Artifact | When |
|----------|------|
| `run.json`, `scores.csv`, `repeats.csv`, `horizon.csv` | Single evaluation under `out/runs/<run-id>/` |
| `summary.csv`, `summary.md`, `index.html` | Single evaluation; `summary.csv` stays the one-shot file |
| `--out-dir/summary.csv` | Single evaluation with `--flat-summary` (copy of the aggregated one-file `summary.csv`) |
| `{stem}_hist.svg`, `_clusters.svg`, `_scores.svg` | Single evaluation |
| `{stem}_predictions.csv` | Clustering with `--write-predictions`. An outlier run writes the score stream for the reports |
| `{stem}_scatter.html` | a single file, unless `--no-viz` / search |
| `search.json`, `trials.csv`, `search.csv`, `search_detail.csv`, `search.md`, `search.html`, `winners.csv` | search under `out/searches/<search-id>/`. A trial points at a run id |
| `experiment.json`, `validation.csv`, `test.csv`, `budget.csv` | experiment under `out/experiments/<experiment-id>/` |

Scatter (SDO pipeline): two canvases (ground truth vs prediction), play/pause, window. Clustering shows observers (active/idle, `hard_label`, `cluster_of`, cutoff ellipse, complementarity) and a label table that keeps the plot height and scrolls. Outlier colors the score and marks ground-truth `−1`, without observers. The player stores every feature and lets X/Y pick the two axes; `--viz-x` / `--viz-y` are the opening axes. Parallel runs keep one observer snapshot per chunk. The HTML holds one JSON block per field so a large run still parses in the browser. A trial without a scatter file stays empty on Visualization.

## Dashboard

Static dashboard, English, no npm. Server: `python3 scripts/viz_server.py` → `http://127.0.0.1:8766/viz/`. One run at a time. Controls: [DESIGN.md](DESIGN.md). Form state in `out/.form-state.json`, per start mode and per Local/Remote, including the loaded run and algorithm configuration names. Named run configurations of the current Evaluation page live in `out/.presets/run/<mode>/` and load only on that mode. Named algorithm configurations live in `out/.presets/algo/<algorithm>/` and load on every Evaluation page that shows that algorithm. The Run bar sits under the Evaluation header on Local and on Remote. The Algorithm bar sits in the Parameters panel of that algorithm, including each selected algorithm on Experiment. Each select loads the chosen name, and New, Save, and Delete sit beside it. A run configuration holds place, datasets, protocol, search space, and remote fields. An algorithm configuration holds only the fixed ParamEditor values and switches. Loading an algorithm configuration does not change place. Older mixed files under `out/.presets/<mode>/` still load and split into those two parts. Remote keeps Scenario, Commands, and shards on a separate bar below the Run bar. A remote run needs `ci/scenarios/<name>.json` on `eval/standalone` and the ARFF files from `sdo-data`. Dispatch checks that the scenario is on the remote branch. Clustering | Outlier sits beside the Evaluation panel heading. Algorithms follows that choice: Outlier offers only sdostream, Clustering every algorithm except sdostream. The other modes are chips in the title row. Pareo is a fifth Evaluation chip: remote only, one file, two objectives, and a Pareo scenario as the artifact. Without a token, Play writes the scenario and Commands stays copy-paste. With a token and the dispatch switch, Play asks for confirmation and may call `gh` only after the scenario is on the Pareo branch and that scenario has no running chain.

| View | Task |
|------|------|
| `#trial` | Single evaluation: set flags, start locally, or write a GitHub scenario. A page without stored form state starts from the Settings seed, repeats, place, and default ranking metric. Without a token, Commands stays copy-paste. With a token and the dispatch switch, Play asks for confirmation and may call `gh` after the scenario is on the remote branch. Run bar for this mode; Algorithm bar in Parameters |
| `#random` | Parameter analysis (`--search random`). A page without stored form state starts from the Settings seed, repeats, place, and default ranking metric. Run bar for this mode; Algorithm bar in Parameters |
| `#optimizer` | Hyperparameter search with TPE, DE, or Grid. Grid hides n-trials. A page without stored form state starts from the Settings seed, repeats, place, and default ranking metric. Run bar for this mode; Algorithm bar in Parameters |
| `#experiment` | Start an experiment: validation, test, and arms. A page without stored form state starts from the Settings seed, repeats, and place. The ranking default stays `ts`. Run bar for this mode; Algorithm bar in each Parameters panel |
| `#pareo` | Pareo study: one ARFF, two objectives with max/min, search space, and study fields. A page without stored study fields starts from the Settings seed and repeats. Objectives may be quality KPIs, `elapsed_s`, `ts`, or the hyperparameter columns `target_sampling_rate` and `k`. A hyperparameter objective must also be a search parameter. The scenario declares the shard sampler and threshold, Pareo-owned per-seed trials (`repeat_rows=per_seed`, `{seed}`, `source=pareo`, per-objective aggregation), and optional archive-spread `pareto.epsilon_auto` beside manual epsilon. Remote only. Play writes `../pareo/ci/scenarios/<name>.json` and shows copyable commands for `5imonk/pareo`. Commands does not dispatch. With a token and the dispatch switch, Play asks for confirmation and may call `gh` only after that scenario is committed and pushed and no chain for it is running. No local `cargo run`. Run bar for this mode; Algorithm bar in Parameters |
| `#results` | How good this run was: score table, horizon, parameters, protocol. The report list shows searches and designated single runs. A search keeps a foldable trial list; the star opens that trial. Open Visualization of a trial without scatter replays the stored hyperparameters. The KPI strip shows Cluster / Label, Run, and Outlier when the run scored both. The best-trial chart lives on Search space. Dataset, Algorithm, Task, and Place filter the catalog. File `all files` keeps the mean across the glob. The horizon uses one chosen KPI. Settings chart default opens Horizon or the score charts first. Archive, restore, and delete cover searches and designated single runs. Append trials stays on a random search. |
| `#experiments` | KPI table, runtime, and the distribution of trials until the winner. The Experiment select shows the scenario name of a remote run when that name is known, otherwise `exp-<n>`; the CI run id sits under the field. Folder and dataset filter the tables and charts. KPI, aggregator, phase, and file tree apply to the box plot and the table together. The KPI list follows the experiment task. Repeats of one run stay in the file. Datasets from one start stay one experiment. Archive, restore, or delete an experiment |
| `#searchspace` | Why the search space had a winner: shared mask, best-trial chart, histogram, parameter-score scatter, two-axis scatter, trial table. Search and Compare use the same filters as Runs. A comparison keeps the same KPI on both searches. A clustering search that scored outliers can pick an outlier favorite as the KPI. |
| `#pareo-report` | Reports chip for a study pulled with `scripts/pull_pareo.sh` into `out/pareo/<run-id>/`: hypervolume, exact front, ε-front, archive, stop, regions. The front-point select sits under the front. The archive table folds. A front point fills Trial from `params_json` as the sdostream-c algorithm configuration. Place, datasets, and seeds stay on Trial. A trial opens its evaluation run only when that trial folder still holds `run.json`. A GitHub pull is the lean study state without seed reports, so a CI trial stays on the study view. |
| `#viz` | Scatter film of a finished trial. Filters match Runs, including Task and File. Clustering shows observers and the cutoff. Outlier colors the score and marks ground-truth `−1`, without observers. Favorite KPIs come from that trial's score table. Trials without a scatter stay in the list and leave the player empty. The parameter line shows `horizon` as the block length. |
| `#settings` | Settings, Workplace: data, reports, Pareo checkout, and eval binary. Save writes those paths. |
| `#settings-defaults` | Settings, Defaults: ranking metric per task, seed, repeats, and place. A fresh Evaluation form without stored page state reads those values. |
| `#settings-display` | Settings, Display: chart default, log dock, archive default, and KPI favorites. Stars save on click. Reports opens Horizon or the score charts from the chart default. |
| `#settings-remote` | Settings, Remote: repos, default branch, token, and dispatch. Save without a new token keeps the stored token. The token is returned only as set or unset. |
| `#settings-catalog` | Settings, Catalog: search and arm catalog. Save catalog writes that offer. The catalog can only narrow the schema. |

The navigation has four links: Evaluation, Reports, Visualization, Settings. The hashes above stay as modes of those four surfaces. The nav also shows the copyright, `LGPL-3.0-only`, and a link to `/LICENSE`.

The Evaluation forms use DatasetPicker, ParamEditor, and the add list. The target pictures are in [docs/ui/](docs/ui/README.md).

A new flag, a new metric, or a new scatter field must hit the CLI, the run, the report, **and** the view that displays the value. The couplings are in [AGENTS.md](AGENTS.md).
