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
disk            0.535    0.834           0.352     0.888        0.735    0.915       0.112       0.161   0.877      0.264
ellipse         0.382    0.416           0.359     0.824        0.383    0.233       0.176       0.169   0.895      0.428
line            0.182    0.110           0.316     0.637        0.124    0.020       0.363       0.146   0.981      0.557
ring            0.310    0.758           0.203     0.799        0.654    0.920       0.201       0.087   0.849      0.256
spiral          0.333    0.754           0.170     0.820        0.633    0.867       0.180       0.062   0.725      0.251
uniform_square  0.519    0.790           0.354     0.855        0.650    0.914       0.145       0.164   0.876      0.247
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
| `h_shape` | 0.324 | 0.98 | 3.22 |
| `h` | 0.233 | 0.98 | 2.62 |
| `c_data_cov` | 0.030 | 0.94 | 1.51 |
| `circularity` | 0.286 | 0.92 | 1.84 |
| `h_distribution` | 0.090 | 0.92 | 1.52 |

### Schwächste / fragile Metriken

| Metrik | mean_gap | win_rate | Cohen's d |
|--------|----------|----------|-----------|
| `thickness` | -0.109 | 0.00 | -2.71 |
| `lcc_ratio` | 0.000 | 0.00 | 0.00 |
| `c_degree` | -0.000 | 0.46 | -0.02 |
| `n_components` | 0.482 | 0.50 | 0.47 |
| `perimeter_convexity` | -0.014 | 0.54 | -0.23 |

## Trennung nach Negativklasse

| Metrik | vs ring | vs line | vs spiral | vs ellipse | vs pooled |
|--------|---------|---------|-----------|------------|-----------|
| `h` | 0.89 | 1.00 | 0.94 | 0.99 | 0.98 |
| `h_shape` | 0.52 | 1.00 | 0.84 | 1.00 | 0.98 |
| `h_distribution` | 0.83 | 0.71 | 0.98 | 0.43 | 0.92 |
| `pca_iso` | 0.39 | 1.00 | 0.90 | 1.00 | 1.00 |
| `circularity` | 0.51 | 0.95 | 0.81 | 0.93 | 0.92 |
| `c_tort` | 0.74 | 0.00 | 0.74 | 0.20 | 0.67 |
| `hole_ratio` | 0.49 | 0.84 | 0.81 | 0.92 | 0.88 |
| `c_coverage` | 0.82 | 0.60 | 0.94 | 0.43 | 0.82 |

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
