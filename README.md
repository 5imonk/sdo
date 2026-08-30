# IPW observer sampling (SDO-style active set)

Two standalone Python experiments on two clearly separated 2D Gaussians, an SDO-like active/idle split, and iterative replacement of the worst observers.

- **Experiment 1** uses known group shares `p1`, `p2` for inverse-probability sampling and hit weights.
- **Experiment 2** treats those shares as unknown: local `p_hat` comes from unweighted nearest-observer scores; sampling and later scoring use `1/p_hat`.
- **Experiment 3** draws observers uniformly (like experiment 2) and scores hits as `+1` (no `1/p_g`). Only experiment 1 uses IPW draws.

All three with the same flags and seed:

```bash
./experiments/run_all.sh
SEED=123 ./experiments/run_all.sh --p1 0.9 --p2 0.1 --k 60 --m 5
```

Plots: `experiments/exp1_ipw_sampling.png`, `exp2_ipw_nn_sampling.png`, `exp3_unweighted_hits.png`. Override via `N`, `P1`, `P2`, `K`, `X`, `RHO`, `M`, `P`, `SEED`, `OUTDIR`, `PYTHON`.

## Experiment 1: known shares

### Idea

1. **Population.** `n` points from two 2D normals (means `(-3, 0)` and `(3, 0)`). Group sizes follow `p1 : p2` (`n1 = round(p1 / (p1 + p2) * n)`).
2. **Observers (t=0).** Draw `k` points without replacement with likelihood `∝ 1 / p_g`. Both groups then have the same expected mass, so `E[k1] = E[k2]`. Uniform sampling would instead give `k_g / k ≈ p_g`.
3. **Hits.** Every population point adds `1 / p_g` to each of its `x` nearest observers (Euclidean). Self-hits of observer points are allowed. Scores **accumulate** across passes.
4. **Age.** After each full pass, every current observer gets `age += n` (unweighted: as if each hit were `1`). New observers start at `obs_score=0`, `age=0` and receive `+n` only after their first pass.
5. **Active set.** Sort observers by raw `obs_score` (ties: smaller index first). `k_idle = floor(rho * k)` are idle; the rest are active.
6. **Resampling.** For `m` rounds, replace `round(p/100 * k)` observers with the lowest `obs_score / age` (ties: smaller index). Replacements are **new** draws from the same Gaussians with IPW-equivalent group chance `P(g)=1/2`. Then score the full population again.

The figure has `m+1` rows (t=0 initial, then each resampling step) and three columns: population, all `k` observers, active observers (idle in grey).

### Run

```bash
pip install -r experiments/ipw_sampling/requirements.txt
python experiments/ipw_sampling/experiment.py
```

Without `--show`, the plot is written next to the script as `active_observers.png`.

```bash
python experiments/ipw_sampling/experiment.py --show
python experiments/ipw_sampling/experiment.py --p1 0.9 --p2 0.1 --k 60 --m 5 --p 20 --out /tmp/active.png
```


| Flag            | Default                | Role                                                    |
| --------------- | ---------------------- | ------------------------------------------------------- |
| `--n`           | 2000                   | population size                                         |
| `--p1` / `--p2` | 0.8 / 0.2              | group shares and IPW weights                            |
| `--k`           | 40                     | observer count                                          |
| `--x`           | 5                      | nearest observers per hit                               |
| `--rho`         | 0.3                    | idle fraction in `[0, 1)`                               |
| `--m`           | 5                      | resampling rounds after the initial step                |
| `--p`           | 20                     | percent of observers replaced each round, in `[0, 100]` |
| `--seed`        | random                 | RNG (printed; omit for a new seed each run)             |
| `--out`         | `active_observers.png` | output path (unless `--show` only)                      |
| `--show`        | off                    | interactive window                                      |


Stdout prints population counts, then per-step observer / active counts per group.

## Experiment 2: unknown shares (`p_hat` from neighbors)

`p1` / `p2` build the population and appear in the report only. Sampling and scoring never see them.

### Idea

1. **Observers (t=0).** Draw `k` points uniformly without replacement from the population.
2. **Two scores.** Each population point hits its `x` nearest observers. `raw_score` gets `+1` per hit (used only to estimate `p_hat`). `ipw_score` gets `+1 / p_hat`. Both **accumulate**. Age is `+n` per pass, as in experiment 1.
3. `p_hat`**.** Freeze `raw_score` / `age` at the start of a pass. For a query, take the `x` nearest observers.
  - Cold start: if the query has no `raw_score` and every observer has `raw_score == 0`, then `p_hat = x / k`.
  - Otherwise: mean of `raw_score / age` over those of the `x` neighbors that already have `raw_score > 0`. If that set is empty but some observers elsewhere have scores, use the mean over all scored observers.
4. **Active set.** Sort by `ipw_score` only (`k_idle = floor(rho * k)`). `raw_score` is not used here.
5. **Resampling.** Replace the worst `round(p/100 * k)` observers by lowest `ipw_score / age`. New observers are drawn **from the remaining population** with `P(i) ∝ 1 / p_hat`. New slots start at `raw_score = ipw_score = age = 0`.



### Run

```bash
pip install -r experiments/ipw_nn_sampling/requirements.txt
python experiments/ipw_nn_sampling/experiment.py
```

Without `--show`, the plot is written next to the script as `nn_active_observers.png`.

```bash
python experiments/ipw_nn_sampling/experiment.py --show
python experiments/ipw_nn_sampling/experiment.py --p1 0.9 --p2 0.1 --k 60 --m 5 --p 20 --out /tmp/nn_active.png
```

Flags match experiment 1 (`--n`, `--p1`, `--p2`, `--k`, `--x`, `--rho`, `--m`, `--p`, `--seed`, `--out`, `--show`). `--p1` / `--p2` are true shares for the world model only.

Stdout also prints min/mean/max of `p_hat` on the population before each resampling round.

## Experiment 3: uniform draws, unweighted hits

Observers at t=0 are drawn uniformly without replacement from the population (`k_g / k ≈ p_g`). Replacements are uniform from the unused remainder. Hits add `+1` to each of the `x` nearest observers instead of `1/p_g`, so the active set and replacement ranking see majority-cluster volume. Only experiment 1 uses `P ∝ 1/p_g`.

### Run

```bash
pip install -r experiments/unweighted_hits/requirements.txt
python experiments/unweighted_hits/experiment.py
```

Without `--show`, the plot is written next to the script as `unweighted_hits.png`.

```bash
python experiments/unweighted_hits/experiment.py --show
python experiments/unweighted_hits/experiment.py --p1 0.9 --p2 0.1 --k 60 --m 5 --p 20 --out /tmp/unweighted.png
```

Flags match experiment 1.