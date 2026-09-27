# Cluster-Form-Metriken (Batch-SDO, 2D)

Experimentiert mit Metriken, die beschreiben, wie „schön“ ein SDO-Cluster geformt ist:
rund/konvex und gleichmäßig flächenfüllend (keine Löcher, kein Ring).

## Pipeline

1. **Sample** `k` Observer (uniform, ohne IPW)
2. **Observe** `+1` an die `x` nächsten Observer
3. **Active** via `rho` (`n_active = k - floor(rho·k)`)
4. **Cutoff** rein lokal: `chi = round(chi_prop · k)` (geklemmt), `local_i` = Distanz zum chi-ten aktiven Nachbarn
5. **Graph** mutual: Kante wenn `d < local_i` und `d < local_j` → DFS Connected Components
6. **Metriken** pro Komponente auf den aktiven Observer-Positionen (Alpha Shape)

Kein Stream, kein Fading, kein zeta, keine Importance Weights.

## Parameter

| Param | Default | Bedeutung |
|-------|---------|-----------|
| `k` | 80 | Anzahl Observer |
| `x` | 5 | Nachbarn beim Observing |
| `rho` | 0.1 | Idle-Anteil |
| `chi_prop` | 0.1 | `chi ≈ chi_prop · k` |
| `seed` | 0 | RNG |

## Setup

```bash
cd experiments/cluster_shape
python -m venv .venv
source .venv/bin/activate
pip install -r requirements.txt
python run_experiment.py
```

Ergebnisse unter `results/`: `metrics.csv`, `summary.csv`, Scatter-Plots, Heatmap.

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
