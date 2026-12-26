# Optimizer

Single-objective search. Methods: `random`, `grid`, `tpe`, `de`. Grid is an optimizer mode of the same parameter editor, not its own navigation entry. The editor must accept list and range before Grid appears in the dashboard. **Today** Grid is CLI only.

The ranking metric comes from the task catalog. Clustering defaults to a cluster score. Outlier defaults to an outlier score. The search ranks exactly that one metric. With several files the rank is the mean across the chosen files, for every method, unless the user picks one file. **Today** TPE and DE rank each file on its own.

A trial is invalid when any chosen file fails. A skipped file must not change the denominator.

## Parameters

| Parameter | Default | Effect |
|-----------|---------|--------|
| `search` | off | `random`, `grid`, `tpe`, or `de` |
| `n-trials` | 20 in the dashboard | Finished trials, `1..=10000`. Grid stops above 1_000_000 combinations. |
| `search-seed` | 0 | Draw seed. Not the model seed. |
| `metric` | `ari`, or `outlier-roc-auc` for outlier | Ranking metric of the task |
| `sample` | uniform | Random draw: `uniform` or `sobol` |
| `tpe-startup` | 10 | Finished trials before TPE uses its model |
| `tpe-gamma` | 0.4 | Share of trials TPE treats as good |
| `tpe-init` | random | Startup draw |
| `tpe-random` | 0.25 | Chance of a uniform proposal after startup |
| `de-population` | 20 | DE population |
| `stop-patience` | empty | Stop after this many trials without `stop-min-delta`. Empty turns it off. TPE and DE. |
| `stop-min-delta` | 0 | Gain that resets patience |
| `stop-plateau-window` | empty | Window for the relative plateau. Set together with `stop-plateau-rel`. |
| `stop-plateau-rel` | empty | Relative gain below this stops the search |
| `repeat-prune` | true | TPE and DE may skip remaining repeats of a weak trial |
| `repeat-prune-after` | 2 | Repeats before prune may skip the rest |

A new search starts with the current core parameters already on the add list. Further parameters are added. Range, list, log, or grid values sit on the added row. Removing a row makes the parameter fixed again.

## Dependencies

Stop rules apply to TPE and DE. Repeat-prune is idle while `n-repeats` is not above `repeat-prune-after`. A searched parameter that is redundant under the current switches is not a search dimension.
