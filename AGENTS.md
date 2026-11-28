# AGENTS.md — Hinweise für KI-Agenten und Beiträger

Kurzkontext für Arbeit an diesem Workspace. Fachliche Architektur: [ARCHITECTURE.md](ARCHITECTURE.md). Nutzer-Einstieg: [README.md](README.md).

## Workspace

- Drei Crates: `sdo` (Batch), `sdostream` (Stream), `sdostream-clust` (Clustering).
- `mtree` kommt als **Path-Dependency** `../mtree` (nicht stillschweigend auf Git umstellen, ohne den Nutzer zu fragen).
- Sprache im Dialog mit dem Maintainer: **Deutsch**. Code/API-Kommentare und öffentliche Docs: README eher Englisch, ARCHITECTURE eher Deutsch — bestehende Konvention beibehalten.
- Keine Secrets committen; keine Force-Pushes auf `main`; Commits nur auf ausdrückliche Anweisung.

## Dokumentation aktuell halten

Bei **architekturelevanten** Änderungen (Pipeline-Phasen, Cutoff-/RkNN-Semantik, öffentliche APIs, Config-Defaults, Crate-Grenzen, Dependency-Versionen von mtree) **dieselbe Session** aktualisieren:

1. [ARCHITECTURE.md](ARCHITECTURE.md) — Typen, Datenfluss, Modulmaps, kNN/Graph/RkNN, Cutoff-Invalidierung
2. [README.md](README.md) — Features, Modul-Tabelle, Parameter-Defaults, Quick-Start, wenn sich die Nutzer-Oberfläche ändert

Nicht nur den Diff der letzten Commits spiegeln: vor dem Schreiben den **Ist-Zustand** im Code prüfen (Config-Defaults, wer wen aufruft). Doc-only-PRs sind ok, wenn Code schon voraus ist.

Kleine lokale Fixes (Tippfehler, private Hilfsfunktion ohne API-Wirkung) brauchen keine Doc-Runde.

## Architektur-Leitplanken (nicht ohne Absprache brechen)

- Batch-Punkte gehören **nicht** in den M-Tree; Chunk-`nearest` wird gepatcht (Layer C), nicht per Tree-RkNN.
- Insert/Replace-Cutoff-Affected: `rknn_from_observer` **nach** Insert (Identity-ε), nicht Needle-`rknn(coords)` mit ε=0.
- Stream-Active-Membership für den Active-Graphen über **faded** Actives (`sync_active_knn_graph_members`), nicht Batch-`SdoModel::is_active` (raw counts).
- Live-Graph: `k_max = x`. Active-Graph: `k_max = χ`, lazy enable wenn χ gesetzt — nicht `k_active = k`.
- `ActiveCutoff` (Active/Idle-Schwelle) ≠ `CutoffCache` (Density/Graph-Skalare).

## Tests

Nach Pipeline-/Cutoff-/Graph-Änderungen mindestens:

```bash
cargo test --workspace
```

Für Clust-Regression nach RkNN/Cutoff: auch `cargo test -p sdostream-clust --test cutoffs`.

## Sibling-Repos

- `../mtree` — Index + RkNN; Plan: `docs/RKNN_SDO_PLAN.md`
- `../sdo-benches` — orphan `benches/standalone` (Profiling)
- `../sdo-eval` — orphan `eval/standalone` (Evaluation)

Änderungen an mtree-APIs hier nur gegen die lokale Path-Version verdrahten; Tag-Pin separat klären.

## Scope

Keine unaufgeforderten Refactors, keine neuen Markdown-Dateien außer explizit gewünscht (diese Datei und Doc-Updates aus Auftrag sind erlaubt). Feature-Branches für größere Themen anlegen, wenn der Nutzer das will.
