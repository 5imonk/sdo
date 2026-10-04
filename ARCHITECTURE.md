# Architektur — SDO, SDOstream, SDOstream-clust

Dieses Dokument beschreibt die Struktur der Rust-Crates `sdo` (Batch), `sdostream` (Streaming) und `sdostream-clust` (Clustering), ihre Typen, Abhängigkeiten und den Datenfluss. Algorithmische Kurzfassung auch im [README](README.md); hier liegt der Fokus auf **Code-Architektur**.

## Crate-Übersicht

```
sdo/                          # Workspace
├── crates/sdo/               # Batch-SDO + gemeinsames SdoModel
├── crates/sdostream/         # Streaming (hängt von sdo ab)
├── crates/sdostream-clust/   # Streaming-Clustering (hängt von sdostream ab)
├── crates/sdo-python/        # PyO3-Bindings (_sdo_native)
└── python/sdo/               # Python-Paket-Wrapper
```


| Crate              | Aufgabe                                                                                     |
| ------------------ | ------------------------------------------------------------------------------------------- |
| `sdo`              | Eager Learning: einmal `fit`, dann `score_samples` gegen kompaktes Observer-Modell (M-Tree) |
| `sdostream`        | Online-Variante: fest `k` Observer, Replace des schlechtesten, exponentielles Fading        |
| `sdostream-clust`  | SDOclust: Distanz-Cutoffs, DFS-Komponenten, semantische Labels auf dem Stream-Modell         |
| `sdo-python`       | `SDO` / `SDOstream` für Python (gleiche Semantik; kein Clust-Binding)                       |


`sdostream` nutzt `SdoModel` / `SdoConfig` aus `sdo` und erweitert sie um Zeit, Age und Sampling. `sdostream-clust` hält pro Observer eine **Nearest-Liste** (aktiv und idle) und mischt lokale/globale Cutoffs.

---



## Schichtenmodell

```
┌─────────────────────────────────────────────────────────┐
│  API          SdoStream / SdoStreamClust /              │
│               fit+score_samples (sdo)                   │
│               (+ Python: SDO, SDOstream)                │
├─────────────────────────────────────────────────────────┤
│  Orchestrierung   learn, pipeline, StreamSession        │
├─────────────────────────────────────────────────────────┤
│  Algorithmik      search, sampler, observer, cutoff  │
├─────────────────────────────────────────────────────────┤
│  Zustand          SdoStreamClustModel / SdoStreamModel │
│                   / SdoModel, RankCache, CutoffCache     │
│                   StreamMeta, M-Tree                    │
├─────────────────────────────────────────────────────────┤
│  Config           SdoStreamClustConfig →               │
│                   SdoStreamConfig → SdoConfig           │
└─────────────────────────────────────────────────────────┘
```

---



## Batch-SDO (`crates/sdo`)



### Typen

```mermaid
flowchart LR
  SdoConfig --> SdoModel
  fit["train::fit"] --> SdoModel
  SdoConfig --> fit
  score["score::score_samples"] --> SdoModel
  search["search::score_row"] --> SdoModel
  score --> search
```




| Typ / Modul   | Rolle                                                                                                |
| ------------- | ---------------------------------------------------------------------------------------------------- |
| `SdoConfig`   | `k`, `x`, `rho`, `n_features`, `seed` — `n_features` wird bei `fit` nur **validiert**, nicht gesetzt |
| `SdoModel`    | Observer im M-Tree (Koordinaten = Key, `obs_count` = Value), stabile `ObserverIndex`                 |
| `tree_index`  | `ObserverIndex` ↔ `EntryId`; kNN, gefiltertes kNN, Annulus (`min < dist ≤ max`)                     |
| `train::fit`  | Samplet `k` Observer, zählt Hits der `x` nächsten Nachbarn (parallel)                                |
| `search`      | Score = `m`-te aktive Distanz, `m = ⌈x/2⌉`; `oversampling_x` ist derzeit `x` (gefiltertes kNN)     |
| `score`       | `score_samples(&mut model, …)`: erst `fit` (Cutoff cachen), dann parallel scoren                    |
| `observer`    | Sortierordnung Active/Idle (`observer_gt` / `observer_ge`)                                           |




### Hauptaufrufe

```rust
let config = SdoConfig::new(k, x, rho, n_features, seed);
let mut model = fit(&data, n_rows, n_cols, &config)?;
let scores = score_samples(&mut model, &data, n_rows, n_cols)?;
```



### Active / Idle

- `k_idle = ⌊ρ·k⌋`, `n_active = k − k_idle`
- Observer nach `obs_count` absteigend (Tie-Break: kleinerer Index)
- Idle-Observer liegen in dünnen Regionen und gehen nicht in den Score ein (`knn_active` / `knn_filtered`)

### kNN-Filter (M-Tree)

- `knn` — `k` nächste **live** Observer
- `knn_filtered` / `knn_active` — Suche läuft weiter, bis `k` **aktive** Treffer da sind (kein Oversampling `y = ⌈x/q⌉+2`)
- `knn_filtered_from_observer` / `_min` — dasselbe ab einem gespeicherten Observer; optional Idle **innerhalb** des Radius (`include_inactive`); optional `min_radius` / `max_radius` (`min < dist ≤ max`)
- `neighbors_annulus_from_observer` — alle anderen Live-Observer im Band (Range-Search, kein Active-Filter)

`sdostream::SdoStreamModel` spiegelt das als `knn_until_active_from_observer(_min)` und `neighbors_annulus_from_observer`.

---



## SDOstream (`crates/sdostream`)



### Typgraph

```mermaid
flowchart TB
  subgraph api["Öffentliche Fassade"]
    SdoStream
    SdoStreamConfig
  end

  subgraph state["Laufzeit"]
    SdoStreamModel
    StreamSession
    RNG["ChaCha8Rng"]
  end

  subgraph sdo_crate["crate sdo"]
    SdoConfig
    SdoModel["SdoModel + M-Tree"]
  end

  subgraph modules["Module"]
    Init["init::InitialModelSpec"]
    Learn["learn"]
    Pipeline["pipeline"]
    Search["search"]
    Sampler["sampler"]
    Meta["observer::StreamMeta"]
    Cache["rank_cache::RankCache"]
  end

  SdoStream --> SdoStreamConfig
  SdoStream --> SdoStreamModel
  SdoStream --> StreamSession
  SdoStream --> RNG

  SdoStreamConfig --> SdoConfig
  SdoStreamConfig --> Init
  SdoStreamModel --> SdoModel
  SdoStreamModel --> Meta
  SdoStreamModel --> Cache

  SdoStream -->|fit_predict / fit| Pipeline
  SdoStream -->|learn| Learn
  Learn --> Pipeline
  Pipeline --> Search
  Pipeline --> Sampler
  Pipeline --> SdoStreamModel
  SdoStream -->|score| Search
```





### Rollen


| Typ                | Rolle                                                                           |
| ------------------ | ------------------------------------------------------------------------------- |
| `SdoStream`        | Controller: Config, Modell, RNG, Session; öffentliche Methoden                  |
| `SdoStreamConfig`  | Hyperparameter: `base: SdoConfig` + Memory `t`, Batch-Mode, Init, Sampling-Rate |
| `SdoStreamModel`   | Zustand: Core-Modell + `stream_meta` + `fading` + `RankCache`                   |
| `StreamMeta`       | Pro Observer: `obs_at`, `age`, `age_at` (Counts liegen im Tree)                 |
| `RankCache`        | Cached faded Count-Summe und `worst_index`                                      |
| `StreamSession`    | `last_index`, `last_batch_end_time` (Δt / Sampling-Fenster)                     |
| `InitialModelSpec` | Bau der ersten `k` Observer                                                     |
| `pipeline`         | Phasen query → sample → repair → fit → predict → age                            |
| `learn`            | Incremental vs. Parallel-Chunks                                                 |
| `search`           | kNN (`x` Nachbarn, gefiltert aktiv außer `fit_only`), Repair, Score           |
| `sampler`          | `l ~ Binomial(n, p)`, `p = (rate·Δt)/n` (gewichtet: `/sum(w)`); niedrigste Keys |




### Felder



#### `SdoStream`


| Feld      | Bedeutung                  |
| --------- | -------------------------- |
| `model`   | aktuelles `SdoStreamModel` |
| `config`  | nach `new` fest            |
| `rng`     | Sampling / Init            |
| `session` | Fortschritt Zeit/Index     |




#### `SdoStreamConfig`


| Feld                   | Bedeutung                                    |
| ---------------------- | -------------------------------------------- |
| `base`                 | `k`, `x`, `rho`, `n_features`, `seed`        |
| `t`                    | Memory-Länge → `fading = exp(-1/t)`          |
| `batch_mode`           | `Incremental` oder `Parallel { chunk_size }` |
| `initial`              | `InitialModelSpec`                           |
| `target_sampling_rate` | Ziel-Samples pro Zeiteinheit                 |




#### `SdoStreamModel`


| Feld          | Bedeutung                              |
| ------------- | -------------------------------------- |
| `core`        | `SdoModel` (Koordinaten + `obs_count`) |
| `stream_meta` | `ObserverIndex → StreamMeta`           |
| `fading`      | Faktor `f`                             |
| `rank_cache`  | Worst-Observer / Summen-Cache          |




#### `StreamMeta`


| Feld     | Bedeutung                       |
| -------- | ------------------------------- |
| `obs_at` | letzte Fit-Zeit für `obs_count` |
| `age`    | theoretische Stream-Exposition  |
| `age_at` | Referenzzeit für `age`          |


Qualität für Replace: **faded** `obs_count / age` (minimal = worst).

#### `InitialModelSpec`


| Feld     | Varianten                                       |
| -------- | ----------------------------------------------- |
| `points` | `RandomUnitSquare` oder `Given(k × n_features)` |
| `counts` | `Random` in `[0, 1)` oder `Given(k)`            |
| `t0`     | Startzeit der Observer                          |


---



## Datenfluss SDOstream

```mermaid
sequenceDiagram
  participant U as Caller
  participant S as SdoStream
  participant L as learn / pipeline
  participant M as SdoStreamModel
  participant C as SdoModel M-Tree

  Note over U,S: Konstruktion
  U->>S: new(config)
  S->>M: from_initial(&config, rng)
  M->>C: insert_observer × k

  Note over U,S: Ein Punkt
  U->>S: fit_predict(point, time)
  S->>L: process_batch (1 Zeile)
  L->>C: knn query
  L->>M: sample? → worst_index → replace
  L->>M: repair_nearest
  L->>M: apply_fit_nearest
  L->>L: predict_score
  L->>M: apply_batch_age_end
  S-->>U: score

  Note over U,S: Batch
  U->>S: learn(data, n_rows, times?)
  S->>L: learn_batch
  L-->>U: Vec scores

  Note over U,S: Read-only
  U->>S: score(data, n_rows)
  S->>C: parallel knn + Median
```





### Öffentliche API `SdoStream`


| Methode                       | Effekt                                                                             |
| ----------------------------- | ---------------------------------------------------------------------------------- |
| `new(config)`                 | Validieren via `from_initial`, `k` Observer aus `config.initial`, Session bei `t0` |
| `fit_predict(p, t)`           | volle Pipeline → `StepOutcome { score, sampled }`                                  |
| `fit(p, t)`                   | Pipeline ohne Score-Nutzung → `sampled: bool`                                      |
| `learn(data, n_rows, times?)` | Batch → `Vec<StepOutcome>`                                                         |
| `predict(p)`                  | Scoring eines Punkts ohne Modell-Update                                            |
| `score(data, n_rows)`         | paralleles Scoring ohne Modell-Update                                              |
| `observer_count()`            | immer `k`                                                                          |
| `data_points_processed()`     | `session.last_index`                                                               |




### Pipeline-Phasen (`process_batch`)

1. **Query** — `x` Nachbarn (`knn` bei `fit_only`, sonst `knn_active`)
2. **Sample/Replace** — Binomial-Maske aus Batch-Δt; Replace des Observers mit minimalem `obs/age`
3. **Repair** — entfernte IDs streichen, neue Observer einfügen wenn näher
4. **Fit** — für `x` Nachbarn: `obs_count ← faded(obs_count) + 1`
5. **Predict** — `m`-te aktive Distanz, `m = ⌈x/2⌉`
6. **Batch age** — für alle Observer:
  `age ← f^(T_end − age_at)·age + Σ_t f^(T_end − t)`



### Incremental vs. Parallel


| Mode                      | Verhalten                                                         |
| ------------------------- | ----------------------------------------------------------------- |
| `Incremental`             | eine Zeile = ein Mini-Batch (exakte Semantik)                     |
| `Parallel { chunk_size }` | Query parallel auf Snapshot; Sample/Fit/Age sequentiell am Modell |


---



## Modulmap `sdostream`


| Modul        | Inhalt                                                          |
| ------------ | --------------------------------------------------------------- |
| `stream`     | `SdoStream` API                                                 |
| `config`     | `SdoStreamConfig`, `StreamBatchMode`                            |
| `model`      | `SdoStreamModel`                                                |
| `init`       | Initialmodell                                                   |
| `learn`      | Batch-Orchestrierung                                            |
| `pipeline`   | Phasen + `StreamSession`                                        |
| `search`     | Query, Repair, Predict (`oversampling_x` → `x`)               |
| `sampler`    | Sampling-Wahrscheinlichkeit                                     |
| `observer`   | `StreamMeta`, Fading-Helfer, `observer_is_worse`                |
| `rank_cache` | Worst/Summen-Cache                                              |
| `batch`      | DTOs: `RowQuery`, `RowFit`, `RowOutcome`                        |
| `error`      | `SdoStreamError`                                                |


---



---



## SDOstream-clust (`crates/sdostream-clust`)

Clustering auf dem Stream-Modell: Distanz-Cutoffs, Zusammenhangskomponenten, semantische Labels (`L_ω`). Referenz: dSalmon `SDOcluststream.h`.

```mermaid
flowchart TB
  SdoStreamClust --> SdoStreamClustConfig
  SdoStreamClust --> SdoStreamClustModel
  SdoStreamClustConfig --> SdoStreamConfig
  SdoStreamClustModel --> SdoStreamModel
  SdoStreamClustModel --> CutoffCache
  SdoStreamClustModel --> ClusterLabelState
  CutoffCache --> nearest["per-observer nearest lists"]
  PipelineC["pipeline::process"] --> SdoStreamClustModel
```

| Typ / Feld | Rolle |
| ---------- | ----- |
| `SdoStreamClust` | Fassade analog `SdoStream`; Outcomes inkl. Cluster-Label |
| `SdoStreamClustConfig` | `stream` plus `chi` (`f64`: Prop in `(0,1]` → `max(3, ⌊chi·k⌋)`, oder absolute Ganzzahl `≥ 3`), `zeta`, `e` (Min. Komponentengröße, Default `3`), `nearest_radius_safeguard` (`ε`, Default `0.2`), `nearest_chi_safeguard` (Default `0`), `importance_weighted_sampling` (Default an) / `importance_weighted_observe` (Default aus) |
| `SdoStreamClustModel` | `SdoStreamModel` + `CutoffCache` + Labels |
| `CutoffCache` | `nearest` (Distanz aufsteigend, aktiv **und** idle, nicht auf `χ` gekürzt), `local`, lagged `global`, DFS-`clusters` (nur Komponenten mit Größe ≥ `e`) |

### Nearest-Listen und Cutoffs

Nach Stream-`fit` (Active/Idle) repariert `CutoffCache` die Listen inkrementell:

1. Neue Live-Observer und frisch aktive in bestehende Listen einfügen, wenn näher als das Listenende; entfernte IDs streichen.
2. **Coverage:** mindestens `χ + nearest_chi_safeguard` aktive Nachbarn; alle Live-Observer im Ball `global · (1 + ε)` (Annulus-Fill ab der aktuellen Listenreichweite, dann `knn_until_active_from_observer_min` falls noch zu wenige Aktive).
3. **Lokal:** Distanz zum `χ`-ten **aktiven** Nachbarn in der Liste.
4. **Global:** Median der Locals; DFS nutzt den **lagged** Wert der vorherigen Epoche (`final = ζ · local + (1 − ζ) · global`).
5. Kante im Graph nur wenn die Distanz **beidseitig** unter dem jeweiligen Final-Cutoff liegt.
6. **Cluster:** nur DFS-Komponenten mit Größe ≥ `e` (Default `3`) erhalten semantische Labels.

Pipeline: query → sample → repair `nearest` (Stream) → observe → **cluster fit** (Listen + DFS + Labels) → predict (Score + Label) → age.

---

## Abhängigkeiten (kurz)

- **[mtree](https://github.com/5imonk/mtree)** — metrische Indexstruktur (L2), genutzt von `SdoModel`
- **rayon** — paralleles Batch-Training / Query-Chunks
- **rand / rand_chacha** — Observer-Sample, Stream-Sampling, Init

---



## Referenzen

- F. Iglesias Vázquez et al., *Outlier Detection Based on Low Density Models*, ICDMW 2018
- A. Hartl et al., *SDOstream: Low-Density Models for Streaming Outlier Detection*, ESANN 2020
- Referenz-C++: [CN-TU/dSalmon](https://github.com/CN-TU/dSalmon) (`SDOstream.h`, `SDOcluststream.h`)

