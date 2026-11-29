# Sampling in SDOstream

Detailbeschreibung von Sample/Replace inkl. Complementarity-IPW und Batch-Modes.
Observe/Fit/Age nach dem Sample: [OBSERVE.md](OBSERVE.md).
Kurzüberblick auch in [ARCHITECTURE.md](../../../ARCHITECTURE.md) (§ Complementarity IPW, Pipeline-Phasen, Incremental vs. Parallel).

**Code:** `sampler.rs`, `complementarity.rs`, `pipeline.rs` (`sample` / `process_core` / `process`), `config.rs`, `learn.rs`, `stream.rs`.

`sdostream-clust` **ändert diesen Pfad nicht**: es ruft `sdostream::process_core` und hängt Clustering/Labeling danach an.

---

## Gesamtfluss (ein Chunk / Mini-Batch)

```text
INPUT:
  points[0..n-1]          # Feature-Vektoren
  timestamps[0..n-1]      # Zeiten
  last_batch_end_time     # Session: Ende des vorherigen Batches
  model, config, rng

OUTPUT (pro Zeile):
  StepOutcome { score, sampled }   # sampled = true wenn Replace gelungen

PIPELINE process(points, timestamps):
  0. model.fit(last_batch_end_time)          # Active-Cutoff warmen (Snapshot)
  1. nearest ← live QUERY(model, points)     # Rayon wenn n > 1
  2. (flags, replaces, nearest) ← SAMPLE(...)  # nearest_w inkrementell; lazy w(p)
  3. OBSERVE(nearest)                        # live Hits; optional w(o)
  4. scores ← PREDICT(nearest)               # fit; Actives aus nearest / knn_active
  5. AGE(timestamps)                         # sequentiell
  6. session.last_batch_end_time ← t_chunk_end
```

- **Incremental** = dieselbe Pipeline mit `n = 1` (`process_point` → `process`).
- **Parallel `{ chunk_size }`** = dieselbe Pipeline auf Chunks; Query/Predict parallel lesend, Sample sequentiell.

`process_core` stoppt nach Observe (ohne Predict/Age); `process` hängt Predict + Age an. Kein separates Post-Sample-Requery — Sample liefert die Observe-`nearest`.

---

## Complementarity (`complementarity.rs`)

Formel für Sampling-Gewicht `w(p)` und Observe-Gewicht `w(o)`:

```text
# Nachbarn: (observer_j, distance_j), j = 1..x
# cutoff_x(o) = Density-Cutoff = Distanz zum x-ten *live* Nachbarn von o

r = AGG_j ( d_j / cutoff_x(o_j) )     # default: GeometricMean
γ = artanh(1 / max_weight) / neutral_ratio
w = max_weight · tanh(γ · r)           # ∈ (0, max_weight)

# Spezialfälle:
#   keine gültigen Ratios → w = NEUTRAL_WEIGHT = 1
#   r = neutral_ratio     → w = 1   (kalibriert über γ)
```

Aggregation (`ComplementarityRatioAgg`): Max, Min, Mean, Median, **GeometricMean** (Default).
Bei GeometricMean zählen nur strikt positive endliche Ratios.

### `w(p)` — Sampling-IPW

| | |
| --- | --- |
| Wann | `importance_weighted_sampling == true` (Default) |
| Input | Working-Copy von `nearest` (live-Patches) + lazy Density (`ensure_model_density`) |
| Wirkung | Budget `E[l] ≈ rate · Δt · mean(w)`; Ranking-Keys `s_i / w_i` |
| Mid-batch | nach jedem Replace: dirty Zeilen lazy neu (RkNN-affected ∩ nearest, oder neuer Obs näher) |

Intuition: großes `d / cutoff` (dünne Region) → großes `w` → eher Sample. Nach Insert in der Nähe sinkt `w` benachbarter Batch-Punkte → weniger Doppel-Samples.

### `w(o)` — Observe-IPW

| | |
| --- | --- |
| Wann | `importance_weighted_observe && !fit_only` (Default: aus) |
| Funktion | `observer_complementarity_weights` — pro live Observer: `knn_from_observer(obs, x)` + Density |
| Wirkung | Hit: `obs_count ← faded · obs_count + w(o)` statt `+1` |

Age bleibt ungewichtet (`model.age`).

`uses_complementarity()` = Sampling- **oder** Observe-IPW → Density-`CutoffCache` wird allokiert.

---

## Sampler-Hilfen (`sampler.rs`)

Budget und Keys (Pipeline nutzt sie im sequentiellen Loop; `sample_mask` bleibt One-Shot-Helper für Tests):

```text
Δt ← max(0, timestamps[n-1] − last_batch_end_time)   # batch_time

mean_w ← mean(w) if weights else 1.0
p ← clamp(target_rate · Δt · mean_w / n, 0, 1)
l ~ Binomial(n, p)          # E[l] ≈ rate · Δt · mean_w

s[i] ~ U(0,1)               # einmal merken
key[i] ← s[i]               # ungewichtet
         oder s[i]/w[i]     # IPW
```

| Funktion | Rolle |
| --- | --- |
| `batch_time` | `max(0, end − last)` |
| `sample_probability` | `p` wie oben |
| `sample_count` | `l ~ Binomial(n, p)` |
| `sample_keys` | `s_i ~ U(0,1)` einmal |
| `sample_rank_key` | `s` bzw. `s/w` |
| `sample_mask` | One-Shot-Maske (Tests) |

- Incremental `n = 1`: `P = clamp(rate · Δt · w, 0, 1)`.

---

## Sequentielles Sample/Replace (`pipeline::sample`)

```text
SAMPLE(model, nearest, points, timestamps, last_batch_end):

  nearest_w ← clone(nearest)             # live Working-Copy → Rückgabe für Observe

  if IPW:
      refresh_density()                  # einmal warm starten
      w[i] ← complementarity(nearest_w[i], ensure_density)
  else:
      w[i] ← 1

  s[i] ~ U(0,1)                          # einmal merken, nie neu würfeln
  budget_template ← rng.clone()
  l ← Binomial(n, p(mean(w))) mit budget_template.clone()

  worst_q ← observers_worst_first(..., limit=k)
  sampled_count ← 0
  replaces ← []

  while (l − sampled_count) > 0:
      # dirty ⇒ nur w neu (nearest_w wurde eagerly gepatcht)
      for i dirty und nicht gesampelt:
          w[i] ← complementarity(nearest_w[i], ensure_density)
          dirty[i] ← false

      i* ← argmin_{ungesampelt} s[i]/w[i]
      ev ← replace(worst_q.pop, point[i*], t[i*])   # oder break wenn Queue leer
      freeze w[i*]; sampled_flags[i*] ← true
      sampled_count ← sampled_count + 1

      # RkNN-affected schon in model.replace markiert (Density = None)
      for i ungesampelt:
          # A) removed ∈ nearest_w → Layer-C patch; Full-Requery nur wenn Patch failt
          # B) inserted näher als k-ter → lokaler Insert (kein Full-Requery)
          # C) nur Neighbor in affected → nearest_w unverändert
          nearest_changed ← apply_event_to_nearest_w(nearest_w[i], ev)
          density_dirty ← nearest_w[i] ∩ affected ≠ ∅
          if nearest_changed or density_dirty:
              dirty[i] ← true   # w neu; nicht automatisch requery

      replaces.push(ev)

      # Budget immer neu mit demselben Seed; meist l' = l
      l ← Binomial(n, p(mean(w))) mit budget_template.clone()
      # gesampelte w bleiben frozen in mean(w)

  return (sampled_flags, replaces, nearest_w)
```

Distanzen nur über `distance_point_to_observer` / Tree-kNN (mtree-ε). Predict filtert Actives aus dieser Liste (Fallback `knn_active` wenn &lt; `m` Actives).

Zufallszahlen:

| Was | Wann | Danach |
| --- | --- | --- |
| `s[i]` | einmal am Chunk-Start | nur merken; Key = `s[i]/w[i]` mit aktualisiertem `w` |
| Budget `l` | Start **und nach jedem Sample** | RNG-Snapshot; Ergebnis ändert sich nur selten (`l' = l`) |

Replace liefert `ReplaceEvent { removed, inserted, affected }`. Density der Affected bleibt lazy bis `ensure_model_density`. Neue Observer kommen nicht zurück in `worst_q` (≤ `k` Replaces / Chunk).

Mid-batch-`nearest_w` für `w(p)`: **live**, inkrementell (A/B/C oben). Dieselbe Liste geht an Observe; Predict filtert Actives (siehe [OBSERVE.md](OBSERVE.md)).

---

## Incremental vs. Parallel

Config: `StreamBatchMode::{ Incremental | Parallel { chunk_size } }` (Default: Incremental).

| Mode | Pfad |
| --- | --- |
| `Incremental` | Schleife `learn_point` → `process_point` → `process(n=1)` |
| `Parallel { chunk_size }` | `learn` → Chunks → `process` pro Chunk |

| | Incremental | Parallel `{ chunk_size }` |
| --- | --- | --- |
| Δt | pro Punkt: `t_i − last_batch_end` | pro Chunk: `t_last − last_batch_end` |
| Query sieht | alle vorherigen Replaces sofort | **Snapshot** am Chunk-Start |
| Sample | sequentiell (n=1 trivial) | sequentiell im Chunk; lazy `w` zwischen Replaces |
| Semantik | exakt online | Query approximiert auf Snapshot |

### Was parallel / was sequentiell?

| Phase | Parallel-Chunk (`n > 1`) | Incremental (`n = 1`) |
| --- | --- | --- |
| Query | **Rayon** auf Snapshot | 1 Zeile |
| Density / `w(p)` / Replace | **sequentiell** | sequentiell |
| Observe | sequentiell | sequentiell |
| Predict | `fit` dann **Rayon** Score | 1 Zeile |
| Age | sequentiell | sequentiell |

---

## I/O der Schlüsselstufen

| Stufe | Funktion | Inputs | Outputs / Side-effects |
| --- | --- | --- | --- |
| Query | `query` / `query_point` | model, points, `fit_only` | `nearest[i]` = `x` Nachbarn |
| Sample | `sample` | model, config, nearest, points, ts, last_batch_end, rng | `(flags, ReplaceEvent[], nearest_w)` |
| (Helper) | `requery` / Layer-C | — | nur noch intern/Tests; kein Pipeline-Schritt nach Sample |
| Observe | `observe` | model, config, nearest, … | `obs_count`-Updates |
| Predict | `predict` | model, nearest, flags, chunk_end | `Vec<(score, sampled)>` |
| Core | `process_core` | … | `ProcessCore { nearest, sampled_flags, sampled, replaces }` |

`ProcessCore.sampled` = eingefügte Observer-Indizes in Replace-Reihenfolge.

---

## Config-Parameter (Defaults)

| Parameter | Default | Rolle |
| --- | --- | --- |
| `target_sampling_rate` | `2.0` | Samples pro Zeiteinheit; `E[l] ≈ rate · Δt · mean(w)` |
| `importance_weighted_sampling` | `true` | `w(p)` + lazy mid-batch Refresh |
| `importance_weighted_observe` | `false` | `w(o)` → Hits |
| `neutral_ratio` | `1.0` | `r` mit `w = 1` |
| `max_weight` | `2.0` | Asymptote der tanh-Kurve (`> 1`) |
| `complementarity_ratio_agg` | GeometricMean | Aggregation der Ratios |
| `batch_mode` | Incremental | Incremental vs Parallel-Chunks |

---

## Dateikarte

| Pfad | Relevanz |
| --- | --- |
| `src/complementarity.rs` | Formel, `w(p)` / `w(o)` |
| `src/sampler.rs` | Binomial, Keys, One-Shot-Maske |
| `src/pipeline.rs` | sequentielles `sample`, Dirty/`w`-Refresh, `process_core` |
| `src/search.rs` | `ReplaceEvent` (+ `affected`), Layer-C-Patch |
| `src/model.rs` | Replace → affected, `ensure_model_density` |
| `src/learn.rs` / `src/stream.rs` | Chunk-Loop / Mode-Dispatch |
| `../sdostream-clust/src/pipeline.rs` | `process_core` + Cluster-Fit/Label |
