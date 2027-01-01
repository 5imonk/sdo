# Pareo

Multi-objective study. Pareo stays an adapter on the one-shot evaluation contract. It is not a second evaluation domain. The dashboard writes the scenario. The study itself runs in the sibling checkout `../pareo`.

Objectives are two columns with `max` or `min`. `objectives[0]` is the tie-break preference. A hyperparameter objective must also be a search parameter. Clustering and outlier use the same study form; the objective list follows the task.

## Dashboard defaults

| Field | Default | Effect |
|-------|---------|--------|
| scenario slug | empty, then the scenario name | Archive identity |
| scenario seed | 11 | Study randomness |
| max regions | 4 | Region cap |
| trials per shard | 8 | Trials in one region |
| profile | fast | Timing profile |
| runner class | hosted | `hosted` or `self_hosted` |
| expected trial time | 2 s | Timing hint |
| trial timeout | 60 s | Must not exceed the shard budget |
| shard wall budget | 1800 s | Shard cap |
| epsilon | 0, 0 | Manual Pareto epsilon |
| epsilon auto | off | Factor 0.25, min trials 5 |
| sampler | lhs | `lhs`, `sobol`, `nsga2`, or `auto` |
| sampler threshold | 32 | Auto-sampler switch |
| hv scale | fixed after round 0 | Production scale |
| max rounds | 4 | Stop |
| max evals | 128 | Stop |
| hv eps | 0.01 | HV patience threshold |
| hv patience | 2 | Rounds |
| seed base | 0 | First model seed of the common block |
| n repeats | 5 | Seed subprocesses per trial |

The writer already emits v2: `--seed {seed}`, `--n-repeats 1`, `repeat_rows=per_seed`, `repeat_aggregation.source=pareo`. Quality objectives use penalized median with parameter 0.0. `elapsed_s` uses the mean. See [aggregation.md](../aggregation.md).

## Search space

The same add list as the optimizer. A new study starts with the core parameters already added. Fixed trial switches that are not search dimensions are written to `eval.args`, including `weighted-sampling`, `weighted-observe`, `sample-repair`, ratio aggregators, batch, windows, and label flags. Otherwise the evaluation keeps its defaults.

The log toggle writes `log_range` or `log_int`, default base 2. The dashboard treats `log_int` as reaching every integer in the declared interval. Pareo already allows every integer in `[lo, hi]`.

## Writer

The writer emits v2 seeds and `source=pareo`. `eval.csv` is still `summary.csv`. `eval.args` carries the trial switches, including `weighted-observe`. The Pareo report is a Reports chip. Dispatch runs only when Settings store a token and turn dispatch on.

## Start

Play writes `../pareo/ci/scenarios/<name>.json`. The scenario must be committed and pushed before a dispatch. With a token in Settings, Play asks for confirmation and then may call `gh`. Commands writes the scenario when needed and only shows copy-paste commands. Without a token, the Commands dialog stays the start. The same scenario is not started while its chain is running.

## Report

Pull a finished round with `scripts/pull_pareo.sh <run-id>` in this checkout. The study lands in `out/pareo/<run-id>/`. The Pareo report reads those artifacts. Hypervolume and stop stay on the study ε-front in `pareto_front_latest.csv`. The scatter also shows the exact Pareto front of the archive. A trial opens an evaluation run by run id only when that folder still holds `run.json`. A GitHub pull is the lean study state without seed reports, so a CI trial does not open a run report. A later report needs an optional raw artifact or a local re-eval. A front point fills Trial from `params_json` as the sdostream-c algorithm configuration. Place, datasets, protocol, and seeds stay on Trial. See [ui/reports-pareo.md](../ui/reports-pareo.md).
