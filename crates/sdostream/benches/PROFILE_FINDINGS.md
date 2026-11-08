# learn_parallel — Profiling Findings

Stand Instant (mtree 2.0 / `feature/stream-point-perf`): siehe
[`phase_profile_learn_parallel.txt`](phase_profile_learn_parallel.txt)
(`chunk_size=128`, `n=10_000`, `dim=32`, 3 Repeats). Ältere `perf`-Zahlen unten: 2026-08-05.

Wiederholen: [`FLAMEGRAPH.md`](FLAMEGRAPH.md), Instant-Test
`cargo test -p sdostream --features profile --release profile_learn_parallel_phases -- --nocapture`
(und analog `-p sdostream-clust` für ClustFit).

---

## Kurzfazit

**sdostream:** Query + Full-Requery zusammen oft ~40–50%; bei `k=200` rücken Sample/Sort stärker nach vorne.
Full-Requery nach Replace bleibt bewusst (kein partielles Repair).
**sdostream-clust:** bei `k=200` dominiert **ClustFit** (~50%) — bewusst später.

`Mutex::lock_contended` in älteren Traces: unter **mtree 2.0** kein Tree-`Mutex` mehr; bei Bedarf neu mit `perf` prüfen.

---

## 1. Wall-Clock-Phasen (Instant)

Methode: Timer um `query_chunk`, `observers_worst_first`, `update_observations`;
Rest = Sample/Replace + Repair + Predict + Age + Alloc.
Rohdaten: [`phase_profile_learn_parallel.txt`](phase_profile_learn_parallel.txt)
(Werte können je nach Machine leicht schwanken).

| Setting | Query | Fit | Sort | Rest | Dominant |
|---------|------:|----:|-----:|-----:|----------|
| k=50    | ~57%  | ~14% | ~1% | ~27% | Query |
| k=200   | ~53–55% | ~6% | ~3% | ~36% | Query |

- Sort steigt mit `k`, bleibt aber ≪ 5%.
- Rest wächst mit `k=200` (mehr Repair/Predict/Tree-Arbeit pro Chunk).

---

## 2. `perf report` (Self-Time, `--no-children`)

Erfolgreicher Lauf: `sdostream_bench` direkt unter `perf record` (~1.9k Samples).
Self-Time fragmentiert Blattfunktionen — Query erscheint nicht als ein Symbol `query_chunk`.

### Top-Signale (gerundet)

| Overhead | Symbol | Phase / Deutung |
|---------:|--------|-----------------|
| ~21% | `mtree::…::ObjectNode::key` | Query — Tree-Traversal |
| ~11% | `Mutex::lock_contended` → `knn_search` | Query — Rayon-Contention am M-Tree |
| ~8% | `sdostream::search::update_nearest` | Rest / Repair (Phase 3) |
| ~5–6% | `DefaultHasher` / `hash_one` | Query-nah (Lookups) |
| ~3–4% | `malloc` / free / `memmove` | Alloc (Query + Repair) |
| ~2–3% | `MTree::knn_search`, `PlaceholderQueue`, `SdoModel::coords` | Query |
| ~1.5% | `euclidean_f64_simd_avx` | Query — Distanz (klein vs. Tree/Locks) |

**Nicht** in den Top ≥1%: `update_observations` (Fit), `observers_worst_first` (Sort).

### Lesart

1. Query-Kosten = vor allem **M-Tree-Struktur + Locks + Hashing**, nicht der Distanz-Kernel.
2. `update_nearest` (~8% Self) erklärt einen klaren Teil des Instant-„Rest“.
3. Fit/Sort fehlen oben → Instant-Anteile bestätigt.

Caveat: `--no-children` summiert Phasen nicht zu 100%. Für Stack-Breite Flamegraph
(`flamegraph_learn_parallel.svg`, lokal, gitignored) ergänzend nutzen.

---

## 3. Ideen → siehe [`OPTIMIZATION_IDEAS.md`](../OPTIMIZATION_IDEAS.md)

Prioritäten und konkrete Hebel sind dort findings-gestützt aktualisiert
(Locks unter `knn_search`, Repair/`update_nearest`, Alloc vor Fit/Sort).

Kurz:

| Hebel | Priorität |
|-------|-----------|
| M-Tree/kNN (Locks, Traversal, `knn_need`) | Hoch |
| Alloc / `chunk_size` | Hoch |
| Repair (`update_nearest`) | Mittel |
| Fit-Batching | Niedrig–Mittel |
| Top-m Worst (Sort) | Niedrig bei k≤200 |
