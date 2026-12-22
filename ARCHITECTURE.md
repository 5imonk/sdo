# Architektur — SDO, SDOstream, SDOstream-clust

Struktur der Rust-Crates `sdo` (Batch), `sdostream` (Streaming) und `sdostream-clust` (Clustering): Typen, Abhängigkeiten, Datenfluss und die mtree-RkNN-Schicht. Algorithmische Kurzfassung auch im [README](README.md); Agent-Hinweise in [AGENTS.md](AGENTS.md).

## Crate-Übersicht

```
sdo/                          # Workspace
├── crates/sdo/               # Batch-SDO + gemeinsames SdoModel / TreeIndex
├── crates/sdostream/         # Streaming (hängt von sdo ab)
└── crates/sdostream-clust/   # Streaming-Clustering (hängt von sdostream ab)
```

| Crate | Aufgabe |
| ----- | ------- |
| `sdo` | Eager Learning: einmal `fit`, dann `score_samples` gegen kompaktes Observer-Modell (M-Tree + Live-kNN-Graph) |
| `sdostream` | Online: fest `k` Observer, Replace des schlechtesten, Fading, optional Density-/Graph-`CutoffCache`, IPW |
| `sdostream-clust` | SDOclust: Graph-Cutoffs (Active-RkNN), DFS-Komponenten, semantische Labels |

`sdostream` nutzt `SdoModel` / `SdoConfig` und erweitert um Zeit, Age, Sampling und Cutoffs. `sdostream-clust` setzt χ auf dem Stream-`CutoffCache`, aktiviert den Active-kNN-Graphen und baut Cluster über ζ-gemischte Final-Cutoffs.

**mtree:** Workspace-Dependency `path = "../mtree"` (aktuell **2.1.2**). Opt-in materialisierte kNN-Graphen: All-Live immer (`k_max = x`); Active-only wenn Clustering `χ` setzt.

---

## Schichtenmodell

```
┌─────────────────────────────────────────────────────────┐
│  API          SdoStream / SdoStreamClust /              │
│               fit + score_samples (sdo)                 │
├─────────────────────────────────────────────────────────┤
│  Orchestrierung   learn, pipeline, StreamSession        │
├─────────────────────────────────────────────────────────┤
│  Algorithmik      search, sampler, complementarity,     │
│                   cutoff (skalar), ClusterGraph         │
├─────────────────────────────────────────────────────────┤
│  Zustand          SdoStreamClustModel / SdoStreamModel  │
│                   / SdoModel, RankCache, CutoffCache,   │
│                   StreamMeta, M-Tree + Live/Active Graph│
├─────────────────────────────────────────────────────────┤
│  Config           SdoStreamClustConfig →                │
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

| Typ / Modul | Rolle |
| ----------- | ----- |
| `SdoConfig` | `k`, `x`, `rho`, `n_features`, `seed` — `n_features` bei `fit` nur **validiert** |
| `SdoModel` | Observer im M-Tree (Koordinaten = Key, `obs_count` = Value), stabile `ObserverIndex`; hält Live-Graph |
| `ActiveCutoff` | Cached Active/Idle-Schwelle (Batch: raw counts; Stream setzt faded `FirstIdle` mit `ref_time`) |
| `tree_index` | `ObserverIndex` ↔ `EntryId`; Forward-kNN, RkNN, Graph-Listen, Annulus |
| `train::fit` | Samplet `k` Observer, zählt Hits der `x` nächsten (parallel) |
| `search` | Score = `m`-te aktive Distanz, `m = ⌈x/2⌉` |
| `score` | `score_samples`: erst `SdoModel::fit` (**ActiveCutoff** cachen), dann parallel scoren |
| `observer` | Sortierordnung Active/Idle (`observer_gt` / `observer_ge`) |
| `profile` | optional (`--features profile`): Query-/Section-Stats via `mtree/knn_stats` |

### Hauptaufrufe

```rust
let config = SdoConfig::new(k, x, rho, n_features, seed);
let mut model = fit(&data, n_rows, n_cols, &config)?;
let scores = score_samples(&mut model, &data, n_rows, n_cols)?;
```

### Active / Idle

- `k_idle = ⌊ρ·k⌋`, `n_active = k − k_idle`
- Observer nach `obs_count` absteigend (Tie-Break: kleinerer Index)
- Idle-Observer gehen nicht in den Score ein (`knn_active`)
- `active_epoch` steigt bei Cutoff-Invalidierung (Stream-Graph-Cache)

### kNN und Graphen (M-Tree)

**Forward (Queries):**

- `knn(point, k, seed?)` — `k` nächste **live** Observer; optionaler Seed
- `knn_active(point, k, seed?)` — bis `k` **aktive** Treffer
- `knn_from_observer` / `knn_active_from_observer` — ab gespeichertem Observer
- `knn_from_observer_batch` — dieselbe Live-kNN für mehrere Observer in einem mtree-Aufruf
- `neighbors_annulus_from_observer` — Live-Observer im Band / Ball

**Materialisierte Graphen (mtree Side-State):**

- All-Live-Graph bei Konstruktion: `k_max = x`
- Active-Graph: `enable_active_knn_graph(reach)` (Clust); Membership via `sync_active_knn_graph` / `sync_active_knn_graph_members`. `reach = min(χ + buffer, n_active − 1)`, Buffer `0` bei `ζ = 1`. Graph-Cutoff liest weiter Rang `χ`.
- `live_graph_neighbors` / `live_graph_rank_distance` — Density-O(1)
- `active_graph_neighbors` / `active_graph_rank_distance` — Graph-χ-O(1)
- `active_graph_neighbors_batch` — Active-Graph-Listen für mehrere Observer in einem Aufruf

**Reverse-kNN (Affected-Sets):**

- `rknn` / `rknn_from_observer` — Live: wer hätte den Needle unter den `k` Nächsten?
- `rknn_active` / `rknn_active_from_observer` — dasselbe im Active-Universe
- Produktiv: nach Insert/Replace `rknn_from_observer` (Identity-ε), nicht Needle mit ε=0

Streaming nutzt dieselbe Oberfläche; Active-Filter dort mit **faded** Counts nach `SdoStreamModel::fit(now)`.

### Modulmap `sdo`

| Modul | Inhalt |
| ----- | ------ |
| `config` | `SdoConfig` |
| `model` | `SdoModel`, `ActiveCutoff`, Graph-/RkNN-API |
| `tree_index` | M-Tree-Wrapper |
| `train` / `score` / `search` | Fit, Batch-Score, Einzel-Score |
| `observer` | Active/Idle-Vergleiche |
| `error` | `SdoError` |
| `profile` | Feature-gated |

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
    SdoModel["SdoModel + M-Tree + Graphs"]
  end

  subgraph modules["Module"]
    Init["init::InitialModelSpec"]
    Learn["learn"]
    Pipeline["pipeline"]
    Search["search"]
    Sampler["sampler"]
    Meta["observer::StreamMeta"]
    Cache["rank_cache::RankCache"]
    Cutoff["cutoff::CutoffCache"]
    Comp["complementarity"]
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
  SdoStreamModel --> Cutoff

  SdoStream -->|fit_predict / fit| Pipeline
  SdoStream -->|learn| Learn
  Learn --> Pipeline
  Pipeline --> Search
  Pipeline --> Sampler
  Pipeline --> Comp
  Pipeline --> SdoStreamModel
  SdoStream -->|score| Search
```

### Rollen

| Typ | Rolle |
| --- | ----- |
| `SdoStream` | Controller: Config, Modell, RNG, Session |
| `SdoStreamConfig` | `base: SdoConfig` + Memory `t`, Batch-Mode, Init, Sampling, IPW-Flags, `SampleRepair` |
| `SdoStreamModel` | Core + `stream_meta` + `fading` + `RankCache` + optional `CutoffCache` |
| `StreamMeta` | Pro Observer: `obs_at`, `age`, `age_at` |
| `RankCache` | Faded Count-Summe und `worst_index` |
| `CutoffCache` | Skalare Density- (`x`) und optional Graph-Cutoffs (`χ`) |
| `StreamSession` | `last_index`, `last_batch_end_time` |
| `pipeline` | Phasen inkl. Layer-C-Patch |
| `search` | Query, `ReplaceEvent`-Patch / Requery, Predict |
| `complementarity` | `w(p)` / `w(o)` |
| `sampler` | Binomial-Budget, Keys; One-Shot-`sample_mask` (Tests) |

### `SdoStreamModel`-Felder

| Feld | Bedeutung |
| ---- | --------- |
| `core` | `SdoModel` (Koordinaten + `obs_count` + Graphen) |
| `stream_meta` | `ObserverIndex → StreamMeta` |
| `fading` | Faktor `f` |
| `rank_cache` | Worst / Summen |
| `cutoff` | `None` oder `CutoffCache` (IPW und/oder Clust-χ) |

Qualität für Replace: **faded** `obs_count / age` (minimal = worst).

### CutoffCache (Density / Graph)

| Cutoff | Semantik | Hotpath |
| ------ | -------- | ------- |
| **Density** | Distanz zum `x`-ten **live** Nachbarn | `live_graph_rank_distance`, Fallback `knn_from_observer` |
| **Graph** | Distanz zum `χ`-ten **active** Nachbarn (`chi: Some`) | `active_graph_rank_distance`, Fallback `knn_active_from_observer` |

**Invalidierung:**

- `on_observers_changed(removed, affected)` — **selektiv** nach insert/replace; Affected = Live-RkNN-Opfer ∪ Active-RkNN-Opfer ∪ neuer Observer; **kein** `live_gen++`
- `set_config` — Rank-Wechsel: Full-Clear + `live_gen++`
- `on_active_epoch` — nur Graph-Skalare bei Epoch-Wechsel
- `on_live_changed` — Full-Invalidate (API vorhanden; Replace-Pfad nutzt den selektiven Weg)

Insert/Replace sammeln Affected über `rknn_from_observer` / `rknn_active_from_observer` **nach** Insert (Identity-ε), Erase-Opfer **vor** Remove.

### Complementarity IPW

```text
r = agg_j (d_j / cutoff_x(o_j))
γ = artanh(1/max_weight) / neutral_ratio
w = max_weight · tanh(γ · r)
```

Defaults: Sampling-IPW an, Observe-IPW aus. `w(p)` und `w(o)` haben getrennte Kurven (`sample_curve`, `observe_curve`: `neutral_ratio`, `max_weight`, Aggregation). Ist keine der drei Angaben eines Pfads gesetzt, übernimmt er die aufgelöste Kurve des anderen. Sind beide ungesetzt, gilt `neutral_ratio = 1`, `max_weight = 2`, Agg = geometric mean. Die Setter ohne Pfad-Präfix schreiben dasselbe Feld auf beide Kurven. Sampling-Keys: `s_i / w_i` (`s_i` einmal merken).

Sample-Phase ist **sequentiell**. `SampleRepair` (Default `Full`) steuert den Mid-Batch-Aufwand bei Sampling-IPW:

- **Full:** nach jedem Replace `nearest` für alle Zeilen inkrementell (Remove→Patch/Requery-only-on-fail, näherer Insert→lokal, sonst unverändert; Distanzen ε-aware); dirty Zeilen (Listenänderung oder Density-`affected`) lazy nur `w(p)` via `ensure_model_density`; Budget `l` mit demselben RNG-Snapshot neu (meist `l' = l`). Observe nutzt diese Liste, kein zweites Requery.
- **Candidate:** `w` nur für den aktuellen Sieger, und nur wenn ein in diesem Chunk neu eingesetzter Observer in dessen Start-`nearest` käme (`d ≤ k-te`, kürzere Liste immer). Danach neu ranken (`s/w`). Kein `l`-Update, kein Density-only-Dirty.
- **Frozen:** `w` und `l` bleiben die Startwerte.

Candidate und Frozen patchen `nearest` nicht im Sample-Loop. `process_core` macht danach **ein** paralleles live-`requery` (Layer C, Full-`knn` nur wenn die Liste kürzer als `x` bleibt), unabhängig vom Learn-`fit_only`, dann Observe. Predict filtert Actives. Batch-Punkte liegen nicht im M-Tree, deshalb ist „neuer Observer wäre Neighbor“ ohne eine Distanz pro Zeile nicht markierbar.

Detail (Pseudocode, Incremental vs Parallel, I/O): [crates/sdostream/docs/SAMPLE.md](crates/sdostream/docs/SAMPLE.md).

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
  S->>M: from_initial
  M->>C: insert_observer × k

  Note over U,S: Ein Punkt / Batch-Zeile
  U->>S: fit_predict / learn
  S->>L: process / process_core
  L->>C: live knn query
  L->>M: sample? → replace + RkNN affected cutoffs
  L->>L: patch nearest (Layer C) else seeded requery
  L->>M: observe nearest
  L->>L: predict score
  L->>M: batch age
  S-->>U: outcome
```

### Öffentliche API `SdoStream`

| Methode | Effekt |
| ------- | ------ |
| `new(config)` | `from_initial`, Session bei `t0` |
| `fit_predict(p, t)` | volle Pipeline → `StepOutcome { score, sampled }` |
| `fit(p, t)` | Pipeline ohne Score-Nutzung → `sampled` |
| `learn(data, n_rows, times?)` | Batch → `Vec<StepOutcome>` |
| `predict` / `score` | Scoring ohne Modell-Update |
| `observer_count()` | immer `k` |
| `data_points_processed()` | `session.last_index` |

Optional: `learn_with_profile` bei Feature `profile`.

### Pipeline-Phasen (`process` / `process_core`)

1. **Query** — live `x` Nachbarn (`knn`)
2. **Sample/Replace** — sequentiell: Keys `s_i` einmal; live-`nearest_w` inkrementell patchen (ε via `distance_point_to_observer`); optional IPW + lazy `w(p)`; Budget-Recompute mit RNG-Snapshot; gibt `nearest_w` zurück (kein separates Post-Requery). `Candidate`/`Frozen` lassen die Start-Query stehen
3. **Requery** — nur `Candidate`/`Frozen`: einmal live `x`-NN nach dem Sample (wie Query und Full), unabhängig vom Caller-`fit_only`. Learn übergibt `fit_only = false`; Active-Filter gehört in Predict
4. **Observe** — bis `x` Hits auf Sample-`nearest`: `obs_count ← faded + w` (`w = w(o)` oder `1`)
5. **Predict** — Actives aus live-`nearest` filtern wenn ≥ `m` (`m = ⌈x/2⌉`), sonst seeded `knn_active`
6. **Batch age** — `age ← f^(T_end−age_at)·age + Σ_t f^(T_end−t)` für alle Observer

Gesamtfluss: [crates/sdostream/docs/PIPELINE.md](crates/sdostream/docs/PIPELINE.md). Observe/Fit/Age: [crates/sdostream/docs/OBSERVE.md](crates/sdostream/docs/OBSERVE.md). Predict: [crates/sdostream/docs/PREDICT.md](crates/sdostream/docs/PREDICT.md). Sampling: [crates/sdostream/docs/SAMPLE.md](crates/sdostream/docs/SAMPLE.md).

### Incremental vs. Parallel

| Mode | Verhalten |
| ---- | --------- |
| `Incremental` | eine Zeile = ein Mini-Batch |
| `Parallel { chunk_size }` | Query parallel auf Snapshot; Sample/Fit/Age sequentiell |

### Modulmap `sdostream`

| Modul | Inhalt |
| ----- | ------ |
| `stream` | `SdoStream` API |
| `config` | `SdoStreamConfig`, Batch-Mode, IPW-Flags |
| `model` | `SdoStreamModel`, Replace/Insert + RkNN-Affected |
| `cutoff` | `CutoffCache` / `CutoffConfig` |
| `complementarity` | `w(p)` / `w(o)` |
| `init` | Initialmodell |
| `learn` / `pipeline` | Orchestrierung, `ReplaceEvent`-Fluss |
| `search` | Query, Patch, Predict |
| `sampler` / `observer` / `rank_cache` / `batch` / `error` | Sampling, Meta, Cache, DTOs |

---

## SDOstream-clust (`crates/sdostream-clust`)

Clustering auf dem Stream-Modell: **Graph**-Cutoffs (ActiveOnly), DFS, Labels (`L_ω`). Density + IPW liegen in `sdostream`.

```mermaid
flowchart TB
  SdoStreamClust --> SdoStreamClustConfig
  SdoStreamClust --> SdoStreamClustModel
  SdoStreamClustConfig --> SdoStreamConfig
  SdoStreamClustModel --> SdoStreamModel
  SdoStreamModel --> CutoffCache["CutoffCache density + graph χ"]
  SdoStreamClustModel --> ClusterGraph
  SdoStreamClustModel --> ClusterLabelState
  ClusterGraph --> CutoffCache
  PipelineC["pipeline::process"] --> process_core["sdostream::process_core"]
  PipelineC --> SdoStreamClustModel
```

| Typ | Rolle |
| --- | ----- |
| `SdoStreamClust` | Fassade; Outcomes inkl. Cluster-Label |
| `SdoStreamClustConfig` | `stream` + `chi`, `chi_buffer`, `zeta`, `e`; `label_outliers` und `weight_labels_by_fit` (Default beide `true`) |
| `SdoStreamClustModel` | Stream + `ClusterGraph` + Labels; setzt `cutoff_config` + Active-Graph |
| `ClusterGraph` | DFS über ζ-Final-Cutoffs; Größe ≥ `e` |

### χ / ζ / e

- `chi` in `(0,1]` → `max(3, ⌊chi·k⌋)`; oder absolute Ganzzahl `≥ 3`
- `chi_buffer`: Wert in `(0, 1)` → `ceil(p·χ)` (mindestens 1); nichtnegative Ganzzahl → absolute Extra-Ränge (Default `1`, `0` erlaubt). Bei `ζ = 1` ist der Buffer `0` (`validate` warnt, wenn trotzdem ein Buffer gesetzt ist)
- `reach = min(χ + buffer, n_active − 1)` mit `n_active = k − ⌊ρ·k⌋`. Active-Graph `k_max = max(reach, χ, active_x)`
- `final(o) = ζ · graph_cutoff(o) + (1 − ζ) · median(graph_cutoff der χ Active-Nachbarn)` — Nachbarn bevorzugt aus `active_graph_neighbors`
- `refresh_clusters` liest Graph-Cutoffs über `model_graph_cutoffs_batch` und χ-Nachbarlisten über `active_graph_neighbors_batch`
- Kandidat, wenn einer den anderen in seiner `reach`-Liste führt. Kante zusätzlich `d < final(a) ∧ d < final(b)`
- Cluster: iterative DFS über diese Listen, Komponenten mit Größe ≥ `e` (Default 3)

Pipeline: `process_core` → **cluster fit** (Active sync, Graph-Cutoffs, DFS, Labels) → predict (Score + Label) → age. Detail: [crates/sdostream-clust/docs/PIPELINE.md](crates/sdostream-clust/docs/PIPELINE.md), [PREDICT.md](crates/sdostream-clust/docs/PREDICT.md), [CLUSTER.md](crates/sdostream-clust/docs/CLUSTER.md).

### Modulmap `sdostream-clust`

| Modul | Inhalt |
| ----- | ------ |
| `stream` / `config` / `model` | Fassade, Config, Modell |
| `cutoff` | `ClusterGraph`, Final-Cutoff, DFS |
| `label` | Semantische Labels / `L_ω` |
| `pipeline` / `learn` / `batch` / `error` | Orchestrierung, DTOs |

---

## Begriffsklärung

| Begriff | Bedeutung |
| ------- | --------- |
| **ActiveCutoff** (`sdo`) | Schwelle Active vs. Idle (Count-Ranking) |
| **CutoffCache** (`sdostream`) | Density (x-ter liver Nachbar), Graph (χ-ter aktiver Nachbar), Active-x (x-ter aktiver Nachbar, relativer Outlier-Score). χ, `reach` und Active-x aus einer Active-kNN der Länge `max(χ, reach, active_x)` |
| **Live-Graph** | Materialisierte kNN-Listen aller Tree-Observer (`k_max = x`) |
| **Active-Graph** | Dasselbe nur über SDO-aktive Membership (`k_max = max(reach, χ, active_x)`). `reach` ist die Cluster-Kandidatenlänge |
| **OutlierScores** | `absolute` (Distanz-Aggregat, Default Median) und `relative` (Wahrscheinlichkeit `tanh(γ · agg(d / cutoff_active_x))`, `γ = artanh(outlier_ref_prob) / outlier_ref_ratio`, Defaults `0.5` und `5`, Agg GeometricMean). Modus `Both` / `Absolute` / `Relative` |
| **RkNN** | Reverse-kNN: wer hat den Query-Punkt / Observer in seiner Forward-kNN? |

---

## Abhängigkeiten (kurz)

- **[mtree](https://github.com/5imonk/mtree)** — M-Tree L2 + opt-in Live/Active-RkNN (`path = "../mtree"`)
- **rayon** — paralleles Training / Query-Chunks
- **rand / rand_chacha** — Init und Sampling

---

## Referenzen

- F. Iglesias Vázquez et al., *Outlier Detection Based on Low Density Models*, ICDMW 2018
- A. Hartl et al., *SDOstream: Low-Density Models for Streaming Outlier Detection*, ESANN 2020
- Referenz-C++: [CN-TU/dSalmon](https://github.com/CN-TU/dSalmon) (`SDOstream.h`, `SDOcluststream.h`)
- mtree RkNN-Plan (Sibling): `../mtree/docs/RKNN_SDO_PLAN.md`
