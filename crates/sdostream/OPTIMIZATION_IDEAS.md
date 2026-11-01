# SDOstream Parallel-Pfad — Optimierungsideen

Ideen zum Merken, **nicht** als Roadmap oder TODO zum sofortigen Umsetzen.
Stand: nach Rust-Benches und Profiling `learn_parallel` (2026-08-05).

Messung: [`benches/PROFILE_FINDINGS.md`](benches/PROFILE_FINDINGS.md)
(Instant-Phasen + `perf`; Anleitung [`benches/FLAMEGRAPH.md`](benches/FLAMEGRAPH.md)).

## Kontext

Im `StreamBatchMode::Parallel`-Pfad sind bereits parallel (Rayon):

- Phase 1: Query / kNN auf Modell-Snapshot (`query_chunk`)
- Phase 3: Seeded Re-Query nach Replace (kein manuelles Nearest-Repair mehr)
- Phase 5: Predict (`score`)

Sequentiell (Modell-Mutation):

- Phase 2: Sample/Replace
- Phase 4: Fit (`update_observations` pro Zeile)
- Phase 6: Age (`update_age`)
- Worst-Queue: `observers_worst_first` vor Replace

Parallel gewinnt heute vor allem durch paralleles Query. Weitere Rayon auf Mutationsphasen ohne Snapshot-/Merge-Semantik ist algorithmisch heikel.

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

- Zu klein → Rayon-Overhead; zu groß → längere sequentielle Fit/Sample-Phase, ältere Query-Snapshots.
- Sweep: `crates/sdostream/benches` (`learn_chunk_size`). Default oft `512`.
- Findings: Query und Rest teilen sich ~80%+ — Chunk-Größe verschiebt diese Balance spürbar; zuerst messen.

### 2. Allokationen im Hot Path (einfach–mittel) — hoch (perf: malloc/free)

Ort: `learn_chunk` (`learn.rs`), `sample_and_replace` (`pipeline.rs`), kNN-Ergebnisvektoren.

- Pro Chunk neu: `indices`, `points`, `timestamps` — Buffer wiederverwenden oder Index-Range + Slice.
- `replace(..., point.to_vec(), ...)` kopiert jeden Sample.
- Findings: `malloc` / `_int_free` / `memmove` sichtbar unter Query und `update_nearest` — weniger temporäre `Vec`s in kNN/Repair hilft Query *und* Rest.

### 3. kNN / M-Tree (mittel–schwer) — höchster Hebel laut Profile

Ort: `sdo` / `mtree`, `search.rs` (`knn_need`, `query_row`), paralleles `query_chunk`.

Findings-getrieben (Priorität innerhalb dieser Idee):

1. **Lock-Contention** — `Mutex::lock_contended` hängt unter `knn_search` (~11% Self bei parallelem Query). Prüfen: welcher Lock im M-Tree/Sdo-Modell? Optionen: read-only Snapshot ohne Mutex, `RwLock`, sharded Struktur, oder weniger parallele Tiefe wenn Contention > Nutzen.
2. **Tree-Traversal / Lookups** — `ObjectNode::key`, `PlaceholderQueue`, `hash_one` dominieren Self-Time vs. Distanz. Tree-Parameter, weniger Node-Hopping, günstigere Key-/Hash-Pfade.
3. **Kleineres `knn_need`** — `max(x, candidate_k)` oft größer als nötig für Score; weniger Nachbarn → kürzere Suche (Scores/Semantik prüfen).
4. **SIMD-Distanz** — bereits `euclidean_f64_simd_avx` im Profile, aber nur ~1.5% Self → **nachrangig** gegenüber Locks/Tree.
5. Optional: approximatives kNN nur im Parallel-Mode (bewusst andere Scores dokumentieren).

### 4. Repair entlasten (`update_nearest`) (mittel) — neu aus perf

Ort: `search.rs` (`update_nearest`, `insert_sampled_observers`).

- Findings: ~8% Self-Time; Teil des Instant-„Rest“ (~27–36%).
- Weniger Arbeit wenn `batch_new` leer (Fast-Path nur `retain` / skip).
- Distanz zu neuen Observern: heute skalarer Loop in `observer_distance` — an SIMD-/gemeinsamen Distanz-Helper anbinden falls Repair nach Query-Opt noch groß ist.
- Alloc: `nearest.push` / `retain` ohne unnötige Reallocs; Kapazität vorhalten.
- Vermeiden, dass Repair oder Predict erneut volles `knn` triggert (`score_point` / Fit-Requery), wenn die Liste nach Repair schon reicht.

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

## Priorität (nach Findings 2026-08-05)

| Priorität | Maßnahme | Begründung aus Profile |
|-----------|----------|-------------------------|
| Hoch | M-Tree / kNN: **Locks**, Traversal, `knn_need` | Query ~55%; Mutex+`ObjectNode::key` Top-Self |
| Hoch | Alloc / Buffer-Reuse / weniger `to_vec` | malloc/free im Hot Path |
| Hoch | `chunk_size` sweep + nachmessen | verschiebt Query vs. Rest |
| Mittel | Repair (`update_nearest`) schlanker | ~8% Self; großer Rest-Anteil |
| Niedrig–Mittel | Fit-Batching / weniger Fit-Requery | Fit ~6–14%; Requery trifft wieder kNN |
| Niedrig | Top-m Worst statt Fullsort | Sort ~1–3% bei k≤200 |
| Später | SIMD-Distanz weiter tunen | schon da, ~1.5% Self |
| Später | `update_age`-Layout | nicht dominant im aktuellen Profile |

## Verwandte Dateien

- Pipeline: `crates/sdostream/src/pipeline.rs`, `learn.rs`
- Modell/Fit/Age: `crates/sdostream/src/model.rs`, `observer.rs`, `rank_cache.rs`
- Suche/Repair: `crates/sdostream/src/search.rs`
- Benches / Profile: `crates/sdostream/benches/`
