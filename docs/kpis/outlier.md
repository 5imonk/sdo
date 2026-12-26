# Outlier scores

Task `outlier`. Higher is better. The positive class is the anomaly. On the current ARFF files that class is stored as `-1`. The report names the role `outlier`, not the number.

A point with a non-finite score is left out of the ranking. ROC-AUC and average precision are undefined when every finite score is positive or every finite score is negative.

## Scores

| Score | Rankable | Meaning | Parameters |
|-------|----------|---------|------------|
| ROC-AUC | yes | Area under the ROC curve of the outlier score against the anomaly class | `score-offset` |
| AP | yes | Average precision of the same ranking | `score-offset` |
| P@k | yes | Precision among the top `k` scores. `k` is the number of finite anomaly labels. | `score-offset` |
| TPR@FPR | yes | Highest true-positive rate whose false-positive rate is at most the chosen FPR | `outlier-fpr` default 0.01; `score-offset` |
| h-ROC-AUC, h-AP, h-P@k, h-TPR@FPR | yes | Mean of the base score over tumbling blocks | `horizon` default 1000; `outlier-fpr` for the TPR mean |

`outlier-fpr` changes only TPR@FPR and its horizon mean. It does not change ROC-AUC, AP, or P@k.

The window uses the same outlier scores on the scored suffix.

## Favorites

Settings keep at most three outlier favorites, and at least one. An outlier report does not show the clustering chart. A clustering report that scored outliers shows the outlier favorites on the KPI strip and in the trial table.

## Default rank

A search on task `outlier` ranks `outlier-roc-auc` unless the user picks another outlier score. A cluster score is not a valid outlier rank.
