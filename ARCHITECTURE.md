# Architektur — SDO, SDOstream, SDOstream-clust

Dieses Dokument beschreibt die Struktur der Rust-Crates `sdo` (Batch), `sdostream` (Streaming) und `sdostream-clust` (Clustering), ihre Typen, Abhängigkeiten und den Datenfluss. Algorithmische Kurzfassung auch im [README](README.md); hier liegt der Fokus auf **Code-Architektur**.

## Crate-Übersicht

```
sdo/                          # Workspace
├── crates/sdo/               # Batch-SDO + gemeinsames SdoModel
├── crates/sdostream/         # Streaming (hängt von sdo ab)
└── crates/sdostream-clust/   # Streaming-Clustering (hängt von sdostream ab)
```


| Crate              | Aufgabe                                                                                     |
| ------------------ | ------------------------------------------------------------------------------------------- |
| `sdo`              | Eager Learning: einmal `fit`, dann `score_samples` gegen kompaktes Observer-Modell (M-Tree) |
| `sdostream`        | Online-Variante: fest `k` Observer, Replace des schlechtesten, exponentielles Fading        |
| `sdostream-clust`  | SDOclust: Distanz-Cutoffs, DFS-Komponenten, semantische Labels auf dem Stream-Modell         |


`sdostream` nutzt `SdoModel` / `SdoConfig` aus `sdo` und erweitert sie um Zeit, Age und Sampling. `sdostream-clust` berechnet Graph-Cutoffs per M-Tree und mischt lokalen Cutoff mit dem Median der χ nächsten aktiven Nachbarn.

---



## Schichtenmodell

```
┌─────────────────────────────────────────────────────────┐
│  API          SdoStream / SdoStreamClust /              │
│               fit+score_samples (sdo)                   │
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
| `search`      | Score = `m`-te aktive Distanz, `m = ⌈x/2⌉` (gefiltertes Active-kNN)                              |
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
- Idle-Observer liegen in dünnen Regionen und gehen nicht in den Score ein (`knn_active`)

### kNN (M-Tree)

- `knn(point, k, seed?)` — `k` nächste **live** Observer; optionaler Seed-Hint für Pruning
- `knn_active(point, k, seed?)` — Suche bis `k` **aktive** Treffer; optionaler Seed
- `knn_from_observer` / `knn_active_from_observer` — dasselbe ab einem gespeicherten Observer
- `neighbors_annulus_from_observer` — alle anderen Live-Observer im Band (Range-Search)

Streaming nutzt dieselbe Oberfläche; Active-Filter dort mit faded Counts.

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
| `pipeline`         | Phasen query → sample → seeded re-query → fit → predict → age                   |
| `learn`            | Incremental vs. Parallel-Chunks                                                 |
| `search`           | kNN (`x` Nachbarn, gefiltert aktiv außer `fit_only`), Score                     |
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
  L->>C: seeded re-query
  L->>M: observe nearest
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
2. **Sample/Replace** — parallel über `sample_mask`: `l ~ Binomial`, dann die `l` niedrigsten Keys. Unweighted: Keys `s_i`. Mit Complementarity-IPW (`importance_weighted_sampling`, auch bei `fit`): einmal `refresh_density`, `w(p)` aus Query-`nearest` mit `r = agg_j(d/cutoff_x)` (Default geometric mean; alternativ max/min/mean/median), Keys `s_i/w_i`, Replace, danach erneut `refresh_density` (TODO: Weight-Change der neu gesampleten Punkte prüfen)
3. **Re-Query** — nach Batch-Replace: volle kNN-Liste neu mit Seed aus vorherigem `nearest`
4. **Observe/Fit** — für `x` Nachbarn: `obs_count ← faded(obs_count) + w` (`w = w(o)` wenn Observe-IPW an, sonst `1`)
5. **Predict** — `m`-te aktive Distanz, `m = ⌈x/2⌉` (sonst seeded `knn_active`)
6. **Batch age** — für alle Observer:
  `age ← f^(T_end − age_at)·age + Σ_t f^(T_end − t)`



### Incremental vs. Parallel


| Mode                      | Verhalten                                                         |
| ------------------------- | ----------------------------------------------------------------- |
| `Incremental`             | eine Zeile = ein Mini-Batch (exakte Semantik)                     |
| `Parallel { chunk_size }` | Query parallel auf Snapshot; Sample/Fit/Age sequentiell am Modell |


---



## Modulmap `sdostream`


| Modul             | Inhalt                                                          |
| ----------------- | --------------------------------------------------------------- |
| `stream`          | `SdoStream` API                                                 |
| `config`          | `SdoStreamConfig`, `StreamBatchMode`, Density-/IPW-Flags        |
| `model`           | `SdoStreamModel` (+ optional skalarer `CutoffCache` bei IPW)    |
| `cutoff`          | skalarer `CutoffCache` / `CutoffConfig` (`x`, optional `chi`)  |
| `complementarity` | `w(p)` / `w(o)` Formel                                          |
| `init`            | Initialmodell                                                   |
| `learn`           | Batch-Orchestrierung                                            |
| `pipeline`        | Phasen + `process_core` + `StreamSession`                       |
| `search`          | Query / seeded Re-Query, Predict                                |
| `sampler`         | Sampling-Wahrscheinlichkeit                                     |
| `observer`        | `StreamMeta`, Fading-Helfer, `observer_is_worse`                |
| `rank_cache`      | Worst/Summen-Cache                                              |
| `batch`           | DTOs: `RowQuery`, `RowFit`, `RowOutcome`                        |
| `error`           | `SdoStreamError`                                                |


---



---



## SDOstream-clust (`crates/sdostream-clust`)

Clustering auf dem Stream-Modell: **Graph**-Cutoffs (ActiveOnly), DFS-Komponenten, semantische Labels (`L_ω`). Density + Complementarity-IPW liegen in `sdostream`. Referenz: dSalmon `SDOcluststream.h`.

```mermaid
flowchart TB
  SdoStreamClust --> SdoStreamClustConfig
  SdoStreamClust --> SdoStreamClustModel
  SdoStreamClustConfig --> SdoStreamConfig
  SdoStreamClustModel --> SdoStreamModel
  SdoStreamModel --> CutoffCache["Optional scalar CutoffCache density and graph"]
  SdoStreamClustModel --> ClusterGraph
  SdoStreamClustModel --> ClusterLabelState
  ClusterGraph --> CutoffCache
  PipelineC["pipeline::process"] --> process_core["sdostream::process_core"]
  PipelineC --> SdoStreamClustModel
```

| Typ / Feld | Rolle |
| ---------- | ----- |
| `SdoStreamClust` | Fassade analog `SdoStream`; Outcomes inkl. Cluster-Label |
| `SdoStreamClustConfig` | `stream` plus `chi`, `zeta`, `e`; IPW-Flags auf `stream` |
| `SdoStreamClustModel` | `SdoStreamModel` + `ClusterGraph` + Labels |
| `ClusterGraph` | DFS über ζ-blended graph cutoffs; Komponentengröße ≥ `e` |

### Graph-Cutoffs und Cluster

1. `graph_cutoff(o)` = Distanz zum `χ`-ten **aktiven** Nachbarn (M-Tree, skalar gecacht).
2. `final(o) = ζ · graph_cutoff(o) + (1 − ζ) · median(graph_cutoff der χ nächsten Aktiven von o)`.
3. Kante nur bei beidseitigem Final-Cutoff (`d < final(a) ∧ d < final(b)`).
4. **Cluster:** DFS-Komponenten mit Größe ≥ `e`.

Pipeline: `process_core` (Stream: query/sample/observe inkl. IPW) → **cluster fit** (Graph + DFS + Labels) → predict (Score + Label) → age.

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

