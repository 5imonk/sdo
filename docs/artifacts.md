# Artifacts

Old `out/` trees do not have to stay readable. The catalog reads manifests, not a recursive search for `summary.csv`.

## Run

A run is an id, not a dataset path.

```
out/runs/<run-id>/
  run.json
  scores.csv
  repeats.csv
  horizon.csv
  optional plots, predictions, scatter
```

`run.json` names task, algorithm, dataset, place, parameters, protocol, ranking metric, and status. Clustering and outlier write the same score table. A metric that does not apply is absent or empty. The ranking metric is a column.

## Search

```
out/searches/<search-id>/
  search.json
  trials.csv
  detail
```

A materialized trial points at a run id. `search.csv` and `trials.csv` hold one row per parameterization after the seed repeats are aggregated. `search.json` lists every trial. Scatter and horizon of a later visualization may sit in that run folder or in `trials/trial-<n>`; the catalog reads both. The search rank is the ranking metric of the task. A CI merge writes that same contract.

## Experiment

```
out/experiments/<experiment-id>/
  experiment.json
  arms point at search and test runs
```

Outlier experiments use this same layout.

## Pareo

Pareo keeps its study tree: `global/`, `round-<k>/`, shards, `archive.csv`, `pareto_front_latest.csv`. Shard and state artifacts carry CSV and JSON only: `trials.csv`, `shard_meta.json`, `global/*`, and `round-<k>/` files `plan.json`, `trials.csv`, `regions.csv`, `next_regions.json`, `merge_meta.json`, `pareto_front_delta.csv`. Seed reports under `trial-<t>/seed-<s>/`, including `run.json`, stay on the runner and are absent after `scripts/pull_pareo.sh`. The pull lands in `out/pareo/<run-id>/` for Reports, Pareo. A GitHub pull is that study tree without eval `run.json`. A local Pareo run still writes the seed folders with `run.json` and the score table, so a local trial can open the evaluation run.

## One-shot

The driver still receives one score row. The nested run stays under its run id. A flat copy is only for the driver.

## Catalog

The dashboard lists search manifests and designated single-run manifests under `out/runs/`, `out/searches/`, `out/experiments/`, and `out/remote/`. A materialized search trial stays inside its search and is opened from the trial list. A designated run trial carries the hyperparameters of its score table. Scatter of a later visualization may sit in `trials/trial-1` of that run. A remote pull enters the catalog once, with place `remote`. The copy under `out/searches/<ci-run-id>/` or `out/runs/<ci-run-id>/` stays a file tree, not a second catalog row. Pareo trial folders that contain `run.json` appear as runs. That listing applies to local Pareo runs. A GitHub pull of a Pareo study has the study tree without those seed folders.
