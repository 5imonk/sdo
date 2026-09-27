# Cluster-Form-Metriken: Random-Search-Report

## Ziel

Metriken finden, die ein **flächig wohlgeformtes** Cluster (`disk`) robust von
**Ringen/Löchern**, **Linien**, **Spiralen** und **Ellipsen** unterscheiden —
über viele zufällige SDO- und Ring-Parametrisierungen hinweg.

## Setup

- Random Search: **100** Trials × **3** Seeds
- `n` ∈ [429, 2460], `k` ∈ [31, 200]
- `rho` ∈ [0.004, 0.399], `chi_prop` ∈ [0.030, 0.297]
- Ring `inner_ratio` ∈ [0.202, 0.896] (`r_outer=1`)
- Linie: Länge **L≈8** (Pfadlänge der Default-Spirale), Breite 0.05
- `x=5` fest
- Positivklasse: `disk`; Negativ: `ring`, `line`, `spiral`, `ellipse`

## Illustrationen

![Morphologie-Galerie](report/gallery.png)

![Alpha-Shapes](report/alpha_shapes.png)

## Mittlere Scores (über alle Trials, alle aktiven Observer)

```
                    h  h_shape  h_distribution  solidity  circularity  pca_iso  hole_ratio  c_coverage  c_tort  thickness
dataset                                                                                                                  
disk            0.538    0.836           0.357     0.894        0.735    0.915       0.106       0.168   0.860      0.265
ellipse         0.385    0.418           0.363     0.830        0.385    0.233       0.170       0.176   0.878      0.429
line            0.184    0.111           0.321     0.640        0.129    0.020       0.360       0.154   0.962      0.554
ring            0.313    0.758           0.207     0.801        0.654    0.920       0.199       0.094   0.832      0.256
spiral          0.339    0.758           0.176     0.828        0.639    0.867       0.172       0.071   0.707      0.253
two_blobs       0.449    0.534           0.367     0.923        0.780    0.215       0.077       0.180   0.873      0.275
uniform_square  0.522    0.794           0.356     0.862        0.655    0.914       0.138       0.168   0.859      0.249
```

## Ranking: Trennkraft Disk vs. pooled Negativ

Gap > 0 bedeutet: Disk schneidet im gewünschten Sinne besser ab
(bei `hole_ratio` / `empty_skew` / `n_components` ist niedriger besser → Gap geflippt).

![Ranking pooled](report/ranking_pooled.png)

![Win-Rates](report/winrates.png)

### Top-Metriken

| Metrik | mean_gap | win_rate | Cohen's d |
|--------|----------|----------|-----------|
| `pca_iso` | 0.405 | 1.00 | 13.47 |
| `c_mst` | 0.068 | 1.00 | 4.10 |
| `c_local` | 0.053 | 1.00 | 3.42 |
| `h_shape` | 0.324 | 0.99 | 3.25 |
| `h` | 0.233 | 0.98 | 2.62 |
| `c_data_cov` | 0.030 | 0.94 | 1.51 |
| `h_distribution` | 0.090 | 0.92 | 1.50 |
| `circularity` | 0.283 | 0.91 | 1.78 |

### Schwächste / fragile Metriken

| Metrik | mean_gap | win_rate | Cohen's d |
|--------|----------|----------|-----------|
| `thickness` | -0.108 | 0.00 | -2.66 |
| `lcc_ratio` | 0.000 | 0.00 | 0.00 |
| `c_degree` | -0.000 | 0.44 | -0.03 |
| `n_components` | 0.477 | 0.48 | 0.46 |
| `perimeter_convexity` | -0.012 | 0.55 | -0.21 |

## Trennung nach Negativklasse

| Metrik | vs ring | vs line | vs spiral | vs ellipse | vs pooled |
|--------|---------|---------|-----------|------------|-----------|
| `h` | 0.89 | 1.00 | 0.93 | 1.00 | 0.98 |
| `h_shape` | 0.52 | 1.00 | 0.83 | 1.00 | 0.99 |
| `h_distribution` | 0.84 | 0.70 | 0.97 | 0.42 | 0.92 |
| `pca_iso` | 0.39 | 1.00 | 0.90 | 1.00 | 1.00 |
| `circularity` | 0.50 | 0.93 | 0.80 | 0.92 | 0.91 |
| `c_tort` | 0.73 | 0.00 | 0.74 | 0.18 | 0.67 |
| `hole_ratio` | 0.50 | 0.84 | 0.81 | 0.91 | 0.88 |
| `c_coverage` | 0.82 | 0.60 | 0.92 | 0.42 | 0.81 |

## Robustheit

![Gap-Boxplots](report/gap_boxplots.png)

![Sensitivität h vs rho](report/sens_h_rho.png)

![Sensitivität h vs ring](report/sens_h_ring.png)

![Sensitivität pca_iso vs k](report/sens_pca_k.png)

## Empfohlung

- Stärkste Einzel-/Aggregatsignale im Sweep: `pca_iso`, `c_mst`, `c_local`, `h_shape`, `h`.
- Shape-Seite trägt vor allem über: `pca_iso`, `h_shape`.
- Verteilungsseite: `c_mst`, `c_local`.
- Aggregat `h`: Win-Rate 0.98 gegen pooled Negativ — brauchbar als Gesamtscore.
- Für **Löcher/Ringe**: `hole_ratio`, `c_coverage` / `empty_skew` und niedrige Solidity beachten.
- Für **Linie vs. Ellipse**: `pca_iso` und `circularity` (Linie L≈8 ist klar elongierter).
- Für **Spirale**: `c_tort` und niedrige Coverage.

## Reproduktion

```bash
python run_sweep.py --trials 100 --n-seeds 3 --seed 0
python analyze_report.py --sweep results/sweep_metrics.csv
```
