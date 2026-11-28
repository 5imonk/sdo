# Oracle vs. Idee C (Cutoff-first) — was das ist und wie es passt

Erläuterung der beiden Begriffe aus den RkNN-/Density-Ideendocs, plus skizzierter
Ablauf und Fit zu `CutoffCache` / Replace.

Kontext: [`RKNN_INCREMENTAL_IDEAS.md`](RKNN_INCREMENTAL_IDEAS.md) §C,
[`RKNN_ACHTERT_FIT.md`](RKNN_ACHTERT_FIT.md), [`RKNN_RDT_FIT.md`](RKNN_RDT_FIT.md).

Stand: 2026-11-08. Ideen / Messplan, keine Implementierungspflicht.

---

## 0. Kurzfazit

| | **Oracle** | **Idee C (Cutoff-first)** |
|--|------------|---------------------------|
| Zweck | **Mess-Obergrenze**: „Was wäre, wenn wir die Affected-Menge *kostenlos und exakt* kennten?“ | **Produktnaher Hot Path**: Cutoffs gezielt invalidieren statt global |
| Liefert | Benchmark / Go-No-Go für RDT/Achtert/A | Änderbare `CutoffCache`-Semantik |
| Finden der Affected | beliebig teuer (Brute), zählt oft nicht zur „Gewinn“-Story | muss selbst billig sein (Scan / Range / Heuristik) |
| State | keine dauerhafte Architektur | weiter nur Skalar-Cutoffs (wie heute) |
| Empfehlung | **zuerst** als Experiment | wenn Oracle lohnt → C (oder A) bauen |

Beide zielen auf denselben Hotspot: Density ~36–60% Instant bei stream `k≥200`,
verursacht durch `on_live_changed` → alle Densities tot → `ensure_densities` =
\(k\times\) `knn_from_observer(x)`.

---

## 1. Gemeinsame Basis: was „Affected“ ist

Replace \(p \rightarrow p'\) (erase + insert, neuer Index). Ein Observer \(q\) braucht
einen **neuen Density-Cutoff** genau dann, wenn sich sein \(x\)-ter live-Nachbar
ändern kann:

\[
A_\mathrm{del}(p) = \{ q : p \in \mathrm{NN}_x(q) \}
  = \mathrm{RkNN}_x(p)
\]

\[
A_\mathrm{ins}(p') = \{ q : d(q,p') < r_x(q) \}
  \quad\text{(Influence; \(r_x\) = alter Density-Cutoff)}
\]

\[
A = A_\mathrm{del}(p) \cup A_\mathrm{ins}(p') \cup \{p'\}
\]

Im Mittel \(|A_\mathrm{del}| \approx x\) (nicht \(k\)) — siehe Achtert-Doc §2.3.
Heute wird so getan, als wäre \(A = \) alle live Observer.

**Wichtig:** Dafür müssen die **alten** \(r_x(q)\) noch bekannt sein *bevor* man den
Cache global invalidiert. Heutiges `on_live_changed` löscht genau diese Information.

---

## 2. Was „Oracle“ meint

### 2.1 Definition

**Oracle** = Experiment-/Messkonstrukt, **kein** Produktionsalgo:

1. Vor Replace: Cutoffs sind warm (`ensure_densities` oder Cache gültig).
2. Berechne \(A\) **exakt** mit einer Methode, deren Kosten man **separat** stoppt
   oder bewusst ignoriert (Brute ist ok).
3. Invalidiere **nur** Observer in \(A\) (kein globaler `live_gen++` für alle Werte).
4. Recompute nur `compute_density` für \(A\).
5. Vergleiche Wandzeit / `#knn_from_observer` mit heutigem Full-Refresh.

Damit misst man: **ob selektives Recompute überhaupt helfen kann**, unabhängig davon
ob RDT, Achtert oder Idee C das Finden von \(A\) billig genug hinbekommen.

### 2.2 Wie Exact-\(A\) bruteforcen (Oracle-Implementierungsskizze)

Vorauswahl: alle live \(q\) mit gültigem `cached_density(q) = r_x(q)`.

**Delete-Teil** (ohne RkNN-Index):

```text
für jedes live q ≠ p:
  hits = knn_from_observer(q, x)   // oder: dist(q,p) ≤ r_x(q) als schnelle Vorfilter
  wenn p unter den x Hits (bzw. dist(q,p) ≤ r_x(q) und Rank bestätigt):
    A.add(q)
```

Schneller Vorfilter: `dist(q,p) ≤ r_x(q)` ist **notwendig** für \(p \in \mathrm{NN}_x(q)\);
danach optional Full-kNN nur für diese Kandidaten. Bei kleinem \(k\) reicht oft:

```text
A_del = { q | dist(q,p) ≤ r_x(q) }   // exakt für „Cutoff kann sich ändern“
```

(Wenn \(p\) der \(x\)-te war und ein anderer genau so weit ist, Ties — ε hilft.)

**Insert-Teil:**

```text
A_ins = { q | dist(q,p') < r_x(q) }
p' immer in A
```

Alles mit `TreeIndex::distance_between` (ε-Metrik), nicht rohes Euclidean.

### 2.3 Was Oracle bewusst *nicht* optimiert

- Wie billig man \(A\) findet (Brute \(O(k)\) Distanzen bei \(k=500\) ist für die
  **Messung** ok; in Produktion will man das später ersetzen).
- Chunk-`nearest` / Phase-3 Requery.
- Graph-Cutoff / ClustFit (kann analog als zweites Oracle).

### 2.4 Erwartete Aussage der Messung

| Ergebnis | Folgerung |
|----------|-----------|
| Oracle-Recompute ≈ Full | Incremental Density lohnt **nicht** (Overlap, Batch-Replaces, zu großes \(A\)) → RDT/Achtert/C depriorisieren |
| Oracle ≪ Full (z. B. 5–20× weniger kNNs) | Hebel da → Idee C (billiges Finden) oder A; RDT/Achtert nur wenn Finden teurer als Scan |

---

## 3. Was Idee C ist (Cutoff-first Incremental)

### 3.1 Definition

**Idee C** = Produktionsvariante derselben Affected-Logik, aber das **Finden** von
\(A\) muss praktisch sein und der Cache bleibt skalar (kein Neighbor-Graph):

- Kein globales „alles stale“.
- Pro Replace (oder pro Chunk-Welle): \(A\) schätzen/berechnen → nur diese Einträge
  `density_cutoff = None` (oder Gen nur lokal).
- `ensure_densities` / lazy `density_cutoff()` füllt nur Misses.

### 3.2 Varianten (von exact-sicher bis approx)

**C0 — Brute mit warmen Cutoffs (Exact, kleines \(n\))**  
Wie Oracle-Finden, aber **im Hot Path**: \(O(k)\) ε-Distanzen + \(|A|\times\) kNN.
Bei \(k\le500\) oft schon der Sweet Spot — kein RDT nötig.

**C1 — max-Ball + Range (sicher, evtl. oversized)**  
\(R = \max_q r_x(q)\); `range_search` um \(p\) bzw. \(p'\) mit Radius \(R\); Kandidaten
gegen \(r_x(q)\) filtern. Exact, wenn alle Cutoffs warm und \(R\) echt das Max ist.
Risiko: \(R\) groß → fast alle Punkte.

**C2 — Perzentil- / Median-Ball (Approx)**  
Radius = P90/Median der \(r_x\). Kleinere \(A\), mögliche False Negatives → stale
Cutoffs → IPW-Drift.

**C3 — Proxy über Forward-Nachbarn von \(p\)**  
Top-\(M\) von \(p\) als \(A_\mathrm{del}\)-Schätzung (unvollständig) + Oversample.
Sehr billig, stark approx.

Idee C in den Ideendocs meint vor allem **C0/C1** als Kern, C2/C3 als Approx-Optionen.

### 3.3 Skizze API / Cache-Änderung

Heute:

```text
replace → on_live_changed(Some(worst))  // live_gen++, ALLE None
sample-Ende → refresh_density()         // ensure_densities alle
```

Idee C:

```text
// VOR erase: cutoffs müssen warm sein (oder lazy vor Replace-Welle einmalig)
A = affected_density(model, removed=p, inserted_coords=…)  // C0/C1/…
replace (erase+insert) ohne globales Wipe
für obs in A: invalidate_one(obs)   // nur dieser Eintrag
// optional: kein zweites Full-refresh; lazy bei nächstem density_cutoff()
// oder ensure_densities_only(A)
```

Konkrete Hook-Ideen in `cutoff.rs`:

- `invalidate_observers(&[ObserverIndex])` statt nur `on_live_changed`.
- `on_live_changed` behalten als „Full“-Fallback / Rank-Config-Wechsel.
- `affected_after_replace(...)` als reine Funktion für Tests + Oracle.

`live_gen` global zu bumpen **und** alte Werte zu behalten widerspricht sich — besser
**kein** Gen-Bump bei selektiver Invalidierung, oder per-Observer Gen.

### 3.4 Batch-Replace im Chunk

`sample` kann viele Replaces machen, danach **ein** `refresh_density`.

Idee C sollte ideal:

```text
A_chunk = ∅
für jeden Replace i:
  A_chunk ∪= affected(p_i, p'_i)   // Cutoffs der Nicht-Affected bleiben gültig
einmal ensure nur A_chunk
```

Sonst: 50× Finden + Recompute kann Full schlagen. Oracle sollte **beide** Regime messen
(pro Replace vs. Union am Ende).

### 3.5 Insert-Influence und „warme“ Cutoffs

Ohne warme \(r_x\) kein Exact-C0/C1. Pipeline-Reihenfolge anpassen:

1. Vor der Replace-Schleife: sicherstellen Densities warm (erster IPW-Refresh tut das
   schon oft).
2. Während Replace: **nicht** alle invalidieren.
3. Nach Welle: nur \(A_chunk\) füllen.

Konflikt mit heutigem `replace` → `on_live_changed`: dieser Call muss entschärft werden.

---

## 4. Fit zu SDO / mtree

| Anforderung | Oracle | Idee C |
|-------------|--------|--------|
| Nur Skalar-Cache | ja (Messung) | **ja** (Designziel) |
| ε-Distanz | `distance_between` | gleich |
| `knn_from_entry` | nur für Recompute von \(A\) | gleich |
| `range_search` | optional | C1 |
| Side-Graph / RkNN-Index | nein | nein |
| Parallel Query-Phase | unberührt | unberührt (Mutation sequentiell) |
| Active / Graph-Cutoff | ausklammern oder 2. Oracle | analog `r_χ` + active-Dist |
| Approx erlaubt | Oracle exact | C0 exact; C2/C3 approx |

**Passung Idee C:** hoch und minimal-invasiv — Hauptarbeit in `cutoff.rs` +
`model::replace` / `pipeline::sample`, nicht in mtree.

---

## 5. Aufwand (grob)

| Schritt | Aufwand |
|---------|---------|
| Oracle-Harness in `sdo-benches` oder sdostream-`cfg(test)`/`profile` | 1–3 Tage |
| Messung Full vs. Oracle (phase_profile Density, kNN-Zähler) | 1 Tag |
| Idee C0 im Hot Path (selektive Invalidierung + Batch-Union) | 2–5 Tage |
| C1 Range-Variante | +1–2 Tage |
| Approx C2 + IPW-Drift-Metrik | +2–4 Tage |
| Graph-Cutoff analog | später, optional |

Klar unter RDT/Achtert.

---

## 6. Abgrenzung zu RDT / Achtert / Idee A

```text
Oracle  --misst-->  "lohnt selektives Recompute?"
            |
            ja
            v
     Finden von A billig genug mit C0 Scan?
        /              \
      ja                nein
      v                  v
   Idee C0/C1         Idee A (Listen) oder RDT/Achtert
```

- **RDT/Achtert** = teure/ approx **Suchverfahren** für \(A_\mathrm{del}\), sinnvoll wenn
  \(k\) groß wird oder Scan nicht reicht.
- **Idee A** = \(A_\mathrm{del}\) per Reverse-Lookup \(O(|A|)\); speicherintensiver,
  Finden billig.
- **Idee C** = Finden über Distanz/Range zu **Skalarradien**; speicherarm.

Bei aktuellem Suite-Default (\(k\le500\)) ist die Wahrscheinlichkeit hoch, dass
**Oracle + C0** die relevante Antwort liefern, bevor Search-Algos nötig sind.

---

## 7. Offene Fragen vor dem Bauen

1. Oracle nur Density oder auch Graph-Cutoff?
2. Messregime: pro Replace, Chunk-Union, oder beides?
3. Akzeptanz Approx (C2): max erlaubte Cutoff-/IPW-Abweichung?
4. Bleibt zweiter `refresh_density` nach Sample (TODO w(p)) — und invalidiert der
   wieder zu aggressiv?
5. Threshold: wenn `|A|/k > τ` → Full-Refresh (Hybrid)?

---

## 8. Verwandt

- Pipeline Density: `../sdo/crates/sdostream/src/pipeline.rs` (`sample`, `refresh_density`)
- Cache: `../sdo/crates/sdostream/src/cutoff.rs` (`on_live_changed`, `ensure_densities`)
- Ideenüberblick: [`RKNN_INCREMENTAL_IDEAS.md`](RKNN_INCREMENTAL_IDEAS.md)
- Wenn Search: [`RKNN_RDT_FIT.md`](RKNN_RDT_FIT.md), [`RKNN_ACHTERT_FIT.md`](RKNN_ACHTERT_FIT.md)
