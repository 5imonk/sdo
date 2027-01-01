# Evaluation, analysis

## Purpose

Draw random parameter sets and see which region of the search space scores well.

## Modes and states

Same states as trial. Search mode is random, uniform or Sobol.

## Data contract

Loads the same catalog, schema, run configurations of this mode, algorithm configurations of the current algorithm, and Settings. A page without stored form state starts from the Settings seed, repeats, place, and default ranking metric. Start emits a random search. The ranking metric is the task metric. Outlier ranks an outlier score. Window stays on both tasks.

## Actions

Fixed values stay in ParamEditor. The add list holds the searched dimensions, including integer log ranges. A searched dimension is grey in the editor. A new page starts with the core offer already added. Remove keeps that dimension fixed after ParamEditor Apply and after a reload. Start, stop, run configuration, algorithm configuration in the Parameters panel, and remote match trial. A run configuration stores the search space. An algorithm configuration stores only the fixed values.

## Validation

At least one searched parameter. A redundant parameter cannot be added as a dimension. Ranges need `lo < hi`. A trial is invalid if any chosen file fails. A remote start needs a scenario name. Dispatch needs a token and a scenario that is on the remote branch.

## Building blocks

DatasetPicker, ParamEditor, add list, Run bar, Algorithm bar in the Parameters panel, remote bar, log dock.
