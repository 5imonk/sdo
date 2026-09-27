# Degree vs χ — Random-Search Report

Mutual-Cutoff-Graph: `local_i` = Distanz zum χ-ten aktiven Nachbarn; Kante nur bei
`d < local_i` und `d < local_j`. Ohne Mutualität wären höchstens ~χ−1 Nachbarn im
offenen Ball; Mutualität und Morphologie drücken den Degree weiter. Analysiert wird
**degree / χ** über zufällige Parametrisierungen.

## Daten

- Runs (Aggregat): **2700**
- Aktive Observer (Long-form): **253854**
- Datasets: disk, ellipse, ring, ring_thick, ring_mid, ring_thin, spiral, line, uniform_square
- Params: `n∈[400,2500]`, `k∈[30,min(200,n/2)]`, `chi_prop∈[0.03,0.30]`, `rho∈[0,0.40]`

## Mittelwerte pro Dataset

| dataset | mean_deg_over_chi | median_deg_over_chi_nodes | frac_isolated | frac_lt_chi | mean_chi | n_runs |
| --- | --- | --- | --- | --- | --- | --- |
| disk | 0.712 | 0.778 | 0.031 | 1.0 | 13.7 | 300 |
| ellipse | 0.711 | 0.778 | 0.028 | 1.0 | 13.7 | 300 |
| ring | 0.748 | 0.833 | 0.03 | 1.0 | 13.7 | 300 |
| ring_thick | 0.724 | 0.8 | 0.029 | 1.0 | 13.7 | 300 |
| ring_mid | 0.75 | 0.833 | 0.03 | 1.0 | 13.7 | 300 |
| ring_thin | 0.769 | 0.857 | 0.029 | 1.0 | 13.7 | 300 |
| spiral | 0.638 | 0.688 | 0.032 | 1.0 | 13.7 | 300 |
| line | 0.753 | 0.833 | 0.027 | 1.0 | 13.7 | 300 |
| uniform_square | 0.707 | 0.778 | 0.031 | 1.0 | 13.7 | 300 |

## Beobachtungen

- Höchste mittlere relative Degree: **ring_thin** (`mean_deg_over_chi` ≈ 0.769).
- Niedrigste mittlere relative Degree: **spiral** (`mean_deg_over_chi` ≈ 0.638).
- Meiste Isolate: **spiral** (`frac_isolated` ≈ 0.032).
- Erwartung: dicht/rund (disk, uniform_square) → höhere `deg_over_chi`; dünn/elongiert
  (line, spiral, ring_thin) → niedriger, mehr Isolate.

## Korrelation Param ↔ mean(deg_over_chi)

| Param | Pearson r |
|-------|-----------|
| `chi_prop` | 0.471 |
| `k` | 0.441 |
| `rho` | -0.088 |
| `n` | 0.036 |
| `chi` | 0.607 |

## Plots

| Datei | Inhalt |
|-------|--------|
| `degree/violin_by_dataset.png` | Violin `deg_over_chi` nach Dataset |
| `degree/ecdf_by_dataset.png` | ECDF pro Dataset |
| `degree/mean_vs_chi.png` | Mean relative Degree vs χ |
| `degree/param_facets.png` | vs `chi_prop`, `k`, `rho`, `n` |
| `degree/heatmap_chi_prop.png` | Dataset × `chi_prop`-Bins |
