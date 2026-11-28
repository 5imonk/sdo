# SDOstream Parallel-Pfad — Optimierungsideen

Ideen zum Merken, **nicht** als Roadmap oder TODO zum sofortigen Umsetzen.

Stand: migriert nach `sdo-benches` (2026-11-08); Prioritäten an frischer Instant-
Messung (mtree **v2.0.0**, sdo inkl. PR #18) ausgerichtet.
Details: [`PROFILE_FINDINGS.md`](PROFILE_FINDINGS.md),
[`out/phase_profile.md`](out/phase_profile.md). Ältere `perf`-Self-Times (Aug 2026 / v1) nur noch Kontext.

Messung: Instant-Phasen + Criterion + optional `perf`; Anleitung [`FLAMEGRAPH.md`](FLAMEGRAPH.md).

## Kontext

Im `StreamBatchMode::Parallel`-Pfad sind bereits parallel (Rayon, nur wenn Chunk `> 1` Zeile):

- Phase 1: Query / kNN auf Modell-Snapshot
- Phase 3: Seeded **Full-Requery** nach Replace (bewusst; kein partielles Repair)
- Phase 5: Predict (`score`)

Sequentiell (Modell-Mutation):

- Phase 2: Sample/Replace
- Phase 4: Observe / Fit
- Phase 6: Age
- Worst-Queue: `observers_worst_first` vor Replace

**Bereits umgesetzt (Hot Path):** TLS-Needle-Reuse in `TreeIndex::knn*`, wiederverwendete Chunk-`rows` + Timestamp-Slices in `learn`, sequentieller Fast-Path bei `n ≤ 1` (PR #18 / `stream-point-perf`).

Parallel gewinnt vor allem durch paralleles Query/Requery. Weitere Rayon auf Mutationsphasen ohne Snapshot-/Merge-Semantik ist algorithmisch heikel.

### Was das Profile sagt (kurz, 2026-11-08 Instant)

| Phase | stream k=50 / k=200 / k=500 | Hinweis |
|-------|-----------------------------|---------|
| Query+Requery | ~45% / ~34% / ~20% | fällt mit `k` |
| Density (IPW) | ~8% / ~36% / ~62% | **dominant** ab k≈200 |
| Observe / Sort | ~19+5% / ~9+5% / ~4+3% | nachrangig |
| ClustFit (clust) | ~24% / ~69% / ~84% | **dominant** für clust |

→ Stream: zuerst **Density/IPW** und `chunk_size`, dann kNN/M-Tree.
→ Clust: zuerst **ClustFit**. mtree-2.0-Mutex weg; Traversal weiter relevant bei kleinem k.

---

## Ideen (nach Aufwand / Hebel, findings-gestützt)

### 1. `chunk_size` tunen (einfach, kein Code) — weiter hoch

- Zu klein (`1`/`8`) → Rayon-Overhead (bei `n≤1` inzwischen sequentieller Fast-Path); zu groß → längere sequentielle Sample/Observe-Phase, ältere Query-Snapshots.
- Praktischer Desktop-Bereich: **`128..=512`** (Suite-Default `256`; Sweep `*_chunk`).
- Findings: Query und Rest teilen sich ~80%+ — Chunk-Größe verschiebt diese Balance spürbar; nach Code-Änderungen neu messen.

### 2. Allokationen im Hot Path — teilweise erledigt

Erledigt: TLS-Needle in `sdo::tree_index` / `train`; `learn` ohne Index-/Timestamp-Kopie, `rows`-Buffer-Reuse.

Offen: kNN-Hit-`Vec`s, `replace` muss Coords weiterhin besitzen (`to_vec` beim Insert).

### 3. kNN / M-Tree (mittel–schwer) — höchster Hebel laut Profile

Ort: `sdo` / `mtree`, `search.rs` (`knn_need`, `query_row`), paralleles `query_chunk`.
Fortsetzung mtree-seitig: Sibling `../mtree/docs/PERF_NEXT_SDO_SAFE.md`.

Findings-getrieben (Priorität innerhalb dieser Idee):

1. **Lock-Contention** — historisch `Mutex::lock_contended` unter `knn_search` (~11% Self). mtree 2.0: kein per-node Tree-`Mutex`; Value-Pfad / andere Locks ggf. neu profilen.
2. **Tree-Traversal / Lookups** — `ObjectNode::key`, `PlaceholderQueue`, `hash_one` dominieren Self-Time vs. Distanz. Tree-Parameter, weniger Node-Hopping, günstigere Key-/Hash-Pfade.
3. **Kleineres `knn_need`** — `max(x, candidate_k)` oft größer als nötig für Score; weniger Nachbarn → kürzere Suche (Scores/Semantik prüfen).
4. **SIMD-Distanz** — bereits `euclidean_f64_simd_avx` im Profile, aber nur ~1.5% Self → **nachrangig** gegenüber Locks/Tree.
5. Optional: approximatives kNN nur im Parallel-Mode (bewusst andere Scores dokumentieren).

### 4. Partielles Requery / nearest-Repair — Default bleibt Full-Requery

Heute: nach jedem Replace im Chunk **Full-Requery** aller Zeilen (seeded). Teuer (~Query-Anteil), aber einfach und korrekt.

Theoretisches Potenzial: nur „stale“ Zeilen neu abfragen. **Problem:** neu eingefügte Observer können in *jeder* Query erscheinen — Skip nur bei toten Hits ist korrectheitsgefährlich. Historisches `update_nearest`-Repair war teuer an Komplexität *und* Runtime. Full-Requery bleibt der **Default-Trade-off**.

Ideensammlung (RkNN, Cutoff-first, Side-Graph, Index-Alternativen, Approx erlaubt):
[`RKNN_INCREMENTAL_IDEAS.md`](RKNN_INCREMENTAL_IDEAS.md) — nicht als Umsetzungsauftrag.

### 5. Fit entlasten (`update_observations`) (mittel) — nachrangig solange Fit ≪ Query

Ort: `model.rs` in `../sdo/crates/sdostream`.

- Rank-Cache: Updates batchen (ein Lock pro Chunk).
- Requery (`knn`), wenn `nearest.len() < x` — vermeiden, wenn Repair schon genug hält (spart **Query**-Zeit im Fit-Pfad).
- Fit-Deltas sammeln, weniger `set_count`-Churn am M-Tree.
- Findings: Fit nur ~6–14% Instant, kein Top-Symbol → erst angehen wenn Query/Repair/Alloc schon enger sind, oder wenn Fit-Requery im Flamegraph als kNN auftaucht.

### 6. Worst-Queue statt Fullsort (mittel) — niedriger Hebel bei k≤200

Ort: `observers_worst_first` (`observer.rs` / `model.rs`).

- Heute: Fullsort `O(k log k)`. Alternative: Top-`m` Worst (Heap / `select_nth`).
- Findings: Sort ~1–3% Instant, nicht in perf-Top → **nur** bei deutlich größerem `k` oder extrem vielen Samples pro Chunk interessant.

### 7. `update_age` (klein–mittel) — nur wenn Rest danach noch groß

Ort: `model.rs`.

- `batch_age` / `powf` vorberechnen; dichtere Meta-Speicherung statt nur `HashMap`-Iteration.
- Findings: Age nicht als Top-Symbol gesehen — nach Query/Repair erneut profilieren.

### 8. Bewusst nicht anfassen

- Sample/Replace und Fit am **einen** live Modell parallelisieren ohne neue Semantik.
- Shard-and-merge / multi-model Parallelismus = anderer Algorithmus, nicht „schnellerer Parallel-Pfad“.

---

## Priorität (aktualisiert 2026-11-08)

| Priorität | Maßnahme | Begründung |
|-----------|----------|------------|
| Hoch | Density / complementarity-Pfad schlanker (stream) | ~36–62% Instant bei k≥200 |
| Hoch | ClustFit (Graph-kNN / DFS) schlanker | ~69–84% Instant bei k≥200 |
| Hoch | `chunk_size` ≥128 (clust nie 1; Prefer 256–512+) | Criterion: clust chunk1 ~82 s |
| Mittel | M-Tree / kNN Traversal (`perf` unter 2.0) | Query+Requery noch ~20–45% |
| Mittel | Fit-Batching / weniger Fit-interne Requery | Observe ~4–19% |
| Niedrig | Top-m Worst statt Fullsort | Sort ~3–5% |
| Später | SIMD-Distanz weiter tunen | hist. ~1.5% Self |
| **Nicht** (Default) | Partielles Requery / nearest-Repair | Korrektheit + Komplexität; Ideen: [`RKNN_INCREMENTAL_IDEAS.md`](RKNN_INCREMENTAL_IDEAS.md) |
| Erledigt | TLS-Needle, learn-Buffer, `n≤1` ohne Rayon; Tree-Mutex | PR #18 / mtree 2.0 |

## Verwandte Dateien

- Pipeline: `../sdo/crates/sdostream/src/pipeline.rs`, `learn.rs`
- Modell/Fit/Age: `../sdo/crates/sdostream/src/model.rs`, `observer.rs`, `rank_cache.rs`
- Suche/Repair: `../sdo/crates/sdostream/src/search.rs`
- Diese Suite: [`benches/`](benches/), [`src/bin/phase_profile.rs`](src/bin/phase_profile.rs)
- mtree next: `../mtree/docs/PERF_NEXT_SDO_SAFE.md`
- RkNN / incremental Ideen: [`RKNN_INCREMENTAL_IDEAS.md`](RKNN_INCREMENTAL_IDEAS.md)
- RkNN-Algorithmen & Implementierungen: [`RKNN_ALGORITHMS.md`](RKNN_ALGORITHMS.md)
- Achtert metric RkNN (Idee B) Fit/Aufwand: [`RKNN_ACHTERT_FIT.md`](RKNN_ACHTERT_FIT.md)
- RDT approx RkNN Fit/Impl-Fragen: [`RKNN_RDT_FIT.md`](RKNN_RDT_FIT.md)
- Oracle + Cutoff-first (Idee C): [`RKNN_ORACLE_IDEE_C.md`](RKNN_ORACLE_IDEE_C.md)
