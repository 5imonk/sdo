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
  2. (flags, replaces, nearest) ← SAMPLE(...)  # Repair-Modus steuert w(p) und nearest
  3. wenn Repair ≠ Full: REQUERY(nearest)    # ein paralleler Layer-C-Pass
  4. OBSERVE(nearest)                        # live Hits; optional w(o)
  5. scores ← PREDICT(nearest)               # fit; Actives aus nearest / knn_active
  6. AGE(timestamps)                         # sequentiell
  7. session.last_batch_end_time ← t_chunk_end
```

- **Incremental** = dieselbe Pipeline mit `n = 1` (`process_point` → `process`).
- **Parallel `{ chunk_size }`** = dieselbe Pipeline auf Chunks; Query/Predict parallel lesend, Sample sequentiell.

`process_core` stoppt nach Observe (ohne Predict/Age); `process` hängt Predict + Age an. `SampleRepair::Full` (Default) pflegt Observe-`nearest` im Sample. `Candidate` und `Frozen` lassen die Start-Query stehen und lassen `process_core` einmal `requery` aufrufen.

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
| Mid-batch | `sample_repair`: Full (dirty `w` + `l`), Candidate (nur Sieger, nur bei nahem Insert), Frozen (nie) |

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

`SampleRepair` (Default `Full`):

| Modus | `w` nach einem Replace | `l` | `nearest` für Observe |
| --- | --- | --- | --- |
| `Full` | alle dirty Zeilen (Listenänderung oder `nearest ∩ affected`) | jedes Mal neu, meist `l' = l` | eager im Loop |
| `Candidate` | nur der aktuelle Sieger, und nur wenn ein früherer Insert in dessen **Start**-`nearest` käme; dann neu ranken | Startwert | ein `requery` nach dem Sample |
| `Frozen` | bleibt der Startwert | Startwert | ein `requery` nach dem Sample |

Ohne Sampling-IPW ist `w = 1`. `Full` patcht `nearest` trotzdem eager. `Candidate` und `Frozen` überlassen das dem Requery.

```text
SAMPLE(model, nearest, points, timestamps, last_batch_end):

  nearest_w ← clone(nearest)             # Full: Working-Copy; sonst Start-Query

  if IPW:
      refresh_density()
      w[i] ← complementarity(nearest_w[i], ensure_density)
  else:
      w[i] ← 1

  s[i] ~ U(0,1)
  budget_template ← rng.clone()
  l ← Binomial(n, p(mean(w))) mit budget_template.clone()

  while (l − sampled_count) > 0:
      if repair = Full und IPW:
          for i dirty und nicht gesampelt:
              w[i] ← complementarity(nearest_w[i], ensure_density)
              dirty[i] ← false
          i* ← argmin s[i]/w[i]
      if repair = Candidate und IPW:
          wiederholen bis stabil:
              i* ← argmin s[i]/w[i]
              wenn ein inserted mit d ≤ k-te der Start-nearest[i*] (oder Liste < x):
                  w[i*] ← complementarity(patch(Start-nearest[i*], replaces))
              sonst: break
      if repair = Frozen:
          i* ← argmin s[i]/w[i]          # w unverändert

      ev ← replace(...)
      sampled_flags[i*] ← true

      if repair = Full:
          for i:
              nearest_changed ← apply_event_to_nearest_w(nearest_w[i], ev)
              density_dirty ← nearest_w[i] ∩ affected ≠ ∅
              if nearest_changed or density_dirty: dirty[i] ← true
          l ← Binomial(n, p(mean(w))) mit budget_template.clone()

      replaces.push(ev)

  return (sampled_flags, replaces, nearest_w)
```

Full-Patches: removed ∈ Liste → Layer C, Full-Requery nur wenn der Patch failt; inserted näher als k-ter → lokaler Insert; nur Density-`affected` → Liste bleibt, `w` wird lazy neu.

Candidate prüft die Nähe nur am Sieger und gegen die **Start**-Liste, nicht gegen eine schon gepatchte Working-Copy. Dafür reicht eine Distanz pro bisherigem Insert. Density-Änderungen ohne neuen Neighbor zählen nicht.

Das Observe-Requery für Candidate/Frozen ist [`requery`](../src/pipeline.rs): pro Zeile `try_patch_nearest` über alle `ReplaceEvent`s, parallel bei `n > 1`. „removed ∈ nearest“ wäre per Index-Scan kostenlos erkennbar; „inserted wäre nearest“ braucht dieselbe Distanz und lässt sich nicht aus dem M-Tree lesen, weil Batch-Punkte nicht im Baum stehen. Der Candidate-Check ersetzt diesen Pass nicht.

Distanzen nur über `distance_point_to_observer` / Tree-kNN (mtree-ε). Predict filtert Actives aus der Observe-Liste (Fallback `knn_active` wenn &lt; `m` Actives).

Zufallszahlen:

| Was | Wann | Danach |
| --- | --- | --- |
| `s[i]` | einmal am Chunk-Start | nur merken; Key = `s[i]/w[i]` |
| Budget `l` | Start; bei `Full` auch nach jedem Sample | RNG-Snapshot; `Candidate`/`Frozen` behalten das Start-`l` |

Replace liefert `ReplaceEvent { removed, inserted, affected }`. Density der Affected bleibt lazy bis `ensure_model_density`. Neue Observer kommen nicht zurück in `worst_q` (≤ `k` Replaces / Chunk).

Bei `Full` ist Mid-batch-`nearest` live und geht direkt an Observe. Bei `Candidate`/`Frozen` kommt Observe-`nearest` aus einem Requery nach dem Sample (siehe [OBSERVE.md](OBSERVE.md)).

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
| Sample | sequentiell (n=1 trivial) | sequentiell im Chunk; `w`-Repair laut `sample_repair` |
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
| Requery | `requery` | nearest, replaces | nur `Candidate`/`Frozen`: ein Pass vor Observe |
| Observe | `observe` | model, config, nearest, … | `obs_count`-Updates |
| Predict | `predict` | model, nearest, flags, chunk_end | `Vec<(score, sampled)>` |
| Core | `process_core` | … | `ProcessCore { nearest, sampled_flags, sampled, replaces }` |

`ProcessCore.sampled` = eingefügte Observer-Indizes in Replace-Reihenfolge.

---

## Config-Parameter (Defaults)

| Parameter | Default | Rolle |
| --- | --- | --- |
| `target_sampling_rate` | `2.0` | Samples pro Zeiteinheit; `E[l] ≈ rate · Δt · mean(w)` |
| `importance_weighted_sampling` | `true` | `w(p)` |
| `sample_repair` | `Full` | `Full` / `Candidate` / `Frozen` |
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
