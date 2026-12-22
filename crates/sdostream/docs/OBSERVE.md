# Observe / Fit in SDOstream

Detailbeschreibung von Query für Observe, Fit-Hits und Age.
Gesamtfluss: [PIPELINE.md](PIPELINE.md). Predict: [PREDICT.md](PREDICT.md). Sampling: [SAMPLE.md](SAMPLE.md).
Kurzüberblick auch in [ARCHITECTURE.md](../../../ARCHITECTURE.md) (§ Pipeline-Phasen, Incremental vs. Parallel).

**Code:** `pipeline.rs` (`query` / `observe` / `process_core` / `process`), `model.rs` (`observe_with` / `fit` / `age`), `observer.rs` (`batch_age`, `StreamMeta`), `complementarity.rs` (`w(o)`).

`sdostream-clust` **ändert diesen Pfad nicht**: es ruft `sdostream::process_core` (inkl. Observe) und hängt Clustering/Labeling danach an.

---

## Einordnung

Reihenfolge des Chunks: [PIPELINE.md](PIPELINE.md). `process_core` endet nach Observe und liefert `ProcessCore { nearest, sampled_flags, sampled, replaces }`. `process` hängt Predict und Age an. Observe und Age laufen immer sequentiell.

---

## Observe vs Age (zwei Zähler)

| Größe | Feld | Wann | Semantik |
| --- | --- | --- | --- |
| **Fit / Observe** | `obs_count` (+ `StreamMeta.obs_at`) | pro Batch-Zeile in `observe` | wie oft / wie stark der Observer „getroffen“ wurde |
| **Age** | `StreamMeta.age` (+ `age_at`) | einmal am Batch-Ende | theoretische Exposition aller Observer gegenüber dem Batch |

Replace-Qualität nutzt faded `obs_count / age` — deshalb getrennt aktualisiert.

Fading-Faktor: `f = exp(-1/T)` mit Memory `config.t`.

### Batch: Hits sammeln, Active erst danach

Wichtig für Kosten und Semantik:

```text
für alle Batch-Zeilen:          # Observe-Phase
    obs_count += hit            # nur Zähler / obs_at / RankCache-Beiträge
    ActiveCutoff ← invalid      # KEIN Neu-Sortieren wer active ist

einmal nach dem Chunk:          # Predict (siehe PREDICT.md)
    fit(t_end)                  # ActiveCutoff neu + Active-Graph-Membership
```

- Während Observe wird **nicht** nach jedem Hit die Active/Idle-Ordnung neu berechnet (das wäre teuer: Sort/Cutoff pro Observation).
- `invalidate_threshold_cache` markiert die Schwelle nur als kalt; `RankCache.on_fit_observer` updated lediglich skalare Beiträge (Summe), kein Full-Ranking der Observer.
- **Wer active ist**, steht erst fest, wenn nach allen Hits des Batches einmal `fit(t_end)` läuft — ein Cutoff für den ganzen Chunk. Details: [PREDICT.md](PREDICT.md).
- Age analog: erst am Batch-Ende für alle Observer, nicht pro Hit.

---

## Phase 1: Live-Query

```text
model.fit(last_batch_end_time)   # Active-Cutoff Snapshot (Stand vor diesem Chunk)
for each point p_i:              # parallel wenn n > 1
    nearest[i] ← model.knn(p_i, x, seed=None)
```

- Immer **live** `knn` — Observe und Sampling-IPW brauchen live-`x`-NN. Learn (`fit_only = false`) ändert das nicht.
- Distanzen sind **ε-aware** (mtree Identity-ε über Tree / `distance_point_to_observer`).
- Danach Sample. `SampleRepair::Full` liefert die gepflegte `nearest`-Liste. `Candidate` und `Frozen` lassen sie stehen; `process_core` macht ein live Requery vor Observe, ebenfalls unabhängig von Learn-`fit_only`. Details: [SAMPLE.md](SAMPLE.md).

---

## Phase 3: Observe / Fit-Hits

Nur **akkumulieren**: Zähler anheben. Active-Menge bleibt die vom Chunk-Start (bzw. Cache kalt), bis Predict einmal `fit` aufruft.

### Pipeline-Wrapper (`pipeline::observe`)

```text
OBSERVE(model, config, nearest, points, timestamps, fit_only):

  if importance_weighted_observe && !fit_only:
      refresh_density()
      W ← observer_complementarity_weights(...)   # HashMap: obs → w(o)
  else:
      W ← None                                    # Hit-Gewicht 1

  for i in 0..n:                                  # sequentiell; nur counts
      model.observe_with(nearest[i], points[i], timestamps[i], fit_only,
                         |obs| W.get(obs).unwrap_or(1))
  # kein fit() hier — ActiveCutoff bleibt invalid bis Predict
```

### Kern (`SdoStreamModel::observe_with`)

```text
OBSERVE_WITH(nearest, point, now, fit_only, weight_of):

  if nearest.len() < x:                           # Fallback (selten nach Sample)
      if fit_only:
          to_observe ← knn(point, x, seed_from_nearest)
      else:
          fit(now)                                # nur dieser Fallback-Pfad
          to_observe ← knn_active(point, x, seed_from_nearest)
  else:
      to_observe ← nearest                        # Full: live aus Sample; sonst ein Requery davor

  for (obs, _) in to_observe.take(x):
      if !has_observer(obs): continue
      hit ← weight_of(obs)                        # w(o) oder 1; ≤0 / non-finite → 0
      count ← core.count(obs)
      count ← count · f^(now − obs_at) + hit      # Fade seit letztem Fit-Hit
      core.set_count(obs, count)
      obs_at ← now
      RankCache.on_fit_observer(obs, now)         # Beitragssumme, kein Active-Sort

  if any hits:
      invalidate ActiveCutoff-Cache               # deferred: fit() später
```

| | |
| --- | --- |
| Hits | bis zu `x` Einträge aus `to_observe` (Reihenfolge = Distanzordnung) |
| Liste | `Full`: live aus Sample. `Candidate`/`Frozen`: ein live `requery` nach Sample. Fallback wenn `len < x` |
| `fit_only` | Score-Pfad aus; Observe-IPW aus (`w(o)` nur wenn `!fit_only`) |
| Side-effects | `obs_count`, `obs_at`, RankCache-Beiträge; ActiveCutoff **nur invalid**, nicht neu berechnet |

### `w(o)` — Observe-IPW

| | |
| --- | --- |
| Wann | `importance_weighted_observe && !fit_only` (Default: **aus**) |
| Berechnung | pro live Observer: `knn_from_observer(obs, x)` + Density-Cutoffs der Nachbarn → Complementarity-Formel (wie `w(p)`, siehe SAMPLE / `complementarity.rs`) |
| Wirkung | Hit-Inkrement `+w(o)` statt `+1` |
| Age | bleibt ungewichtet |

---

## Phase 5: Batch Age

```text
AGE(timestamps):
  t_end ← max(timestamps)
  contrib ← Σ_i f^(t_end − timestamps[i])         # batch_age
  for every live observer:
      age ← f^(t_end − age_at) · age + contrib
      age_at ← t_end
```

Betrifft **alle** Observer (active und idle), nicht nur die Getroffenen. Unabhängig von `w(o)`.

---

## Incremental vs Parallel (Observe-Sicht)

| | Incremental | Parallel `{ chunk_size }` |
| --- | --- | --- |
| Query | 1 Punkt, sieht alle vorherigen Replaces | Snapshot am Chunk-Start (Rayon) |
| Observe | 1 Zeile | sequentiell über Chunk-Zeilen |
| Age | nach jedem Punkt | einmal pro Chunk mit allen Chunk-Zeiten |

Observe selbst ist nie parallelisiert (mutiert `obs_count` / RankCache). Predict: [PREDICT.md](PREDICT.md).

---

## I/O der Schlüsselstufen

| Stufe | Funktion | Inputs | Outputs / Side-effects |
| --- | --- | --- | --- |
| Warm | `model.fit(t)` | Zeit | ActiveCutoff-Cache |
| Query | `query` / `query_point(..., fit_only=true)` | model, points | live `nearest[i]` Länge `x` |
| Sample | siehe SAMPLE | … | `(flags, replaces, nearest)` |
| Requery | `requery(..., fit_only=true)` | nearest, replaces | nur `Candidate`/`Frozen`: live `nearest` vor Observe |
| Observe | `pipeline::observe` → `observe_with` | nearest, points, ts, fit_only | `obs_count` / `obs_at` / RankCache-Beiträge; ActiveCutoff invalid |
| Age | `model.age` | timestamps | `age` / `age_at` aller Observer |
| Core | `process_core` | … | `ProcessCore` (nach Observe) |
| Full | `process` | … | Outcomes + Age; Predict siehe PREDICT |

---

## Config-Parameter (Observe-relevant)

| Parameter | Default | Rolle |
| --- | --- | --- |
| `x` | Pflicht | Anzahl Observe-Hits und Query-Nachbarn |
| `t` | Pflicht | Memory → `f = exp(-1/T)` |
| `importance_weighted_observe` | `false` | `w(o)` statt `+1` |
| `observe_curve` | ungesetzt | `neutral_ratio`, `max_weight`, `ratio_agg` für `w(o)`. Kein gesetztes Feld → Kopie der aufgelösten Sample-Kurve; beide ungesetzt → `1.0`, `2.0`, GeometricMean. Validierung nur bei Observe-IPW |
| `batch_mode` | `Incremental` | Chunk- oder Punkt-Observe und Age |

---

## Dateikarte

| Pfad | Relevanz |
| --- | --- |
| `src/pipeline.rs` | `query`, `observe`, `process_core`, `process` |
| `src/model.rs` | `observe_with`, `fit`, `age`, Density/`ensure_*` |
| `src/observer.rs` | `StreamMeta`, `batch_age`, faded counts |
| `src/complementarity.rs` | `w(o)` / `observer_complementarity_weights` |
| `docs/SAMPLE.md` | Sample/Replace vor Observe |
| `docs/PREDICT.md` | Score nach Observe |
| `../sdostream-clust/src/pipeline.rs` | `process_core` + Cluster danach |
