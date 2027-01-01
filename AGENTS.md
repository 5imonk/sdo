# AGENTS.md — Hinweise für KI-Agenten und Beiträger

Kurzkontext für Arbeit an diesem Workspace. Fachliche Architektur: [ARCHITECTURE.md](ARCHITECTURE.md). Nutzer-Einstieg: [README.md](README.md).

## Workspace

- Drei Crates: `sdo` (Batch), `sdostream` (Stream), `sdostream-clust` (Clustering).
- `mtree` kommt als **Path-Dependency** `../mtree` (nicht stillschweigend auf Git umstellen, ohne den Nutzer zu fragen).
- Sprache im Dialog mit dem Maintainer: **Deutsch**. Code/API-Kommentare und öffentliche Docs: README eher Englisch, ARCHITECTURE eher Deutsch — bestehende Konvention beibehalten.
- Keine Secrets committen; keine Force-Pushes auf `main`; Commits nur auf ausdrückliche Anweisung.
- Lizenz LGPL-3.0-only. `LICENSE`, `COPYING` und `NOTICE` gehören zu diesem Tree.

## Thesis

Im Ordner [`thesis/`](thesis/) liegt die LaTeX-Fassung der Thesis (`thesis.tex`). Sie ist für den größten Teil die fachliche Quelle dieses Codes: Semantik, Formeln und Begründungen dort nachschlagen, bevor Annahmen über die Implementierung getroffen werden. Code und Thesis können auseinanderlaufen; bei Widerspruch den Ist-Zustand im Code prüfen und die Abweichung nicht stillschweigend „korrigieren“.

Das Repo der ursprünglichen Thesis-Implementierung liegt unter `../../Master_thesis/pysdoclust-stream` (`Repos/Master_thesis/pysdoclust-stream`). Dieser Workspace ist keine vollständige Kopie davon, folgt aber bei vielen Ideen sehr nah daran. Zum Abgleich der ursprünglichen Semantik dort nachsehen; Abweichungen hier nicht stillschweigend angleichen.

## Dokumentation aktuell halten

Bei **architekturelevanten** Änderungen (Pipeline-Phasen, Cutoff-/RkNN-Semantik, öffentliche APIs, Config-Defaults, Crate-Grenzen, Dependency-Versionen von mtree) **dieselbe Session** aktualisieren:

1. [ARCHITECTURE.md](ARCHITECTURE.md) — Typen, Datenfluss, Modulmaps, kNN/Graph/RkNN, Cutoff-Invalidierung
2. [README.md](README.md) — Features, Modul-Tabelle, Parameter-Defaults, Quick-Start, wenn sich die Nutzer-Oberfläche ändert
3. [crates/sdostream/docs/PIPELINE.md](crates/sdostream/docs/PIPELINE.md) — wenn sich die Reihenfolge der Stream-Phasen, `process` vs `process_core` oder Incremental vs Parallel ändert
4. [crates/sdostream/docs/SAMPLE.md](crates/sdostream/docs/SAMPLE.md) — wenn sich Sampling, Complementarity-IPW (`w(p)`/`w(o)`), `sample_mask`/Replace, Batch-Modes (Incremental vs Parallel) oder deren I/O ändern (auch wenn Clust nur `process_core` nutzt)
5. [crates/sdostream/docs/OBSERVE.md](crates/sdostream/docs/OBSERVE.md) — wenn sich Query-für-Observe, Observe/Fit-Hits (`obs_count`/`obs_at`), `w(o)` oder Batch-Age ändern
6. [crates/sdostream/docs/PREDICT.md](crates/sdostream/docs/PREDICT.md) — wenn sich Predict (`fit` nach dem Chunk, Active-Filter, `score`) ändert
7. [crates/sdostream-clust/docs/PIPELINE.md](crates/sdostream-clust/docs/PIPELINE.md), [PREDICT.md](crates/sdostream-clust/docs/PREDICT.md), [CLUSTER.md](crates/sdostream-clust/docs/CLUSTER.md) — wenn sich der Clust-Pfad, das Punktlabel oder Graph/L_ω ändern

Nicht nur den Diff der letzten Commits spiegeln: vor dem Schreiben den **Ist-Zustand** im Code prüfen (Config-Defaults, wer wen aufruft). Doc-only-PRs sind ok, wenn Code schon voraus ist.

Kleine lokale Fixes (Tippfehler, private Hilfsfunktion ohne API-Wirkung) brauchen keine Doc-Runde.

## Architektur-Leitplanken (nicht ohne Absprache brechen)

- Batch-Punkte gehören **nicht** in den M-Tree; Chunk-`nearest` wird gepatcht (Layer C), nicht per Tree-RkNN.
- Insert/Replace-Cutoff-Affected: `rknn_from_observer` **nach** Insert (Identity-ε), nicht Needle-`rknn(coords)` mit ε=0.
- Stream-Active-Membership für den Active-Graphen über **faded** Actives (`sync_active_knn_graph_members`), nicht Batch-`SdoModel::is_active` (raw counts).
- Live-Graph: `k_max = x`. Active-Graph: `k_max = max(reach, χ, active_x)`, lazy enable wenn χ gesetzt — nicht `k_active = k`. `reach = min(χ + buffer, n_active − 1)`, Buffer 0 bei `ζ = 1`.
- `ActiveCutoff` (Active/Idle-Schwelle) ≠ `CutoffCache` (Density/Graph-Skalare).

## Tests

Nach Pipeline-/Cutoff-/Graph-Änderungen mindestens:

```bash
cargo test --workspace
```

Für Clust-Regression nach RkNN/Cutoff: auch `cargo test -p sdostream-clust --test cutoffs`.

## Sibling-Repos

Dieselbe Remote [`5imonk/sdo`](https://github.com/5imonk/sdo). `main` ist die Bibliothek. Eval, Benches und die kleinen Experimente sind **Orphan-Branches** (kein gemeinsamer Verlauf mit `main`), jeweils als eigenes Worktree:

- `../mtree` — eigenes Repo [`5imonk/mtree`](https://github.com/5imonk/mtree), Teil des Algorithmus (M-Tree, Live-Graph, Active-RkNN); Plan: `docs/RKNN_SDO_PLAN.md`. Workspace-Pin `path = "../mtree"`, aktuell **2.1.2**
- `../sdo-eval` — orphan `eval/standalone` (Evaluation, Dashboard)
- `../sdo-benches` — orphan `benches/standalone` (Criterion, Phase-Profile)
- `../sdo-cluster-metrics` — orphan `experiment/cluster_metrics`
- `../sdo-ipw-sampling` — orphan `experiment/ipw-sampling`

Die ausführliche Karte steht in [`../sdo-eval/AGENTS.md`](../sdo-eval/AGENTS.md).

Änderungen an mtree-APIs hier nur gegen die lokale Path-Version verdrahten; Tag-Pin separat klären.

## Standalone-Repos (nicht Teil dieses Workspace)

Diese Repos liegen als **Sibling-Checkouts** neben `sdo` und gehören nicht zum
Workspace. Sie werden nicht mit `cargo test --workspace` abgedeckt.

| Repo | Pfad | Zweck | Hauptdateien |
|------|------|-------|-------------|
| `sdo-benches` | `~/Documents/Repos/rust/sdo-benches` | Criterion + Phase-Profile Performance-Benchmarks | `benches/stream.rs`, `benches/clust.rs`, `benches/rknn.rs`, `scripts/run_phase_profile.sh`, `out/phase_profile.md` |
| `sdo-eval` | `~/Documents/Repos/rust/sdo-eval` | ARFF-Stream-Datensatz-Evaluierung (Cluster-Label-Qualität) | `src/main.rs`, `benches/instructions.rs`, `ci/scenarios` |

### Wichtige Hinweise

- Beide nutzen **path-Dependencies** auf `../sdo/crates/*` (und `sdo` auf `../mtree`). Sie sind **keine** Workspace-Mitglieder.
- `cargo test --workspace` im `sdo`-Repo deckt diese Repos **nicht** ab.
- Änderungen an `sdo`-APIs (insb. `sdostream-clust`) müssen in beiden Standalone-Repos kompilieren — vor einem PR auf `main` sollte dort `cargo build` bzw. `cargo test` laufen.
- `sdo-benches` enthält die Basis-Messung für PR 4 (`benches/baseline.rs`, n=5000, k∈{50,200,500}, rate∈{0.05,0.15,0.4}, chi∈{0.05,0.15,0.4}).
- `sdo-eval` enthält die Evaluierung auf ARFF-Daten (Qualität, nicht Performance).

## Scope

Keine unaufgeforderten Refactors, keine neuen Markdown-Dateien außer explizit gewünscht (diese Datei und Doc-Updates aus Auftrag sind erlaubt). Feature-Branches für größere Themen anlegen, wenn der Nutzer das will.
