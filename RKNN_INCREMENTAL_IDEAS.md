# RkNN / inkrementelle kNN — Ideensammlung

Ideen zum Merken, **nicht** als Roadmap oder Implementierungsauftrag.
Stand: 2026-11-08. Bezieht sich auf Sibling-Checkouts `sdo` / `mtree` und die Messungen in
[`PROFILE_FINDINGS.md`](PROFILE_FINDINGS.md) / [`OPTIMIZATION_IDEAS.md`](OPTIMIZATION_IDEAS.md).

**Approx ist erlaubt.** Exakte Semantik bleibt der Default-Pfad (heutiges Full-Requery /
globale Cutoff-Invalidierung). Die Ideen hier zielen auf Stellen, an denen man Full-Recompute
durch Affected-Sets ersetzen *könnte*.

---

## 1. Ziel / Non-Goals

**Ziel:** Festhalten, ob und wie bekannte Reverse-kNN- (RkNN) und incremental-kNN-Graph-
Techniken in die bestehende SDOstream-Struktur passen — besonders wo heute nach Replace
oder Live-Set-Änderung alles neu berechnet wird (Chunk-`nearest`, Density-/Graph-Cutoffs).

**Non-Goals:**

- Keine Code-Änderung in diesem Dokument-Schritt.
- Kein Ersatz für die bewusste Full-Requery-Entscheidung in
  [`OPTIMIZATION_IDEAS.md`](OPTIMIZATION_IDEAS.md) §4 als *Default*.
- Keine Pflicht zur Exactness: Approx-Varianten und Hybrid (Stale-Budget → gelegentlich Full)
  sind explizit im Scope.

---

## 2. Ist-Pipeline und wo Full-Recompute passiert

Orchestrierung: `../sdo/crates/sdostream/src/pipeline.rs` (`process_core`).

```text
learn → process → process_core
  0. fit(last_batch_end)
  1. Query: knn / knn_active(x) → nearest[row]
  2. Sample:
       [IPW] refresh_density (alle live) + w(p) aus nearest
       mask → worst queue → replace(remove+insert)
       [nach Replace] refresh_density (alle live) erneut
  3. Requery: fit(chunk_end); seeded Full-kNN für JEDE Chunk-Zeile
  4. Observe: [opt. refresh_density + w(o)]; observe(nearest…)
  5. Predict: score(nearest) [ggf. knn_active(m)]
  6. Age
```

### 2.1 Phase-3 Full-Requery (Chunk-`nearest`)

- `pipeline::requery` → `search::requery_point`: **alle** Rows neu abfragen.
- Seed = erster noch live Observer aus der alten Liste (`seed_from_nearest`) — nur
  M-Tree-Pruning, **kein** Affected-Set.
- Historisches `update_nearest`-Repair existiert im Code **nicht** mehr (nur alte
  `perf`-Zeile / Docs).

### 2.2 Density- / Graph-Cutoffs

Datei: `../sdo/crates/sdostream/src/cutoff.rs`.

- Cache speichert **nur Skalare** (`density_cutoff` = Distanz zum `x`-ten anderen live
  Nachbarn; optional `graph_cutoff` = `χ`-te aktive Distanz).
- Expliziter Kommentar: *„There is no nearest-list maintenance“*.
- `on_live_changed` (bei jedem `replace` / `insert`): `live_gen++`, **alle** densitiy-
  und graph-Werte auf `None`.
- `refresh_density` → `ensure_densities` → für **jeden** live Observer bei Miss
  `knn_from_observer(obs, x)`.

Density läuft im Chunk oft **mehrfach** (vor IPW-Sample, nach Replace, ggf. vor
observe-IPW). Das erklärt den Instant-Anteil **Density ~36–62% bei stream `k≥200`**.

### 2.3 Replace-Semantik

`SdoStreamModel::replace`: `remove_observer(worst)` + `insert_observer(coords)` mit
**neuem** `ObserverIndex` (kein In-Place-Overwrite). Danach `CutoffCache::on_live_changed(Some(worst))`.

### 2.4 Clust / Graph

`sdostream-clust`: `ensure_active_graph_cutoffs` + pro aktivem Observer oft nochmals
`knn_active_from_observer(χ)` für ζ-blended Final-Cutoff + DFS über Annulus/Range.
Bei großem `k` dominiert ClustFit (~69–84%) — gleiches „globale Invalidierung → viele
Forward-kNN“-Muster.

---

## 3. Formale Affected-Sets (Replace = Delete + Insert)

Sei \(S\) das live Observer-Set, \(p\) der entfernte Observer, \(p'\) der neu eingefügte,
\(r_k(q)\) die Distanz zum \(k\)-ten Nachbarn von \(q\) (bzw. Cutoff-Rank \(x\) oder \(\chi\)).

| Schicht | Menge, die sich ändern kann | Aktion |
|---------|-----------------------------|--------|
| Chunk-`nearest` (Datenzeilen) | Rows mit \(p\) in Hits **oder** \(d(\mathrm{row},p') < r_k(\mathrm{row})\) | partielles Repair / Patch / Full nur für diese |
| Density-Cutoff | \(\mathrm{RkNN}_x(p) \cup \{ q : d(q,p') < r_x(q) \}\) plus \(p'\) selbst | nur diese Observer neu `knn_from_observer` |
| Graph-Cutoff | analog über **active** und Rank \(\chi\) | nur stale Actives |
| Neuer Observer \(p'\) | immer | eine volle Forward-kNN (Density + ggf. Graph) |

**RkNN\(_k(p)\)** = \(\{ q \in S : p \in \mathrm{kNN}_k(q) \}\) — die Punkte, die \(p\)
als einen ihrer \(k\) nächsten hatten.

Ohne materialisierte Reverse-Listen oder Nachbarschaftslisten muss man RkNN/Influence
je Update **suchen** (Range/Filter-Refinement auf dem Index) oder **überschätzen**
(größeres Affected-Set → immer noch besser als „alle“, solange \(\ll |S|\)).

---

## 4. Ideen A–E

### A. Side-Structure: Forward-kNN-Listen + Reverse-Adjazenz (in `sdostream`)

**Idee:** Neben dem M-Tree pro Observer die aktuelle Top-\(x\) (und optional Top-\(\chi\)
active) Liste halten sowie Reverse-Edges \(q \leftarrow p\) für jeden Forward-Hit.

Bei Replace:

1. **Delete \(p\):** Affected = Reverse-Liste von \(p\). Für jedes \(q\): \(p\) aus Forward
   streichen; fehlenden Slot nachfüllen (1× Forward-kNN oder „next NN“-Suche). Reverse
   der evicted/inserted Nachbarn aktualisieren. Cutoff = Distanz des neuen \(x\)-ten.
2. **Insert \(p'\):** Forward-kNN von \(p'\) berechnen; für jeden Treffer \(q\) prüfen, ob
   \(d(p',q) < r_x(q)\) → \(p'\) in Forward von \(q\) einschieben, farthest evicten,
   Reverse syncen.
3. Optional Influence-Suche: `range_search` um \(p'\) mit Radius
   \(\approx \max_q r_x(q)\) (oder Perzentil / Oversample) als Kandidaten-Filter, falls
   Reverse unvollständig (Approx).

**Passung:** Nutzt bestehende `knn_from_entry` / `range_search` / `distance_between`
(inkl. \(\varepsilon\)). State liegt in `sdostream`, nicht in `mtree`.

**Korrektheit:** Exakt möglich, wenn Listen immer warm gehalten werden. Approx-Varianten:
capped Reverse-Degree, lazy Repair, periodischer Full-Rebuild.

**Hebel:** Primär **Density** (vermeidet \(O(k)\) Full-kNN pro Replace-Welle) und
sekundär Chunk-Requery, falls man Chunk-`nearest` ähnlich patcht.

**Kosten/Risiken:** Speicher \(O(k \cdot x)\); Sync bei jedem Replace; Active-Filter
braucht **zweite** Listen oder gefilterte Ableitung; parallele Query-Phase liest Model-
Snapshot — Side-Structure-Updates bleiben sequentiell in Sample/Replace (ok).

### B. M-Tree-natives RkNN ohne Reverse-State (Filter-Refinement)

**Idee:** Klassische metric RkNN (**Achtert et al., EDBT 2009** — oft fälschlich als
SIGMOD’09 notiert) auf M-Tree: Self- + Mutual-Pruning mit Distanzbounds, kein
Precompute, dynamische Updates gratis.

**Passung / Aufwand / Performance:** ausführlich in
[`RKNN_ACHTERT_FIT.md`](RKNN_ACHTERT_FIT.md). Kurz: API-Fit **hoch**, Workload-Fit bei
Sample \(n\approx k\le500\) **nur bedingt** (Paper I/O-lastig; CPU-Bounds-Overhead);
Hebel gegen Density theoretisch groß (\(|\mathrm{RkNN}_x|\approx x\)), praktisch erst
per Oracle-Messung glaubwürdig. Full-Port ~Wochen + Korrektheitsfallen
([arXiv:1506.04867](https://ar5iv.labs.arxiv.org/html/1506.04867)).

**Gedanke:** Als `mtree`-Library-Feature oder Referenz interessant; für SDO-Density
zuerst Oracle/Idee C/A, nicht Full-Achtert.

### C. Cutoff-first Incremental (nur Skalare \(r_x\) / \(r_\chi\)) — Density-Hebel

**Idee:** Weiterhin **keine** Neighbor-Listen (wie heute), aber `on_live_changed` ersetzt
durch gezielte Invalidierung:

- **Delete \(p\):** Für jedes \(q\) mit cached \(r_x(q)\): wenn \(d(q,p) \le r_x(q)\)
  (oder unbekannt), Cutoff von \(q\) invalidieren. Ohne Distanz zu allen: Range um \(p\)
  mit Radius = max bekannter Cutoffs, oder Approx „invalide top-\(M\) nearest von \(p\)
  plus random sample“.
- **Insert \(p'\):** Range um \(p'\) mit Radius = max/percentile der Cutoffs; Treffer
  invalidieren. \(p'\) selbst immer berechnen.
- Rest der Cache-Einträge **bleiben gültig** (Gen nicht global bumpen).

**Passung:** Minimal-invasiv gegenüber `CutoffCache`; nutzt `range_search` /
`neighbors_annulus_from_entry`. Kein Graph-State.

**Korrektheit:** Exakt nur mit korrekter Influence-Radius-Abdeckung. Mit max-Cutoff-
Ball oft **überschätztes** Affected-Set (sicher, aber ggf. noch groß). Mit Perzentil /
Nachbar-Heuristik **approx** (Cutoff kann stale bleiben → IPW-Gewichte leicht falsch).

**Hebel:** Direkt gegen den größten Instant-Block bei stream `k≥200` (Density). Passt
zum bestehenden TODO in `sample` („ob w(p) nach Density-Refresh stark ändert“).

**Priorität unter den Ideen:** für Experimente **zuerst** denken.
Ausführlich (inkl. **Oracle** als Mess-Obergrenze): [`RKNN_ORACLE_IDEE_C.md`](RKNN_ORACLE_IDEE_C.md).

### D. Chunk-`nearest` Hybrid mit Stale-Budget

**Idee:** Nach Replace nicht blind alle Rows requeryen:

1. Drop Hits, deren Observer tot ist (`has_observer` false).
2. Für Rows, deren Liste noch Länge \(x\) hat und deren \(k\)-te Distanz \(r\) erfüllt
   \(d(\mathrm{row},p') \ge r\): **kein** Insert-Verdacht → Skip.
3. Sonst: Patch (Distanz zu \(p'\) einfügen / evict) oder einzelne `requery_point`.
4. **Stale-Budget:** wenn zu viele Skip-Heuristiken unsicher sind (z. B. fehlende
   Distanzen zu \(p'\), active-Filter, zu viele Tote), Full-Requery für den Chunk oder
   für eine Row-Teilmenge.

**Passung:** Nur Pipeline/`search.rs`; M-Tree unverändert. Seed bleibt nutzbar.

**Korrektheit:** Skip-only-bei-toten-Hits ist bekanntermaßen **falsch** (neuer Observer
kann in jeder Query auftauchen) — deshalb Budget/Hybrid. Approx-Scores bewusst
dokumentieren, analog zu OPTIMIZATION_IDEAS „approx kNN nur Parallel-Mode“.

**Hebel:** Query+Requery ~20–45% (stärker bei kleinem \(k\)). Historisches
`update_nearest` war komplex *und* langsam — Hybrid muss schlanker sein als Full, sonst
sinnlos.

### E. Shared kNN-Graph für Cutoffs **und** Clust-DFS

**Idee:** Eine wartbare Approx-kNN-Graph-Schicht speist Density-Cutoffs, Graph-Cutoffs
und ersetzt/teilweise ersetzt wiederholte `knn_active_from_observer` + Annulus-Scans im
ClustFit.

**Passung:** Größter architektonischer Eingriff in `sdostream` + `sdostream-clust`.
M-Tree bleibt Source of Truth für Exact-Forward bei Bedarf (Rebuild/Verify).

**Korrektheit:** Typisch approx; periodischer Resync gegen M-Tree.

**Hebel:** ClustFit bei großem \(k\); Density parallel. Hoher Aufwand — erst nach C/A.

---

## 5. Was in mtree passt vs. Side-Structure vs. Index-Wechsel

### 5.1 Load-bearing SDO-Anforderungen an den Index

Aus `TreeIndex` (`../sdo/crates/sdo/src/tree_index.rs`) und
`../mtree/docs/PERF_NEXT_SDO_SAFE.md`:

| Anforderung | Warum |
|-------------|--------|
| Exact kNN unter `&self`, parallel (Rayon) | Query / Requery / Score |
| `KnnConfig::seed` | Requery / Predict-Pruning |
| `KnnConfig::with_active` (Filter auf Payload `f64`) | Active-kNN |
| `knn_from_entry` | Cutoffs, Complementarity |
| `range_search` / Annulus | Graph-Nachbarschaft / Clust |
| `insert_with_identity` + \(\varepsilon\) | gleiche Coords, Distanz \(\|·\|_2+\|Δε\|\) |
| `erase_by_id` + `update_value` | Replace / Fit-Counts |
| `EntryId` ↔ `ObserverIndex` Maps | stabile Handles |

**Kein Index-Trait** — SDO hängt konkret an `TreeIndex` → `MTree`. Swap = Rewrite von
`tree_index.rs` und aller Call-Sites, nicht Drop-in.

### 5.2 mtree allein

- Forward exact kNN, Range, Filter, Dynamic Delete: **ja**.
- Reverse-Adjazenz / RkNN-Index: **nein** (Covering radii nur intern für Pruning).
- RkNN **on demand** über Idee B: **ja**, ohne Schema-Änderung.

### 5.3 Empfehlung: mtree behalten + Side-Layer

Für incremental Maintenance (Ideen A/C/D/E) gehört der Zustand nach **`sdostream`**
(oder optional dünne Hilfsstruktur neben `TreeIndex`), nicht in den M-Tree-Kern.
mtree bleibt Exact-Forward-Engine und Source of Truth.

---

## 6. Fremdpakete / Neuimplementierung statt mtree

| Kandidat | Forward | Filtered active | Range/Annulus | Dynamic erase + ε | Parallel `&` | RkNN/Graph natürlich | Fazit |
|----------|---------|-----------------|---------------|-------------------|--------------|----------------------|-------|
| **mtree + Side-Graph** | exact | ja | ja | ja | ja | Side-Layer | **beste Passung** |
| HNSW / DEG / proximity (z. B. `hnsw_rs`, eigene Impl) | meist approx | typisch fehlend/anders | schwach | Updates ok, ε/identity unüblich | oft interne Sync | Reverse-Edges stark | nur Experiment; Semantikwechsel (Scores/Tests) |
| VP-Tree / Ball-Tree | exact, ggf. schneller | selbst bauen | möglich | Delete oft teuer | möglich | wie mtree kein Reverse | lohnt eher als Faster-Forward, nicht für RkNN |
| RdNN / Vicinity-Trees | RNN stark | — | — | Updates bei frequent Replace teuer | — | ja | ungeeignet für Stream-Replace-Rate |

**Fremdpaket mitverwenden:** realistisch nur als **zusätzlicher** approx Index für
Query/Requery-Experimente — nicht als Ersatz für Cutoff/`knn_from_entry`/Annulus/ε
ohne großen Adapter. Neuimplementierung „HNSW mit allen SDO-Constraints“ ≈ eigenes
Projekt, kein Gewinn gegenüber Side-Graph auf mtree für die RkNN-Frage.

---

## 7. Ideenpriorität (nur Sammel-Reihenfolge)

Abgeleitet aus Instant-Profil (stream Density vs. Query+Requery vs. ClustFit):

1. **Idee C** (Cutoff-first) — trifft Density-Hotspot, kleinster struktureller Eingriff.
2. **Idee A** (Listen + Reverse) — exakter/reicher; Grundlage für C und teilweise D/E.
3. **Idee D** (Chunk-Requery-Hybrid) — relevant bei kleinem \(k\); Stale-Budget Pflicht.
4. **Idee B** (natives RkNN) — Fallback/Mess-Baseline gegen A/C.
5. **Idee E** (Shared Graph für Clust) — hoher Aufwand; nach Stream-Density.

Default-Produktionspfad bleibt Full-Requery + globale Invalidierung, bis ein Experiment
zeigt, dass Approx/Hybrid Wall-Clock und Score-Qualität akzeptabel sind.

---

## 8. Offene Risiken / Denkkanten

- **Live vs. active:** Density nutzt live-kNN; Score/Graph nutzen active-Filter. Eine
  Reverse-Struktur muss Rank/Filter trennen oder zwei Sichten halten.
- **ε-Metrik:** Alle Distanzen/Range-Radii müssen `TreeIndex::distance_between` bzw.
  Tree-Distanz folgen, nicht reines Euclidean ohne ε.
- **Neuer `ObserverIndex` bei Replace:** Reverse-Maps und Chunk-Hits referenzieren IDs —
  Delete muss Maps und Chunk-Listen konsistent säubern; Insert bekommt frische ID.
- **Parallel-Snapshot:** Query/Requery lesen `&model`; Side-Structure-Mutation nur in
  sequentieller Sample-Phase — gleiche Kontrakt-Idee wie mtree Writer.
- **Influence-Ball zu groß:** `max r_x` über alle Observer kann fast ganz \(S\) treffen
  → dann kein Gewinn vs. `ensure_densities`. Perzentil/Approx oder Idee A nötig.
- **Historisches Repair:** Komplexität und Runtime waren schlecht — jede neue Variante
  braucht Mikrobench (phase_profile Density/Requery) bevor sie „besser als Full“ heißt.
- **IPW-Feedback:** Nach Replace Density zu ändern kann \(w(p)\) der *bereits*
  gesampelten Menge retrospektiv anders machen (TODO in `sample`) — incremental Cutoffs
  ändern diese Diskussion nicht, machen sie aber billiger zu explorieren.

---

## 9. Verwandte Dateien

| Thema | Pfad |
|-------|------|
| Pipeline | `../sdo/crates/sdostream/src/pipeline.rs` |
| Requery/Score | `../sdo/crates/sdostream/src/search.rs` |
| Cutoffs | `../sdo/crates/sdostream/src/cutoff.rs` |
| IPW | `../sdo/crates/sdostream/src/complementarity.rs` |
| Replace/Density API | `../sdo/crates/sdostream/src/model.rs` |
| Tree-Wrapper | `../sdo/crates/sdo/src/tree_index.rs` |
| Clust Graph/DFS | `../sdo/crates/sdostream-clust/src/cutoff.rs` |
| mtree SDO-Constraints | `../mtree/docs/PERF_NEXT_SDO_SAFE.md` |
| Suite-Prioritäten | [`OPTIMIZATION_IDEAS.md`](OPTIMIZATION_IDEAS.md), [`PROFILE_FINDINGS.md`](PROFILE_FINDINGS.md) |
| RkNN-Algo-/Impl-Liste | [`RKNN_ALGORITHMS.md`](RKNN_ALGORITHMS.md) |
| Idee B vertieft (Achtert) | [`RKNN_ACHTERT_FIT.md`](RKNN_ACHTERT_FIT.md) |
| RDT Fit / Impl-Fragen | [`RKNN_RDT_FIT.md`](RKNN_RDT_FIT.md) |
| Oracle + Idee C | [`RKNN_ORACLE_IDEE_C.md`](RKNN_ORACLE_IDEE_C.md) |

### Literatur-Stichworte (zum Nachlesen)

- Ausführliche Algo-/Impl-Tabelle: [`RKNN_ALGORITHMS.md`](RKNN_ALGORITHMS.md)
- Reverse kNN / metric RkNN (u. a. Achtert et al.; Tao/Papadias multidimensional RkNN)
- Continuous kNN / influence lists bei Point-Updates
- Incremental kNN-Graph / proximity-graph maintenance (HNSW-Updates, DEG, …)
- Dynamic HDBSCAN-artig: Core-Distance-Updates genau auf RkNNs
