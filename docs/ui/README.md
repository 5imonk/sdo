# UI target pictures

Each page below has the same six parts: purpose, modes and states, data contract, actions, validation, and shared building blocks.

The navigation stays four areas: Evaluation, Reports, Visualization, Settings. Pareo report is a Reports chip. Under those links the nav shows the copyright, `LGPL-3.0-only`, that there is no warranty, and a link to `/LICENSE`. The dashboard document uses `lang="en"`.

| Surface | Page |
|---------|------|
| Evaluation, trial | [evaluation-trial.md](evaluation-trial.md) |
| Evaluation, analysis | [evaluation-analysis.md](evaluation-analysis.md) |
| Evaluation, search | [evaluation-search.md](evaluation-search.md) |
| Evaluation, experiment | [evaluation-experiment.md](evaluation-experiment.md) |
| Evaluation, Pareo | [evaluation-pareo.md](evaluation-pareo.md) |
| Reports, runs | [reports-runs.md](reports-runs.md) |
| Reports, experiments | [reports-experiments.md](reports-experiments.md) |
| Reports, search space | [reports-searchspace.md](reports-searchspace.md) |
| Reports, Pareo | [reports-pareo.md](reports-pareo.md) |
| Visualization | [visualization-observer.md](visualization-observer.md) |
| Settings, Workplace | [settings.md](settings.md) |
| Settings, Defaults | [settings.md](settings.md) |
| Settings, Display | [settings.md](settings.md) |
| Settings, Remote | [settings.md](settings.md) |
| Settings, Catalog | [settings.md](settings.md) |

## Shared building blocks

**ParamEditor.** One modal per algorithm. Modes: fixed, search, read-only, bulk. The modal edits fixed values and switches, grouped by topic. Each field label names its control. A searched dimension stays visible and grey, with the reason to change it on the add list. A redundant field stays visible and grey, with the reason. The start form shows a short line and opens this modal. Protocol stays on the start form.

**DatasetPicker.** Collapsed, it shows only the current choice. Expanded, the groups `real`, `synthetic`, `example`, and `external` fold, then families, and for Pareo the files. A filter named Filter datasets narrows the rows. The list scrolls in a fixed height. Groups that contain the current choice may start open. Evaluation may select a folder. Pareo selects one file.

**Add list.** Search, Pareo, and experiment show only the chosen dimensions. Add and Remove are `+` and a trash icon. Range, list, log, or arm levels sit on that row. From, to, and list fields carry the parameter name. Log applies to integer and float ranges, not to lists and not to Grid. Remove makes it fixed again. A new search or study starts with the core offer already added. The star stays for KPI favorites only.

**KPI table.** Columns follow the task catalog. Favorites shorten the first view.

**Charts.** One parameterization per mask. Labels and legends stay outside the plot. Plot height stays fixed. More than four legend entries collapse to `+N`. Long names are shortened, not rotated.

**Log dock.** Fixed at the bottom. Height is draggable. Scroll stays put unless the reader is at the end. Copy, clear the view, download. The server keeps the buffer across view changes.

**Confirm modal.** Overwrite, delete, and new seeds use the existing modal.

## System states

Every surface has loading, empty, error, and offline. Offline means the local server did not answer. A remote view that cannot reach GitHub says so and keeps the last pulled catalog.
