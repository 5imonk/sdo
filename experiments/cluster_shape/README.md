# Cluster-Form-Metriken (Batch-SDO, 2D)

Experimentiert mit Metriken, die beschreiben, wie „schön“ ein SDO-Cluster geformt ist:
rund/konvex und gleichmäßig flächenfüllend (keine Löcher, kein Ring).

## Pipeline

1. **Sample** `k` Observer (uniform, ohne IPW)
2. **Observe** die `x` nächsten Observer: default `+1` je Nachbar; mit `--observe-decay p` Gewicht `p^r` für Rank `r` (0 = nächster)
3. **Active** via `rho` (`n_active = k - floor(rho·k)`)
4. **Cutoff** rein lokal: `chi = round(chi_prop · k)` (geklemmt), `local_i` = Distanz zum chi-ten aktiven Nachbarn (auch für Idle)
5. **Optional Cleanup** (`--cleanup`): Observer `i` verwerfen, wenn unter seinen `x` nächsten Observern ein höher bewerteter `j` mit `d(i,j) < proximity · local_cutoff_x[j]` liegt (`local_cutoff_x` = Distanz zum x-ten Observer-Nachbarn). Verworfene Slots neu samplen: Candidate nur erlaubt, wenn nach Berechnung seiner `local_cutoff_x` und hypothetischem Update der `local_cutoff_x` seiner x-NN **weder** der Candidate **noch** einer dieser Nachbarn rejected würde. Unter den zulässigen Candidates wird der mit höchstem tanh-Sampling-Weight gewählt (`r = min_j d_j/local_x[j]` zu den x Survivor-NNs; bei `r = proximity` ist `w = weight_at_proximity`, default 0.5). Danach Hits/Active/Cutoffs neu (einmalig, kein weiteres Cleanup). Cleanup und `--observe-decay` sind kombinierbar.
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
| `observe_decay` | off | Rank-Gewicht `p^r` beim Observe (statt einheitlich +1) |
| `compare_modes` | off | Plots/Metriken für baseline \| decay \| cleanup \| both |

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

# Rank-Decay Observe (ohne Cleanup): Plots vergleichen uniform (+1) | decay (p^r)
python run_experiment.py --observe-decay 0.5

# Alle 4 Setups nebeneinander (3×4): baseline | decay | cleanup | both
python run_experiment.py --compare-modes --observe-decay 0.5 --proximity 0.5
```

Mit `--observe-decay` zeigen die Scatter-Plots für jedes `(k, χ_prop)` **uniform** und **decay** nebeneinander (gleiche Seeds → gleiche Observer-Menge, nur Score-Gewichtung unterscheidet sich).
Mit `--compare-modes` ein **3×4**-Grid (Zeilen = `k`, Spalten = vier Modi) bei festem `--chi-prop`; Metriken für alle vier Modi in `metrics.csv` (`mode`-Spalte); Summary/Heatmap über `mode=both`.

Cleanup-Resample-Weight: `r = min_j (d_j / local_x[j])` zu den `x` Survivor-Nachbarn;
`z = tanh((r - proximity) / τ)` mit `τ = weight_scale` (default `proximity`);
`w = mid + (1-mid)·z` falls `r ≥ proximity`, sonst `w = mid·(1+z)` (`mid = weight_at_proximity`).

Ergebnisse unter `results/`: `metrics.csv`, `summary.csv`, Scatter-Plots, Heatmap.
Mit `--cleanup` zeigen die Scatter-Plots für jedes `(k, χ_prop)` **before** und **after** nebeneinander.
Before markiert zur Rejection vorgesehene Observer (rote Ringe), After markiert neu gesampelte Slots (orange Ringe); jedes Before/After-Paar teilt dieselbe Achsenskala.
Mit `--observe-decay` analog **uniform** | **decay** nebeneinander (gleiche Achsenskala).
Mit `--compare-modes`: **baseline** | **decay** | **cleanup** | **both** (Cleanup-Spalten markieren neu gesampelte Slots orange).

## Random Search + Report

Systematische Studie über zufällige Parametrisierungen (`n`, `k`, `chi_prop`, `rho`, Ring-`inner_ratio`, Spirale-`thickness`/`turns`). **Cleanup ist im Sweep standardmäßig an**; `proximity` pro Trial ∈ `{0.25, 0.5}`. Mit `--observe-decay p` läuft der Sweep ohne Cleanup und mit Rank-gewichteten Hits.

```bash
# ~100 Trials × 3 Seeds × 6 Morphologien (kann einige Minuten dauern)
python run_sweep.py --trials 100 --n-seeds 3 --seed 0

# Alternativ: Rank-Decay statt Cleanup
python run_sweep.py --trials 100 --n-seeds 3 --seed 0 --observe-decay 0.5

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

Sampling-Ranges: `n∈[400,2500]`, `k∈[30,min(200,n/2)]`, `chi_prop∈[0.03,0.30]`, `rho∈[0,0.40]`, Ring-`inner_ratio∈[0.2,0.9]`, Spirale-`thickness∈[0.02,0.10]`, Spirale-`turns∈[1.0,4.0]`, `proximity∈{0.25,0.5}`. Linie mit Länge **L≈8** (Pfadlänge der Default-Spirale).

Named Ringe: `ring_thick` (0.25), `ring_mid` (0.55), `ring_thin` (0.85).

Named Spiralen:

| Name | thickness | turns |
|------|-----------|-------|
| `spiral` / `spiral_mid` | 0.04 | 2.5 |
| `spiral_thick` | 0.08 | 2.5 |
| `spiral_thin` | 0.02 | 2.5 |
| `spiral_tight` | 0.02 | 4.0 |
| `spiral_loose` | 0.02 | 1.2 |

`turns`: Windungen bis Außenradius 1 (weniger = spiralisiert schneller weg). `thickness`: Gaußsche Armbreite.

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
