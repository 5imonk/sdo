# Evaluation, Pareo

## Purpose

Write a two-objective study for one file and start it remotely.

## Modes and states

Create, remote only. No local run and no stop button. Play writes the scenario.

## Data contract

Loads single files, the task catalog, study defaults, and Settings. A page without stored study fields starts from the Settings seed and repeats. Play writes a v2 scenario. Fixed switches go to `eval.args`. Search dimensions come from the add list. A preset restores the file, objectives, search dimensions, study fields, and the fixed switches.

## Actions

Pick one file in DatasetPicker. Set two objectives and their sense. Add search dimensions. Open ParamEditor for the fixed switches and values. Set study fields. Play. Copy commands, or dispatch when Settings allow it and a token is set.

## Validation

One file, not a folder. Two different objectives. A hyperparameter objective is also searched. At least one search dimension. Ranges need `lo < hi`. Trial timeout does not exceed the shard budget. Play checks the scenario name, the file, and the objectives before the dispatch dialog. The scenario is committed and pushed before dispatch. The same scenario is not started while its chain runs.

## Building blocks

DatasetPicker, ParamEditor, add list, preset bar, Commands dialog, log dock.
