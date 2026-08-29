# IPW observer sampling (SDO-style active set)

Standalone Python experiment: two clearly separated 2D Gaussians, inverse-probability observer draws, and an SDO-like active/idle split.

## Idea

1. **Population.** `n` points from two 2D normals (means `(-3, 0)` and `(3, 0)`). Group sizes follow `p1 : p2` (`n1 = round(p1 / (p1 + p2) * n)`).
2. **Observers.** Draw `k` points without replacement with likelihood `∝ 1 / p_g`. Both groups then have the same expected mass, so `E[k1] = E[k2]`. Uniform sampling would instead give `k_g / k ≈ p_g`.
3. **Hits.** Every population point adds `1 / p_g` to each of its `x` nearest observers (Euclidean). Self-hits of observer points are allowed.
4. **Active set.** Sort observers by that score (ties: smaller index first). `k_idle = floor(rho * k)` are idle; the rest are active.

The figure has three panels: population (colour = group), all `k` observers, then active observers (idle in grey).

## Run

```bash
pip install -r experiments/ipw_sampling/requirements.txt
python experiments/ipw_sampling/experiment.py
```

Without `--show`, the plot is written next to the script as `active_observers.png`.

```bash
python experiments/ipw_sampling/experiment.py --show
python experiments/ipw_sampling/experiment.py --p1 0.9 --p2 0.1 --k 60 --out /tmp/active.png
```

| Flag | Default | Role |
|------|---------|------|
| `--n` | 2000 | population size |
| `--p1` / `--p2` | 0.8 / 0.2 | group shares and IPW weights |
| `--k` | 40 | observer count |
| `--x` | 5 | nearest observers per hit |
| `--rho` | 0.3 | idle fraction in `[0, 1)` |
| `--seed` | 0 | RNG |
| `--out` | `active_observers.png` | output path (unless `--show` only) |
| `--show` | off | interactive window |

Stdout prints population / observer / active counts per group.
