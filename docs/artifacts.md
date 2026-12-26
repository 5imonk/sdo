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

A materialized trial points at a run id. The search rank is the ranking metric of the task.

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

## What today looks like

Single runs sit under `<dataset>/trials/`. Newer searches sit under `<dataset>/<algorithm>/<method>/`. Older searches sit directly under the dataset and may rank `mean_ari` on an outlier task. Remote copies that tree again under `out/remote/<run-id>/`. Pareo trials are invisible to the eval report list. The target replaces that guesswork. It does not keep a compatibility reader as a requirement.
