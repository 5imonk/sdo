# Evaluation, search

## Purpose

Search one ranking metric with TPE, DE, or Grid.

## Modes and states

Same states as analysis. The method chip chooses TPE, DE, or Grid. Grid appears once the editor can express lists and ranges.

## Data contract

Loads optimizer parameters plus the algorithm schema, run configurations of this mode, algorithm configurations of the current algorithm, and Settings. A page without stored form state starts from the Settings seed, repeats, place, and default ranking metric. Start emits one search. Stop rules and repeat-prune belong to this mode. Outlier ranks an outlier score. Window stays on both tasks. A run configuration stores the optimizer fields and the search space. An algorithm configuration stores only the fixed values and loads on Trial as well.

## Actions

Add list for ranges, lists, and log. ParamEditor for the remaining fixed values; a searched dimension is grey there. Remove keeps that dimension fixed after ParamEditor Apply and after a reload. Start, stop, run configuration, algorithm configuration in the Parameters panel, remote. Append trials belongs to a finished random search on the report, not to this start form. TPE, DE, and Grid stay a finished trial set.

## Validation

Same as analysis. Grid hides n-trials and needs a finite product of the declared lists. TPE and DE may stop early by patience, plateau, or ceiling. The rank is the mean across chosen files unless one file is selected. Dispatch needs a token and a scenario that is on the remote branch.

## Building blocks

DatasetPicker, ParamEditor, add list, optimizer fields, Run bar, Algorithm bar in the Parameters panel, remote bar, log dock.
