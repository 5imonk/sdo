# RkNN-Algorithmen — kurze Übersicht

Recherche-Stichwortliste (populäre Verfahren + öffentliche Implementierungen).
Kein Umsetzungsauftrag. Kontext für SDO/mtree: [`RKNN_INCREMENTAL_IDEAS.md`](RKNN_INCREMENTAL_IDEAS.md).

Stand: 2026-11-08.

---

## 1. Populäre Algorithmen (klassisch → modern)

| Name | Idee kurz | Raum / Index | Exact? | Relevanz für SDO/mtree |
|------|-----------|--------------|--------|------------------------|
| **Six-regions** (Stanoi et al.) | Raum um \(q\) in 6 Sektoren; pro Sektor höchstens 1 RNN-Kandidat (2D) | Euclidean 2D | exact | eher historisch |
| **RNN-tree / RdNN-tree** (Korn/Muthukrishnan; Yang/Lin) | Vicinity-Circles vorrechnen; RNN über Index auf Kreisen | R-tree-artig | exact | Updates teuer bei frequent Replace |
| **SAA / SFT** | Filter über NN-Strukturen + Verifikation | diverse | exact | SFT auch als Approx-Baseline in High-D |
| **TPL** (Tao/Papadias/Lian, VLDB’04 / VLDBJ) | Halfspace-/Bisector-Pruning + Filter/Refinement in einem R-tree-Lauf | R-tree, Euclidean, high-d | exact | Klassiker; **nicht** metric-generisch |
| **TPL++** | stärkere Pruning-Variante von TPL | R-tree | exact | wie TPL |
| **FINCH** | weiteres geometric pruning | R-tree | exact | im Cheema-Repro-Bundle |
| **InfZone / Influence Zone** | geometrische Influence-Region um \(q\) | R\*-tree | exact | gut für Insert-Influence-Denken |
| **SLICE** | Winkel-Sektoren (oft 12×30°) + Regions-Pruning; lange SOTA spatial | R-tree, meist 2D/low-d | exact | stark in Benchmarks, wenig high-d |
| **CSD-RkNN** | Conic-section discriminance | R-/VoR-tree | exact | neuere spatial Variante |
| **VR-RkNN** | VoR-tree-basiert | VoR-tree | exact | oft mit CSD verglichen |
| **Achtert et al. (EDBT’09)** | RkNN auf **beliebigen Metrik-Trees** (R- + **M-Tree**); Self+Mutual-Pruning | metric | exact* | **direkt mtree-passend** — Fit/Aufwand: [`RKNN_ACHTERT_FIT.md`](RKNN_ACHTERT_FIT.md) |
| **RDT** (Casanova/Houle et al., PVLDB’17) | Expanding search + Intrinsic-Dim-Test (\(t\)); nur Forward-kNN-Index | any forward-NN | **approx** | Fit/Impl-Fragen: [`RKNN_RDT_FIT.md`](RKNN_RDT_FIT.md) |
| **HAMG** (Song et al. 2024) | Graph-basiert approx RkNN | proximity graphs | approx | High-D Vektoren |
| **HRNN** (2026) | Hybrid HNSW + ranked KNN + Reverse-Listen | HNSW + \(G_{KNN}\) | approx | Maintenance bei Insert; kein Rust-Drop-in |

**Survey / Repro-Einstieg:** Cheema et al., *Reverse k Nearest Neighbors Query Processing: Experiments and Analysis* (PVLDB 2015) — Six-regions, TPL, TPL++, FINCH, InfZone, SLICE.

Papers (Auswahl):

- TPL / multi-d RkNN: [VLDB’04](https://cse.hkust.edu.hk/~dimitris/PAPERS/VLDB04-RNN.pdf), [VLDBJ](https://cse.hkust.edu.hk/~dimitris/PAPERS/VLDBJ07-RNN.pdf)
- Metric RkNN (Achtert, EDBT’09): [ACM](https://doi.org/10.1145/1516360.1516462); Bewertung SDO: [`RKNN_ACHTERT_FIT.md`](RKNN_ACHTERT_FIT.md)
- Korrektheitskritik Branch-and-Bound RkNN: [arXiv:1506.04867](https://ar5iv.labs.arxiv.org/html/1506.04867)

\*Achtert: Completeness laut Dawar et al. angreifbar — vor Exact-Einsatz Fixes/Tests einplanen.
- RDT: [PVLDB PDF](https://www.vldb.org/pvldb/vol10/p769-houle.pdf); SDO-Fit: [`RKNN_RDT_FIT.md`](RKNN_RDT_FIT.md)
- HRNN: [arXiv](https://arxiv.org/abs/2606.03225)

---

## 2. Öffentliche Implementierungen

| Repo / Artefakt | Was drin | Sprache | Hinweis |
|-----------------|----------|---------|---------|
| [Cheema RkNN Reproducibility](https://www.aamircheema.com/reproducibility/rknn/) | Six-regions, TPL, TPL++, FINCH, InfZone, SLICE | C++ (Paper-Code) | **beste Referenz** für klassische spatial Algos |
| [simon2/RT-RkNN](https://github.com/simon2/RT-RkNN) | TPL, SLICE, InfZone, R\*-tree, naive, GPU RT-Varianten | C++/CUDA/OptiX | moderne Baselines + GPU |
| [HPSCIL/CSD-RkNN](https://github.com/HPSCIL/CSD-RkNN) | CSD, SLICE, VR-RkNN + R-/VoR-tree | Python | Mono- & Bi-RkNN |
| [FlorianLiebhart/RkNN-embedding](https://github.com/FlorianLiebhart/RkNN-embedding) | Eager (Graph-RkNN), TPL-Variante | Java/Scala | Graph-Einbettung, nicht Stream-L2 |
| ELKI (Java) | diverse NN/RkNN-Experimente historisch | Java | oft in Papers zitiert; Version prüfen |
| Achtert metric RkNN | Paper auf R-/M-Tree | oft ELKI/Autoren | **kein** fertiges Drop-in für Rust-`mtree` |
| HRNN / HAMG / RDT | Papers + teils Research-Code | meist C++/Python | Approx High-D; selten library-ready |
| generische M-Tree-Repos (`erdavila/M-Tree`, `travisjungroth/m_tree`) | nur Forward-kNN | C++/Python | **kein** RkNN |

**Rust:** Kein etabliertes RkNN-crate. Praxis: Forward-API von `mtree` + eigene Schicht (Achtert-Stil / RDT / Reverse-Listen) — siehe Ideendokument.

---

## 3. Sortierung für dieses Projekt

1. **Lernen / Vergleichen:** Cheema-Bundle + RT-RkNN (TPL / SLICE / InfZone).
2. **Zu mtree:** Achtert metric RkNN (exact on-demand) und RDT (approx, nur Forward-kNN).
3. **Density nach Replace:** InfZone/Influence + Reverse-Listen/HRNN-Idee näher als SLICE (SLICE stark 2D-spatial).
4. **Nicht erwarten:** fertige Rust-Lib mit ε-Metrik, active-Filter und parallelen `&`-Queries out of the box.

---

## 4. Verwandt

- Ideen SDO-Pipeline: [`RKNN_INCREMENTAL_IDEAS.md`](RKNN_INCREMENTAL_IDEAS.md)
- Suite-Prioritäten: [`OPTIMIZATION_IDEAS.md`](OPTIMIZATION_IDEAS.md)
