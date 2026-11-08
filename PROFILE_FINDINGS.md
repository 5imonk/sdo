# learn_parallel — Profiling Findings

**Aktuell (2026-11-08):** Instant via `./scripts/run_phase_profile.sh` →
[`out/phase_profile.md`](out/phase_profile.md) / [`out/phase_profile.tsv`](out/phase_profile.tsv);
Criterion via `./scripts/run_matrix.sh` → `target/criterion/report/index.html`,
Kurz [`out/criterion_summary.md`](out/criterion_summary.md).

Libs: `sdo` `e41775a` (inkl. PR #18 TLS/Buffer-Reuse), `mtree` **v2.0.0**.
Defaults der Suite: `n=10_000`, base `chunk=256`, `dim=32`, `rate=0.2`, IPW on.

**`perf` / flamegraph:** hier nicht lauffähig (`perf_event_paranoid=4`) —
siehe [`out/perf_status.md`](out/perf_status.md). Ersatz: Instant-Phasen + M-Tree
Visit-Counter (`routing` / `leaves` in `phase_profile.*`).

Wiederholen: [`FLAMEGRAPH.md`](FLAMEGRAPH.md),
`cargo run --release --features profile --bin phase_profile`.

---

## Kurzfazit (2026-11-08)

**sdostream:** Query+Requery zusammen ~20–45% (fällt mit `k`); bei `k≥200` dominiert
**Density** (Complementarity/IPW, ~36% bei k=200, ~62% bei k=500). Observe/Sort klein.
Full-Requery nach Replace bleibt bewusst.

**sdostream-clust:** bei `k=200` dominiert **ClustFit** (~69%), bei `k=500` ~84% —
stärker als in älteren ~50%-Notizen. Stream-Phasen werden relativ unbedeutend.

mtree 2.0: kein Tree-`Mutex` mehr. Historische `Mutex::lock_contended`-Zahlen (unten)
gelten für v1; bei Bedarf neu mit `perf` prüfen.

---

## 1. Wall-Clock-Phasen (Instant) — 2026-11-08

Methode: `ProfileSection` um Query / Density / Sample / Sort / Requery / Observe /
Predict / Age / ClustFit. Mittel über seeds×repeats, `group=k_rate`, `rate=0.2`.
Vollständige Tabelle inkl. Visits: [`out/phase_profile.md`](out/phase_profile.md).
Kurzfassung auch in [`README.md`](README.md) § Latest results.

| Setting | Query | Requery | Density | Observe | Sort | ClustFit | Dominant |
|---------|------:|--------:|--------:|--------:|-----:|---------:|----------|
| stream k=50 | ~22% | ~25% | ~8% | ~17% | ~4% | — | Query+Requery (~47%) |
| stream k=200 | ~17% | ~18% | ~36% | ~9% | ~5% | — | Density |
| stream k=500 | ~11% | ~12% | ~60% | ~4% | ~3% | — | Density |
| clust k=50 | ~14% | ~14% | ~4% | ~10% | ~2% | ~24% | Query+Requery / ClustFit / Predict |
| clust k=200 | ~6% | ~6% | ~10% | ~2% | ~1% | ~67% | ClustFit |
| clust k=500 | ~2% | ~2% | ~10% | ~1% | ~1% | ~83% | ClustFit |

Wall totals (mean): stream k=50/200/500 ≈ **0.05 / 0.13 / 0.40 s**;
clust ≈ **0.10 / 0.51 / 2.69 s**. Chunk-Sweep: größere Chunks deutlich schneller
(clust chunk 1 pathologisch ~100 s Instant).

M-Tree visits (rate=0.2, mean): stream k=200 ≈ **28k queries / 0.94M routing / 0.83M leaves**;
k=500 ≈ **41k / 2.0M / 1.8M**. Clust k=200 ≈ **51k / 1.5M / 1.3M**.

---

## 2. Criterion wall-clock (2026-11-08, seed 42)

Mean point estimates (`n=10_000`). HTML: `target/criterion/report/index.html`.

| Case | Mean |
|------|-----:|
| stream `k50_rate0.2` | 60 ms |
| stream `k200_rate0.2` | 147 ms |
| stream `k500_rate0.2` | 388 ms |
| clust `k50_rate0.2` | 111 ms |
| clust `k200_rate0.2` | 536 ms |
| clust `k500_rate0.2` | 2.39 s |
| stream chunk 256 / 512 / 2048 | 158 / 131 / 94 ms |
| clust chunk 256 / 512 / 2048 | 467 / 292 / 142 ms |
| batch `sdo_fit` k50/200/500 dim32 | 5.9 / 17.7 / 35.5 ms |
| batch `sdo_score` k50/200/500 dim32 | 7.7 / 20.4 / 37.1 ms |

---

## 3. `perf report` (Self-Time) — **historisch** 2026-08-05 (mtree **v1**)

Nur Anhang. **Kein** aktueller Lauf unter mtree 2.0 (2026-11-08: `perf` blocked —
[`out/perf_status.md`](out/perf_status.md)). `Mutex::lock_contended` gilt nicht mehr
für den Tree-Hotpath in 2.0. Für aktuelle Attribution: Instant + Visits (oben / README).

Damals: `sdostream_bench` unter `perf record` (~1.9k Samples).

| Overhead | Symbol | Phase / Deutung |
|---------:|--------|-----------------|
| ~21% | `mtree::…::ObjectNode::key` | Query — Tree-Traversal |
| ~11% | `Mutex::lock_contended` → `knn_search` | Query — v1 Contention (weg in 2.0) |
| ~8% | `sdostream::search::update_nearest` | Rest / Repair |
| ~5–6% | `DefaultHasher` / `hash_one` | Query-nah |
| ~3–4% | `malloc` / free / `memmove` | Alloc |
| ~1.5% | `euclidean_f64_simd_avx` | Distanz (klein) |

---

## 4. Ideen → siehe [`OPTIMIZATION_IDEAS.md`](OPTIMIZATION_IDEAS.md)

Priorität nach **heutigem** Instant-Profil:

| Hebel | Priorität |
|-------|-----------|
| Density / complementarity (IPW) bei stream `k≥200` | Hoch |
| ClustFit (Graph-kNN / DFS) | Hoch (clust) |
| `chunk_size` (128–512+, nie 1 für clust) | Hoch |
| M-Tree/kNN Traversal (Query+Requery) | Mittel–Hoch bei kleinem k / ohne IPW-Dominanz |
| Observe / Sort | Niedrig |
| Partielles Requery | **Nicht** |
