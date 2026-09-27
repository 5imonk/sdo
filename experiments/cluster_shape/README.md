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

## Metriken (Minimalset)

| Dimension | Metrik | Ziel |
|-----------|--------|------|
| Konvexität | Solidity | hoch |
| Rundheit | Circularity | hoch |
| Isotropie | PCA Aspect Ratio | hoch |
| lokal | `C_local = 1/(1+CV_kNN)` | hoch |
| Coverage | Empty-Space Q95 → `C_coverage` | hoch |
| Graph | LCC-Ratio, `#CC` | hoch / niedrig |

Aggregiert: `H_shape`, `H_distribution`, `H` (LCC multiplikativ).

Alpha Shape: Radius `R = 0.75 · median(d_χ)`, `alphashape`-Parameter `alpha = 1/R`.

## Erwartetes Muster

| Form | Solidity | Circularity | PCA | Coverage | Connectivity |
|------|----------|-------------|-----|----------|--------------|
| disk | hoch | hoch | hoch | hoch | hoch |
| ring | mittel | mittel/hoch | hoch | niedrig | hoch |
| spiral | niedrig | niedrig | mittel | niedrig | parameterabhängig |
| line | niedrig | niedrig | sehr niedrig | niedrig | hoch |
| two_blobs | — | — | — | — | `#CC ≈ 2` |
