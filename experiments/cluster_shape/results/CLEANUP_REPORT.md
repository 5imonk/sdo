# Cleanup proximity — Random-Search Report

Prä-Cleanup: für jeden Observer `i` die Distanz zum r-ten Observer-Nachbarn `j`
geteilt durch `local_cutoff_x[j]` (`r ∈ {1, 3, 7}`).
Reject: unter den `ClustConfig.x` NNs ein höher bewerteter `j` mit
`d < proximity · local_cutoff_x[j]`. Kandidaten: min über die x nächsten Survivors
`d / local_cutoff_x` (wie `_candidate_ok`).

## Daten

- Runs × Rank (Aggregat): **3**
- Observer × Rank (Long-form): **414**
- Kandidaten: **138**
- Datasets: disk
- Params: `n∈[400,2500]`, `k∈[30,min(200,n/2)]`, `chi_prop∈[0.03,0.30]`, `rho∈[0,0.40]`
- NN-ranks: 1, 3, 7

## Mittelwerte pro Dataset × Rank

| dataset | nn_rank | mean_dist_over_local | p50_dist_over_local_nodes | p10_dist_over_local | frac_lt_025 | frac_lt_050 | cand_frac_ok_025 | n_runs |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| disk | 1 | 0.411 | 0.384 | 0.161 | 0.254 | 0.703 | 0.696 | 1 |
| disk | 3 | 0.813 | 0.746 | 0.529 | 0.0 | 0.08 | nan | 1 |
| disk | 7 | 1.277 | 1.242 | 0.961 | 0.0 | 0.0 | nan | 1 |

## Beobachtungen

- Höchster Anteil `dist/local < 0.25` (r=1): **disk** (`frac_lt_025` ≈ 0.254).
- Niedrigster Anteil `dist/local < 0.25` (r=1): **disk** (`frac_lt_025` ≈ 0.254).
- Global (r=1): p10(`dist/local`) ≈ **0.161**, p25 ≈ **0.248**.
- Kandidaten mit `min_over_local ≥ 0.25`: **0.696** Anteil.
- Kalibrierhinweis: `proximity` unter dem globalen p10 von r=1 verwirft den nächsten
  höher bewerteten Nachbarn nur selten; Werte um p10–p25 von r=1 sind der natürliche
  Suchbereich (Default 0.25 liegt nahe/über dem
  empirischen p10). Nenner ist `local_cutoff_x[j]` (Survivor), nicht chi-`local`.

## Korrelation Param ↔ p50(dist/local_cutoff_x[j]) (r=1)

| Param | Pearson r |
|-------|-----------|
| `chi_prop` | nan |
| `k` | nan |
| `rho` | nan |
| `n` | nan |
| `chi` | nan |

## Plots

| Datei | Inhalt |
|-------|--------|
| `cleanup/violin_by_rank.png` | Violin dist/local_cutoff_x[j] nach Dataset × Rank |
| `cleanup/ecdf_by_rank.png` | ECDF pro Dataset × Rank |
| `cleanup/reject_frac_bars.png` | Anteil < 0.25 / < 0.50 |
| `cleanup/candidate_vs_nn1.png` | Kandidaten vs Observer r=1 ECDF |
| `cleanup/param_facets_r1.png` | p50(dist/local_cutoff_x[j]) vs Params, r=1 |
| `cleanup/param_facets_r3.png` | p50(dist/local_cutoff_x[j]) vs Params, r=3 |
| `cleanup/param_facets_r7.png` | p50(dist/local_cutoff_x[j]) vs Params, r=7 |
