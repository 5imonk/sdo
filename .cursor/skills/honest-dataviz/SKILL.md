---
name: honest-dataviz
description: >-
  Keeps sdo-eval charts, KPI strips, scatters, and tables honest and readable
  on the existing dark dashboard. Use before adding or changing a plot, Chart.js
  helper, canvas scatter, scatter player in src/scatter.rs, viz/js/views/viz.js,
  horizon, histogram, box plot, Pareto front, or KPI tile, and when choosing
  chart colors, legends, axes, or whether a table is enough. Follow DESIGN.md
  and docs/ui; do not introduce a new visual language.
---

# Honest charts on this dashboard

A figure on this app answers one question from [docs/ui/](../../../docs/ui/README.md). [DESIGN.md](../../../DESIGN.md) lists the existing `panel`, `stats`, `chart-row`, and `table-wrap`. Reuse those. Do not add a parallel chart style, a light theme, or a second legend language.

Keyboard and names of player buttons belong to [accessibility-auditing](../accessibility-auditing/SKILL.md). This skill checks the question, the mask, and whether the figure stays honest.

A review request reports only. Challenge a request that contradicts the UI page before drawing it.

Read the matching UI page before drawing:

| Surface | Hash | Question the figure answers |
|---------|------|-----------------------------|
| Reports, runs | `#results` | How good this run was. One KPI, one file choice. Horizon of that KPI. |
| Reports, experiments | `#experiments` | Which arm wins, whether the gap is stable, time and search effort. Quality and runtime stay two views. |
| Reports, search space | `#searchspace` | Why the search had a winner. Histogram, one parameter against the score, two-axis scatter. |
| Reports, Pareo | `#pareo-report` | Which compromise the study found. Hypervolume line, 2D front, archive. |
| Visualization | `#viz` | What the model did on the stream. Not a second score report. |

## First decision: chart or table

Follow the page contract.

- A single file and a single repeat on Runs show a table, not bars or boxes of the same numbers.
- KPI favorites shorten the first table view. The strip can show Cluster / Label, Run, and Outlier together; clustering and outlier **charts** stay apart.
- Search space keeps parallel coordinates off the target page.
- Visualization does not offer a KPI choice per canvas. Favorite KPIs stay context.
- More categories than the legend can carry belong in the table, or collapse in the legend (`+N` after four entries). Long names are shortened, not rotated into the plot.

## Existing drawing rules

From [docs/ui/README.md](../../../docs/ui/README.md):

- One parameterization per mask.
- Labels and legends stay outside the plot.
- Plot height stays fixed.
- Shared helpers live in `viz/js/charts.js`. Series colors come from `colorAt` / `COLORS`. Axis and tick colors stay the muted greys already in `chartOptions`.
- Log Y only when `spanWantsLog` (positive span of at least one order of magnitude), or when the page already asks for a log axis.
- Durations use `formatDuration`. Missing numbers render as `–`.

Palette and status colors are in `viz/css/dashboard.css`: `--accent`, `--ok`, `--danger`, `--muted`. Spend color on data or status. Do not recolor chrome. Do not reuse `--ok` / `--danger` as ordinary series colors. `--danger` `#c75c5c` is already one of the series colors in `COLORS`; a new series must stay distinguishable from status and from its neighbors. Color is never the only encoding: keep labels, table values, or marker shape.

A canvas needs a readable alternative next to the figure: the KPI table, the legend, or player text.

## Honesty

- The ranking metric, aggregator, file, and task on the mask apply to the table and the chart together.
- A search ranks the mean across chosen files unless one file is selected. Do not plot a single-file series under an `all files` mask.
- Seed repeats feed the box plot from `search_detail.csv`. A box is `{min, q1, median, q3, max}`.
- Sample size, repeat count, and file choice belong next to the figure they describe.
- An empty catalog, a trial without scatter, or a missing `run.json` stays the empty/error state of that page. Do not draw a placeholder series.
- Pareo axes are the two study objectives. Senses come from the stored HV bounds. The page does not recompute the ε-front.
- Dual Y axes are out. Runtime and quality stay two charts.

## After a change

1. Serve with `python3 scripts/viz_server.py` and open `http://127.0.0.1:8766/viz/` on the affected hash from the table above.
2. Load a real report from `out/` when one exists. Do not invent KPI numbers.
3. Screenshot the chart at the default desktop width. Check that labels sit outside the plot, the legend matches the series, and the table still agrees with the figure.
4. If the change touched filters, switch dataset / file / KPI and confirm the chart and table move together.
5. On Visualization, `#viz` is not enough. Open the player through the iframe `src` or the `scatter.html` file. `browser_snapshot` often cannot see iframe content. Speed, Time, X, and Y captions in `src/scatter.rs` are `span` elements beside the control.
