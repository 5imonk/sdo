# Reports, search space

## Purpose

Answer why this search space had a winner: the score distribution, which parameter moves the score, and how two parameters play together.

## Modes and states

View. A comparison is a second search beside the first. Archive is read-only.

## Data contract

Loads the search trials and detail rows. Each parameterization is one trial row. Seed repeats stay in `search_detail.csv`. The ranking metric, aggregator, file, top fraction, and max rate belong to the mask. The search list shows searches, not the materialized trials of a search. A clustering search that scored outliers offers the outlier favorites as analysis KPIs beside the clustering favorites.

## Actions

Filter the search. Optionally compare a second search. Choose one parameter against the score. Choose two parameters as axes; color is the score, and runtime may be point size. Open the trial table.

## Validation

A comparison keeps the same KPI on both sides. OLS importance and the correlation matrix stay collapsed hints. The k-by-rate table appears only when the search contains both columns. Parallel coordinates are not the target chart. Top fraction and max rate are filters.

## Building blocks

Shared mask controls, best-trial chart, histogram, parameter-score scatter, two-axis scatter, trial table, log dock. Per chart, only the axis choice.
