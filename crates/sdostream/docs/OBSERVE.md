# Observe / Fit in SDOstream

Detailbeschreibung von Batch-Query → Observe (Fit-Hits) → Predict (kurz) → Age.
Sampling/Replace: nur Verweis — Details in [SAMPLE.md](SAMPLE.md).
Kurzüberblick auch in [ARCHITECTURE.md](../../../ARCHITECTURE.md) (§ Pipeline-Phasen, Incremental vs. Parallel).

**Code:** `pipeline.rs` (`query` / `observe` / `predict` / `process_core` / `process`), `model.rs` (`observe_with` / `fit` / `age`), `observer.rs` (`batch_age`, `StreamMeta`), `search.rs` (`score`), `complementarity.rs` (`w(o)`).

`sdostream-clust` **ändert diesen Pfad nicht**: es ruft `sdostream::process_core` (inkl. Observe) und hängt Clustering/Labeling danach an.

---

## Gesamtfluss (ein Chunk / Mini-Batch)

```text
INPUT:
  points[0..n-1]          # Feature-Vektoren
  timestamps[0..n-1]      # Zeiten
  last_batch_end_time     # Session: Ende des vorherigen Batches
  model, config, rng

OUTPUT (pro Zeile, volle process-Pipeline):
  StepOutcome { score, sampled }

PIPELINE process(points, timestamps):
  0. model.fit(last_batch_end_time)     # ActiveCutoff warmen (Snapshot)
  1. nearest ← live QUERY(points, x)    # knn; Rayon wenn n > 1; ε via Tree
  2. SAMPLE → (flags, replaces, nearest)  # siehe SAMPLE.md
  3. OBSERVE(nearest)                   # Hits sammeln (counts); Active noch nicht neu
  4. scores ← PREDICT(nearest)          # fit(t_end)=Active neu; dann Score
  5. AGE(timestamps)                    # theoretisches age aller Observer
  6. session.last_batch_end_time ← t_chunk_end
```

- **`process_core`**: Schritte 0–3 (endet nach Observe); liefert `ProcessCore { nearest, sampled_flags, sampled, replaces }`.
- **`process`**: `process_core` + Predict + Age.
- **Incremental** = `n = 1`; **Parallel** = Chunk; Observe/Age immer sequentiell, Query/Predict Rayon bei `n > 1`.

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

einmal nach dem Chunk:          # Predict (bzw. nächster fit)
    fit(t_end)                  # ActiveCutoff neu + Active-Graph-Membership
```

- Während Observe wird **nicht** nach jedem Hit die Active/Idle-Ordnung neu berechnet (das wäre teuer: Sort/Cutoff pro Observation).
- `invalidate_threshold_cache` markiert die Schwelle nur als kalt; `RankCache.on_fit_observer` updated lediglich skalare Beiträge (Summe), kein Full-Ranking der Observer.
- **Wer active ist**, steht erst fest, wenn nach allen Hits des Batches einmal `fit(t_end)` läuft — ein Cutoff für den ganzen Chunk.
- Age analog: erst am Batch-Ende für alle Observer, nicht pro Hit.

---

## Phase 1: Live-Query

```text
model.fit(last_batch_end_time)   # Active-Cutoff Snapshot (Stand vor diesem Chunk)
for each point p_i:              # parallel wenn n > 1
    nearest[i] ← model.knn(p_i, x, seed=None)
```

- Immer **live** `knn` (nicht `knn_active`) — Observe und Sampling-IPW brauchen live-`x`-NN.
- Distanzen sind **ε-aware** (mtree Identity-ε über Tree / `distance_point_to_observer`).
- Danach Sample. `SampleRepair::Full` liefert die gepflegte `nearest`-Liste. `Candidate` und `Frozen` lassen sie stehen; `process_core` macht ein Requery vor Observe. Details: [SAMPLE.md](SAMPLE.md).

---

## Phase 3: Observe / Fit-Hits

Nur **akkumulieren**: Zähler anheben. Active-Menge bleibt die vom Chunk-Start (bzw. Cache kalt), bis Phase 4 einmal `fit` aufruft.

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
| Liste | `Full`: live aus Sample. `Candidate`/`Frozen`: ein `requery` nach Sample. Fallback wenn `len < x` |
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

## Phase 4: Predict (kurz)

Nur in `process` / `fit_predict`, nicht in `process_core`. Hier passiert der **eine** Active-Recompute nach dem gesamten Observe-Batch:

```text
PREDICT(nearest, flags, t_end):
  if fit_only: return (0, sampled) pro Zeile
  model.fit(t_end)                                # jetzt: ActiveCutoff + Active-Graph
                                                  # aus allen gesammelten obs_count
  for each row (Rayon wenn n > 1):
      score ← score(nearest[i], model, point[i])
        # Actives aus live-nearest filtern wenn ≥ m = ⌈x/2⌉
        # sonst seeded knn_active(m); geometrisch äquivalent wenn genug Actives in live-x
```

Score = Distanz des `m`-ten aktiven Nachbarn (Outlier-Score).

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
| Predict | 1 Zeile nach `fit` | `fit` dann Rayon-Score |

Observe selbst ist nie parallelisiert (mutiert `obs_count` / RankCache).

---

## I/O der Schlüsselstufen

| Stufe | Funktion | Inputs | Outputs / Side-effects |
| --- | --- | --- | --- |
| Warm | `model.fit(t)` | Zeit | ActiveCutoff-Cache |
| Query | `query` / `query_point(..., fit_only=true)` | model, points | live `nearest[i]` Länge `x` |
| Sample | siehe SAMPLE | … | `(flags, replaces, nearest)` |
| Observe | `pipeline::observe` → `observe_with` | nearest, points, ts, fit_only | `obs_count` / `obs_at` / RankCache-Beiträge; ActiveCutoff invalid |
| Predict | `predict` → `fit` + `score` | nearest, flags, t_end | ActiveCutoff neu; `(score, sampled)[]` |
| Age | `model.age` | timestamps | `age` / `age_at` aller Observer |
| Core | `process_core` | … | `ProcessCore` (nach Observe) |
| Full | `process` | … | Outcomes + Age |

---

## Config-Parameter (Observe-relevant)

| Parameter | Default | Rolle |
| --- | --- | --- |
| `base.x` | (Caller) | Anzahl Observe-Hits / Query-Nachbarn |
| `t` | (Caller) | Memory → `f = exp(-1/T)` |
| `importance_weighted_observe` | `false` | `w(o)` statt `+1` |
| `neutral_ratio` / `max_weight` / `complementarity_ratio_agg` | `1` / `2` / GeoMean | nur wenn Observe-IPW an |
| `batch_mode` | Incremental | Chunk- vs Punkt-Observe/Age |

---

## Dateikarte

| Pfad | Relevanz |
| --- | --- |
| `src/pipeline.rs` | `query`, `observe`, `predict`, `process_core`, `process` |
| `src/model.rs` | `observe_with`, `fit`, `age`, Density/`ensure_*` |
| `src/observer.rs` | `StreamMeta`, `batch_age`, faded counts |
| `src/search.rs` | `score`, Active-Filter / `knn_active`-Fallback |
| `src/complementarity.rs` | `w(o)` / `observer_complementarity_weights` |
| `docs/SAMPLE.md` | Sample/Replace vor Observe |
| `../sdostream-clust/src/pipeline.rs` | `process_core` + Cluster danach |
