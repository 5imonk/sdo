---
name: sdo-docs-sync
description: Updates sdo architecture docs after architecture-relevant code changes. Use when pipeline phases, cutoff or RkNN semantics, public APIs, config defaults, crate boundaries, or the mtree dependency version change.
when-to-use: ARCHITECTURE.md, PIPELINE.md, SAMPLE.md, OBSERVE.md, PREDICT.md, CLUSTER.md, config defaults, public API
---

# sdo-docs-sync

Dokumentation in **derselben Session** nachziehen, in der sich die Architektur ändert. Kleine lokale Fixes brauchen keine Doc-Runde. Keine neuen Markdown-Dateien anlegen, außer der Nutzer verlangt das ausdrücklich.

## Ablauf

1. **Ist-Zustand im Code lesen**, nicht nur den letzten Diff. Config-Defaults, Aufrufer und Phasenreihenfolge prüfen.
2. Nur die betroffenen Dateien aktualisieren:

| Änderung | Datei |
|----------|--------|
| Typen, Datenfluss, Modulmaps, kNN/Graph/RkNN, Cutoff-Invalidierung | `ARCHITECTURE.md` |
| Features, Modul-Tabelle, Parameter-Defaults, Quick-Start, Nutzer-Oberfläche | `README.md` |
| Stream-Phasen, `process` vs `process_core`, Incremental vs Parallel | `crates/sdostream/docs/PIPELINE.md` |
| Sampling, Complementarity-IPW (`w(p)`/`w(o)`), `sample_mask`/Replace, Batch-Modes | `crates/sdostream/docs/SAMPLE.md` |
| Query-für-Observe, `obs_count`/`obs_at`, `w(o)`, Batch-Age | `crates/sdostream/docs/OBSERVE.md` |
| Predict (`fit` nach dem Chunk, Active-Filter, `score`) | `crates/sdostream/docs/PREDICT.md` |
| Clust-Pfad, Punktlabel, Graph/`L_ω` | `crates/sdostream-clust/docs/PIPELINE.md`, `PREDICT.md`, `CLUSTER.md` |

3. Bestehende Sprachkonvention beibehalten: README eher Englisch, ARCHITECTURE und Crate-Docs eher Deutsch.
4. Doc-only-PRs sind in Ordnung, wenn der Code schon voraus ist.

## Nicht tun

- Thesis- oder Python-Semantik stillschweigend in die Docs schreiben, wenn der Code abweicht. Dafür `sdo-thesis-delta`.
- Architektur-Leitplanken in `AGENTS.md` ohne Absprache ändern.
