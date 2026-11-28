# RDT (Dimensional Testing) — Fit und Implementierungsfragen

Bewertung von **RDT** (*Reverse kNN by Dimensional Testing*, Casanova / Houle /
Kröger / Nett / Schubert / Zimek et al., **PVLDB 2017**) für SDOstream / `mtree`.

Kontext: Idee-Familie in [`RKNN_INCREMENTAL_IDEAS.md`](RKNN_INCREMENTAL_IDEAS.md),
Algo-Liste [`RKNN_ALGORITHMS.md`](RKNN_ALGORITHMS.md), Vergleich Exact-Search
[`RKNN_ACHTERT_FIT.md`](RKNN_ACHTERT_FIT.md).

Paper: [PVLDB PDF](https://www.vldb.org/pvldb/vol10/p769-houle.pdf).
Stand: 2026-11-08. **Ideen / Schätzungen**, keine Implementierung.

---

## 0. Kurzfazit

| Frage | Einschätzung |
|-------|----------------|
| Passt zur mtree-API? | **Sehr gut** — braucht nur **inkrementelles Forward-NN** (kein Reverse-State, kein spezialisierter RkNN-Index) |
| Passt zu Approx-OK + High-d (dim≈32)? | **Gut** — Paper zielt genau auf High-d / Approx-Tradeoff |
| Passt zu Sample \(n\approx 50…500\)? | **Offen / eher gemischt** — Expanding Search kann schnell ganz \(S\) besuchen; Witness-Schleife \(O(\|F\|^2)\) |
| Hebel Density vs. `ensure_densities`? | Wie bei Achtert: Affected im Mittel \(\approx x\); Gewinn nur wenn RDT+Recompute ≪ \(k\times\) Forward-kNN |
| Aufwand MVP | **niedrig–mittel** (Tage–~2 Wochen), klar unter Full-Achtert |
| Empfehlung | Als Search interessant *nach* Oracle/Idee-C ([`RKNN_ORACLE_IDEE_C.md`](RKNN_ORACLE_IDEE_C.md)); vor Achtert wenn Search nötig |

---

## 1. Was RDT macht (knapp)

### 1.1 Ziel

Approx von \(\mathrm{RNN}_k(q) = \{ v \in S : q \in \mathrm{NN}_k(v) \}\).

Explizit auch motiviert für **dynamische** Szenarien: Objekte finden, die von einem
Update „beeinflusst“ werden (Cluster/Outlier-Tracking) — nah an eurem Replace →
Cutoff-Invalidierung.

### 1.2 Algorithmus (Algorithm 1 im Paper)

Voraussetzung: Index \(I\) mit **inkrementellem** Forward-NN („next neighbor of \(q\)“).

1. **Expanding search** von \(q\): nacheinander Nachbarn \(v\) holen (Rank \(s = \rho(q,v)\)).
2. **Filter-Set \(F\):** alle bisher gesehenen Kandidaten.
3. **Witness-Counter \(W(\cdot)\):** für Paare in \(F\) zählt, wie oft ein Punkt „näher am
   anderen als \(q\)“ ist — lokale False-Positive-Filterung ohne Full-kNN.
4. Frühe True-Hits möglich unter Distanz-/Witness-Bedingungen.
5. **Dimensional Test / Termination:** aus GED/LID-Heuristik ein Radius-Cap \(\omega\)
   aktualisieren:
   \[
   \omega \leftarrow \min\bigl(\omega,\; d(q,v)\big/\bigl((s/k)^{1/t}-1\bigr)\bigr)
   \]
   Stop, wenn \(d(q,v) > \omega\) **oder** \(s \ge \min(n,\, 2^{t} k)\).
6. **Refinement:** für verbleibende \(v\in F\setminus R\) mit \(W(v)<k\): prüfe
   \(d_k(v) \ge d(q,v)\) (echtes oder approx Forward-kNN von \(v\)).

**Scale-Parameter \(t \ge 0\):** größer \(t\) → mehr Recall (weniger False Negatives),
mehr Laufzeit. \(t\) steuert den Approx-Charakter bewusst.

### 1.3 Was RDT *nicht* ist

- Kein Exact-Guarantee wie (korrigiertes) Achtert Branch-and-Bound.
- Kein Side-Graph / keine Reverse-Listen (kein persistenter State).
- Kein Ersatz für Insert-Influence allein: RDT(\(q\)) ≈ RkNN(\(q\)), nicht
  \(\{u : d(u,q) < r_k(u)\}\) mit fremden Cutoffs — siehe §3.

---

## 2. Fit zu eurer Struktur

### 2.1 mtree / TreeIndex

| Bedarf RDT | Vorhanden? | Lücke |
|------------|------------|-------|
| Forward-kNN | `knn_search`, `knn_from_entry` | — |
| **Inkrementell** „next NN“ | faktisch: einmal `knn` mit großem \(k\), oder eigenen Iterator | sauberer Incremental-API fehlt; MVP: batch Top-\(K\) mit \(K=\min(n,2^t x)\) |
| Metric / ε-Distanz | Tree nutzt \(\|·\|_2+\|Δε\|\) | GED-Theorie distanz-agnostisch unter Stetigkeit; ε-Störungen bei gleichen Coords beachten |
| Parallel `&self` | ja | RDT-Lauf read-only auf Snapshot — ok |
| Active-Filter | `knn_filtered` | RDT „live“ vs. Graph-„active“: zwei Läufe oder Filter in Witness/Refinement — extra Frage |

**Im Vergleich zu Achtert:** keine Directory-Bounds, keine Contribution-Listen, kein
Subtree-Cardinality-Zwang. Deutlich dünnere Abhängigkeit vom M-Tree-Innenleben —
Logik kann in **`sdostream`** (oder dünnem `sdo`-Helper) leben und nur Forward-API
nutzen.

### 2.2 Cutoff / Density-Pfad

Heute: Replace → `on_live_changed` → alle Densities tot → `ensure_densities` =
\(k\times\) `knn_from_observer(x)`.

RDT-Nutzung für Delete von \(p\):

```text
A ← RDT(q=p, k=x, t=…)   // approx RkNN_x(p)
für obs in A: density_cutoff(obs) neu
für p': density_cutoff(p') neu
```

Insert-Influence von \(p'\) zusätzlich (nicht durch RDT(\(p'\)) allein gelöst) — siehe §3.2.

### 2.3 Chunk-Requery

RDT auf **Observer**-Menge hilft Phase-3-`nearest` der **Datenzeilen** nur indirekt.
Für Idee D bleibt RDT zweitrangig.

---

## 3. Implementierungsfragen (Checkliste)

### 3.1 Semantik: Exactness vs. Approx

- SDO erlaubt Approx (Ideendocs). RDT ist dafür gebaut.
- **Frage:** Welche Recall-Untergrenze für Density/IPW ist akzeptabel?
  (z. B. Missing Affected → stale Cutoff → falsches \(w(p)\).)
- **Messgate:** Oracle-Exact-RkNN vs. RDT-Recall/Precision auf Synth-Suite
  (`dim=32`, \(k\in\{50,200,500\}\), \(x\in\{3,5,10\}\)).
- Parameter \(t\): Sweep; Startwerte Paper-ähnlich, dann an IPW-Score-Drift koppeln.

### 3.2 Delete-RkNN vs. Insert-Influence

| Event | Ideal-Menge | RDT? |
|-------|-------------|------|
| Delete \(p\) | \(\mathrm{RkNN}_x(p)\) | **ja** (Kernanwendung) |
| Insert \(p'\) | \(\{q : d(q,p') < r_x(q)\}\) | **nur Proxy** — RDT(\(p'\)) ≠ Influence |
| Neuer Observer | eigene Cutoff | Forward-kNN einmal |

**Frage:** Influence separat (warm cached \(r_x\) + Distanz-Scan \(O(k)\), oder
`range_search` mit \(\max r_x\)) und RDT nur für Delete? Das ist oft die schlankeste
Kombi.

### 3.3 Batch-Replace vs. per-Replace

Chunk mit vielen Samples: 50× RDT kann teurer sein als **ein** Full-`ensure_densities`.

**Fragen:**

- RDT nur wenn `#replaces ≤ threshold`, sonst Full?
- Oder Affected-Sets über den Chunk **union** und einmal recomputen?
- Cutoffs vor der Replace-Welle warm halten (heute Invalidierung zerstört das)?

### 3.4 Incremental-NN-API

Paper: `retrieve next neighbor`. Euer mtree: typisch Top-\(k\)-Batch.

**Optionen:**

1. Ein `knn(q, K)` mit \(K=\min(n,\,2^{t}x)\) — einfach, evtl. zu viel Distanzarbeit.
2. Echten Incremental-Iterator in mtree (Priority-Queue fortsetzen) — mehr Aufwand,
   näher am Paper, besser wenn Early-Stop greift.
3. Approx Forward (wenn je erlaubt) — Paper unterstützt approx Rankings.

**Frage:** Lohnt Incremental in mtree nur für RDT, oder auch für andere Streams?

### 3.5 Witness-Set-Kosten

Innere Schleife über \(F\): grob \(O(|F|^2)\) Distanzvergleiche.

Bei \(n=500\) und Early-Stop spät: \(|F|\) groß → CPU kann Forward-kNN dominieren.

**Fragen:**

- Cap auf \(|F|\) / Early-Abort mit niedrigerem Recall?
- Distanz-Cache für Paare in \(F\)?
- Bei \(n\le N_0\) lieber Brute-RkNN (\(O(n)\) mit warmen \(r_x\)) statt RDT?

### 3.6 Refinement-Phase

Für Kandidaten mit \(W(v)<k\): Forward-kNN von \(v\) (need \(x\)).

**Frage:** Reicht `knn_from_entry(v, x)` (exakt, vorhanden)? Bei vielen Kandidaten
wieder \(O(|F|\cdot C_{\mathrm{knn}})\) — dann RDT-Gewinn weg. Witness sollte die meisten
vor Refine killen; das muss man profilen.

### 3.7 Live vs. Active / Graph-Cutoff

RDT „live“ deckt Density. Graph-Cutoff + ClustFit brauchen **active**-Nachbarschaft.

**Fragen:**

- RDT nur Density, Graph weiter Full-Refresh / Idee C?
- RDT mit `knn_filtered` als Incremental-Quelle (nur Actives in \(S'\))? Semantik:
  RkNN bzgl. Active-Set ≠ RkNN bzgl. Live-Set.

### 3.8 ε-Metrik und Ties

Rank-Definition im Paper bei Ties: maximale Rank-Zuweisung. Euer Tree hat ε, damit
Coords nicht kollidieren — gut für stabile Ordnung.

**Frage:** Dimensional-Test-Formel unverändert mit Tree-Distanz? (Ja, solange dieselbe
`d` überall.)

### 3.9 Wo liegt der Code?

| Ort | Pro | Contra |
|-----|-----|--------|
| `sdostream` (Cutoff/Repair) | nah am Use-Case; kein mtree-API-Zwang | nicht wiederverwendbar |
| `sdo` Helper neben TreeIndex | Batch + Stream | — |
| `mtree::rknn_rdt` | Library-Wert | \(t\)/Approx-Semantik in Low-Level; ε/Point-Typen |

**Empfehlung zur Diskussion:** Logik in `sdo`/`sdostream`, nur Forward über
`TreeIndex`; mtree erst anfassen wenn Incremental-Iterator wirklich nötig.

### 3.10 Tests & Gates

1. Brute Exact-RkNN vs. RDT Recall/Precision (Synth).
2. Oracle-Affected Density-Zeit vs. Full vs. RDT-Affected (phase_profile Density%).
3. IPW: Score-/Sampling-Drift bei stale Misses (max relative cutoff error).
4. Worst-case: alle Punkte ähnlich weit (hohe LID) → Early-Stop schwach.

---

## 4. Aufwandsschätzung

| Paket | Grober Aufwand |
|-------|----------------|
| RDT-Kern (Filter, Witness, \(\omega\), Refine) auf Vec/Index-Adapter | 2–5 Tage |
| Anbindung `TreeIndex` (batch Top-\(K\)) | 1 Tag |
| Cutoff: Delete-Affected via RDT + Insert-Scan | 2–4 Tage |
| \(t\)-Sweep + Recall-Tests | 2–4 Tage |
| Optional: echtes Incremental-NN in mtree | +3–7 Tage |
| Optional: Active-RDT | +2–4 Tage |

**MVP (approx Density nach Replace, batch NN):** grob **~1–2 Wochen**.
Deutlich unter Full-Achtert ([`RKNN_ACHTERT_FIT.md`](RKNN_ACHTERT_FIT.md) §5).

---

## 5. Performance — wann es sich lohnen könnte

**Günstig für RDT**

- Wenige Replaces pro Density-Refresh (oder Union-Affected).
- Early-Stop greift (\(|F| \ll k\)).
- dim hoch, Forward-kNN teuer relativ zu Witness-Logik.
- Approx-Misses für IPW tolerierbar.

**Ungünstig**

- Viele Replaces, danach ohnehin Full günstiger.
- \(n\) klein und \(2^{t}x \ge n\) → Fast-Scan + \(O(n^2)\) Witness.
- Refine fällt auf fast alle \(F\) zurück.

**Daumenregel:** Zuerst **Oracle** (exact Affected, billigstes Finden) messen. Wenn
Oracle kaum hilft → weder RDT noch Achtert. Wenn Oracle hilft, aber Finden teuer →
RDT vs. Brute-mit-Cutoff vs. Idee A vergleichen.

---

## 6. RDT vs. Achtert vs. Idee A/C

| | RDT | Achtert | Idee C (Cutoff-first) | Idee A (Reverse-Listen) |
|--|-----|---------|----------------------|-------------------------|
| Exact? | approx (\(t\)) | exact* | exact möglich / approx Ball | exact möglich |
| Index-Tiefe | nur Forward | Directory-Bounds | Range + Cutoffs | Side-State |
| High-d | starkes Motiv | schwächer | ok | ok |
| Kleines \(n\) | Witness-Risiko | Bounds-Overhead | **Scan \(O(k)\) oft ideal** | Lookup ideal |
| Aufwand | mittel-niedrig | hoch | niedrig | mittel |
| SDO-Density zuerst? | Kandidat #2 nach C/Oracle | später / Library | **Kandidat #1** | parallel zu C |

\*Achtert: Completeness-Kritik siehe Achtert-Doc.

---

## 7. Offene Entscheidungsfragen (zum Abhaken vor Code)

1. Ist Approx-RkNN für Density/IPW produktseitig akzeptabel, und welches Recall-Minimum?
2. RDT nur Delete, Influence immer Cutoff-Scan?
3. Per-Replace, Chunk-Union oder Threshold→Full?
4. Batch-Top-\(K\) reicht vorerst, oder Incremental-NN in mtree Pflicht?
5. Live-only (Density) vs. auch Active (Graph/Clust)?
6. Code-Ort: `sdostream` vs. `sdo` vs. `mtree`?
7. Erfolgsmetrik: Density-Wandzeit, Visit-Counter, oder Score-Stabilität?

Ohne Klärung von (1)+(3)+(7) lohnt Implementierung kaum — erst Oracle-Messung (§5).

---

## 8. Quellen / Verwandt

- Casanova et al.: *Dimensional Testing for Reverse k-Nearest Neighbor Search*, PVLDB 10(7), 2017 — [PDF](https://www.vldb.org/pvldb/vol10/p769-houle.pdf)
- [`RKNN_INCREMENTAL_IDEAS.md`](RKNN_INCREMENTAL_IDEAS.md) — Pipeline / Ideen A–E
- [`RKNN_ACHTERT_FIT.md`](RKNN_ACHTERT_FIT.md) — Exact metric Branch-and-Bound
- [`RKNN_ALGORITHMS.md`](RKNN_ALGORITHMS.md) — Algo-Überblick
- `../sdo/crates/sdostream/src/cutoff.rs`, `../sdo/crates/sdo/src/tree_index.rs`
