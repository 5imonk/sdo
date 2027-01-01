---
name: form-testing
description: >-
  Tests sdo-eval dashboard forms in the browser: Evaluation start forms,
  DatasetPicker, ParamEditor, add list, Run bar, Algorithm bar, remote bar, Pareo study
  fields, Settings paths and token, confirm modals, and Reports archive,
  restore, delete, and trial stars. Use after changing viz form code, params.js,
  dataset-picker.js, param-editor.js, add-list.js, dialog.js, logdock.js,
  help.js, viz_server form/preset/settings APIs, or when the user asks to
  verify validation, presets, start, stop, save, or dispatch.
---

# Dashboard form testing

Exercise the live forms at `http://127.0.0.1:8766/viz/`. Validation rules live on the matching page under [docs/ui/](../../../docs/ui/README.md). Messages for a rejected start or configuration save land in the log dock, not in a generic toast.

Names, keyboard, and focus belong to [accessibility-auditing](../accessibility-auditing/SKILL.md). This skill checks validation and state.

Do not start a long release run on a real ARFF just to click Play. Prefer validation failures, run and algorithm save/load, ParamEditor Apply/Cancel, and Settings save. Start a local job only when the change is the start/stop path, and cancel it with Stop.

Never dispatch a GitHub workflow unless the user asked and confirmed. Pareo Play writes a scenario; Commands stay copy-paste unless Settings hold a token, dispatch is on, and the confirm dialog is accepted.

A review request reports only. Fix failures caused by the change, or that the user asked to repair. Keep flag names, defaults, and units aligned with the CLI and the report columns.

## Start the page

Reuse or start `python3 scripts/viz_server.py`. Open the hash of the form under test. Snapshot before clicking.

| Form | Hash | Contract |
|------|------|----------|
| Trial | `#trial` | [evaluation-trial.md](../../../docs/ui/evaluation-trial.md) |
| Analysis | `#random` | [evaluation-analysis.md](../../../docs/ui/evaluation-analysis.md) |
| Search | `#optimizer` | [evaluation-search.md](../../../docs/ui/evaluation-search.md) |
| Experiment | `#experiment` | [evaluation-experiment.md](../../../docs/ui/evaluation-experiment.md) |
| Pareo | `#pareo` | [evaluation-pareo.md](../../../docs/ui/evaluation-pareo.md) |
| Settings, Workplace | `#settings` | [settings.md](../../../docs/ui/settings.md) |
| Settings, Defaults | `#settings-defaults` | [settings.md](../../../docs/ui/settings.md) |
| Settings, Display | `#settings-display` | [settings.md](../../../docs/ui/settings.md) |
| Settings, Remote | `#settings-remote` | [settings.md](../../../docs/ui/settings.md) |
| Settings, Catalog | `#settings-catalog` | [settings.md](../../../docs/ui/settings.md) |
| Reports, runs | `#results` | [reports-runs.md](../../../docs/ui/reports-runs.md) |
| Reports, experiments | `#experiments` | [reports-experiments.md](../../../docs/ui/reports-experiments.md) |
| Reports, search space | `#searchspace` | [reports-searchspace.md](../../../docs/ui/reports-searchspace.md) |
| Reports, Pareo | `#pareo-report` | [reports-pareo.md](../../../docs/ui/reports-pareo.md) |

Shared blocks: DatasetPicker, ParamEditor, add list, Run bar, Algorithm bar, remote bar, confirm modal, log dock. See [DESIGN.md](../../../DESIGN.md). Files: `viz/js/dataset-picker.js`, `param-editor.js`, `add-list.js`, `dialog.js`, `logdock.js`, `help.js`.

Reports archive, restore, delete, and the trial star sit on the Reports hashes. Trial delete on Runs uses `window.confirm`. Archive, restore, and delete errors use `window.alert`.

## Passes

Run the passes that the change can affect. Use the current form state; restore a run or algorithm configuration afterwards if you changed values.

**Empty or incomplete start**

- Trial / Analysis / Search / Experiment with no dataset: log dock `Select at least one dataset.`
- Remote without a valid scenario name: `Scenario name is missing or has invalid characters.`
- Remote shard product over 256 jobs: `Shard product is ${jobs}; GitHub allows at most 256 jobs.`
- Analysis with no searched parameter, a range where `lo >= hi`, or a redundant dimension: follow the analysis contract.
- Search Grid with a non-finite list product: start stays rejected.
- Experiment with no arm, or a factor with fewer than two levels: start stays rejected.
- Pareo folder instead of one file: `Choose one ARFF file. A folder is not allowed.`
- Pareo: two identical objectives, a hyperparameter objective that is not searched, or no search dimension.

**Invalid values**

- ParamEditor: searched fields stay grey with `Search dimension. Change it on the add list.` Redundant fields stay grey with the stored-but-redundant reason. Apply writes only active, non-searched fields. Cancel discards the draft.
- Run or algorithm configuration name: letters, digits, `.`, `_`, `-`. Empty or other characters: `Preset name is missing or has invalid characters.`
- Settings paths must exist. Favorites keep at least one KPI and at most the cap. The token field never redisplays the secret; after save it shows set or unset.
- Clustering offers every algorithm except `sdostream`. Outlier offers only `sdostream`.

**Valid path**

- DatasetPicker: collapsed summary, expand, filter, fold `real` / `synthetic` / `example` / `external`, pick. Evaluation may pick a folder. Pareo picks one file.
- Run bar: Save (name dialog when none is loaded), load, New (clears only the loaded name), Delete with confirm. A run configuration from another Evaluation mode does not appear. Loading a run configuration may switch Local or Remote and leaves fixed algorithm values.
- Algorithm bar in the Parameters panel: Save, load, New, Delete with confirm. The list shows configurations of that algorithm, including one saved on another Evaluation mode. Loading does not change place, datasets, protocol, or search space. Experiment has one Algorithm bar per selected algorithm, inside that algorithm's Parameters panel.
- Reports, Pareo: Use selected front point as trial values writes only the sdostream-c parameters. Trial keeps its place, datasets, and seeds.
- Settings Save writes the fields of the open chip. Workplace Save does not change favorites. Favorite stars on Display save on click. Catalog uses Save catalog.
- Local Start enables Stop and writes the log dock. Stop cancels. A finished trial can open Reports.
- Confirm modals: overwrite, delete, new seeds, dispatch. Cancel and overlay click leave the form unchanged.

**Edge cases**

- Double-click Start / Play: a second submit must not launch a second local job or a second dispatch. Remote uses `remoteStartBusy`. Pareo uses `startBusy`. Local Start stays clickable during `askVizChoice` and `askSeedChoice`. Busy is set only when `refreshStatus` sees a running job after `/api/run`. Check that local path as well.
- Switch Clustering ↔ Outlier and confirm the algorithm chips and ParamEditor follow.
- Load a run or algorithm configuration, edit a field, confirm the page is create again.
- Log dock keeps the last status across a view change.

## Report

```
Form (hash):
  Empty start: PASS/FAIL — log dock text
  Invalid: PASS/FAIL — …
  Valid: PASS/FAIL — …
  Double submit: PASS/FAIL — …
```
