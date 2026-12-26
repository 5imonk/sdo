# Reports, Pareo

## Purpose

Answer which compromise the study found, and take one front point forward.

## Modes and states

View. Empty means no pulled study. Error covers a missing artifact. Offline keeps the last local pull.

## Data contract

Loads `merge_meta.json`, hypervolume history, `pareto_front_latest.csv`, `archive.csv`, `trials.csv`, and `regions.csv`. A trial opens its run id.

## Actions

Choose the study. Read hypervolume over rounds, the 2D front, the archive, stop reasons, timeout and fail share, and regions per round. Open a trial in Reports, runs. Turn a front point into a preset or fixed trial values.

## Validation

The two axes are the study objectives. A point without a run id cannot open a run. The page does not recompute the front.

## Building blocks

Study picker, line chart, 2D scatter, archive table, region table. No KPI choice per canvas.
