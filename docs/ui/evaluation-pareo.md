# Evaluation, Pareo

## Purpose

Write a two-objective study for one file and start it remotely.

## Modes and states

Create, remote only. No local run and no stop button. Play writes the scenario.

## Data contract

Loads single files, the task catalog, study defaults, Settings, run configurations of this mode, and sdostream-c algorithm configurations. A page without stored study fields starts from the Settings seed and repeats. Play writes a v2 scenario. Fixed switches go to `eval.args`. Search dimensions come from the add list. A run configuration restores the file, objectives, search dimensions, study fields, and protocol switches. An algorithm configuration restores only the fixed sdostream-c values and switches.

## Actions

Pick one file in DatasetPicker. Set two objectives and their sense. Add search dimensions. Open ParamEditor for the fixed switches and values. Set study fields. Save or load a run configuration from the Run bar. Save or load an sdostream-c algorithm configuration from the Algorithm bar in the Parameters panel. Play. Copy commands, or dispatch when Settings allow it and a token is set.

## Validation

One file, not a folder. Two different objectives. A hyperparameter objective is also searched. At least one search dimension. Ranges need `lo < hi`. Trial timeout does not exceed the shard budget. Play checks the scenario name, the file, and the objectives before the dispatch dialog. The scenario is committed and pushed before dispatch. The same scenario is not started while its chain runs.

## Building blocks

DatasetPicker, ParamEditor, add list, Run bar, Algorithm bar in the Parameters panel, Commands dialog, log dock.
