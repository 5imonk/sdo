---
name: accessibility-auditing
description: >-
  Audits the sdo-eval dashboard for missing accessible names, keyboard traps,
  broken tab order, and ARIA misuse. Use after changing viz/js, viz/index.html,
  or src/scatter.rs, when the user asks for accessibility, a11y, screen-reader,
  or keyboard checks, or when verifying Start/Stop, dice, report icons, chips,
  DatasetPicker, ParamEditor, param-tips, the log dock, Settings fields, or the
  scatter player in the browser.
---

# Dashboard accessibility audit

Audit `http://127.0.0.1:8766/viz/` against the live page. [DESIGN.md](../../../DESIGN.md) and [docs/ui/](../../../docs/ui/README.md) stay the visual limit: keep the existing controls, do not add a second control language. Those pages do not list names, keyboard, or language; this skill is the a11y checklist.

A review request reports only. Fix issues that the current change introduced, or that the user asked to repair. Keep icon glyphs; add names. Do not restyle the page to satisfy a generic light-theme checklist.

Form validation belongs to [form-testing](../form-testing/SKILL.md). Chart honesty belongs to [honest-dataviz](../honest-dataviz/SKILL.md).

## Start the page

1. Reuse a running `python3 scripts/viz_server.py` when `http://127.0.0.1:8766/viz/` already answers.
2. Otherwise start that command from the repo root and wait for `sdo-eval dashboard: http://127.0.0.1:8766/viz/`.
3. If the port is taken, identify the process. Reuse it when it is this dashboard. Do not kill unrelated processes.
4. Open every hash the change touches.

The four nav areas are Evaluation, Reports, Visualization, Settings.

| Area | Hashes |
|------|--------|
| Evaluation | `#trial`, `#random`, `#optimizer`, `#experiment`, `#pareo` |
| Reports | `#results`, `#experiments`, `#searchspace`, `#pareo-report` |
| Visualization | `#viz` |
| Settings | `#settings`, `#settings-defaults`, `#settings-display`, `#settings-remote`, `#settings-catalog` |

Take `browser_snapshot` before every click. Prefer snapshot refs over coordinates.

On `#viz`, open the scatter player separately: follow the iframe `src` or the `scatter.html` file. `browser_snapshot` often cannot see iframe content. Check Play, Stop, step, and the player fields on that page.

## Shared chrome

Walk the changed surface, then the shared chrome if the change touched `viz/index.html`, `viz/js/icons.js`, `viz/js/dialog.js`, `viz/js/help.js`, `viz/js/param-editor.js`, `viz/js/dataset-picker.js`, `viz/js/modes.js`, `viz/js/add-list.js`, `viz/js/logdock.js`, `viz/js/report-path.js`, `viz/js/charts.js`, or `src/scatter.rs`.

## Current page vs target

Record the live behavior. A missing target feature is a finding, even when the current page still works with a mouse.

| Control | What the code does today | Target for the audit |
|---------|--------------------------|----------------------|
| `viz/index.html` | `lang="de"` while the UI is English | `lang` matches the English UI. The scatter player already uses `lang="en"`. |
| Start / Stop / Pareo Play | Glyph `▶` / `■` plus `title`, no `aria-label` | Snapshot name is `Start`, `Stop`, or `Write scenario`, not the glyph. `title` alone is weak. |
| Dice, report stars, `✕`, `◉`, `↻` | Glyph plus `title`; report stars have no `aria-pressed` | Same: action name in the snapshot. A selected star keeps `aria-pressed` in sync. |
| `iconButton` | Sets `aria-label` from `title` | New quiet icons keep using that helper. Decorative SVGs stay `aria-hidden="true"`. |
| Favorite and Pareo include stars | `aria-label` and `aria-pressed` stay in sync | Keep that pair. |
| `paramLabel` | `tabindex="0"` for help. The name binds only when `for` matches the control `id`, or the label wraps the control | A visible caption without `for` and without wrapping is a missing name. Placeholder is not a name. |
| DatasetPicker | Summary button text is the choice or `Choose datasets` / `Choose a file`. Filter has placeholder `Filter` only. No `aria-expanded`. Escape does not close | Summary names the choice. Filter has a name. Record open state, Escape, and where focus sits after a pick. |
| ParamEditor | `role="dialog"` and `aria-modal="true"`. Focus stays on the opener. Tab is not trapped. Escape leaves the dialog open. Overlay click closes. Focus does not return to the opener. Field labels have no `for` | Record that current behavior. Target: focus enters, Tab stays usable, Apply/Cancel work, close returns to the opener, Escape matches overlay. |
| `viz/js/dialog.js` | Every confirm moves focus to a button. Overlay click cancels. Only `askWorkflowDispatch` listens for Escape. No `role="dialog"`, `aria-modal`, or `aria-labelledby`. Focus does not return to the opener | Record Escape per dialog. Target for a repair: dialog role, labelled title, Escape cancels, focus returns. |
| Reports delete / archive errors | `window.confirm` / `window.alert` | Native dialogs are reachable. Record them; do not invent a second modal language unless asked. |
| Mode, place, algorithm, log/list chips | Selected state is class `on` only | Selected state is also `aria-pressed` or `aria-current`. Nav `active` should be `aria-current`. |
| `eyeToggle` | Class `on` and `.checked`, no `aria-pressed` | Pressed state is exposed. |
| Log dock | Status text changes without `aria-live`. Resize is pointer-only | Status is announced. Resize has a keyboard path, or the audit records that it does not. |
| Scatter player (`src/scatter.rs`) | Transport buttons are glyphs plus `title`. Speed / Time / X / Y captions are `span`, not `for` | Same name rules as Start/Stop. Player fields have names. |

## What to check

**Names.** Every control needs an accessible name in the snapshot. The name is the action or the field, not `▶`, `■`, `⚄`, `★`, or `Filter` as placeholder only.

Search these places when a name is missing: Start/Stop/Play, dice, report row icons, Settings `pathRow` and token, Pareo `paramLabel`, ParamEditor fields, DatasetPicker filter, add-list `from` / `to` / list, report filters in `report-path.js`, scatter player transport and axes.

**Keyboard.** Tab through the visible controls. Activate mode chips, log/list chips, dice, the picker, ParamEditor, Run and Algorithm New/Save/Delete, confirm modals, and the log dock.

- `paramLabel` sets `tabIndex = 0` and shows the `param-tip` on focus. A new dashboard parameter still needs a `HELP` entry in `viz/js/params.js`. The tip is `role="tooltip"` and is not wired with `aria-describedby`. Escape does not hide it; blur and mouseleave do.
- DatasetPicker: open, filter, fold a group, choose a row, close. Note `aria-expanded` and Escape.
- ParamEditor and confirm modals: follow the table above.

**Language.** `viz/index.html` `lang` matches the English dashboard. The scatter document keeps `lang="en"`.

**Landmarks and headings.** `nav` holds the four links and the license note. Each view has one `h2` in the title row. Do not invent extra nav areas.

**Live status and states.** Log-dock status, empty, error, loading, and offline text from [docs/ui/README.md](../../../docs/ui/README.md) appear as text in the snapshot.

**Canvas.** Charts and the scatter canvas need a readable alternative next to the figure: KPI table, legend, or player text. Color is never the only encoding.

**Focus and contrast.** The dashboard is a single dark theme (`--bg`, `--text`, `--muted`, `--accent`, `--danger`, `--ok` in `viz/css/dashboard.css`). Flag a missing visible focus ring on the dark background, muted text that disappears on `--panel`, and status that is color-only.

## Report

```
Accessibility (surface, hash):
  Critical: missing names, unreachable controls, focus lost in a modal
  Warnings: weak names, Escape/focus gaps, contrast, lang, live status
  Passed: …
```

Mark each current-vs-target gap from the table as Critical or Warning. A review leaves the code unchanged.
