---
name: sdo-mtree-wire
description: Wires sdo against the local mtree path dependency and keeps RkNN, live-graph, and active-graph API usage consistent. Use when calling or changing mtree APIs, bumping the mtree version, or editing insert, replace, kNN, or graph code.
when-to-use: mtree, path dependency, RkNN, Live-Graph, Active-RkNN, v2.1.2, rknn_from_observer
---

# sdo-mtree-wire

`mtree` ist Teil des Algorithmus und kommt als Path-Dependency `../mtree`. Die aktuelle Version steht in `../mtree/Cargo.toml`, im Workspace-`Cargo.toml` und im CI-Pin `.github/workflows/rust.yml`. Nicht aus dem Gedächtnis pinnen.

## Ablauf

1. Lokalen Stand lesen: `../mtree/Cargo.toml`, relevante mtree-APIs, `../mtree/docs/RKNN_SDO_PLAN.md`, plus `AGENTS.md` und `ARCHITECTURE.md` hier.
2. Änderungen an mtree-APIs **nur gegen die lokale Path-Version** in `sdo` verdrahten.
3. `path = "../mtree"` nicht stillschweigend auf Git umstellen. Tag-Pin, CI-`ref` und Versions-Bump separat mit dem Nutzer klären.
4. Architektur-Leitplanken einhalten, insbesondere:
   - Batch-Punkte gehören nicht in den M-Tree; Chunk-`nearest` wird gepatcht, nicht per Tree-RkNN.
   - Insert/Replace-Cutoff-Affected: `rknn_from_observer` **nach** Insert (Identity-ε), nicht Needle-`rknn(coords)` mit ε=0.
   - Stream-Active-Membership über faded Actives (`sync_active_knn_graph_members`).
   - Live-Graph `k_max = x`; Active-Graph `k_max = max(reach, χ, active_x)`.
5. Danach `sdo-verify`. Bei öffentlicher API-Wirkung zusätzlich `sdo-api-break`. Bei Semantik-Änderung `sdo-docs-sync`.

## Nicht tun

- mtree-API aus `sdo-eval` oder `sdo-benches` patchen. Änderungen gehören nach `../mtree`.
- CI von lokalem `../mtree` auf einen anderen Git-Ref umstellen, nur weil der lokale Tree voraus ist.
