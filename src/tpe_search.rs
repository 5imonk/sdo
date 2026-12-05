//! Multivariate TPE search via the `optimizer` crate.

use anyhow::{bail, Context, Result};
use optimizer::parameter::{CategoricalParam, FloatParam, IntParam, Parameter};
use optimizer::prelude::*;
use optimizer::sampler::tpe::MultivariateTpeSampler;

use crate::grid::{FloatSpec, HParams, SearchSpace, UsizeSpec};

const MAX_RESAMPLE: usize = 100;

enum UsizeSlot {
    Fixed(usize),
    Int(IntParam),
    Cat(CategoricalParam<usize>),
}

enum FloatSlot {
    Fixed(f64),
    Float(FloatParam),
    Cat(CategoricalParam<f64>),
}

fn usize_slot(name: &str, spec: &UsizeSpec) -> Result<UsizeSlot> {
    match spec {
        UsizeSpec::Fixed(v) => Ok(UsizeSlot::Fixed(*v)),
        UsizeSpec::List(vs) => {
            if vs.is_empty() {
                bail!("{name}: empty list");
            }
            Ok(UsizeSlot::Cat(
                CategoricalParam::new(vs.clone()).name(name.to_string()),
            ))
        }
        UsizeSpec::Range { lo, hi } => {
            if lo > hi {
                bail!("{name}: empty range {lo}:{hi}");
            }
            Ok(UsizeSlot::Int(
                IntParam::new(*lo as i64, *hi as i64).name(name.to_string()),
            ))
        }
    }
}

fn float_slot(name: &str, spec: &FloatSpec) -> Result<FloatSlot> {
    match spec {
        FloatSpec::Fixed(v) => Ok(FloatSlot::Fixed(*v)),
        FloatSpec::List(vs) => {
            if vs.is_empty() {
                bail!("{name}: empty list");
            }
            Ok(FloatSlot::Cat(
                CategoricalParam::new(vs.clone()).name(name.to_string()),
            ))
        }
        FloatSpec::Range { lo, hi, log } => {
            if lo > hi {
                bail!("{name}: empty range {lo}:{hi}");
            }
            let mut param = FloatParam::new(*lo, *hi).name(name.to_string());
            if *log {
                param = param.log_scale();
            }
            Ok(FloatSlot::Float(param))
        }
    }
}

fn suggest_usize(slot: &UsizeSlot, trial: &mut Trial) -> Result<usize> {
    match slot {
        UsizeSlot::Fixed(v) => Ok(*v),
        UsizeSlot::Int(p) => Ok(p.suggest(trial).context("suggest usize")? as usize),
        UsizeSlot::Cat(p) => Ok(p.suggest(trial).context("suggest usize cat")?),
    }
}

fn suggest_float(slot: &FloatSlot, trial: &mut Trial) -> Result<f64> {
    match slot {
        FloatSlot::Fixed(v) => Ok(*v),
        FloatSlot::Float(p) => Ok(p.suggest(trial).context("suggest float")?),
        FloatSlot::Cat(p) => Ok(p.suggest(trial).context("suggest float cat")?),
    }
}

/// Suggest `x` from a per-trial capped spec (stable name `"x"`, fresh ParamId).
/// Multivariate TPE still models other params jointly; `x` is constrained to `<= k`.
fn suggest_x_capped(x_spec: &UsizeSpec, k: usize, trial: &mut Trial) -> Result<usize> {
    let capped = x_spec
        .capped_for_k(k)
        .with_context(|| format!("no valid x <= k={k} in search space"))?;
    let slot = usize_slot("x", &capped)?;
    suggest_usize(&slot, trial)
}

struct ParamSlots {
    k: UsizeSlot,
    t: FloatSlot,
    chi: FloatSlot,
    zeta: FloatSlot,
    rho: FloatSlot,
    target_sampling_rate: FloatSlot,
    neutral_ratio: FloatSlot,
    max_weight: FloatSlot,
    outlier_ref_ratio: FloatSlot,
    chi_buffer: FloatSlot,
    e: UsizeSlot,
}

impl ParamSlots {
    fn from_space(space: &SearchSpace) -> Result<Self> {
        Ok(Self {
            k: usize_slot("k", &space.k)?,
            t: float_slot("t", &space.t)?,
            chi: float_slot("chi", &space.chi)?,
            zeta: float_slot("zeta", &space.zeta)?,
            rho: float_slot("rho", &space.rho)?,
            target_sampling_rate: float_slot("target_sampling_rate", &space.target_sampling_rate)?,
            neutral_ratio: float_slot("neutral_ratio", &space.neutral_ratio)?,
            max_weight: float_slot("max_weight", &space.max_weight)?,
            outlier_ref_ratio: float_slot("outlier_ref_ratio", &space.outlier_ref_ratio)?,
            chi_buffer: float_slot("chi_buffer", &space.chi_buffer)?,
            e: usize_slot("e", &space.e)?,
        })
    }

    fn suggest_hparams(&self, space: &SearchSpace, trial: &mut Trial) -> Result<HParams> {
        let k = suggest_usize(&self.k, trial)?;
        let x = suggest_x_capped(&space.x, k, trial)?;
        Ok(HParams {
            k,
            x,
            t: suggest_float(&self.t, trial)?,
            chi: suggest_float(&self.chi, trial)?,
            zeta: suggest_float(&self.zeta, trial)?,
            rho: suggest_float(&self.rho, trial)?,
            target_sampling_rate: suggest_float(&self.target_sampling_rate, trial)?,
            neutral_ratio: suggest_float(&self.neutral_ratio, trial)?,
            max_weight: suggest_float(&self.max_weight, trial)?,
            outlier_ref_ratio: suggest_float(&self.outlier_ref_ratio, trial)?,
            chi_buffer: suggest_float(&self.chi_buffer, trial)?,
            e: suggest_usize(&self.e, trial)?,
        }
        .quantize_for_search())
    }
}

/// Run `n_trials` completed TPE evaluations. `evaluate` returns `Ok(Some(score))` to
/// complete a trial, `Ok(None)` to fail it (e.g. all datasets errored), or `Err` to abort.
pub fn run_tpe_search<F>(
    space: &SearchSpace,
    n_trials: usize,
    search_seed: u64,
    mut evaluate: F,
) -> Result<Vec<(usize, HParams, f64)>>
where
    F: FnMut(usize, usize, &HParams) -> Result<Option<f64>>,
{
    if n_trials == 0 {
        bail!("--n-trials must be > 0");
    }

    let slots = ParamSlots::from_space(space)?;
    let sampler = MultivariateTpeSampler::builder()
        .seed(search_seed)
        .group(true)
        .build()
        .map_err(|e| anyhow::anyhow!("TPE sampler: {e}"))?;
    // TPE ranks smaller values as better. The study therefore minimizes `-score`,
    // which maximizes the KPI. Callers still receive the original score.
    let study: Study<f64> = Study::builder().minimize().sampler(sampler).build();

    let max_attempts = n_trials.saturating_mul(MAX_RESAMPLE).max(MAX_RESAMPLE);
    let mut completed = Vec::with_capacity(n_trials);
    let mut attempts = 0usize;

    while completed.len() < n_trials {
        if attempts >= max_attempts {
            bail!(
                "TPE search: only {} completed trials after {max_attempts} attempts (need {n_trials})",
                completed.len()
            );
        }
        attempts += 1;
        let trial_no = completed.len() + 1;
        let mut trial = study.create_trial();
        let hp = match slots.suggest_hparams(space, &mut trial) {
            Ok(hp) => hp,
            Err(e) => {
                study.fail_trial(trial, format!("suggest failed: {e:#}"));
                continue;
            }
        };
        if !hp.is_valid() {
            study.fail_trial(
                trial,
                hp.reject_reason().unwrap_or("invalid hyperparameters"),
            );
            continue;
        }

        match evaluate(trial_no, n_trials, &hp)? {
            Some(score) => {
                if !score.is_finite() {
                    study.fail_trial(trial, "non-finite metric");
                    continue;
                }
                study.complete_trial(trial, -score);
                completed.push((trial_no, hp, score));
            }
            None => {
                study.fail_trial(trial, "no successful dataset runs");
            }
        }
    }

    Ok(completed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::UsizeSpec;

    #[test]
    fn capped_for_k_filters_list_and_range() {
        let list = UsizeSpec::List(vec![3, 5, 20]);
        assert_eq!(
            list.capped_for_k(10),
            Some(UsizeSpec::List(vec![3, 5]))
        );
        assert_eq!(list.capped_for_k(2), None);

        let range = UsizeSpec::Range { lo: 3, hi: 10 };
        assert_eq!(
            range.capped_for_k(5),
            Some(UsizeSpec::Range { lo: 3, hi: 5 })
        );
        assert_eq!(range.capped_for_k(3), Some(UsizeSpec::Fixed(3)));
        assert_eq!(range.capped_for_k(2), None);
    }

    #[test]
    fn tpe_search_maximizes_simple_objective() {
        let space = SearchSpace {
            k: UsizeSpec::Range { lo: 10, hi: 40 },
            x: UsizeSpec::Range { lo: 2, hi: 8 },
            t: FloatSpec::Fixed(100.0),
            chi: FloatSpec::Fixed(0.15),
            zeta: FloatSpec::Range {
                lo: 0.1,
                hi: 0.9,
                log: false,
            },
            rho: FloatSpec::Fixed(0.1),
            target_sampling_rate: FloatSpec::Fixed(0.2),
            neutral_ratio: FloatSpec::Fixed(1.0),
            max_weight: FloatSpec::Fixed(2.0),
            outlier_ref_ratio: FloatSpec::Fixed(5.0),
            chi_buffer: FloatSpec::Fixed(1.0),
            e: UsizeSpec::Fixed(3),
        };
        // Score prefers larger zeta; TPE should find something above mid after a few trials.
        let outcomes = run_tpe_search(&space, 24, 7, |_no, _n, hp| Ok(Some(hp.zeta))).unwrap();
        assert_eq!(outcomes.len(), 24);
        assert!(outcomes.iter().all(|(_, hp, _)| hp.is_valid()));
        let best = outcomes
            .iter()
            .map(|(_, _, s)| *s)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(best > 0.5, "best zeta score {best} should beat 0.5");
    }
}
