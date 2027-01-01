# Reports, Pareo

## Purpose

Answer which compromise the study found, and take one front point forward.

## Modes and states

View. Empty means no study under `out/pareo/`. Error covers a missing artifact. Offline keeps the last local pull.

## Data contract

A pull with `scripts/pull_pareo.sh <run-id>` writes `out/pareo/<run-id>/` with `global/` and `round-<k>/`. The report reads `merge_meta.json` for hypervolume, stop, and `pareto_epsilon`, `global/pareto_front_latest.csv` for the study ε-front, `global/archive.csv`, and the last pulled round's `trials.csv` and `regions.csv`. Earlier successful rounds of the same scenario are pulled into the same folder when their titles match. A GitHub pull carries that study state without eval `run.json`. A trial opens its run id only when that folder still holds `run.json`, as on a local Pareo run. Without `run.json` the trial does not open an evaluation report. A later run report needs an optional raw artifact or a local re-eval.

## Actions

Choose the study. Read hypervolume over rounds, the 2D front, the archive, stop reasons, timeout and fail share, and regions per round. The scatter shows the exact Pareto front from the archive and the study ε-front from `pareto_front_latest.csv`. The front-point select sits under that scatter. Open a trial in Reports, runs only when that run's `run.json` is present. Turn an exact-front point into the sdostream-c algorithm configuration on Trial: `params_json`. Place, datasets, protocol, and seeds stay on the Trial form.

## Validation

The two axes are the study objectives. Objective senses come from the stored HV bounds, with `elapsed_s`, `k`, and `target_sampling_rate` as min when those bounds are missing. A point without a run id, or without `run.json`, does not open a run. The page does not recompute the ε-front. The exact front is the classical 2D nondominated set of the archive.

## Building blocks

Study picker, line chart, 2D scatter, front-point select beside the front, foldable archive table, region table, log dock. No KPI choice per canvas.
