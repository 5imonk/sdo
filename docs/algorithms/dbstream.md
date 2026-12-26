# DBSTREAM

Clustering baseline. Leaders carry a fading weight. A shared-density graph joins leaders, and connected components are the clusters. Task `cluster` only.

The stream clock is the same as SDOstream: a `time` or `timestamp` column, otherwise the row index `1 … n`.

## Parameters

Dashboard defaults are the values the form sends. If the CLI flag is omitted, a search uses the range in the last column. A single evaluation needs a fixed value.

| Parameter | Dashboard default | Effect | Search range when omitted |
|-----------|-------------------|--------|---------------------------|
| `clustering-threshold` | 1 | Radius of a leader. The center steps toward a point inside this radius. | 0.1 … 3 |
| `fading-factor` | 0.1 | Fade `2^(−λ Δt)`. | 0.01 … 0.5 |
| `intersection-factor` | 0.5 | Shared-density threshold for an edge. | 0.1 … 0.9 |
| `minimum-weight` | 0.5 | Minimum weight of a strong leader. | 0.1 … 0.9 |
| `cleanup-interval` | 10 | Points between cleanups. | fixed 10 |

All five are searchable. None depends on another switch of this algorithm.

## Editor

ParamEditor holds the fixed values. A searched dimension is grey there and lives on the add list. An experiment with SDOstream-clust and DBSTREAM shows one editor and one add list per algorithm.

## Labels

Reports use the same label roles as SDOstream, including unassigned `-2`.

## Protocol

A baseline predicts, then trains. The report names that protocol `predict-then-train`. A fair comparison can switch both sides to one named protocol. The default stays the current behavior until that switch is turned on.
