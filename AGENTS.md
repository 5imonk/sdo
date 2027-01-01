# AGENTS.md — Notes for agents and contributors

Short context for work in this workspace. What the app can do, and which run kinds, views, and artifacts exist: [APP.md](APP.md) — read that before guessing a task from the diff alone. User entry (flags, defaults, examples): [README.md](README.md). The target contract, including UI pictures: [docs/README.md](docs/README.md). Library and thesis: sibling checkout `../sdo`.

## Repo and branch

This folder is a worktree of [`5imonk/sdo`](https://github.com/5imonk/sdo) (`origin`), not its own repository. The folder name is only the local checkout. Issues, PRs, CI, and files on GitHub belong on that remote.

`main` holds the library and the thesis. Evaluation, benches, and the small experiments are **orphan** branches: they share no history with `main` and are checked out as sibling worktrees. Do not look for a separate GitHub repo named after the folder.

```
rust/
  sdo/                    # main — library + thesis
  sdo-eval/               # eval/standalone — this tree
  sdo-benches/            # benches/standalone — Criterion + phase profile
  sdo-cluster-metrics/    # experiment/cluster_metrics
  sdo-ipw-sampling/       # experiment/ipw-sampling
  mtree/                  # own repo 5imonk/mtree
  data/                   # datasets; default --data-dir
```

| Worktree | Branch | Contents |
|----------|--------|----------|
| `../sdo` | `main` | Crates `sdo`, `sdostream`, `sdostream-clust`; [`thesis/thesis.tex`](../sdo/thesis/thesis.tex) |
| `.` (this tree) | `eval/standalone` | Eval CLI, dashboard, reports |
| `../sdo-benches` | `benches/standalone` | Criterion benches and phase-profile tooling |
| `../sdo-cluster-metrics` | `experiment/cluster_metrics` | Isolated Python cluster-shape experiment |
| `../sdo-ipw-sampling` | `experiment/ipw-sampling` | Isolated Python IPW observer-sampling experiment |
| `../mtree` | `main` on `5imonk/mtree` | M-Tree, Live graph, Active RkNN graph |

Path dependencies of this tree point at `../sdo/crates/sdostream-clust` and `../sdo/crates/sdostream`. The `sdo` workspace pins `mtree` with `path = "../mtree"` (currently **2.1.2**, Live, Active RkNN, and batched queries). Do not silently switch either dependency to git.

**mtree is part of the algorithm.** Observer coordinates are M-Tree keys. kNN queries, the All-Live graph (`k_max = x`), and the Active-RkNN graph (clustering, `k_max = reach` once χ is set) come from that crate. Replace, cutoff invalidation, and graph refresh go through its RkNN API. Semantics: [`../sdo/ARCHITECTURE.md`](../sdo/ARCHITECTURE.md), [`../sdo/AGENTS.md`](../sdo/AGENTS.md), [`../mtree/docs/RKNN_SDO_PLAN.md`](../mtree/docs/RKNN_SDO_PLAN.md). Do not patch the mtree API from this tree; changes belong in `../mtree` and stay on the local path version.

### This tree (`eval/standalone`)

```
sdo-eval/
├── src/         # CLI, experiment, search, baselines, metrics, report, scatter
├── viz/         # dashboard (vanilla JS)
├── scripts/     # viz server, synthetic/real runners, CI helpers
├── ci/          # scenario drafts for GitHub Actions
├── docs/        # target contract: algorithms, KPIs, protocol, UI pictures
├── tests/
└── out/         # gitignored reports; runs, searches, experiments, pareo
```

Wall-clock Criterion runs and the phase profile live on `benches/standalone` (`../sdo-benches`). The Python experiments on `experiment/*` are separate from `--experiment` in this CLI.

## Workspace

- One binary: `sdostream-clust-eval` (`src/main.rs`), plus a lib of the same crate (`src/lib.rs`) so tests can link it.
- Data lives outside the tree (default `--data-dir ../data`). Reports live under `out/` (gitignored): `runs/`, `searches/`, `experiments/`, and `pareo/`.
- The dashboard (`viz/`), CLI help, README, and these instruction files are **English**. The thesis in `../sdo` stays German.
- Do not commit secrets. Do not force-push `main`. Commit only when explicitly asked.
- License: LGPL-3.0-only. `LICENSE`, `COPYING`, and `NOTICE` belong in this tree.

## Thesis

The technical source is the LaTeX thesis in the **sdo** repo: [`../sdo/thesis/thesis.tex`](../sdo/thesis/thesis.tex) (bibliography: `thesis.bib`). Look up semantics, formulas, and reasons (SDOstreamclust, metrics, parameters, evaluation) there before assuming how the implementation works. Code in `../sdo` and this eval CLI can diverge from the thesis; when they disagree, check the code as it is and do not silently "correct" the divergence.

## Read the target before a visible change

Before a change that the user can see, read the matching page under [docs/](docs/README.md): the algorithm, the KPI or aggregation page, the protocol, the artifacts, or the UI picture of that surface and mode. If the change contradicts that page, challenge the contradiction first. Do not patch one surface and leave the target behind. Update the target, the algorithm page, and [DESIGN.md](DESIGN.md) in the same session.

A new behavior follows the target, not the old star, fork, or dataset list. [APP.md](APP.md) and [README.md](README.md) describe the current binary.

## Keep every surface in sync

An instruction often names only one place (a CLI flag, one view, one plot). The same meaning almost always sits on several surfaces. Before finishing, **search every affected place in the current code and change it too**, even if the request named only one.

Align a new surface with [DESIGN.md](DESIGN.md). A new control or a later redesign is recorded there first; the code follows the table.

| Surface | Where |
|---------|--------|
| CLI | `src/main.rs` (clap), defaults, help |
| Run logic | `src/experiment.rs`, `grid.rs`, `tpe_search.rs`, `baselines/` |
| Reports | `src/report.rs` — `summary.csv` / `summary.md` / `index.html`, search CSVs |
| Scatter | `src/scatter.rs` and the player in `viz/js/views/viz.js` |
| Dashboard | `viz/index.html`, `viz/js/views/{run,results,viz,searchspace,experiments,pareo,settings}.js`, `viz/js/params.js`, [DESIGN.md](DESIGN.md), [docs/ui/](docs/ui/README.md) |
| Server | `scripts/viz_server.py` (one run, `out/`, form state) |
| Shell runs | `scripts/run_synthetic.sh`, `scripts/run_example_real.sh` (`example/`, `real/`, `external/`) |

Typical couplings that hit more than the named file:

- A new or changed hyperparameter flag: clap, config passed to `SdoStreamClust`, search space (`grid` / random / TPE), form `#trial` / `#random` / `#optimizer` (`params.js`, `run.js`), form state, columns in `summary.csv` / `search.csv` / Markdown / `index.html`, experiment view, shell scripts when they forward the flag.
- A metric or ranking (`--metric`, window, `--score-offset`, noise `−1`): `src/metrics.rs`, search ranking, KPI table in `#results` and `#experiments`, report header.
- A scatter field (observer, cutoff, labels, warmup): JSON from `scatter.rs` **and** canvas/sidebar/table in `#viz`.
- Trial slots (`trials/trial-*`, `.active-trial`, search vs single run): `src/slots.rs`, `#results`, `#trial`, server.

After the diff, check that the flag name, default, and unit are the same thing in the CLI, the GUI, and the report. A view that only displays the value counts.

A new or changed dashboard parameter gets a `param-tip` in the same session (`HELP` in `viz/js/params.js`, bound with `paramLabel` / `bindHelp`). The tip states what the value does, its default, and how it differs from a flag that sounds alike (for example `window`, `horizon`, `cmm-horizon`, and `ts-window`). [DESIGN.md](DESIGN.md) records the control. A label whose flag name does not carry the effect is a gap until it has a tip.

## Keep the docs current

When a change is visible to the user (flags, defaults, report files, dashboard behavior, data layout), update [README.md](README.md) to the current state **in the same session** (tables, examples, dashboard section). Doc-only is fine when the code is already ahead.

[APP.md](APP.md) is the capability overview for new tasks (run kinds, artifacts, dashboard views). KPI and aggregator definitions live in `docs/`. Update APP as soon as what the app can do, or which surfaces and report files exist, changes — not only when a flag default moves. Plain flag defaults and examples stay in the README. A target change updates the matching page under `docs/` in the same session.

Small local fixes (typos, private help with no effect on the CLI, reports, or `viz/`) do not need a doc pass. New Markdown outside `docs/` still needs an explicit request. A change to a documented target updates that page in `docs/`.

## Library

Sampling, observe, predict, cutoff, graph, and label semantics live in `../sdo` ([`../sdo/AGENTS.md`](../sdo/AGENTS.md), `crates/sdostream/docs/`, `crates/sdostream-clust/docs/`). The index those crates search — M-Tree, Live graph, Active RkNN — is `../mtree`. This tree only wires them up and evaluates them. Do not patch the sdo or mtree API from here unless the user wants that. The library ref must contain `learn_with_observer_scatter` / `observer_scatter_snapshot`.

## Tests

```bash
cargo test
```

Use release for runs on real ARFFs (`cargo run --release`); debug is noticeably slow around 10k rows. The dashboard is static JS without a test runner: check affected views in the browser against `python3 scripts/viz_server.py` (`http://127.0.0.1:8766/viz/`), not only the CLI path.

## Scope

No unsolicited refactors. Do not commit `out/` or datasets. Open a feature branch for larger topics when the user wants that.
