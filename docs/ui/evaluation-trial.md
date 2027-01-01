# Evaluation, trial

## Purpose

Start one evaluation of one algorithm on the chosen datasets, with fixed parameters.

## Modes and states

Create is the form. There is no bulk select. Read-only applies after a run or algorithm configuration is only being inspected; editing a field returns to create. Loading covers the catalog. Empty means no dataset in the data folder. Error is a rejected start. Offline means the server did not answer.

## Data contract

Loads the dataset catalog, the algorithm schema, run configurations of this mode, algorithm configurations of the current algorithm, form state, and Settings. A page without stored form state starts from the Settings seed, repeats, place, and default ranking metric. A front point from Reports, Pareo fills only the fixed sdostream-c parameters from `params_json`. Dataset, seeds, place, and protocol stay on this form. Start emits one run command per target, or a remote scenario. The command carries `horizon`, `cmm-horizon`, and `outlier-fpr` from the form. The result is a run id.

## Actions

Choose task, algorithm, datasets, and protocol. Window stays on both tasks. CMM half-life stays on clustering. Open ParamEditor for the fixed algorithm values and switches. Save or load a run configuration from the Run bar. Save or load an algorithm configuration from the Algorithm bar in the Parameters panel. Start local, or write a remote scenario. Stop cancels the local run. A finished run opens Reports, runs.

## Validation

One algorithm. Outlier offers only SDOstream. Parameters must pass the algorithm schema. A remote start needs a scenario name. Dispatch needs a token and a scenario that is on the remote branch; otherwise the command is only shown.

## Building blocks

DatasetPicker, ParamEditor, Run bar, Algorithm bar in the Parameters panel, remote bar, log dock, confirm modal.
