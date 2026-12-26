# SDOstream-clust

Clustering on a stream. The model keeps `k` observers, labels points from the active graph, and can mark outliers when `label-outliers` is on. Task `cluster`. Default algorithm of a clustering run.

Shared protocol (batch, windows, repeats, seed) is not listed here. See [protocol.md](../protocol.md).

## When to use

Use this algorithm when the question is the cluster partition of a stream, including drift. For a pure outlier ranking use [sdostream](sdostream.md). Baselines are [DBSTREAM](dbstream.md), [DenStream](denstream.md), and [CluStream](clustream.md).

## Parameters

| Parameter | Default | Unit | Effect | Depends on | Searchable |
|-----------|---------|------|--------|------------|------------|
| `k` | 100 | observers | Model size. `floor(rho·k)` stay idle. | — | yes |
| `x` | 5 | neighbors | Distance to the x-th active neighbor sets the density cutoff. Must be between 1 and the active count. | active observers | yes |
| `t` | 250 | stream clock | Memory. Observations fade with `exp(−1/t)`. | clock | yes |
| `chi` | 0.15 | fraction or rank | Graph cutoff. A value in `(0, 1]` becomes `max(3, floor(chi·k))`. An integer `≥ 3` is the rank. | `k` | yes |
| `zeta` | 0.5 | mix | Edge mix: `zeta · own cutoff + (1 − zeta) · median` of neighbor cutoffs. At 1, `chi-buffer` is unused. | — | yes |
| `chi-buffer` | 1 | fraction or count | Extra ranks above `chi`, only as edge candidates. `(0, 1)` is a fraction of `chi`; an integer `≥ 0` is a count. Unused at `zeta = 1`. Search uses the fraction. | `zeta < 1` | yes |
| `e` | 3 | observers | Minimum connected component that becomes a cluster. | — | yes |
| `rho` | 0.1 | fraction | Idle share in `[0, 1)`. | `k` | yes |
| `target-sampling-rate` | 0.2 | samples per clock unit | Expected replacements per time unit. | clock | yes |
| `weighted-sampling` | true | switch | Draw with weight `w(p)`. | — | later as a list |
| `neutral-ratio` | 1 | ratio | Sampling density where `w(p) = 1`. | `weighted-sampling` | yes |
| `max-weight` | 2 | weight | Asymptotic maximum of `w(p)`. | `weighted-sampling` | yes |
| `ratio-agg` | geometric-mean | operator | Combines neighbor ratios into the sampling ratio. See [aggregation.md](../aggregation.md). | `weighted-sampling` | no |
| `sample-repair` | full | mode | `full`, `candidate`, or `frozen` after a replacement. | `weighted-sampling` | no |
| `weighted-observe` | false | switch | Count a hit as `w(o)` instead of 1. | — | later as a list |
| `observe-neutral-ratio` | 1 | ratio | Observe density where `w(o) = 1`. | `weighted-observe` | yes |
| `observe-max-weight` | 2 | weight | Asymptotic maximum of `w(o)`. | `weighted-observe` | yes |
| `observe-ratio-agg` | geometric-mean | operator | Combines neighbor ratios into the observe ratio. | `weighted-observe` | no |
| `outlier-score` | both | mode | `both`, `absolute`, or `relative`. | — | no |
| `outlier-ref-ratio` | 5 | multiple of cutoff | Relative score reaches `outlier-ref-prob` here. Also used for absolute scores when `label-outliers` is on. | relative score, or absolute with `label-outliers` | yes |
| `outlier-ref-prob` | 0.5 | probability | Relative score at `outlier-ref-ratio`. Stays fixed during search. | same as `outlier-ref-ratio` | no |
| `absolute-outlier-agg` | median | operator | Combines neighbor distances for the absolute score. | absolute or both | no |
| `relative-outlier-agg` | geometric-mean | operator | Combines `d/cutoff` for the relative score. | relative score, or absolute with `label-outliers` | no |
| `label-outliers` | true | switch | Label a point outlier when the relative score is above 0.5. | — | no |
| `weight-labels-by-fit` | true | switch | Weight a label vote by `1 −` relative score. Off in absolute mode. | not absolute | no |

A redundant parameter stays visible in the editor, greyed out, with the reason. It is not dropped from the stored run.

## Core offer

A fresh search offers `k`, `x`, `rho`, `t`, `target-sampling-rate`, `chi`, and `zeta` already on the add list. Settings may narrow what can be added. They cannot invent a flag the schema does not have.

## Editor

The dashboard reads this class from the schema. ParamEditor holds the fixed values and switches, in the topics Observers, Stream, Complementarity, Outlier score, and Clustering. A searched dimension is grey there and lives on the add list. A search starts with the core offer on the add list.
