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

A materialized trial points at a run id. Scatter and horizon of a later visualization may sit in that run folder or in `trials/trial-<n>`; the catalog reads both. The search rank is the ranking metric of the task.

## Experiment

```
out/experiments/<experiment-id>/
  experiment.json
  arms point at search and test runs
```

Outlier experiments use this same layout.

## Pareo

Pareo keeps its study tree: `global/`, `round-<k>/`, shards, `archive.csv`, `pareto_front_latest.csv`. The trial folder also contains the same `run.json` and score table, so the report can open the evaluation run. A remote pull enters the same catalog with place `remote` and the CI run id in the manifest. It is not a second folder world.

## One-shot

The driver still receives one score row. The nested run stays under its run id. A flat copy is only for the driver.

## Catalog

The dashboard lists manifests under `out/runs/`, `out/searches/`, and `out/experiments/`. A remote pull enters the same catalog with place `remote`. Pareo trial folders that contain `run.json` appear as runs.
