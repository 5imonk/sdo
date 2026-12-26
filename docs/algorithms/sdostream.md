# SDOstream

Outlier detection on a stream. Same observer model as [SDOstream-clust](sdostream-c.md), without cluster formation. Task `outlier`. The only outlier algorithm today.

## When to use

Use this algorithm when the question is whether a point is an anomaly, not which cluster it belongs to. Cluster fields `chi`, `zeta`, `e`, and `chi-buffer` do not apply. The ranking default is `outlier-roc-auc`. See [kpis/outlier.md](../kpis/outlier.md).

## Parameters

Cluster cutoffs `chi`, `zeta`, `e`, and `chi-buffer` are absent. Every other parameter keeps the SDOstream-clust default and dependency.

| Parameter | Default | Unit | Effect | Depends on | Searchable |
|-----------|---------|------|--------|------------|------------|
| `k` | 100 | observers | Model size. `floor(rho·k)` stay idle. | — | yes |
| `x` | 5 | neighbors | Distance to the x-th active neighbor sets the density cutoff. | active observers | yes |
| `t` | 250 | stream clock | Memory. Observations fade with `exp(−1/t)`. | clock | yes |
| `rho` | 0.1 | fraction | Idle share in `[0, 1)`. | `k` | yes |
| `target-sampling-rate` | 0.2 | samples per clock unit | Expected replacements per time unit. | clock | yes |
| `weighted-sampling` | true | switch | Draw with weight `w(p)`. | — | later as a list |
| `neutral-ratio` | 1 | ratio | Sampling density where `w(p) = 1`. | `weighted-sampling` | yes |
| `max-weight` | 2 | weight | Asymptotic maximum of `w(p)`. | `weighted-sampling` | yes |
| `ratio-agg` | geometric-mean | operator | Combines neighbor ratios into the sampling ratio. | `weighted-sampling` | no |
| `sample-repair` | full | mode | `full`, `candidate`, or `frozen` after a replacement. | `weighted-sampling` | no |
| `weighted-observe` | false | switch | Count a hit as `w(o)` instead of 1. | — | later as a list |
| `observe-neutral-ratio` | 1 | ratio | Observe density where `w(o) = 1`. | `weighted-observe` | yes |
| `observe-max-weight` | 2 | weight | Asymptotic maximum of `w(o)`. | `weighted-observe` | yes |
| `observe-ratio-agg` | geometric-mean | operator | Combines neighbor ratios into the observe ratio. | `weighted-observe` | no |
| `outlier-score` | both | mode | `both`, `absolute`, or `relative`. | — | no |
| `outlier-ref-ratio` | 5 | multiple of cutoff | Relative score reaches `outlier-ref-prob` here. | relative score, or absolute with `label-outliers` | yes |
| `outlier-ref-prob` | 0.5 | probability | Relative score at `outlier-ref-ratio`. Stays fixed during search. | same as `outlier-ref-ratio` | no |
| `absolute-outlier-agg` | median | operator | Combines neighbor distances for the absolute score. | absolute or both | no |
| `relative-outlier-agg` | geometric-mean | operator | Combines `d/cutoff` for the relative score. | relative score, or absolute with `label-outliers` | no |
| `label-outliers` | true | switch | Label a point outlier when the relative score is above 0.5. | — | no |
| `weight-labels-by-fit` | true | switch | Weight a label vote by `1 −` relative score. Off in absolute mode. | not absolute | no |

A redundant parameter stays visible in the editor, greyed out, with the reason.

The scatter has no observers. Visualization plays the same film: score color, a mark for ground-truth `−1`, play, pause, and axes.

## Core offer

A fresh search offers `k`, `x`, `rho`, `t`, `target-sampling-rate`, and `outlier-ref-ratio` already on the add list. Settings may narrow what can be added.

## Editor

The dashboard reads this class from the schema. ParamEditor holds the fixed values and switches, in the topics Observers, Stream, Complementarity, and Outlier score. A searched dimension is grey there and lives on the add list.

## Dependencies

- `weighted-sampling` off makes `neutral-ratio`, `max-weight`, `ratio-agg`, and `sample-repair` redundant.
- `weighted-observe` off makes the observe curve redundant. A Pareo study must write these switches into `eval.args`, otherwise the run keeps the default `weighted-observe = false` and a searched observe curve does nothing.
- `outlier-score = absolute` makes `outlier-ref-ratio` redundant unless `label-outliers` is on.

## Reports

Outlier search, experiment, and reports use the same slots, aggregation, and report pages as clustering, with the outlier KPI catalog.
