# Settings

## Purpose

Set the workplace, the start defaults, the display, remote access, and the search and arm catalog. Fixed algorithm values stay in ParamEditor and algorithm configurations. How a page runs stays in the run configuration. The license notice stays in the nav, not on this page. A fresh Evaluation form without stored page state reads seed, repeats, place, and the default ranking metric from Defaults. Reports opens Horizon or the score charts from the chart default on Display.

## Modes and states

Five chips beside the Settings title. `#settings` opens Workplace. The other hashes are `#settings-defaults`, `#settings-display`, `#settings-remote`, and `#settings-catalog`. Each chip shows only that surface. Edit. Save writes the fields of the open chip. Favorites save on each star. Catalog uses Save catalog. Loading reads the stored settings. Error keeps the previous values. The token field never redisplays the secret. Save without a new token keeps the stored token. Clear token removes it. Unsaved edits on another chip are discarded on a chip change.

| Chip | Hash | Surface |
|------|------|---------|
| Workplace | `#settings` | Data, reports, Pareo checkout, eval binary |
| Defaults | `#settings-defaults` | Default ranking per task, seed, repeats, place |
| Display | `#settings-display` | Chart default, log dock, archive default, KPI favorites |
| Remote | `#settings-remote` | Remote repos, default branch, token, dispatch |
| Catalog | `#settings-catalog` | Search and arm catalog |

## Data contract

Loads and stores data path, report path, Pareo checkout, eval binary, favorites, default ranking metric per task, chart default, log dock, archive default, seed, repeats, place, remote repos, default branch, dispatch flag, and the search and arm catalog. The token is stored locally and returned only as set or unset.

## Actions

Workplace: browse a folder and Save. Defaults: Save the start defaults. Display: Save chart, log dock, and archive; star a favorite. Remote: paste or clear a token, set dispatch, Save. Open the remote setup notes. Catalog: narrow which parameters an algorithm offers for search or as an arm, with a default range or list when Search is on, then Save catalog.

## Validation

The data path must exist. The report path is created if it is missing. A filled Pareo checkout must be a directory. A filled eval binary must be a file. Empty Pareo checkout and eval binary keep `../pareo` and `cargo run --release`. Each task keeps at least one favorite and at most its cap. The catalog can only narrow the schema. A fresh install offers the current core. Dispatch without a token stays copy-paste. The token file mode is `0600`.

## Building blocks

Mode chips, path rows, favorite stars, catalog rows grouped by algorithm and topic, token field. Search is a chip. Arm is a separate chip on discrete switches. The core offer is highlighted. Labels use the same help as Evaluation. See [remote-setup.md](../remote-setup.md).
