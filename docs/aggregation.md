# Aggregation

Three families. They are not interchangeable.

## Repeat operators

`--repeat-agg` collapses the seed scores of one parameterization. `--repeat-agg-param` is the strength. An empty parameter uses the operator default.

| Operator | Default param | Higher-is-better rule | Param 0 |
|----------|---------------|-----------------------|---------|
| `penalized-median` | 0 | median − λ · (median − worst seed) | median |
| `mean-std` | 0.5 | mean − λ · sample standard deviation | mean |
| `cvar` | 0.25 | mean of the worst `ceil(α · n)` seeds, at least one | — |
| `lower-bound` | 1 | mean − t · s / sqrt(n) | mean |

The default operator of a run is `penalized-median` with parameter 0. The summary row, the search rank, the experiment, and the CI merge all follow the chosen operator. **Today** the one-shot `summary.csv` still writes the median for quality columns and the mean for `elapsed_s`, and the CI merge writes `kpi_*` as a median.

Pareo applies the same palette sense-aware. For `sense: min` the penalty moves toward the worse, larger value. The formula lives here. Pareo refers to this page.

A pruned trial fills missing seeds with the metric floor before the same operator, so a short trial cannot steal the best rank. Floors: `-1` for ARI, AMI, and TS, otherwise `0`.

## Files and blocks

The rank of a multi-file run is the mean of the chosen files. `std` and `n_files` stay beside that mean.

A horizon mean is the mean of the block scores. A trailing remainder stays when it has at least two points, or when it is the only block.

## Neighbor-ratio operators

These operators belong to the model, not to a KPI.

| Flag | Default | Used when |
|------|---------|-----------|
| `ratio-agg` | geometric-mean | `weighted-sampling` |
| `observe-ratio-agg` | geometric-mean | `weighted-observe` |
| `absolute-outlier-agg` | median | absolute or both outlier score |
| `relative-outlier-agg` | geometric-mean | relative score, or absolute with `label-outliers` |

Values: `max`, `min`, `mean`, `median`, `geometric-mean`. Median on the absolute score needs half the neighbors. The other operators need all `x` neighbors.
