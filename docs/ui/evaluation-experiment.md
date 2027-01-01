# Evaluation, experiment

## Purpose

Compare arms on a validation search and a held-out test.

## Modes and states

Create. Bulk is the arm list, not a table selection. Outlier experiments use this same page.

## Data contract

Loads algorithms, schema, the arm catalog from Settings, run configurations of this mode, and algorithm configurations of the chosen algorithm. A page without stored form state starts from the Settings seed, repeats, and place. The ranking default stays `ts` unless the stored form or a run configuration sets another metric. Start writes an experiment. Each arm points at search and test runs.

## Actions

Choose datasets, validation fraction, and ranking metric. Outlier ranks an outlier score. Each selected algorithm has its own ParamEditor and add list. Add factors on the factor list. Open ParamEditor for the fixed values of that algorithm. Remove keeps a search dimension fixed after ParamEditor Apply and after a reload. Start, stop, run configuration, algorithm configuration in each algorithm's Parameters panel, remote. A loaded algorithm configuration writes only that algorithm's fixed values.

## Validation

At least one arm. An outlier arm is SDOstream. A factor needs at least two levels. Ranges need `lo < hi`. Grid hides n-trials. A parameter that Settings do not mark arm-capable cannot be added. Forks beside individual switches are not part of this picture. A remote start needs a scenario name. Dispatch needs a token and a scenario that is on the remote branch.

## Building blocks

DatasetPicker, ParamEditor, add list for arms and factors, Run bar, Algorithm bar in each Parameters panel, remote bar, log dock.
