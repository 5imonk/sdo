# Reports, runs

## Purpose

Answer how good this one run was: scores of the task, the course over the stream, parameters, and protocol.

## Modes and states

View. Archive is read-only until restore. Loading, empty, and error are the catalog states. The report list shows searches and designated single runs. A materialized search trial is not its own report. A search report first shows the trial table; choosing a trial opens the run story of the active trial. The trial list stays on this page and folds.

## Data contract

Loads the run catalog and one `run.json` with its score table and horizon. A search loads one row per parameterization, ranked by the ranking metric. Seed repeats stay in `search_detail.csv` and feed the box plot. The active trial comes from `.active-trial`. Horizon and scatter of a materialized trial may sit in the catalog run or in `trials/trial-<n>`. SDOstream-clust writes clustering scores and, when `label_outliers` is on, the outlier scores of the same run.

## Actions

Filter by dataset, algorithm, task, place, report, and file. Choose one KPI for the horizon line. Open Visualization. Archive, restore, or delete. Append trials only on a search. The star on a trial row sets the active trial. The chart of the best trials belongs to Search space, not to this page.

## Validation

One KPI and one file choice apply to the table and the horizon. A single file and a single repeat show a table, not bars or boxes of the same numbers. The KPI strip shows Cluster / Label, Run, and Outlier together when the run scored both families, the same groups as Visualization. Clustering and outlier charts stay apart: a clustering report keeps the clustering chart, an outlier report keeps the outlier chart. The table lists the favorite KPIs of every scored family. The horizon uses the chosen task KPI, not a fixed ARI or ROC-AUC.

## Building blocks

Report filters, KPI strip, KPI table, horizon chart, foldable trial list, parameter line, log dock. Chart labels stay outside the plot.
