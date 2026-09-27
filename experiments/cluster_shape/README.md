# Cluster-Form-Metriken (Batch-SDO, 2D)

Experimentiert mit Metriken, die beschreiben, wie „schön“ ein SDO-Cluster geformt ist:
rund/konvex und gleichmäßig flächenfüllend (keine Löcher, kein Ring).

## Pipeline

1. **Sample** `k` Observer (uniform, ohne IPW)
2. **Observe** `+1` an die `x` nächsten Observer
3. **Active** via `rho` (`n_active = k - floor(rho·k)`)
4. **Cutoff** rein lokal: `chi = round(chi_prop · k)` (geklemmt), `local_i` = Distanz zum chi-ten aktiven Nachbarn (auch für Idle)
5. **Optional Cleanup** (`--cleanup`): Observer `i` verwerfen, wenn unter seinen `x` nächsten Observern ein höher bewerteter `j` mit `d(i,j) < proximity · local_cutoff_x[j]` liegt (`local_cutoff_x` = Distanz zum x-ten Observer-Nachbarn). Verworfene Slots neu samplen: Candidate nur erlaubt, wenn nach Berechnung seiner `local_cutoff_x` und hypothetischem Update der `local_cutoff_x` seiner x-NN **weder** der Candidate **noch** einer dieser Nachbarn rejected würde. Unter den zulässigen Candidates wird der mit höchstem tanh-Sampling-Weight gewählt (`r = min_j d_j/local_x[j]` zu den x Survivor-NNs; bei `r = proximity` ist `w = weight_at_proximity`, default 0.5). Danach Hits/Active/Cutoffs neu (einmalig, kein weiteres Cleanup).
6. **Graph** mutual: Kante wenn `d < local_i` und `d < local_j` (chi-`local_cutoff`) → DFS Connected Components
7. **Metriken** einmal über **alle aktiven Observer** (nicht nur größte CC); Alpha Shape auf deren Positionen. `n_components` / `lcc_ratio` bleiben Graph-Diagnostik.

Kein Stream, kein Fading, kein zeta, keine Importance Weights.

## Parameter

| Param | Default | Bedeutung |
|-------|---------|-----------|
| `k` | 80 | Anzahl Observer |
| `x` | 5 | Nachbarn beim Observing **und** Cleanup-x-NN / `local_cutoff_x` |
| `rho` | 0.1 | Idle-Anteil |
| `chi_prop` | 0.1 | `chi ≈ chi_prop · k` |
| `seed` | 0 | RNG |
| `cleanup` | off | Reject/Resample zu naher Observer (via `local_cutoff_x`), einmalig |
| `proximity` | 0.25 | Nähe-Schwelle relativ zu `local_cutoff_x` des Survivors |
| `weight_at_proximity` | 0.5 | tanh-Weight bei `r = proximity` (Cleanup-Resample) |
| `weight_scale` | `proximity` | tanh-Skala `τ`; CLI `--weight-scale` |

## Setup

```bash
cd experiments/cluster_shape
python -m venv .venv
source .venv/bin/activate
pip install -r requirements.txt
python run_experiment.py

# Mit Cleanup: Before|After-Plots (3×6) pro Dataset
python run_experiment.py --cleanup --proximity 0.25
# Optional: tanh-Weight-Mittelpunkt / Skala für Resample-Auswahl
python run_experiment.py --cleanup --proximity 0.25 --weight-at-proximity 0.5
```

Cleanup-Resample-Weight: `r = min_j (d_j / local_x[j])` zu den `x` Survivor-Nachbarn;
`z = tanh((r - proximity) / τ)` mit `τ = weight_scale` (default `proximity`);
`w = mid + (1-mid)·z` falls `r ≥ proximity`, sonst `w = mid·(1+z)` (`mid = weight_at_proximity`).

Ergebnisse unter `results/`: `metrics.csv`, `summary.csv`, Scatter-Plots, Heatmap.
Mit `--cleanup` zeigen die Scatter-Plots für jedes `(k, χ_prop)` **before** und **after** nebeneinander.
Before markiert zur Rejection vorgesehene Observer (rote Ringe), After markiert neu gesampelte Slots (orange Ringe); jedes Before/After-Paar teilt dieselbe Achsenskala.

## Random Search + Report

Systematische Studie über zufällige Parametrisierungen (`n`, `k`, `chi_prop`, `rho`, Ring-`inner_ratio`):

```bash
# ~100 Trials × 3 Seeds × 7 Morphologien (kann einige Minuten dauern)
python run_sweep.py --trials 100 --n-seeds 3 --seed 0

# Illustrationen, Diskriminationsanalyse, REPORT.md
python analyze_report.py --sweep results/sweep_metrics.csv
```

Ausgabe:

| Datei | Inhalt |
|-------|--------|
| `results/sweep_metrics.csv` | alle Trial-/Seed-/Dataset-Zeilen inkl. Config |
| `results/discrimination.csv` | Gaps, Win-Rates, Cohen's d |
| `results/sweep_summary.csv` | Mittelwerte pro Morphologie |
| `results/REPORT.md` | Report auf Deutsch |
| `results/report/*.png` | Galerie, Alpha-Shapes, Rankings |

Sampling-Ranges: `n∈[400,2500]`, `k∈[30,min(200,n/2)]`, `chi_prop∈[0.03,0.30]`, `rho∈[0,0.40]`, Ring-`inner_ratio∈[0.2,0.9]`. Linie mit Länge **L≈8** (Pfadlänge der Default-Spirale).

Named Ringe: `ring_thick` (0.25), `ring_mid` (0.55), `ring_thin` (0.85).

## Degree vs χ

Random-Search-Studie: Graph-Degree jedes aktiven Observers relativ zu χ (`degree / χ`).

```bash
python run_degree_sweep.py --trials 100 --n-seeds 3 --seed 0
python analyze_degree.py
```

| Datei | Inhalt |
|-------|--------|
| `results/degree_sweep_nodes.csv` | eine Zeile pro aktivem Observer (`degree`, `deg_over_chi`) |
| `results/degree_sweep_summary.csv` | Aggregat pro Run (Mean/Median/Isolate-Anteil, …) |
| `results/degree_by_dataset.csv` | Mittelwerte pro Morphologie |
| `results/DEGREE_REPORT.md` | kurzer Report |
| `results/degree/*.png` | Violin, ECDF, vs χ/Params, Heatmap |

Gleiche Sampling-Ranges wie beim Form-Sweep. Datasets: alle Einträge in `DATASETS`.

## Cleanup proximity

Prä-Cleanup-Verteilung von `dist / local_cutoff_x[j]` zum r-ten Observer-Nachbarn
(`r ∈ {1,3,7}`; Schwelle vom Survivor `j`) sowie Kandidaten-Probe mit der
hypothetischen Insert-Regel (`_candidate_ok`: Update der x-NN-`local_cutoff_x`,
Reject-Check auf Candidate∪x-NN); diagnostisch zusätzlich `min d / local_cutoff_x`:

```bash
python run_cleanup_sweep.py --trials 100 --n-seeds 3 --seed 0
python analyze_cleanup.py
```

| Datei | Inhalt |
|-------|--------|
| `results/cleanup_sweep_nodes.csv` | Observer × Rank: `dist_over_local`, Reject-Flags |
| `results/cleanup_sweep_candidates.csv` | Datenkandidaten: `min_over_local`, `candidate_ok_*` |
| `results/cleanup_sweep_summary.csv` | Aggregat pro Run × Rank (Quantile, frac_lt_*) |
| `results/cleanup_by_dataset.csv` | Mittelwerte pro Morphologie × Rank |
| `results/CLEANUP_REPORT.md` | kurzer Report + proximity-Hinweis |
| `results/cleanup/*.png` | Violin, ECDF, Reject-Anteile, Candidate-Vergleich, Param-Facets |

Eval-Ränge (`--nn-ranks`) sind Diagnostik; die Cleanup-Regel selbst nutzt die ersten `ClustConfig.x` NNs. Sweep mit `cleanup=False`.

## Metriken

### Form

| Metrik | Ziel |
|--------|------|
| Solidity | hoch |
| Circularity | hoch |
| Perimeter Convexity | hoch |
| PCA Aspect Ratio | hoch |
| Hole Ratio / `n_holes` | niedrig |
| Relative Thickness | hoch |

### Verteilung

| Metrik | Ziel |
|--------|------|
| `C_local` (kNN-CV) | hoch |
| `C_coverage` (Empty-Space Q95 in S) | hoch |
| `empty_skew` | niedrig (Ring: hoch) |
| Voronoi-CV | niedrig |
| `C_mst` | hoch |
| `C_data_cov` (Daten→Observer) | hoch |
| `C_hits` (Hit-Count-CV) | hoch |

### Graph

| Metrik | Ziel |
|--------|------|
| LCC-Ratio | hoch |
| `#CC` | niedrig |
| `C_degree` | hoch |
| `C_tort` | hoch (Spirale: niedrig) |

Aggregiert: `H_shape`, `H_distribution`, `H_graph`, `H` (LCC multiplikativ auf Shape+Dist).

Alpha Shape: Radius `R = 0.75 · median(d_χ)`, `alphashape`-Parameter `alpha = 1/R`.

## Erwartetes Muster

| Form | Shape | Coverage / Holes | Thickness | Tortuosität | `#CC` |
|------|-------|------------------|-----------|-------------|-------|
| disk | hoch | hoch / kein Loch | hoch | hoch | 1 |
| ring | mittel | niedrig / Loch | mittel | hoch | 1 |
| spiral | niedrig | niedrig | niedrig | niedrig | var. |
| line | niedrig | niedrig | niedrig | mittel | var. |
| two_blobs | — | — | — | — | ≈2 |
