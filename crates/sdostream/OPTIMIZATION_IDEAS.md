# SDOstream Parallel-Pfad — Optimierungsideen

Ideen zum Merken, **nicht** als Roadmap oder TODO zum sofortigen Umsetzen.
Stand: aus Diskussion nach Python-/Rust-Benches (`learn_parallel` vs. Incremental/`row_wise`).

## Kontext

Im `StreamBatchMode::Parallel`-Pfad sind bereits parallel (Rayon):

- Phase 1: Query / kNN auf Modell-Snapshot (`query_chunk`)
- Phase 3: Repair (`update_nearest`)
- Phase 5: Predict (`score_point`)

Sequentiell (Modell-Mutation):

- Phase 2: Sample/Replace
- Phase 4: Fit (`update_observations` pro Zeile)
- Phase 6: Age (`update_age`)
- Worst-Queue: `observers_worst_first` vor Replace

Parallel gewinnt heute vor allem durch paralleles Query. Weitere Rayon auf Mutationsphasen ohne Snapshot-/Merge-Semantik ist algorithmisch heikel.

Vor konkreten Änderungen: profilieren (`perf` / `cargo flamegraph` auf `learn_parallel`), ob Query, Fit oder Sort dominiert.

---

## Ideen (nach Aufwand / Hebel)

### 1. `chunk_size` tunen (einfach, kein Code)

- Zu klein → Rayon-Overhead; zu groß → längere sequentielle Fit/Sample-Phase, ältere Query-Snapshots.
- Sweep existiert in `crates/sdostream/benches` (`learn_chunk_size`).
- Default in Python/Config: oft `512` — nur Startwert.

### 2. Allokationen im Hot Path (einfach–mittel)

Ort: `learn_chunk` (`learn.rs`), `sample_and_replace` (`pipeline.rs`).

- Pro Chunk neu: `indices`, `points: Vec<&[f64]>`, `timestamps` — wiederverwendbare Buffer oder Index-Range + Slice auf `data`.
- `replace(..., point.to_vec(), ...)` kopiert jeden Sample; bei hoher Sampling-Rate spürbar.

### 3. Fit entlasten (`update_observations`) (mittel)

Ort: `model.rs`.

- Rank-Cache aktuell oft pro Observer/Zeile gelockt → Updates batchen (ein Lock pro Chunk).
- Requery (`knn`), wenn `nearest.len() < x` — vermeiden, wenn Repair schon genug Nachbarn hält.
- Fit-Deltas sammeln, dann einmal anwenden (weniger `set_count`-Churn am M-Tree).

### 4. Worst-Queue statt Fullsort (mittel, bei großem `k`)

Ort: `observers_worst_first` (`observer.rs` / `model.rs`).

- Heute: alle `k` Observer sortieren `O(k log k)` mit teuren `obs/age`-Vergleichen.
- Alternative: nur Top-`m` Worst (Heap / `select_nth`), `m ≈` erwartete Samples im Chunk.
- Rank-Cache / `worst_index` stärker nutzen (Single-Replace-Pfad existiert schon).

### 5. `update_age` (klein–mittel)

Ort: `model.rs`.

- `O(k)` pro Chunk ist ok; `batch_age` / `powf` vorberechnen.
- Metas dichter speichern statt nur `HashMap`-Iteration (wenn Profiling das zeigt).

### 6. kNN / M-Tree (schwer, oft größter Hebel)

Ort: `sdo` Core + `search.rs` (`knn_need`, `query_row`).

- Query dominiert bei großen Chunks und hohem `k`/`dim`.
- SIMD-Distanz, Tree-Parameter, kleineres `knn_need` (`max(x, candidate_k)`).
- Optional: approximates kNN nur im Parallel-Mode (andere Scores → bewusst dokumentieren).

### 7. Bewusst nicht anfassen

- Sample/Replace und Fit am **einen** live Modell parallelisieren ohne neue Semantik.
- Shard-and-merge / multi-model Parallelismus = anderer Algorithmus, nicht „schnellerer Parallel-Pfad“.

---

## Priorität (Faustregel)

| Priorität | Maßnahme                         | Wann interessant              |
|-----------|----------------------------------|-------------------------------|
| Hoch      | `chunk_size`                     | immer zuerst messen           |
| Hoch      | weniger Alloc / `to_vec`         | Sampling / große Chunks       |
| Mittel    | Fit-Batching + Cache-Locks       | Fit im Profile dominant       |
| Mittel    | Top-m Worst statt Fullsort       | `k ≥ ~200`, viele Samples     |
| Schwer    | M-Tree / kNN                     | Query ≫ 50 % der Zeit         |

## Verwandte Dateien

- Pipeline: `crates/sdostream/src/pipeline.rs`, `learn.rs`
- Modell/Fit/Age: `crates/sdostream/src/model.rs`, `observer.rs`, `rank_cache.rs`
- Suche: `crates/sdostream/src/search.rs`
- Benches: `crates/sdostream/benches/`, `benches/test_sdostream_bench.py`
