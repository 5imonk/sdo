# DESIGN.md — Dashboard controls

Inventory of the controls that exist, not a stylesheet. The source of truth is `viz/css/dashboard.css` and `viz/js/`. What the app can do is in [APP.md](APP.md).

A new control or a later redesign is recorded here first. The code follows this table. New behavior uses the controls that already exist; it does not add a parallel layout or a second visual language.

| Element | Purpose | Where it sits |
|---------|---------|----------------|
| `nav` with `nav-link` | The four areas Evaluation, Reports, Visualization, Settings. A task does not get a fifth area. | `viz/index.html` |
| `view-header`, `title-row`, `h2`, `header-actions` | Page title, mode chips beside it, start and stop on the right. | Every view |
| `chip`, `place-chip` | A few mutually exclusive modes. | Mode chips in the title row; log/list on search fields |
| `primary icon-btn`, `danger icon-btn` | The one primary action and the cancel. | Start and stop. Local/Remote sits in `header-actions`, to the left of those buttons. |
| `icon-quiet` | A side action that does not leave the page. | Star (active trial), archive, eye |
| `control` with a label | One parameter: text, number, or select. | Start forms, filters. Not paths. |
| `path-row` | A directory path, wide enough to read, with Browse. | Settings |
| `radio-row` | A small fixed choice. | on/off, sampling, batch, algorithm |
| `select` in a `control` | A choice with too many options for a radio row. | Ranking metric |
| `details` / `summary` | A collapsed group. Hide fields that do not belong to the task instead of building a second group beside it. | Stream, scores, experiment |
| `summary.with-choice` | A choice on the right of a panel heading. | Clustering / Outliers on the Evaluation panel |
| `spec-row` | Search space of one parameter: fixed, list, or range. | Analysis and Search |
| `fork` | One parameter becomes an arm of an experiment. | Experiment form |
| `dataset-columns` | Dataset choice, grouped. | Start forms |
| `dice` in `seed-field` | Roll a new seed. | Seed fields |
| `meta` | Side information, not an input. | Data path, trial count |
| `param-tip` | Short help on a label. | Parameter labels |
| `log-dock` | Status of the one running job. | Start forms |
| `panel`, `stats`, `chart-row` | A figure, a distribution, a plot. | Runs, Experiments, Search space |
| `table-wrap` | A sortable table. | Runs, Experiments, Search space |
| `filter-cluster` | Filters that narrow a report table. | Runs, Experiments, Search space |
| `eyeToggle` | Show or hide the archive. | Report views |

Clustering / Outliers is a `chip` on the right of the Evaluation panel heading, not in the title row. The score scatter stays the existing player; observer elements are absent in that mode instead of building a second player.
