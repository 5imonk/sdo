# Protocol

Task is a field. Clustering and outlier use the same run, search, experiment, report, and study paths. The score definitions live in [kpis/clustering.md](kpis/clustering.md) and [kpis/outlier.md](kpis/outlier.md). The operators live in [aggregation.md](aggregation.md). This page is the order and the labels.

## Input

Numeric ARFF, last column class. A column named `time` or `timestamp` is the clock and is not a feature. Without that column the clock is `1 … n`. Every algorithm, including the baselines, uses that clock.

After load, each feature column is min-max scaled to `[0, 1]` over the whole file. That scale sees the future. It stays the offline protocol. An online scale is a named option, not a silent default.

## Labels

The domain separates three roles:

| Role | Meaning |
|------|---------|
| `noise` | True class of a clustering point that is not a cluster |
| `outlier` | Predicted anomaly, and the positive class of the outlier task |
| `unassigned` | The model gave the point no cluster |

Export may keep the library codes. The report names the role. Baselines and SDOstream write the same roles, including unassigned.

The same stored `-1` is noise in a clustering score and the positive class in an outlier score. The task decides the role.

## Score order

1. The model sees every point, including the prefix.
2. `score-offset` drops the leading points from every score of the task, including TS.
3. `horizon` cuts the scored suffix into tumbling blocks. `h_*` is the mean of those blocks.
4. `window` is the last part of the scored suffix, not the last part of the raw stream. `window = 0` turns the window scores off.

`cmm-horizon` is the CMM half-life. It is not `horizon`. `ts-window` is the temporal-center window of TS. It is not `window`.

## Repeats

`n-repeats` runs seeds `seed`, `seed+1`, …. The trial score is `--repeat-agg`. Default `penalized-median`. That default is the one-shot contract and is written in the Pareo scenario.

Batch default stays `parallel` with `chunk-size` 16. The protocol is stored on the run. `incremental` remains selectable.

## Named learning protocols

| Name | Order |
|------|--------|
| `train-then-predict` | SDOstream and SDOstream-clust today |
| `predict-then-train` | baselines today |

The report names the protocol. A fair-comparison switch can put both sides on one protocol. The default stays the current behavior.

## One-shot

One file, one parameterization, no search, no experiment. The driver reads one score row and the two declared columns. The file may be `scores.csv` once Pareo points `eval.csv` at it. Until then `summary.csv` remains the one-shot file. `--glob` is not part of the one-shot contract.

## Rank

One ranking metric per search or experiment arm. The report shows that same number as the rank, including baselines. **Today** some baseline reports show median ARI, NMI, and purity instead of the ranking metric.

## Throughput

Out of scope. `elapsed_s` is offline wall time.
