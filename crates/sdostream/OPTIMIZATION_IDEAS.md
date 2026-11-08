# SDOstream Parallel-Pfad — Optimierungsideen

Ideen zum Merken, **nicht** als Roadmap oder TODO zum sofortigen Umsetzen.
Stand: Feature-Branch `feature/stream-point-perf` (mtree 2.0); ältere Instant/`perf`-Zahlen von 2026-08-05.

Messung: [`benches/PROFILE_FINDINGS.md`](benches/PROFILE_FINDINGS.md)
(Instant-Phasen + `perf`; Anleitung [`benches/FLAMEGRAPH.md`](benches/FLAMEGRAPH.md)).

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

**Bereits umgesetzt (Hot Path):** TLS-Needle-Reuse in `TreeIndex::knn*`, wiederverwendete Chunk-`rows` + Timestamp-Slices in `learn`, sequentieller Fast-Path bei `n ≤ 1`.

Parallel gewinnt vor allem durch paralleles Query/Requery. Weitere Rayon auf Mutationsphasen ohne Snapshot-/Merge-Semantik ist algorithmisch heikel.

### Was das Profile sagt (kurz)

| Phase | Instant (k=50 / k=200) | perf-Hinweis |
|-------|------------------------|--------------|
| Query | ~57% / ~55% | M-Tree (`ObjectNode::key`), **`Mutex` unter `knn_search` ~11%**, Hash; SIMD-Distanz nur ~1.5% |
| Rest  | ~27% / ~36% | u.a. `update_nearest` ~8% Self; malloc/free |
| Fit   | ~14% / ~6% | nicht in Top-1%-Symbolen |
| Sort  | ~1% / ~3% | nicht in Top-1%-Symbolen |

→ Hebel zuerst bei **kNN/M-Tree (inkl. Locks)** und **Alloc/Repair**, nicht bei Sort oder Fit-Feintuning.

---

## Ideen (nach Aufwand / Hebel, findings-gestützt)

### 1. `chunk_size` tunen (einfach, kein Code) — weiter hoch

- Zu klein (`1`/`8`) → Rayon-Overhead (bei `n≤1` inzwischen sequentieller Fast-Path); zu groß → längere sequentielle Sample/Observe-Phase, ältere Query-Snapshots.
- Praktischer Desktop-Bereich: **`128..=512`** (Benches oft `512`; Profile-Tests `128`). Sweep: `learn_chunk_size`.
- Findings: Query und Rest teilen sich ~80%+ — Chunk-Größe verschiebt diese Balance spürbar; nach Code-Änderungen neu messen.

### 2. Allokationen im Hot Path — teilweise erledigt

Erledigt: TLS-Needle in `sdo::tree_index` / `train`; `learn` ohne Index-/Timestamp-Kopie, `rows`-Buffer-Reuse.

Offen: kNN-Hit-`Vec`s, `replace` muss Coords weiterhin besitzen (`to_vec` beim Insert).

### 3. kNN / M-Tree (mittel–schwer) — höchster Hebel laut Profile

Ort: `sdo` / `mtree`, `search.rs` (`knn_need`, `query_row`), paralleles `query_chunk`.

Findings-getrieben (Priorität innerhalb dieser Idee):

1. **Lock-Contention** — `Mutex::lock_contended` hängt unter `knn_search` (~11% Self bei parallelem Query). Prüfen: welcher Lock im M-Tree/Sdo-Modell? Optionen: read-only Snapshot ohne Mutex, `RwLock`, sharded Struktur, oder weniger parallele Tiefe wenn Contention > Nutzen.
2. **Tree-Traversal / Lookups** — `ObjectNode::key`, `PlaceholderQueue`, `hash_one` dominieren Self-Time vs. Distanz. Tree-Parameter, weniger Node-Hopping, günstigere Key-/Hash-Pfade.
3. **Kleineres `knn_need`** — `max(x, candidate_k)` oft größer als nötig für Score; weniger Nachbarn → kürzere Suche (Scores/Semantik prüfen).
4. **SIMD-Distanz** — bereits `euclidean_f64_simd_avx` im Profile, aber nur ~1.5% Self → **nachrangig** gegenüber Locks/Tree.
5. Optional: approximatives kNN nur im Parallel-Mode (bewusst andere Scores dokumentieren).

### 4. Partielles Requery / nearest-Repair — bewusst **nicht** angehen

Heute: nach jedem Replace im Chunk **Full-Requery** aller Zeilen (seeded). Teuer (~Query-Anteil), aber einfach und korrekt.

Theoretisches Potenzial: nur „stale“ Zeilen neu abfragen. **Problem:** neu eingefügte Observer können in *jeder* Query erscheinen — Skip nur bei toten Hits ist korrectheitsgefährlich. Historisches `update_nearest`-Repair war teuer an Komplexität *und* Runtime. Full-Requery bleibt der Trade-off.

### 5. Fit entlasten (`update_observations`) (mittel) — nachrangig solange Fit ≪ Query

Ort: `model.rs`.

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

## Priorität (aktualisiert)

| Priorität | Maßnahme | Begründung |
|-----------|----------|------------|
| Hoch | M-Tree / kNN: Traversal, ggf. Contention neu profilen (mtree 2.0 ohne Mutex?) | Query+Requery ~55% |
| Hoch | `chunk_size` sweep + nachmessen (`128..=512`) | verschiebt Query vs. Rest |
| Mittel | Fit-Batching / weniger Fit-interne Requery | Fit ~6–14% |
| Später | ClustFit (Graph-kNN / DFS) schlanker | skaliert mit `#actives·χ` |
| Niedrig | Top-m Worst statt Fullsort | Sort ~1–3% bei k≤200 |
| Später | SIMD-Distanz weiter tunen | schon da, ~1.5% Self |
| **Nicht** | Partielles Requery / nearest-Repair | Korrektheit + Komplexität |
| Erledigt | TLS-Needle, learn-Buffer, `n≤1` ohne Rayon | — |

## Verwandte Dateien

- Pipeline: `crates/sdostream/src/pipeline.rs`, `learn.rs`
- Modell/Fit/Age: `crates/sdostream/src/model.rs`, `observer.rs`, `rank_cache.rs`
- Suche/Repair: `crates/sdostream/src/search.rs`
- Benches / Profile: `crates/sdostream/benches/`
