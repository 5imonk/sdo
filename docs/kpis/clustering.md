# Clustering scores

Task `cluster`. Higher is better for every score on this page. A score is rankable when `--metric` accepts it.

Point sets:

- External scores drop points whose true class is noise.
- CMM uses every point.
- Temporal silhouette is internal. It does not read true labels.

`score-offset`, `window`, and `horizon` are defined in [protocol.md](../protocol.md). This page names which of them a score uses.

## Scores

| Score | Rankable | Points | Meaning | Parameters |
|-------|----------|--------|---------|------------|
| ARI | yes | true class not noise | Adjusted Rand Index | `score-offset`, and `window` for `window_ari` |
| NMI | yes | true class not noise | Normalized mutual information, arithmetic mean of entropies | `score-offset`, `window` |
| Purity | yes | true class not noise | Majority true class inside each predicted cluster | `score-offset`, `window` |
| Homogeneity | no | true class not noise | `1 − H(true\|pred) / H(true)` | `score-offset` |
| Completeness | no | true class not noise | `1 − H(pred\|true) / H(pred)` | `score-offset` |
| V-measure | yes | true class not noise | Harmonic mean of homogeneity and completeness | `score-offset` |
| Macro-F1 | yes | true class not noise | Macro-F1 after mapping each predicted cluster to its majority true class | `score-offset` |
| AMI | yes | true class not noise | Adjusted mutual information, arithmetic normalization | `score-offset` |
| CMM | yes | every point | Point-level Cluster Mapping Measure. Noise and unassigned predictions are never correct. Not the micro-cluster CMM from MOA. | `cmm-horizon` default 1000; `0` is uniform weight. `score-offset` |
| TS | yes | predicted clusters only | Temporal silhouette of the predicted partition | `compute-ts` default on; `ts-window` 100; `ts-neighbors` 1000; `ts-sigma` 1; `score-offset` |
| h-ARI, h-NMI, h-Purity, h-V-measure, h-Macro-F1, h-AMI, h-CMM | yes | same as the base score | Mean of the base score over tumbling blocks | `horizon` default 1000; `0` is one block |

Homogeneity and completeness are listed, not ranked.

The window writes the same clustering scores on the scored suffix, including `window_v_measure`, `window_macro_f1`, `window_ami`, `window_cmm`, and `window_ts`.

## Temporal silhouette

TS follows Iglesias et al. 2023. Points the algorithm left unassigned or marked outlier belong to no cluster and are dropped. True noise that the algorithm put in a cluster stays in the silhouette. TS is not filtered with the external noise rule, because that would put ground truth into an internal score.

`--compute-ts false` leaves TS empty. A ranking metric `ts` then needs the switch on. An outlier run does not compute TS.

## Counts

`n_eval` is the number of points after dropping true noise. `n_true_clusters` and `n_pred_clusters` count labels on those points. `n_noise_true` counts true noise. `n_unassigned` counts predicted unassigned. These counts are not ranking scores.

## Favorites

Settings keep at most five clustering favorites, and at least one. Favorites shorten the first view. The full catalog stays selectable.
