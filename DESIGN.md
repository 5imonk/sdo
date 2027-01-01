# DESIGN.md — Dashboard controls

Inventory of the controls that exist, not a stylesheet. The source of truth is `viz/css/dashboard.css` and `viz/js/`. What the app can do is in [APP.md](APP.md). The target behavior of each surface is in [docs/ui/](docs/ui/README.md).

A new control or a later redesign is recorded here first. The code follows this table. New behavior uses the controls that already exist; it does not add a parallel layout or a second visual language. The star stays only for KPI favorites. Search, Pareo, and experiment use the add list.

| Element | Purpose | Where it sits |
|---------|---------|----------------|
| `nav` with `nav-link` | The four areas Evaluation, Reports, Visualization, Settings. A task does not get a fifth area. | `viz/index.html` |
| `license-note` | Copyright, `LGPL-3.0-only`, no warranty, and a link to `/LICENSE`. Not a fifth nav area. | Bottom of `nav` in `viz/index.html` |
| `view-header`, `title-row`, `h2`, `header-actions` | Page title, mode chips beside it, start and stop on the right. | Every view |
| `chip`, `place-chip` | A few mutually exclusive modes. | Mode chips in the title row, including Pareo beside Trial, Analysis, Search, and Experiment; log/list on search fields |
| `primary icon-btn`, `danger icon-btn` | The one primary action and the cancel. | Start and stop. Local/Remote sits in `header-actions`, to the left of those buttons. Pareo has no Local place and no stop: play writes the scenario and opens Commands. With a token and dispatch on, play asks before it may call `gh`. Commands does not dispatch. |
| `icon-quiet` | A side action that does not leave the page. | Star (active trial), archive, eye; New, Save, and Delete on the preset bar |
| `control` with a label | One parameter: text, number, or select. | Start forms, filters. Not paths. |
| two KPI `select`s with a `max`/`min` chip | The two Pareo objectives. The first select is the tie-break preference. Each has its own sense. Choices are quality columns, `elapsed_s`, `ts` when computed, and the hyperparameter columns `k` and `target_sampling_rate`. Choosing `k` or `rate` sets sense `min`. A hyperparameter objective must also be a search parameter. | Pareo start form, after the dataset |
| study `control` fields | Pareo study: slug, seed base and seed count per trial, regions, trials per shard, timing, manual and optional auto Pareto epsilon, sampler and threshold, stop. Seed and n-repeats feed Pareo's per-seed subprocesses; quality objectives aggregate by penalized median and `elapsed_s` by mean. Sampler is `lhs`, `sobol`, `nsga2`, or `auto`; auto epsilon is off by default and reveals factor, min-trials, and optional max when on. | Pareo start form, after the search space |
| preset bar of `control` fields | One Preset select lists the named parameterizations of the current Evaluation mode and loads the chosen one. New, Save, and Delete sit beside it as `icon-quiet`. Save asks for a name when none is loaded. New clears only the loaded name. | Below the Evaluation header, all Evaluation modes, Local and Remote. Pareo uses the same bar. |
| remote bar of `control` fields | Scenario, Commands, and shards for a GitHub start. | Below the preset bar, Remote only. Pareo shows Scenario and Commands and leaves the eval shards out. |
| `path-row` | A directory path, wide enough to read, with Browse. | Settings |
| `button.star` | Favorite one KPI. A favorite group stops at its cap and keeps at least one. | KPI favorites in Settings |
| `radio-row` | A small fixed choice. | on/off, sampling, batch, algorithm, repeat-prune |
| `select` in a `control` | A choice with too many options for a radio row. | Ranking metric; Place (`all` / `local` / `remote`) beside Dataset, Algorithm, and Task on Runs, Search space, and Visualization. The horizon on Runs has its own KPI select. Search space keeps one mask for KPI, aggregator, top fraction, and max rate. On Runs, Report sits on the next row under those four filters; File sits to the right of Report when the report has several evaluated files. Search space keeps File to the right of Search or Vergleich. Random, grid, and a single evaluation also offer `all files` (the mean across the glob). TPE and DE rank the mean across chosen files. When one file is selected, every method scores that file. |
| `details` / `summary` | A collapsed group. Hide fields that do not belong to the task instead of building a second group beside it. The trial list on Runs uses the same fold and starts open. | Stream, scores, experiment, Runs trial list |
| `summary.with-choice` | Chips directly beside the heading text. | Task, search, stream, outlier score, complementarity, KPI |
| `dataset-picker` | Collapsed, only the current choice. Expanded, groups `real`, `synthetic`, `example`, and `external` fold, then families. A filter narrows the rows. The list scrolls in a fixed height. Evaluation may select a folder. Pareo selects one file. | Start forms |
| `param-editor` | Modal for fixed algorithm values and switches, grouped by topic. Search dimensions stay visible and grey. Redundant fields stay visible and grey, with the reason. The start form shows a short parameter line and opens this modal. One editor per algorithm. Protocol stays on the start form. | Trial, Analysis, Search, Experiment, Pareo |
| `add-list` | Chosen search dimensions, Pareo dimensions, or experiment factors. Add is `+`, Remove is a trash icon. Range, list, log, or arm levels sit on that row. Log applies to integer and float ranges. Remove makes it fixed again. A new search starts with the core offer. | Analysis, Search, Experiment, Pareo |
| `spec-row` | Search space of one added parameter: list or range. A log chip on a range writes a log-scaled interval, including integer ranges. Grid accepts lists. | Inside the add list. Pareo: a float log is `log_range`, an integer log is `log_int`, default `log_base` 2. |
| `catalog-row` | One catalog parameter: name with help, Search chip, optional Arm chip, and a range only while Search is on. Core offer is highlighted. | Settings, search and arm catalog |
| `dice` in `seed-field` | Roll a new seed. | Seed fields |
| `meta` | Side information, not an input. | Data path, trial count; CI run id under a Report, Search, Vergleich, or Experiment select; file count under the File select |
| `param-tip` | Short help on a label: what it does, the default, and how it differs from a similarly named flag. A label whose flag name does not carry the effect needs one. | Parameter labels (`HELP` in `viz/js/params.js`) |
| `log-dock` | Status of the one running job. Fixed at the bottom. Height is draggable. Scroll stays unless the reader is at the end. Copy, clear the view, download. The server keeps the buffer across view changes. | Evaluation and report surfaces |
| `panel`, `stats`, `chart-row` | A figure, a distribution, a plot. | Runs, Experiments, Search space, Visualization |
| `table-wrap` | A sortable table. | Runs, Experiments, Search space |
| `filter-cluster` | Filters that narrow a report table. | Runs, Experiments, Search space |
| `eyeToggle` | Show or hide the archive. | Report views |

Clustering / Outlier is a `chip` directly beside the Evaluation heading. Algorithms is its own panel after Datasets, chips beside that heading. Outlier shows only sdostream. Clustering shows every algorithm except sdostream. The score scatter stays the existing player; observer elements are absent for sdostream. An outlier run without a scatter file stays empty.

Pareo is its own Evaluation chip and route `#pareo`. It stays separate from Search and TPE. The start form takes one file, two KPIs, the add list, and the study fields. Objectives may be quality columns, `elapsed_s`, `ts`, `k`, or `target_sampling_rate`. Choosing `k` or `rate` sets sense `min`. A hyperparameter objective must also be a search parameter. Play writes a Pareo v2 scenario under the sibling checkout `../pareo/ci/scenarios` with `per_seed`, `{seed}`, `repeat_aggregation.source=pareo`, and `eval.args` including `weighted-observe`. Commands stay copyable and do not dispatch. Dispatch runs only when Settings store a token, turn dispatch on, and Play is confirmed, and only after the scenario is on the remote branch and that scenario has no running chain. Reports, Pareo reads a study pulled with `scripts/pull_pareo.sh` into `out/pareo/<run-id>/`. A trial opens Reports, runs only when that trial folder still holds `run.json`. The scatter keeps the study ε-front and adds the exact archive front. Front point is a `control` select; Use selected front point as trial values writes `params_json` into Trial.

Search offers TPE, DE, and Grid once the editor can express lists and ranges. Grid is a chip on Search, not its own navigation entry.
