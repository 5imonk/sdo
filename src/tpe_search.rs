// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Model-based search via the `optimizer` crate (TPE and differential evolution).

use std::collections::HashMap;

use anyhow::{bail, Context, Result};
use optimizer::param::ParamValue;
use optimizer::parameter::{CategoricalParam, FloatParam, IntParam, ParamId, Parameter};
use optimizer::prelude::*;
use optimizer::sampler::de::DESampler;
use optimizer::sampler::sobol::SobolSampler;
use optimizer::sampler::tpe::MultivariateTpeSampler;
use rand::Rng;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

use crate::grid::{sample_random, FloatSpec, HParams, SearchSpace, UsizeSpec};
use crate::stop::{StopPolicy, StopReason};

pub struct OptimizerRun<T> {
    pub completed: Vec<(usize, T, f64)>,
    pub stop: StopReason,
}

const MAX_RESAMPLE: usize = 100;

enum UsizeSlot {
    Fixed(usize),
    Int(IntParam),
    Cat {
        param: CategoricalParam<usize>,
        choices: Vec<usize>,
    },
}

enum FloatSlot {
    Fixed(f64),
    Float(FloatParam),
    Cat {
        param: CategoricalParam<f64>,
        choices: Vec<f64>,
    },
}

fn usize_slot(name: &str, spec: &UsizeSpec) -> Result<UsizeSlot> {
    match spec {
        UsizeSpec::Fixed(v) => Ok(UsizeSlot::Fixed(*v)),
        UsizeSpec::List(vs) => {
            if vs.is_empty() {
                bail!("{name}: empty list");
            }
            Ok(UsizeSlot::Cat {
                param: CategoricalParam::new(vs.clone()).name(name.to_string()),
                choices: vs.clone(),
            })
        }
        UsizeSpec::Range { lo, hi, log } => {
            if lo > hi {
                bail!("{name}: empty range {lo}:{hi}");
            }
            let mut param = IntParam::new(*lo as i64, *hi as i64).name(name.to_string());
            if *log {
                if *lo < 1 {
                    bail!("{name}: log-scale range requires lo >= 1");
                }
                param = param.log_scale();
            }
            Ok(UsizeSlot::Int(param))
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
            Ok(FloatSlot::Cat {
                param: CategoricalParam::new(vs.clone()).name(name.to_string()),
                choices: vs.clone(),
            })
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
        UsizeSlot::Cat { param, .. } => Ok(param.suggest(trial).context("suggest usize cat")?),
    }
}

fn suggest_float(slot: &FloatSlot, trial: &mut Trial) -> Result<f64> {
    match slot {
        FloatSlot::Fixed(v) => Ok(*v),
        FloatSlot::Float(p) => Ok(p.suggest(trial).context("suggest float")?),
        FloatSlot::Cat { param, .. } => Ok(param.suggest(trial).context("suggest float cat")?),
    }
}

struct ParamSlots {
    k: UsizeSlot,
    x: UsizeSlot,
    t: FloatSlot,
    chi: FloatSlot,
    zeta: FloatSlot,
    rho: FloatSlot,
    target_sampling_rate: FloatSlot,
    neutral_ratio: FloatSlot,
    max_weight: FloatSlot,
    observe_neutral_ratio: FloatSlot,
    observe_max_weight: FloatSlot,
    outlier_ref_ratio: FloatSlot,
    chi_buffer: FloatSlot,
    e: UsizeSlot,
}

impl ParamSlots {
    fn from_space(space: &SearchSpace) -> Result<Self> {
        Ok(Self {
            k: usize_slot("k", &space.k)?,
            x: usize_slot("x", &space.x)?,
            t: float_slot("t", &space.t)?,
            chi: float_slot("chi", &space.chi)?,
            zeta: float_slot("zeta", &space.zeta)?,
            rho: float_slot("rho", &space.rho)?,
            target_sampling_rate: float_slot("target_sampling_rate", &space.target_sampling_rate)?,
            neutral_ratio: float_slot("neutral_ratio", &space.neutral_ratio)?,
            max_weight: float_slot("max_weight", &space.max_weight)?,
            observe_neutral_ratio: float_slot(
                "observe_neutral_ratio",
                &space.observe_neutral_ratio,
            )?,
            observe_max_weight: float_slot("observe_max_weight", &space.observe_max_weight)?,
            outlier_ref_ratio: float_slot("outlier_ref_ratio", &space.outlier_ref_ratio)?,
            chi_buffer: float_slot("chi_buffer", &space.chi_buffer)?,
            e: usize_slot("e", &space.e)?,
        })
    }

    fn suggest_hparams(&self, trial: &mut Trial) -> Result<HParams> {
        let k = suggest_usize(&self.k, trial)?;
        let x = suggest_usize(&self.x, trial)?;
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
            observe_neutral_ratio: suggest_float(&self.observe_neutral_ratio, trial)?,
            observe_max_weight: suggest_float(&self.observe_max_weight, trial)?,
            outlier_ref_ratio: suggest_float(&self.outlier_ref_ratio, trial)?,
            chi_buffer: suggest_float(&self.chi_buffer, trial)?,
            e: suggest_usize(&self.e, trial)?,
        }
        .quantize_for_search())
    }

    fn enqueue_hparams(&self, study: &Study<f64>, hp: &HParams) {
        let mut fixed = HashMap::new();
        put_usize(&mut fixed, &self.k, hp.k);
        put_usize(&mut fixed, &self.x, hp.x);
        put_float(&mut fixed, &self.t, hp.t);
        put_float(&mut fixed, &self.chi, hp.chi);
        put_float(&mut fixed, &self.zeta, hp.zeta);
        put_float(&mut fixed, &self.rho, hp.rho);
        put_float(
            &mut fixed,
            &self.target_sampling_rate,
            hp.target_sampling_rate,
        );
        put_float(&mut fixed, &self.neutral_ratio, hp.neutral_ratio);
        put_float(&mut fixed, &self.max_weight, hp.max_weight);
        put_float(
            &mut fixed,
            &self.observe_neutral_ratio,
            hp.observe_neutral_ratio,
        );
        put_float(&mut fixed, &self.observe_max_weight, hp.observe_max_weight);
        put_float(&mut fixed, &self.outlier_ref_ratio, hp.outlier_ref_ratio);
        put_float(&mut fixed, &self.chi_buffer, hp.chi_buffer);
        put_usize(&mut fixed, &self.e, hp.e);
        if !fixed.is_empty() {
            study.enqueue(fixed);
        }
    }
}

fn put_usize(map: &mut HashMap<ParamId, ParamValue>, slot: &UsizeSlot, value: usize) {
    match slot {
        UsizeSlot::Fixed(_) => {}
        UsizeSlot::Int(param) => {
            map.insert(param.id(), ParamValue::Int(value as i64));
        }
        UsizeSlot::Cat { param, choices } => {
            if let Some(index) = choices.iter().position(|choice| *choice == value) {
                map.insert(param.id(), ParamValue::Categorical(index));
            }
        }
    }
}

fn put_float(map: &mut HashMap<ParamId, ParamValue>, slot: &FloatSlot, value: f64) {
    match slot {
        FloatSlot::Fixed(_) => {}
        FloatSlot::Float(param) => {
            map.insert(param.id(), ParamValue::Float(value));
        }
        FloatSlot::Cat { param, choices } => {
            let index = choices
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    (**a - value)
                        .abs()
                        .partial_cmp(&(**b - value).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(index, _)| index);
            if let Some(index) = index {
                map.insert(param.id(), ParamValue::Categorical(index));
            }
        }
    }
}

/// Knobs for TPE. Startup stays uniform. Gamma 0.4 and a 0.25 random draw keep the search wider.
#[derive(Debug, Clone, Copy)]
pub struct TpeOptions {
    pub startup: usize,
    pub gamma: f64,
    /// When true, the startup trials come from the shared Sobol sequence.
    pub init_sobol: bool,
    /// After startup, probability of a uniform draw instead of a TPE proposal.
    pub random_frac: f64,
}

impl Default for TpeOptions {
    fn default() -> Self {
        Self {
            startup: 10,
            gamma: 0.4,
            init_sobol: false,
            random_frac: 0.25,
        }
    }
}

/// Draw `n` valid points from `SobolSampler` over the same slots TPE and DE use.
pub fn sample_sobol(space: &SearchSpace, n: usize, search_seed: u64) -> Result<Vec<HParams>> {
    if n == 0 {
        bail!("sobol sample size must be > 0");
    }
    let slots = ParamSlots::from_space(space)?;
    let study: Study<f64> = Study::builder()
        .minimize()
        .sampler(SobolSampler::with_seed(search_seed))
        .build();
    let max_attempts = n.saturating_mul(MAX_RESAMPLE).max(MAX_RESAMPLE);
    let mut out = Vec::with_capacity(n);
    let mut attempts = 0usize;
    while out.len() < n {
        if attempts >= max_attempts {
            bail!(
                "sobol: only {} valid points after {max_attempts} attempts (need {n})",
                out.len()
            );
        }
        attempts += 1;
        let mut trial = study.create_trial();
        let hp = match slots.suggest_hparams(&mut trial) {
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
        study.complete_trial(trial, 0.0);
        out.push(hp);
    }
    Ok(out)
}

/// Run `n_trials` completed TPE evaluations with [`TpeOptions::default`].
/// `evaluate` returns `Ok(Some(score))` to complete a trial, `Ok(None)` to fail it,
/// or `Err` to abort.
#[cfg(test)]
pub fn run_tpe_search<F>(
    space: &SearchSpace,
    n_trials: usize,
    search_seed: u64,
    evaluate: F,
) -> Result<OptimizerRun<HParams>>
where
    F: FnMut(usize, usize, &HParams) -> Result<Option<f64>>,
{
    run_tpe_search_with(
        space,
        n_trials,
        search_seed,
        TpeOptions::default(),
        StopPolicy::default(),
        evaluate,
    )
}

/// Same as [`run_tpe_search`] with explicit startup, gamma, Sobol init, and random fraction.
pub fn run_tpe_search_with<F>(
    space: &SearchSpace,
    n_trials: usize,
    search_seed: u64,
    options: TpeOptions,
    stop: StopPolicy,
    mut evaluate: F,
) -> Result<OptimizerRun<HParams>>
where
    F: FnMut(usize, usize, &HParams) -> Result<Option<f64>>,
{
    if n_trials == 0 {
        bail!("--n-trials must be > 0");
    }
    if !(0.0 < options.gamma && options.gamma < 1.0) {
        bail!("--tpe-gamma must be in (0, 1)");
    }
    if !(0.0..=1.0).contains(&options.random_frac) {
        bail!("--tpe-random must be in [0, 1]");
    }

    let slots = ParamSlots::from_space(space)?;
    let startup_for_model = if options.init_sobol {
        0
    } else {
        options.startup
    };
    let sampler = MultivariateTpeSampler::builder()
        .seed(search_seed)
        .group(true)
        .n_startup_trials(startup_for_model)
        .gamma(options.gamma)
        .build()
        .map_err(|e| anyhow::anyhow!("TPE sampler: {e}"))?;
    // TPE ranks smaller values as better. The study therefore minimizes `-score`,
    // which maximizes the KPI. Callers still receive the original score.
    let study: Study<f64> = Study::builder().minimize().sampler(sampler).build();
    if options.init_sobol && options.startup > 0 {
        let warmup = options.startup.min(n_trials);
        for hp in sample_sobol(space, warmup, search_seed)? {
            slots.enqueue_hparams(&study, &hp);
        }
    }
    let mut explore = Explore {
        rng: ChaCha8Rng::seed_from_u64(search_seed.wrapping_add(0xA5A5)),
        frac: options.random_frac,
        startup: options.startup,
        space: space.clone(),
    };
    run_scored_loop(
        &slots,
        &study,
        n_trials,
        "TPE search",
        Some(&mut explore),
        stop,
        &mut evaluate,
    )
}

/// Differential evolution. The sampler keeps a population, so several good regions can survive.
/// Population size defaults to the crate (`max(10 * dimensions, 15)`).
pub fn run_de_search<F>(
    space: &SearchSpace,
    n_trials: usize,
    search_seed: u64,
    population: Option<usize>,
    stop: StopPolicy,
    evaluate: F,
) -> Result<OptimizerRun<HParams>>
where
    F: FnMut(usize, usize, &HParams) -> Result<Option<f64>>,
{
    if n_trials == 0 {
        bail!("--n-trials must be > 0");
    }
    if population == Some(0) {
        bail!("--de-population must be > 0");
    }
    let slots = ParamSlots::from_space(space)?;
    let mut builder = DESampler::builder().seed(search_seed);
    if let Some(population) = population {
        builder = builder.population_size(population);
    }
    // DE replaces a parent only when the trial value is smaller. Minimize `-score`.
    let study: Study<f64> = Study::builder().minimize().sampler(builder.build()).build();
    run_scored_loop(&slots, &study, n_trials, "DE search", None, stop, evaluate)
}

struct Explore {
    rng: ChaCha8Rng,
    frac: f64,
    startup: usize,
    space: SearchSpace,
}

fn run_scored_loop<F>(
    slots: &ParamSlots,
    study: &Study<f64>,
    n_trials: usize,
    label: &str,
    mut explore: Option<&mut Explore>,
    stop: StopPolicy,
    mut evaluate: F,
) -> Result<OptimizerRun<HParams>>
where
    F: FnMut(usize, usize, &HParams) -> Result<Option<f64>>,
{
    let max_attempts = n_trials.saturating_mul(MAX_RESAMPLE).max(MAX_RESAMPLE);
    let mut completed = Vec::with_capacity(n_trials);
    let mut attempts = 0usize;
    while completed.len() < n_trials {
        if attempts >= max_attempts {
            bail!(
                "{label}: only {} completed trials after {max_attempts} attempts (need {n_trials})",
                completed.len()
            );
        }
        attempts += 1;
        if let Some(explore) = explore.as_mut() {
            if study.n_enqueued() == 0
                && completed.len() >= explore.startup
                && explore.rng.gen::<f64>() < explore.frac
            {
                let drawn = sample_random(&explore.space, 1, &mut explore.rng)?;
                if let Some(hp) = drawn.into_iter().next() {
                    slots.enqueue_hparams(study, &hp);
                }
            }
        }
        let trial_no = completed.len() + 1;
        let mut trial = study.create_trial();
        let hp = match slots.suggest_hparams(&mut trial) {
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
                if completed.len() >= n_trials {
                    break;
                }
                let scores: Vec<f64> = completed.iter().map(|(_, _, score)| *score).collect();
                if let Some(reason) = stop.early(&scores) {
                    return Ok(OptimizerRun {
                        completed,
                        stop: reason,
                    });
                }
            }
            None => {
                study.fail_trial(trial, "no successful dataset runs");
            }
        }
    }
    Ok(OptimizerRun {
        completed,
        stop: StopReason::Budget,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::UsizeSpec;

    #[test]
    fn capped_for_k_filters_list_and_range() {
        let list = UsizeSpec::List(vec![3, 5, 20]);
        assert_eq!(list.capped_for_k(10), Some(UsizeSpec::List(vec![3, 5])));
        assert_eq!(list.capped_for_k(2), None);

        let range = UsizeSpec::Range {
            lo: 3,
            hi: 10,
            log: false,
        };
        assert_eq!(
            range.capped_for_k(5),
            Some(UsizeSpec::Range {
                lo: 3,
                hi: 5,
                log: false,
            })
        );
        assert_eq!(range.capped_for_k(3), Some(UsizeSpec::Fixed(3)));
        assert_eq!(range.capped_for_k(2), None);
    }

    #[test]
    fn tpe_search_maximizes_simple_objective() {
        let space = SearchSpace {
            k: UsizeSpec::Range {
                lo: 10,
                hi: 40,
                log: false,
            },
            x: UsizeSpec::Range {
                lo: 2,
                hi: 8,
                log: false,
            },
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
            observe_neutral_ratio: FloatSpec::Fixed(1.0),
            observe_max_weight: FloatSpec::Fixed(2.0),
            outlier_ref_ratio: FloatSpec::Fixed(5.0),
            chi_buffer: FloatSpec::Fixed(1.0),
            e: UsizeSpec::Fixed(3),
        };
        // Score prefers larger zeta; TPE should find something above mid after a few trials.
        let outcomes = run_tpe_search(&space, 24, 7, |_no, _n, hp| Ok(Some(hp.zeta))).unwrap();
        assert_eq!(outcomes.completed.len(), 24);
        assert!(outcomes.completed.iter().all(|(_, hp, _)| hp.is_valid()));
        let best = outcomes
            .completed
            .iter()
            .map(|(_, _, s)| *s)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(best > 0.5, "best zeta score {best} should beat 0.5");
    }

    fn zeta_space() -> SearchSpace {
        SearchSpace {
            k: UsizeSpec::Range {
                lo: 10,
                hi: 40,
                log: false,
            },
            x: UsizeSpec::Range {
                lo: 2,
                hi: 8,
                log: false,
            },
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
            observe_neutral_ratio: FloatSpec::Fixed(1.0),
            observe_max_weight: FloatSpec::Fixed(2.0),
            outlier_ref_ratio: FloatSpec::Fixed(5.0),
            chi_buffer: FloatSpec::Fixed(1.0),
            e: UsizeSpec::Fixed(3),
        }
    }

    #[test]
    fn sobol_random_search_matches_tpe_startup() {
        let space = zeta_space();
        let sobol = sample_sobol(&space, 4, 11).unwrap();
        let outcomes = run_tpe_search_with(
            &space,
            4,
            11,
            TpeOptions {
                startup: 4,
                gamma: 0.25,
                init_sobol: true,
                random_frac: 0.0,
            },
            StopPolicy::default(),
            |_no, _n, hp| Ok(Some(hp.zeta)),
        )
        .unwrap();
        let suggested: Vec<_> = outcomes
            .completed
            .into_iter()
            .map(|(_, hp, _)| hp)
            .collect();
        assert_eq!(suggested, sobol);
    }

    #[test]
    fn tpe_random_fraction_spreads_a_free_parameter() {
        let space = zeta_space();
        let outcomes = run_tpe_search_with(
            &space,
            12,
            3,
            TpeOptions {
                startup: 0,
                gamma: 0.25,
                init_sobol: false,
                random_frac: 1.0,
            },
            StopPolicy::default(),
            |_no, _n, _hp| Ok(Some(0.0)),
        )
        .unwrap();
        let mut zeta: Vec<_> = outcomes
            .completed
            .iter()
            .map(|(_, hp, _)| hp.zeta)
            .collect();
        zeta.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let span = zeta.last().unwrap() - zeta.first().unwrap();
        assert!(
            span > 0.2,
            "zeta span {span} should stay wide when every trial is uniform"
        );
    }

    #[test]
    fn de_search_maximizes_simple_objective() {
        let outcomes = run_de_search(
            &zeta_space(),
            24,
            9,
            Some(8),
            StopPolicy::default(),
            |_no, _n, hp| Ok(Some(hp.zeta)),
        )
        .unwrap();
        assert_eq!(outcomes.completed.len(), 24);
        assert_eq!(outcomes.stop, StopReason::Budget);
        let best = outcomes
            .completed
            .iter()
            .map(|(_, _, score)| *score)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(best > 0.5, "best zeta score {best} should beat 0.5");
    }

    #[test]
    fn x_param_id_stays_stable_and_oversize_x_is_rejected() {
        let space = SearchSpace {
            k: UsizeSpec::Fixed(4),
            x: UsizeSpec::Range {
                lo: 1,
                hi: 20,
                log: false,
            },
            t: FloatSpec::Fixed(100.0),
            chi: FloatSpec::Fixed(0.15),
            zeta: FloatSpec::Fixed(0.5),
            rho: FloatSpec::Fixed(0.1),
            target_sampling_rate: FloatSpec::Fixed(0.2),
            neutral_ratio: FloatSpec::Fixed(1.0),
            max_weight: FloatSpec::Fixed(2.0),
            observe_neutral_ratio: FloatSpec::Fixed(1.0),
            observe_max_weight: FloatSpec::Fixed(2.0),
            outlier_ref_ratio: FloatSpec::Fixed(5.0),
            chi_buffer: FloatSpec::Fixed(1.0),
            e: UsizeSpec::Fixed(3),
        };
        let slots = ParamSlots::from_space(&space).unwrap();
        let study: Study<f64> = Study::builder()
            .minimize()
            .sampler(SobolSampler::with_seed(1))
            .build();
        let mut accepted = Vec::new();
        let mut saw_reject = false;
        for _ in 0..30 {
            let mut trial = study.create_trial();
            let hp = slots.suggest_hparams(&mut trial).unwrap();
            if hp.is_valid() {
                study.complete_trial(trial, 0.0);
                accepted.push(hp);
            } else {
                saw_reject = hp.x > hp.k;
                study.fail_trial(trial, "invalid");
            }
            if accepted.len() >= 2 && saw_reject {
                break;
            }
        }
        assert!(saw_reject, "full x range must be proposed, including x > k");
        let trials = study.trials();
        let mut x_ids = Vec::new();
        for trial in &trials {
            let id = trial
                .param_labels
                .iter()
                .find(|(_, label)| label.as_str() == "x")
                .map(|(id, _)| *id);
            x_ids.push(id.expect("x label"));
        }
        assert!(x_ids.len() >= 2);
        assert!(x_ids.iter().all(|id| *id == x_ids[0]));
    }
}
