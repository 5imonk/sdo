# Visualization

## Purpose

Show what the model did on the stream. This page is not a second score report.

## Modes and states

View. Empty means no finished trial. A trial without a scatter stays in the list and leaves the player empty. Loading covers the player. Error means the snapshot did not load.

## Data contract

Loads the report catalog and one trial. Clustering and outlier runs load the same scatter snapshot. Outlier colors the score and marks ground-truth `−1`. There are no observers. A materialized search trial keeps its scatter in the catalog even when the file still sits in `trials/trial-<n>`. The KPI strip reads the chosen trial `scores.csv`. A clustering trial with outlier scores shows Cluster / Label and Outlier together. The parameter line shows `horizon` as the block length. The catalog keeps the `horizon.csv` path for the chart.

## Actions

Filter the report the same way as Runs. Choose the trial. Play, stop, and move the stream. For clustering, color observers and show the cutoff. For outlier, color the score and mark true `−1`. Favorite KPIs stay context. The player names Play, Stop, step, Speed, Time, X, and Y. A scatter written after this change carries those names.

## Validation

A trial without a scatter file stays empty, including an outlier run written without visualization. Reports can still open Visualization: that replay uses the stored hyperparameters of the trial. Search writes no scatter. The page does not offer a KPI choice per canvas.

## Building blocks

Report filters, favorite KPI context, scatter player.
