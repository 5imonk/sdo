# Idee B vertieft: Achtert et al. metric RkNN — Fit, Aufwand, Performance

Bewertung für SDOstream / `mtree`, bezogen auf Idee B in
[`RKNN_INCREMENTAL_IDEAS.md`](RKNN_INCREMENTAL_IDEAS.md).
Algo-Kontext: [`RKNN_ALGORITHMS.md`](RKNN_ALGORITHMS.md).
Approx-Alternative (Forward-only): [`RKNN_RDT_FIT.md`](RKNN_RDT_FIT.md).
Zuerst messen: [`RKNN_ORACLE_IDEE_C.md`](RKNN_ORACLE_IDEE_C.md).

Stand: 2026-11-08. **Schätzungen**, keine Messung.

---

## 0. Kurzfazit

| Frage | Einschätzung |
|-------|----------------|
| Passt algorithmisch zu mtree + dynamischem Replace? | **Ja** — genau der Paper-Scope (metric, hierarchical, dynamic, beliebiges \(k\)) |
| Passt zum SDO-Workload (Sample \(n \approx 50…500\), in-memory)? | **Nur bedingt** — Paper ist I/O-/Page-Access-getrieben; bei kleinem \(n\) oft Overhead |
| Hebel gegen heutiges `ensure_densities`? | **Theoretisch groß** (Affected \(O(x)\) statt \(O(k)\)), **praktisch unsicher**, solange eine volle Achtert-Query teurer ist als \(k\) winzige Forward-kNNs |
| Aufwand Full-Port | **mittel–hoch** (Wochen), plus Korrektheitsfallen |
| Empfehlung | Nicht als erstes Density-Experiment. Eher: (1) einfaches RkNN/Influence für Cutoffs, oder (2) Idee A/C; Achtert nur wenn `mtree` allgemein RkNN anbieten soll |

**Korrektur zur Naming-Notiz:** Das Paper ist **EDBT 2009**, nicht SIGMOD’09
([DOI](https://doi.org/10.1145/1516360.1516462), Authors Achtert/Kriegel/Kröger/Renz/Züfle).
In älteren Notizen „SIGMOD’09“ → EDBT’09 lesen.

---

## 1. Was der Algorithmus macht

### 1.1 Problem

\[
\mathrm{RNN}_k(q) = \{ p \in D \mid q \in \mathrm{NN}_k(p) \}
\]

Naive: für jedes \(p\) ein Forward-kNN → \(O(n)\) Index-Queries.
Mit Index und Materialisierung (RdNN-Tree …): Updates teuer / \(k\) fest.

### 1.2 Kernidee Achtert

Ein **Branch-and-Bound** auf *beliebigem* hierarchischem Index (exemplarisch R-Tree **und M-Tree**):

1. **Self-pruning:** Bounds auf die kNN-Distanz eines Eintrags \(E\) (Objekt oder Subtree)
   aus Regionen / Aggregaten → true drop / true hit ohne andere Objekte.
2. **Mutual-pruning (metric):** \(E\) droppen, wenn es \(k\) andere Einträge \(X\) gibt, die
   „näher an ganz subtree(\(E\))“ liegen als \(q\) — ohne Voronoi (nur Distanzen).
3. Kombiniert zu Regeln auf Lower/Upper Bounds:
   - true hit, wenn \(UB_\mathrm{dist}(E,q) < LB_\mathrm{nn\text{-}dist}(E)\)
   - true drop, wenn \(LB_\mathrm{dist}(E,q) > UB_\mathrm{nn\text{-}dist}(E)\)
4. Distanz-Approximationen zwischen Einträgen: `MinDist`, `MaxDist`, `MinMaxDist`, …
   plus (für \(k>1\)) Kardinalitäten \(|\mathrm{subtree}(E)|\) (aR-tree-artig).
5. **Kein** Precompute von kNN-Distanzen → Insert/Delete nur über den Basis-Index
   (passt zu Stream-Replace).

Ziel im Paper: **eine** Index-Traversal-Runde, möglichst wenige Page-Accesses (I/O-bound).

### 1.3 Korrektheits-Warnung

Dawar/Goyal/Bera ([arXiv:1506.04867](https://ar5iv.labs.arxiv.org/html/1506.04867))
argumentieren, dass Achtert (und verwandte Branch-and-Bound-Varianten) die
**Completeness**-Bedingung verletzen können (fehlende Treffer). Wer Exactness braucht,
sollte die Korrekturen aus diesem Paper (oder eigene Proofs + Exhaustive-Tests gegen
Brute-Force) einplanen — nicht „Paper-Code 1:1 und fertig“.

---

## 2. Mapping auf die SDO-Pipeline

### 2.1 Was wir eigentlich brauchen

Nach Replace \(p \rightarrow p'\) (erase + insert, neuer `ObserverIndex`):

| Bedarf | Rolle von RkNN / Influence |
|--------|----------------------------|
| Density-Cutoffs invalidieren | \(\mathrm{RkNN}_x(p)\) (wer \(p\) unter den \(x\) live-Nachbarn hatte) **plus** Influence von \(p'\): \(\{q : d(q,p') < r_x(q)\}\) |
| Graph-Cutoffs | analog mit active + \(\chi\) |
| Chunk-`nearest` | RkNN hilft nur indirekt (Rows ≠ Observer); Idee D bleibt separat |

Achtert liefert genau \(\mathrm{RNN}_k(q)\) für ein Query-Objekt \(q\). Das deckt die
**Delete-Seite** gut ab (\(q = p\), Rank \(= x\)).

**Insert-Seite** ist nicht dieselbe Query: Influence braucht Punkte, deren *aktueller*
Cutoff größer als \(d(\cdot,p')\) ist. Optionen:

- Achtert-RkNN von \(p'\) unterschätzt/überschätzt Influence nicht 1:1 (RkNN(\(p'\)) ⊆
  Influence nur unter Zusatzannahmen).
- Praktisch: `range_search` um \(p'\) mit Radius \(\approx \max r_x\) / Perzentil, dann
  verifizieren mit cached \(r_x\) (Idee C) — oft billiger als zweites Full-Achtert.

### 2.2 Was heute passiert

`CutoffCache::on_live_changed` → alle Densities tot → `ensure_densities` =
**für jeden der \(k\) live Observer** ein `knn_from_observer(obs, x)`.

Profile (`out/phase_profile.md`, rate=0.2): Density **~36%** bei \(k=200\), **~60%** bei
\(k=500\). Das ist der Hebel, den Idee B anvisiert.

### 2.3 Erwartete Affected-Größe (wichtig)

Im Sample-Graph: \(k\) Knoten, jeder mit Out-Degree \(x\) → \(k\cdot x\) Kanten →
**mittlere Reverse-Degree \(= x\)** (typisch \(x \in \{3,5,10\}\)).

Also: \(|\mathrm{RkNN}_x(p)|\) ist im Mittel \(\approx x\), **nicht** \(\approx k\).
Ideal-incremental: ~\(O(x)\) Cutoff-Recomputes statt \(O(k)\). Speedup-Faktor
größenordnung \(k/x\) (~10–100) **nur auf dem Recompute-Teil**, wenn das Finden der
Affected-Menge billig ist.

---

## 3. Fit zu eurem `mtree`

### 3.1 Was schon da ist

| Baustein | Status in `mtree` / `TreeIndex` |
|----------|----------------------------------|
| Metric + Covering radius + `parent_distance` | ja (Triangle-Pruning) |
| Forward `knn_search` / `knn_from_entry` | ja |
| `range_search` / Annulus | ja |
| Dynamic insert/erase | ja |
| Parallel `&self` Queries | ja (SDO-Constraint) |
| Subtree-Kardinalität pro Routing-Node | `DescendantCounter` existiert als Stats-Hook — prüfen, ob live für Bounds nutzbar |
| MinDist/MaxDist **zwischen zwei Directory-Entries** | **nicht** als fertige RkNN-API; Bounds müsste man aus Covering radii + Routing-Objekten ableiten |
| Contribution / NN-Bound-Listen pro Entry während Traversal | **fehlt** (Kern von Achtert) |

### 3.2 Was gebaut werden müsste

1. Entry–Entry Distanzbounds (M-Tree: Routing object \(c_E\), covering \(r_E\)):
   - \(\mathrm{MinDist}(E,E') \ge \max(0, d(c_E,c_{E'}) - r_E - r_{E'})\)
   - \(\mathrm{MaxDist}(E,E') \le d(c_E,c_{E'}) + r_E + r_{E'}\)
   - analog MinMaxDist / für Self-Region
2. Aggregate \(|\mathrm{subtree}|\) zuverlässig an jedem Routing-Node (für \(k>1\)).
3. Priority-Queue-Traversal mit per-Entry Lower/Upper-NN-Listen, die bei jedem
   gesehenen Peer aktualisiert werden (CPU-lastig).
4. Public API z. B. `MTree::rknn_search(needle, k, …) -> Vec<EntryId>` unter `&self`.
5. SDO-Wrapper: `TreeIndex::rknn` / `SdoStreamModel::rknn_from_observer`.
6. Cutoff-Pfad: statt `on_live_changed` global → RkNN(old) ∪ Influence(new) invalidieren,
   dann nur diese `compute_density`.

ε-Metrik (\(\|·\|_2+|Δε|\)): Bounds müssen dieselbe Distanz nutzen wie der Tree — machbar,
aber in jedem Bound-Test konsequent.

Active-Filter (Graph-Cutoff): Achtert „live“ ≠ „active“. Entweder zweiten Index /
Filter in Bounds (schwer) oder RkNN nur für Density (live) und Graph weiter full/
Idee C.

### 3.3 Architektur-Passung

```text
Option 1 (sauber):  rknn_search in mtree  →  TreeIndex  →  CutoffCache incremental
Option 2 (schlank): kein Full-Achtert; nur „candidates via range + verify cutoffs“
                    (Idee C) — gleiche Pipeline-Integration, weniger Index-Komplexität
```

Achtert in `mtree` hat **Nebenwert** als generische Library-Feature, unabhängig von SDO.
Für SDO allein ist Option 2 oft der bessere ROI.

---

## 4. Performance-Schätzung

### 4.1 Heutige Kosten (Baseline)

Pro Density-Refresh nach Replace (und oft noch einmal vor IPW):

\[
C_\mathrm{today} \approx k \cdot C_{\mathrm{knn}}(n{=}k,\;\mathrm{need}{=}x)
\]

Bei \(k=200…500\), \(\mathrm{dim}=32\), Tree klein: einzelne \(C_{\mathrm{knn}}\) ist schon billig,
aber \(k\)-fach und mehrfach pro Chunk summiert sich (Density-Dominanz im Profil).

### 4.2 Kosten mit Achtert + selektivem Recompute

\[
C_\mathrm{B} \approx C_{\mathrm{RkNN}}(q{=}p) + C_{\mathrm{influence}}(p') + |A| \cdot C_{\mathrm{knn}} + C_{\mathrm{knn}}(p')
\]

mit \(|A| \approx O(x)\) im Mittel.

**Gewinn**, wenn:

\[
C_{\mathrm{RkNN}} + C_{\mathrm{influence}} + O(x)\,C_{\mathrm{knn}} \;\ll\; k \cdot C_{\mathrm{knn}}
\]

### 4.3 Warum das bei SDO knirschen kann

1. **Kleines \(n\):** Paper optimiert Page-Accesses. Bei \(n \le 500\) in RAM ist der
   Bottle-Neck Distanz-/Bound-CPU. Mutual-Pruning hält \(O(\#\mathrm{seen}^2)\)-artige
   Updates der Contribution-Listen — klassischer Overhead bei flachen Bäumen.
2. **Flacher M-Tree:** Wenige Directory-Levels → weniger „early prune auf hohen Levels“,
   genau der Paper-Vorteil schrumpft.
3. **High-d (32) + ε:** Covering radii relativ groß → Bounds locker → mehr Refinement →
   \(C_{\mathrm{RkNN}}\) nähert sich „fast alles anfassen“.
4. **Doppelte Arbeit:** Selbst perfektes RkNN liefert nur IDs; Cutoffs brauchen danach
   trotzdem Forward-kNN (oder Idea A hält Listen).
5. **Mehrere Replaces pro Chunk:** rate \(0.2\) × chunk \(256\) → ~50 Replaces → 50×
   RkNN. Heute: nach der Replace-*Welle* **ein** `ensure_densities` für alle. Batch-
   Semantik beachten: Achtert **pro Replace** vs. **ein Full-Refresh am Ende** —
   Full kann gewinnen, wenn viele Overlaps in Affected-Sets.

Grobe Szenarien (qualitativ):

| Szenario | Erwartung vs. `ensure_densities` |
|----------|-----------------------------------|
| 1 Replace, \(k=500\), \(x=5\), gute Bounds | potenziell klar schneller |
| 50 Replaces/Chunk, am Ende ein Full-Refresh | Full oft **günstiger** als 50× Achtert |
| \(k=50\), dim=32 | Differenz klein; Noise/Overhead |
| Approx Influence-Ball zu groß | Affected → fast \(k\) → kein Gewinn |

### 4.4 Einfachere Konkurrenten (gleiche Idee B-Familie)

Statt Full-Achtert für Density:

1. **Brute RkNN bei kleinem \(n\):** für alle \(q\): wenn `cached_density` warm und
   \(d(q,p) \le r_x(q)\) → betroffen. Braucht **warme** Cutoffs *vor* Delete (heute
   werden sie beim Replace invalidiert — Reihenfolge anpassen). \(O(k)\) Distanzen,
   kein Tree — bei \(k=500\) trivial.
2. **Forward-kNN von \(p\) als Proxy-Affected** (Approx): Top-\(M\) Nachbarn von \(p\)
   als RkNN-Schätzung (unvollständig) + Oversample.
3. **Idee A** Reverse-Listen: Lookup \(O(|\mathrm{RkNN}|)\), kein Search.

Für SDO-Density ist (1) oder Idee A/C oft realistischer als Full-Achtert.

---

## 5. Aufwandsschätzung

| Arbeitspaket | Ort | Grober Aufwand | Risiko |
|--------------|-----|----------------|--------|
| Bounds Min/MaxDist zwischen Nodes | `mtree` | 2–5 Tage | Bounds-Bugs → silent wrong RkNN |
| Kardinalitäten für \(k>1\) | `mtree` stats | 1–3 Tage | muss bei Split/Erase stimmen |
| Traversal + Contribution-Listen | `mtree` neu | 1–3 Wochen | Dawar-Completeness; Testing |
| API `&self` + Scratch/TLS | `mtree` | 2–4 Tage | Parallelitäts-Kontrakt |
| `TreeIndex` / Model-Wrapper | `sdo` | 1–2 Tage | ε, Observer-Maps |
| Cutoff incremental (live only) | `sdostream` | 3–7 Tage | Gen-Logik, Batch-Replace |
| Active/Graph-Variante | später | +1–2 Wochen | Filter in Bounds |
| Korrektheitstests vs. Brute | alle | 3–7 Tage | Pflicht |
| Microbench phase_profile | `sdo-benches` | 1–2 Tage | Gate für Merge |

**Gesamt Full-Achtert + Density-Integration:** grob **~4–8 Personenwochen** bis
vertrauenswürdig (inkl. Korrektur-Literatur), nicht „ein Wochenende“.

**MVP „Achtert-inspiriert“ ohne Full-Mutual:** Bounds + simple prune + Refine per
`knn_from_entry` für Kandidaten: eher **1–2 Wochen**, aber dann näher an klassischem
Filter-Refinement als am Paper.

**Nur Density mit warmen Cutoffs + Distanz-Scan (Brute Influence):** **1–3 Tage** —
wahrscheinlich der richtige erste Messpunkt, bevor man Achtert baut.

---

## 6. Vor- und Nachteile (SDO-Sicht)

**Pro**

- Spezifikation trifft mtree + Replace ohne Materialisierung.
- Exact RkNN (nach Korrektur) als Library-Baustein wiederverwendbar.
- Kein \(O(k\cdot x)\) Side-State wie Idee A.
- Rank \(x\) zur Query-Zeit frei wählbar.

**Contra**

- Implementierungs- und Korrektheitsaufwand hoch.
- Workload klein-\(n\), in-memory, high-d → Paper-Stärke (I/O) greift kaum.
- Batch-Replace vs. per-Replace-RkNN leicht falsch dimensioniert.
- Insert-Influence ≠ RkNN(\(p'\)).
- Active-Cutoffs / ClustFit kaum mitgelöst.
- Historische Repair-Erfahrung: Komplexität kann Runtime **und** Wartung verlieren.

---

## 7. Empfohlene Experiment-Leiter (falls weiterverfolgt)

1. **Mess-Baseline:** Instrumentiere `ensure_densities` — Zeit pro Observer-kNN,
   Anzahl nach Replace.
2. **Oracle-Affected:** Brute berechne echte \(\mathrm{RkNN}_x(p)\) ∪ Influence(\(p'\))
   (mit Cutoffs *vor* Invalidierung); nur diese recomputen. Misst **Obergrenze** des
   Gewinns ohne Achtert-Kosten.
3. Wenn Oracle ≪ Full: baue **Brute/Range-Influence** in den Hot Path (Idee C).
4. Wenn \(n\) später wächst oder `mtree` RkNN als Produkt will: Achtert (mit Dawar-
   Fixes) in `mtree`, dann an Oracle anbinden.
5. Parallel Idee A evaluieren — bei stabilem \(x\) oft bessere Konstanten als Search.

---

## 8. Bezug zu den anderen Ideen

| Idee | Relation zu Achtert |
|------|---------------------|
| **A** Side-Graph | Konkurrent: teurer State, billigere Updates; oft besser für kleines \(k\) |
| **B** dieses Doc | On-demand Search, kein State |
| **C** Cutoff-first | Nutzt Influence-Ball; kann Achtert als Exact-Affected-Oracle ersetzen oder kombinieren |
| **D** Chunk-Hybrid | orthogonal (Datenzeilen, nicht Observer-RkNN) |
| **E** Shared Graph | eher A als B |

---

## 9. Quellen

- Achtert, Kriegel, Kröger, Renz, Züfle: *Reverse k-nearest neighbor search in dynamic and general metric databases*, **EDBT 2009**, [ACM](https://doi.org/10.1145/1516360.1516462)
- Dawar, Goyal, Bera: *Efficient Reverse k Nearest Neighbor evaluation for hierarchical index*, [arXiv:1506.04867](https://ar5iv.labs.arxiv.org/html/1506.04867) (Korrektheitskritik)
- Suite: [`RKNN_INCREMENTAL_IDEAS.md`](RKNN_INCREMENTAL_IDEAS.md), [`RKNN_ALGORITHMS.md`](RKNN_ALGORITHMS.md), [`out/phase_profile.md`](out/phase_profile.md)
- Constraints: `../mtree/docs/PERF_NEXT_SDO_SAFE.md`, `../sdo/crates/sdostream/src/cutoff.rs`
