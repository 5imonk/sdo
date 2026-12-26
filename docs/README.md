# Target contract

These pages are the target picture for `sdo-eval`. The running CLI and dashboard still follow [APP.md](../APP.md) and [README.md](../README.md) until the implementation lands. Where a page says **today**, that sentence describes the current binary. Everything else is the contract the next implementation must meet.

The thesis in `../sdo` is the starting point, not this contract. Baselines stay in this tree.

| Page | What it holds |
|------|----------------|
| [algorithms/sdostream-c.md](algorithms/sdostream-c.md), [sdostream.md](algorithms/sdostream.md), [dbstream.md](algorithms/dbstream.md), [denstream.md](algorithms/denstream.md), [clustream.md](algorithms/clustream.md) | One file per algorithm: purpose, every parameter, default, dependency, searchable |
| [studies/optimizer.md](studies/optimizer.md) | Single-objective search: random, grid, TPE, DE |
| [studies/pareo.md](studies/pareo.md) | Multi-objective study |
| [kpis/clustering.md](kpis/clustering.md) | Clustering scores and their parameters |
| [kpis/outlier.md](kpis/outlier.md) | Outlier scores and their parameters |
| [aggregation.md](aggregation.md) | Repeat, file, horizon, and neighbor-ratio operators |
| [protocol.md](protocol.md) | Task, labels, windows, repeats, one-shot |
| [artifacts.md](artifacts.md) | Run, search, experiment, and Pareo layout |
| [remote-setup.md](remote-setup.md) | GitHub token, storage, and a second person's setup |
| [ui/](ui/README.md) | One target picture per surface and mode |

A visible change reads the matching target first. A change that contradicts it is challenged before it is patched. The target, the algorithm page, and [DESIGN.md](../DESIGN.md) are updated in the same session.
