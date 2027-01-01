// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Search space for DBSTREAM, DenStream, and CluStream.
//!
//! Unspecified CLI values become the first ranges from the thesis hyperparameter table.
//! `time_window` and `max_micro_clusters` are stored as quantiles and mapped per file
//! with τ = 0.1 · n and κ = the number of non-noise ground-truth labels.

use std::collections::HashMap;

use anyhow::{bail, Context, Result};
use optimizer::param::ParamValue;
use optimizer::parameter::{CategoricalParam, FloatParam, IntParam, Parameter};
use optimizer::prelude::*;
use optimizer::sampler::de::DESampler;
use optimizer::sampler::sobol::SobolSampler;
use optimizer::sampler::tpe::MultivariateTpeSampler;
use rand::Rng;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

use crate::grid::{quantize_search_float, FloatSpec, UsizeSpec};
use crate::stop::{StopPolicy, StopReason};
use crate::tpe_search::{OptimizerRun, TpeOptions};

const MAX_RESAMPLE: usize = 100;
const XI: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algorithm {
    Sdo,
    /// Outlier scores only. Not a cluster baseline; search uses the stream fields.
    Sdostream,
    Dbstream,
    Denstream,
    Clustream,
}

impl Algorithm {
    pub fn parse(text: &str) -> Result<Self> {
        match text {
            "sdo" | "sdostream-c" => Ok(Self::Sdo),
            "sdostream" => Ok(Self::Sdostream),
            "dbstream" => Ok(Self::Dbstream),
            "denstream" => Ok(Self::Denstream),
            "clustream" => Ok(Self::Clustream),
            other => bail!(
                "algorithm `{other}` is not implemented (sdostream-c, sdostream, dbstream, denstream, clustream)"
            ),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sdo => "sdostream-c",
            Self::Sdostream => "sdostream",
            Self::Dbstream => "dbstream",
            Self::Denstream => "denstream",
            Self::Clustream => "clustream",
        }
    }
}

/// CLI specs for the three baselines. A spec that is still the clap default is
/// replaced by the thesis table when a search space is built.
#[derive(Debug, Clone)]
pub struct CliBaseline {
    pub clustering_threshold: Option<FloatSpec>,
    pub fading_factor: Option<FloatSpec>,
    pub cleanup_interval: Option<UsizeSpec>,
    pub intersection_factor: Option<FloatSpec>,
    pub minimum_weight: Option<FloatSpec>,
    pub decaying_factor: Option<FloatSpec>,
    pub beta: Option<FloatSpec>,
    pub mu: Option<FloatSpec>,
    pub epsilon: Option<FloatSpec>,
    pub n_samples_init: Option<UsizeSpec>,
    pub stream_speed: Option<UsizeSpec>,
    pub n_macro_clusters: Option<UsizeSpec>,
    pub max_micro_clusters: Option<UsizeSpec>,
    pub micro_cluster_r_factor: Option<FloatSpec>,
    pub time_window: Option<UsizeSpec>,
    pub time_gap: Option<UsizeSpec>,
    pub halflife: Option<FloatSpec>,
    pub sigma: Option<FloatSpec>,
    pub clu_mu: Option<FloatSpec>,
}

#[derive(Debug, Clone)]
enum Dim {
    Float {
        name: &'static str,
        spec: FloatSpec,
    },
    Usize {
        name: &'static str,
        spec: UsizeSpec,
    },
    /// Uniform position later mapped with this file's n or κ.
    Quantile {
        name: &'static str,
    },
}

impl Dim {
    fn name(&self) -> &'static str {
        match self {
            Self::Float { name, .. } | Self::Usize { name, .. } | Self::Quantile { name } => name,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BaselineSpace {
    algorithm: Algorithm,
    dims: Vec<Dim>,
    n_macro_kappa: bool,
    n_macro_fixed: usize,
}

/// One searched point. Quantile dimensions stay in `[0, 1]` until [`resolve`].
#[derive(Debug, Clone)]
pub struct BaselineParams {
    pub algorithm: Algorithm,
    pub names: Vec<&'static str>,
    pub values: Vec<f64>,
    n_macro_kappa: bool,
    n_macro_fixed: usize,
}

/// Concrete arguments for one file.
#[derive(Debug, Clone, Copy)]
pub struct ResolvedBaseline {
    pub clustering_threshold: f64,
    pub fading_factor: f64,
    pub cleanup_interval: u64,
    pub intersection_factor: f64,
    pub minimum_weight: f64,
    pub decaying_factor: f64,
    pub beta: f64,
    pub mu: f64,
    pub epsilon: f64,
    pub n_samples_init: usize,
    pub stream_speed: usize,
    pub n_macro: usize,
    pub max_micro: usize,
    pub r_factor: f64,
    pub time_window: i64,
    pub time_gap: i64,
    pub halflife: f64,
    pub sigma: f64,
    pub clu_mu: f64,
}

impl BaselineSpace {
    pub fn column_names(&self) -> Vec<String> {
        self.dims.iter().map(|dim| dim.name().to_string()).collect()
    }

    pub fn has_range(&self) -> bool {
        self.dims.iter().any(|dim| match dim {
            Dim::Float { spec, .. } => spec.is_range(),
            Dim::Usize { spec, .. } => spec.is_range(),
            Dim::Quantile { .. } => true,
        })
    }

    fn pack(&self, values: Vec<f64>) -> BaselineParams {
        BaselineParams {
            algorithm: self.algorithm,
            names: self.dims.iter().map(Dim::name).collect(),
            values,
            n_macro_kappa: self.n_macro_kappa,
            n_macro_fixed: self.n_macro_fixed,
        }
    }

    /// Names are CLI flags, with or without underscores.
    pub fn apply_log_scale(&mut self, names: &[String]) -> Result<()> {
        for raw in names {
            let name = raw.trim().replace('_', "-");
            if name.is_empty() {
                bail!("empty --log-scale name");
            }
            let dim_name = name.replace('-', "_");
            let dim = self
                .dims
                .iter_mut()
                .find(|dim| dim.name() == dim_name)
                .with_context(|| format!("unknown --log-scale parameter {name}"))?;
            match dim {
                Dim::Float { spec, .. } => spec.apply_log_scale(&name)?,
                Dim::Usize { spec, .. } => spec.apply_log_scale(&name)?,
                Dim::Quantile { .. } => {
                    bail!("{name}: --log-scale applies only to a lo:hi range")
                }
            }
        }
        Ok(())
    }

    pub fn log_scale_names(&self) -> Vec<String> {
        self.dims
            .iter()
            .filter_map(|dim| match dim {
                Dim::Float { name, spec } if spec.is_log_range() => Some(name.replace('_', "-")),
                Dim::Usize { name, spec } if spec.is_log_range() => Some(name.replace('_', "-")),
                _ => None,
            })
            .collect()
    }
}

impl BaselineParams {
    pub fn get(&self, name: &str) -> Option<f64> {
        self.names
            .iter()
            .position(|n| *n == name)
            .map(|i| self.values[i])
    }

    pub fn columns(&self) -> &[f64] {
        &self.values
    }

    pub fn brief(&self) -> String {
        self.names
            .iter()
            .zip(&self.values)
            .map(|(name, value)| format!("{name}={}", fmt_param(*value)))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub fn build_space(algorithm: Algorithm, cli: &CliBaseline) -> Result<BaselineSpace> {
    let dims = match algorithm {
        Algorithm::Sdo | Algorithm::Sdostream => {
            bail!("sdo and sdostream do not use the baseline search space")
        }
        Algorithm::Dbstream => vec![
            float_dim(
                "clustering_threshold",
                &cli.clustering_threshold,
                FloatSpec::Range {
                    lo: 0.1,
                    hi: 3.0,
                    log: false,
                },
            ),
            float_dim(
                "fading_factor",
                &cli.fading_factor,
                FloatSpec::Range {
                    lo: 0.01,
                    hi: 0.5,
                    log: false,
                },
            ),
            usize_dim(
                "cleanup_interval",
                &cli.cleanup_interval,
                UsizeSpec::Fixed(XI),
            ),
            float_dim(
                "intersection_factor",
                &cli.intersection_factor,
                FloatSpec::Range {
                    lo: 0.1,
                    hi: 0.9,
                    log: false,
                },
            ),
            float_dim(
                "minimum_weight",
                &cli.minimum_weight,
                FloatSpec::Range {
                    lo: 0.1,
                    hi: 0.9,
                    log: false,
                },
            ),
        ],
        Algorithm::Denstream => vec![
            float_dim(
                "decaying_factor",
                &cli.decaying_factor,
                FloatSpec::Range {
                    lo: 0.1,
                    hi: 0.9,
                    log: false,
                },
            ),
            float_dim(
                "beta",
                &cli.beta,
                FloatSpec::Range {
                    lo: 0.1,
                    hi: 0.9,
                    log: false,
                },
            ),
            float_dim("mu", &cli.mu, FloatSpec::Fixed(20.0)),
            float_dim(
                "epsilon",
                &cli.epsilon,
                FloatSpec::Range {
                    lo: 0.01,
                    hi: 0.3,
                    log: false,
                },
            ),
            usize_dim("n_samples_init", &cli.n_samples_init, UsizeSpec::Fixed(40)),
            usize_dim("stream_speed", &cli.stream_speed, UsizeSpec::Fixed(XI)),
        ],
        Algorithm::Clustream => {
            let time_window = match &cli.time_window {
                None => Dim::Quantile {
                    name: "time_window_q",
                },
                Some(spec) => Dim::Usize {
                    name: "time_window",
                    spec: spec.clone(),
                },
            };
            let max_micro = match &cli.max_micro_clusters {
                None => Dim::Quantile {
                    name: "max_micro_q",
                },
                Some(spec) => Dim::Usize {
                    name: "max_micro_clusters",
                    spec: spec.clone(),
                },
            };
            vec![
                time_window,
                max_micro,
                float_dim(
                    "micro_cluster_r_factor",
                    &cli.micro_cluster_r_factor,
                    FloatSpec::Range {
                        lo: 1.5,
                        hi: 4.0,
                        log: false,
                    },
                ),
                float_dim(
                    "halflife",
                    &cli.halflife,
                    FloatSpec::Range {
                        lo: 0.1,
                        hi: 0.9,
                        log: false,
                    },
                ),
                float_dim(
                    "sigma",
                    &cli.sigma,
                    FloatSpec::Range {
                        lo: 0.1,
                        hi: 5.0,
                        log: false,
                    },
                ),
                float_dim(
                    "mu",
                    &cli.clu_mu,
                    FloatSpec::Range {
                        lo: 0.0,
                        hi: 1.0,
                        log: false,
                    },
                ),
                usize_dim("time_gap", &cli.time_gap, UsizeSpec::Fixed(XI)),
            ]
        }
    };
    let (n_macro_kappa, n_macro_fixed, dims) = if algorithm == Algorithm::Clustream {
        match &cli.n_macro_clusters {
            None => {
                bail!("CluStream search requires n-macro-clusters");
            }
            Some(spec) => {
                let mut dims = dims;
                dims.insert(
                    0,
                    Dim::Usize {
                        name: "n_macro_clusters",
                        spec: spec.clone(),
                    },
                );
                (false, 1, dims)
            }
        }
    } else {
        (false, 1, dims)
    };
    Ok(BaselineSpace {
        algorithm,
        dims,
        n_macro_kappa,
        n_macro_fixed,
    })
}

fn float_dim(name: &'static str, given: &Option<FloatSpec>, thesis: FloatSpec) -> Dim {
    Dim::Float {
        name,
        spec: given.clone().unwrap_or(thesis),
    }
}

fn usize_dim(name: &'static str, given: &Option<UsizeSpec>, thesis: UsizeSpec) -> Dim {
    Dim::Usize {
        name,
        spec: given.clone().unwrap_or(thesis),
    }
}

/// One point for a run without search. A file-scaled quantile uses the middle of `[0, 1]`.
pub fn fixed_point(space: &BaselineSpace) -> Result<BaselineParams> {
    let mut values = Vec::with_capacity(space.dims.len());
    for dim in &space.dims {
        let value = match dim {
            Dim::Quantile { .. } => 0.5,
            Dim::Float { name, spec } => match spec {
                FloatSpec::Fixed(v) => *v,
                FloatSpec::List(_) | FloatSpec::Range { .. } => {
                    bail!("{name}: comma lists and ranges require --search")
                }
            },
            Dim::Usize { name, spec } => match spec {
                UsizeSpec::Fixed(v) => *v as f64,
                UsizeSpec::List(_) | UsizeSpec::Range { .. } => {
                    bail!("{name}: comma lists and ranges require --search")
                }
            },
        };
        values.push(quantize_search_float(value));
    }
    let params = space.pack(values);
    if !acceptable(&params) {
        bail!("beta * mu must be greater than 1");
    }
    Ok(params)
}

/// Non-noise ground-truth labels. At least 1, so a macro-cluster count stays usable.
pub fn kappa_of(labels: &[i64]) -> usize {
    let mut labels: Vec<i64> = labels.iter().copied().filter(|label| *label >= 0).collect();
    labels.sort_unstable();
    labels.dedup();
    labels.len().max(1)
}

pub fn resolve(params: &BaselineParams, n_rows: usize, kappa: usize) -> Result<ResolvedBaseline> {
    let kappa = kappa.max(1);
    let n_macro = if let Some(value) = params.get("n_macro_clusters") {
        (value.round() as usize).max(1)
    } else if params.n_macro_kappa {
        kappa
    } else {
        params.n_macro_fixed.max(1)
    };
    let time_window = if params.algorithm != Algorithm::Clustream {
        1
    } else if let Some(q) = params.get("time_window_q") {
        quantile_usize(10, tau(n_rows), q)? as i64
    } else {
        params
            .get("time_window")
            .context_missing("time_window")?
            .round() as i64
    };
    let max_micro = if params.algorithm != Algorithm::Clustream {
        1
    } else if let Some(q) = params.get("max_micro_q") {
        quantile_usize(5 * kappa, 20 * kappa, q)?
    } else {
        params
            .get("max_micro_clusters")
            .context_missing("max_micro_clusters")?
            .round() as usize
    };
    Ok(ResolvedBaseline {
        clustering_threshold: params.get("clustering_threshold").unwrap_or(0.0),
        fading_factor: params.get("fading_factor").unwrap_or(0.0),
        cleanup_interval: params.get("cleanup_interval").unwrap_or(0.0).round() as u64,
        intersection_factor: params.get("intersection_factor").unwrap_or(0.0),
        minimum_weight: params.get("minimum_weight").unwrap_or(0.0),
        decaying_factor: params.get("decaying_factor").unwrap_or(0.0),
        beta: params.get("beta").unwrap_or(0.0),
        mu: params.get("mu").unwrap_or(0.0),
        epsilon: params.get("epsilon").unwrap_or(0.0),
        n_samples_init: params.get("n_samples_init").unwrap_or(0.0).round() as usize,
        stream_speed: params.get("stream_speed").unwrap_or(0.0).round() as usize,
        n_macro,
        max_micro: max_micro.max(1),
        r_factor: params.get("micro_cluster_r_factor").unwrap_or(0.0),
        time_window: time_window.max(1),
        time_gap: params.get("time_gap").unwrap_or(XI as f64).round() as i64,
        halflife: params.get("halflife").unwrap_or(0.5),
        sigma: params.get("sigma").unwrap_or(1.0),
        clu_mu: if params.algorithm == Algorithm::Clustream {
            params.get("mu").unwrap_or(0.0)
        } else {
            0.0
        },
    })
}

fn tau(n_rows: usize) -> usize {
    let n = ((n_rows as f64) * 0.1).floor() as usize;
    n.max(10)
}

fn quantile_usize(lo: usize, hi: usize, q: f64) -> Result<usize> {
    if !(0.0..=1.0).contains(&q) || !q.is_finite() {
        bail!("quantile {q} is outside [0, 1]");
    }
    let hi = hi.max(lo);
    if lo == hi {
        return Ok(lo);
    }
    let span = (hi - lo) as f64;
    Ok((lo + (q * span).round() as usize).clamp(lo, hi))
}

trait Missing {
    fn context_missing(self, name: &str) -> Result<f64>;
}

impl Missing for Option<f64> {
    fn context_missing(self, name: &str) -> Result<f64> {
        self.ok_or_else(|| anyhow::anyhow!("baseline draw is missing {name}"))
    }
}

pub fn detail_columns(algorithm: Algorithm) -> Vec<String> {
    match algorithm {
        Algorithm::Sdo | Algorithm::Sdostream => Vec::new(),
        Algorithm::Dbstream => [
            "clustering_threshold",
            "fading_factor",
            "cleanup_interval",
            "intersection_factor",
            "minimum_weight",
        ]
        .into_iter()
        .map(str::to_string)
        .collect(),
        Algorithm::Denstream => [
            "decaying_factor",
            "beta",
            "mu",
            "epsilon",
            "n_samples_init",
            "stream_speed",
        ]
        .into_iter()
        .map(str::to_string)
        .collect(),
        Algorithm::Clustream => [
            "n_macro_clusters",
            "max_micro_clusters",
            "micro_cluster_r_factor",
            "time_window",
            "time_gap",
            "halflife",
            "sigma",
            "mu",
        ]
        .into_iter()
        .map(str::to_string)
        .collect(),
    }
}

pub fn detail_values(algorithm: Algorithm, resolved: &ResolvedBaseline) -> Vec<f64> {
    match algorithm {
        Algorithm::Sdo | Algorithm::Sdostream => Vec::new(),
        Algorithm::Dbstream => vec![
            resolved.clustering_threshold,
            resolved.fading_factor,
            resolved.cleanup_interval as f64,
            resolved.intersection_factor,
            resolved.minimum_weight,
        ],
        Algorithm::Denstream => vec![
            resolved.decaying_factor,
            resolved.beta,
            resolved.mu,
            resolved.epsilon,
            resolved.n_samples_init as f64,
            resolved.stream_speed as f64,
        ],
        Algorithm::Clustream => vec![
            resolved.n_macro as f64,
            resolved.max_micro as f64,
            resolved.r_factor,
            resolved.time_window as f64,
            resolved.time_gap as f64,
            resolved.halflife,
            resolved.sigma,
            resolved.clu_mu,
        ],
    }
}

pub fn fmt_param(value: f64) -> String {
    if !value.is_finite() {
        return "n/a".into();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{}", quantize_search_float(value))
    }
}

fn acceptable(params: &BaselineParams) -> bool {
    if params.algorithm != Algorithm::Denstream {
        return true;
    }
    let (Some(beta), Some(mu)) = (params.get("beta"), params.get("mu")) else {
        return false;
    };
    beta > 0.0
        && beta <= 1.0
        && mu * beta > 1.0
        && params.get("decaying_factor").unwrap_or(0.0) != 0.0
}

pub fn expand_grid(space: &BaselineSpace) -> Result<Vec<BaselineParams>> {
    if space.has_range() {
        bail!(
            "baseline ranges and file-scaled parameters need --search random, tpe, or de; pass comma lists for --search grid"
        );
    }
    let axes: Vec<Vec<f64>> = space
        .dims
        .iter()
        .map(|dim| match dim {
            Dim::Float { spec, .. } => match spec {
                FloatSpec::Fixed(v) => Ok(vec![*v]),
                FloatSpec::List(vs) => Ok(vs.clone()),
                FloatSpec::Range { .. } => unreachable!(),
            },
            Dim::Usize { spec, .. } => match spec {
                UsizeSpec::Fixed(v) => Ok(vec![*v as f64]),
                UsizeSpec::List(vs) => Ok(vs.iter().map(|v| *v as f64).collect()),
                UsizeSpec::Range { .. } => unreachable!(),
            },
            Dim::Quantile { .. } => unreachable!(),
        })
        .collect::<Result<_>>()?;
    let mut product = 1usize;
    for axis in &axes {
        product = product
            .checked_mul(axis.len())
            .filter(|n| *n <= 1_000_000)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "grid has more than 1000000 combinations; use --search random, tpe, or de"
                )
            })?;
    }
    let mut out = vec![Vec::new()];
    for axis in &axes {
        let mut next = Vec::new();
        for prefix in &out {
            for value in axis {
                let mut row = prefix.clone();
                row.push(quantize_search_float(*value));
                next.push(row);
            }
        }
        out = next;
    }
    let rows: Vec<_> = out
        .into_iter()
        .map(|values| space.pack(values))
        .filter(acceptable)
        .collect();
    if rows.is_empty() {
        bail!("baseline grid has no valid points (check beta * mu > 1)");
    }
    Ok(rows)
}

pub fn sample_random(
    space: &BaselineSpace,
    n: usize,
    rng: &mut ChaCha8Rng,
) -> Result<Vec<BaselineParams>> {
    if n == 0 {
        bail!("--n-trials must be > 0");
    }
    let mut out = Vec::with_capacity(n);
    let mut attempts = 0usize;
    let max_attempts = n.saturating_mul(MAX_RESAMPLE).max(MAX_RESAMPLE);
    while out.len() < n {
        if attempts >= max_attempts {
            bail!(
                "baseline search: only {} valid points after {max_attempts} draws",
                out.len()
            );
        }
        attempts += 1;
        let values = space
            .dims
            .iter()
            .map(|dim| sample_dim(dim, rng))
            .collect::<Vec<_>>();
        let params = space.pack(values);
        if acceptable(&params) {
            out.push(params);
        }
    }
    Ok(out)
}

fn sample_dim(dim: &Dim, rng: &mut ChaCha8Rng) -> f64 {
    let value = match dim {
        Dim::Float { spec, .. } => match spec {
            FloatSpec::Fixed(v) => *v,
            FloatSpec::List(vs) => vs[rng.gen_range(0..vs.len())],
            FloatSpec::Range { lo, hi, log: false } => rng.gen_range(*lo..=*hi),
            FloatSpec::Range { lo, hi, log: true } => rng.gen_range(lo.ln()..=hi.ln()).exp(),
        },
        Dim::Usize { spec, .. } => match spec {
            UsizeSpec::Fixed(v) => *v as f64,
            UsizeSpec::List(vs) => vs[rng.gen_range(0..vs.len())] as f64,
            UsizeSpec::Range { lo, hi, log: false } => rng.gen_range(*lo..=*hi) as f64,
            UsizeSpec::Range { lo, hi, log: true } => {
                let draw = rng.gen_range((*lo as f64).ln()..=(*hi as f64).ln()).exp();
                draw.round().clamp(*lo as f64, *hi as f64)
            }
        },
        Dim::Quantile { .. } => rng.gen_range(0.0..=1.0),
    };
    quantize_search_float(value)
}

enum Slot {
    Fixed(f64),
    Float(FloatParam),
    Int(IntParam),
    Cat {
        param: CategoricalParam<f64>,
        choices: Vec<f64>,
    },
}

struct Slots {
    slots: Vec<Slot>,
}

impl Slots {
    fn from_space(space: &BaselineSpace) -> Result<Self> {
        let mut slots = Vec::with_capacity(space.dims.len());
        for dim in &space.dims {
            slots.push(match dim {
                Dim::Quantile { name } => {
                    Slot::Float(FloatParam::new(0.0, 1.0).name((*name).to_string()))
                }
                Dim::Float { name, spec } => float_slot(name, spec)?,
                Dim::Usize { name, spec } => usize_slot(name, spec)?,
            });
        }
        Ok(Self { slots })
    }

    fn suggest(&self, trial: &mut Trial) -> Result<Vec<f64>> {
        let mut values = Vec::with_capacity(self.slots.len());
        for slot in &self.slots {
            let value = match slot {
                Slot::Fixed(v) => *v,
                Slot::Float(param) => param.suggest(trial).context("suggest float")?,
                Slot::Int(param) => param.suggest(trial).context("suggest int")? as f64,
                Slot::Cat { param, .. } => param.suggest(trial).context("suggest category")?,
            };
            values.push(quantize_search_float(value));
        }
        Ok(values)
    }

    fn enqueue(&self, study: &Study<f64>, values: &[f64]) {
        let mut fixed = HashMap::new();
        for (slot, value) in self.slots.iter().zip(values) {
            match slot {
                Slot::Fixed(_) => {}
                Slot::Float(param) => {
                    fixed.insert(param.id(), ParamValue::Float(*value));
                }
                Slot::Int(param) => {
                    fixed.insert(param.id(), ParamValue::Int(value.round() as i64));
                }
                Slot::Cat { param, choices } => {
                    if let Some(index) = nearest_index(choices, *value) {
                        fixed.insert(param.id(), ParamValue::Categorical(index));
                    }
                }
            }
        }
        if !fixed.is_empty() {
            study.enqueue(fixed);
        }
    }
}

fn nearest_index(choices: &[f64], value: f64) -> Option<usize> {
    choices
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (*a - value)
                .abs()
                .partial_cmp(&(**b - value).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(index, _)| index)
}

fn float_slot(name: &str, spec: &FloatSpec) -> Result<Slot> {
    match spec {
        FloatSpec::Fixed(v) => Ok(Slot::Fixed(*v)),
        FloatSpec::List(vs) => {
            if vs.is_empty() {
                bail!("{name}: empty list");
            }
            Ok(Slot::Cat {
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
            Ok(Slot::Float(param))
        }
    }
}

fn usize_slot(name: &str, spec: &UsizeSpec) -> Result<Slot> {
    match spec {
        UsizeSpec::Fixed(v) => Ok(Slot::Fixed(*v as f64)),
        UsizeSpec::List(vs) => {
            if vs.is_empty() {
                bail!("{name}: empty list");
            }
            let choices: Vec<f64> = vs.iter().map(|v| *v as f64).collect();
            Ok(Slot::Cat {
                param: CategoricalParam::new(choices.clone()).name(name.to_string()),
                choices,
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
            Ok(Slot::Int(param))
        }
    }
}

pub fn sample_sobol(
    space: &BaselineSpace,
    n: usize,
    search_seed: u64,
) -> Result<Vec<BaselineParams>> {
    if n == 0 {
        bail!("sobol sample size must be > 0");
    }
    let slots = Slots::from_space(space)?;
    let study: Study<f64> = Study::builder()
        .minimize()
        .sampler(SobolSampler::with_seed(search_seed))
        .build();
    let mut out = Vec::with_capacity(n);
    let mut attempts = 0usize;
    let max_attempts = n.saturating_mul(MAX_RESAMPLE).max(MAX_RESAMPLE);
    while out.len() < n {
        if attempts >= max_attempts {
            bail!(
                "sobol: only {} valid baseline points after {max_attempts} attempts",
                out.len()
            );
        }
        attempts += 1;
        let mut trial = study.create_trial();
        let values = match slots.suggest(&mut trial) {
            Ok(values) => values,
            Err(err) => {
                study.fail_trial(trial, format!("{err:#}"));
                continue;
            }
        };
        let params = space.pack(values);
        if !acceptable(&params) {
            study.fail_trial(trial, "beta * mu must be greater than 1");
            continue;
        }
        study.complete_trial(trial, 0.0);
        out.push(params);
    }
    Ok(out)
}

pub fn run_tpe<F>(
    space: &BaselineSpace,
    n_trials: usize,
    search_seed: u64,
    options: TpeOptions,
    stop: StopPolicy,
    evaluate: F,
) -> Result<OptimizerRun<BaselineParams>>
where
    F: FnMut(usize, usize, &BaselineParams) -> Result<Option<f64>>,
{
    if n_trials == 0 {
        bail!("--n-trials must be > 0");
    }
    let slots = Slots::from_space(space)?;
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
        .map_err(|err| anyhow::anyhow!("TPE sampler: {err}"))?;
    let study: Study<f64> = Study::builder().minimize().sampler(sampler).build();
    if options.init_sobol && options.startup > 0 {
        let warmup = options.startup.min(n_trials);
        for params in sample_sobol(space, warmup, search_seed)? {
            slots.enqueue(&study, &params.values);
        }
    }
    let mut explore = Some((
        ChaCha8Rng::seed_from_u64(search_seed.wrapping_add(0xA5A5)),
        options.random_frac,
        options.startup,
    ));
    run_loop(
        space,
        &slots,
        &study,
        n_trials,
        "TPE search",
        &mut explore,
        stop,
        evaluate,
    )
}

pub fn run_de<F>(
    space: &BaselineSpace,
    n_trials: usize,
    search_seed: u64,
    population: Option<usize>,
    stop: StopPolicy,
    evaluate: F,
) -> Result<OptimizerRun<BaselineParams>>
where
    F: FnMut(usize, usize, &BaselineParams) -> Result<Option<f64>>,
{
    if n_trials == 0 {
        bail!("--n-trials must be > 0");
    }
    if population == Some(0) {
        bail!("--de-population must be > 0");
    }
    let slots = Slots::from_space(space)?;
    let mut builder = DESampler::builder().seed(search_seed);
    if let Some(population) = population {
        builder = builder.population_size(population);
    }
    let study: Study<f64> = Study::builder().minimize().sampler(builder.build()).build();
    run_loop(
        space,
        &slots,
        &study,
        n_trials,
        "DE search",
        &mut None,
        stop,
        evaluate,
    )
}

fn run_loop<F>(
    space: &BaselineSpace,
    slots: &Slots,
    study: &Study<f64>,
    n_trials: usize,
    label: &str,
    explore: &mut Option<(ChaCha8Rng, f64, usize)>,
    stop: StopPolicy,
    mut evaluate: F,
) -> Result<OptimizerRun<BaselineParams>>
where
    F: FnMut(usize, usize, &BaselineParams) -> Result<Option<f64>>,
{
    let max_attempts = n_trials.saturating_mul(MAX_RESAMPLE).max(MAX_RESAMPLE);
    let mut completed = Vec::with_capacity(n_trials);
    let mut attempts = 0usize;
    while completed.len() < n_trials {
        if attempts >= max_attempts {
            bail!(
                "{label}: only {} completed baseline trials after {max_attempts} attempts",
                completed.len()
            );
        }
        attempts += 1;
        if let Some((rng, frac, startup)) = explore.as_mut() {
            if study.n_enqueued() == 0 && completed.len() >= *startup && rng.gen::<f64>() < *frac {
                if let Some(params) = sample_random(space, 1, rng)?.into_iter().next() {
                    slots.enqueue(study, &params.values);
                }
            }
        }
        let trial_no = completed.len() + 1;
        let mut trial = study.create_trial();
        let values = match slots.suggest(&mut trial) {
            Ok(values) => values,
            Err(err) => {
                study.fail_trial(trial, format!("{err:#}"));
                continue;
            }
        };
        let params = space.pack(values);
        if !acceptable(&params) {
            study.fail_trial(trial, "invalid baseline parameters");
            continue;
        }
        match evaluate(trial_no, n_trials, &params)? {
            Some(score) => {
                if !score.is_finite() {
                    study.fail_trial(trial, "non-finite metric");
                    continue;
                }
                study.complete_trial(trial, -score);
                completed.push((trial_no, params, score));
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
            None => study.fail_trial(trial, "no successful dataset runs"),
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

    fn defaults() -> CliBaseline {
        CliBaseline {
            clustering_threshold: None,
            fading_factor: None,
            cleanup_interval: None,
            intersection_factor: None,
            minimum_weight: None,
            decaying_factor: None,
            beta: None,
            mu: None,
            epsilon: None,
            n_samples_init: None,
            stream_speed: None,
            n_macro_clusters: None,
            max_micro_clusters: None,
            micro_cluster_r_factor: None,
            time_window: None,
            time_gap: None,
            halflife: None,
            sigma: None,
            clu_mu: None,
        }
    }

    #[test]
    fn thesis_defaults_replace_clap_defaults() {
        let space = build_space(Algorithm::Dbstream, &defaults()).unwrap();
        assert!(space.has_range());
        assert_eq!(
            space.column_names(),
            vec![
                "clustering_threshold",
                "fading_factor",
                "cleanup_interval",
                "intersection_factor",
                "minimum_weight",
            ]
        );
        let den = build_space(Algorithm::Denstream, &defaults()).unwrap();
        let fixed_mu = den
            .dims
            .iter()
            .find_map(|dim| match dim {
                Dim::Float { name: "mu", spec } => Some(spec.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(fixed_mu, FloatSpec::Fixed(20.0));
    }

    #[test]
    fn explicit_cli_range_overrides_thesis() {
        let mut cli = defaults();
        cli.fading_factor = Some(FloatSpec::Fixed(0.2));
        let space = build_space(Algorithm::Dbstream, &cli).unwrap();
        let fading = space
            .dims
            .iter()
            .find_map(|dim| match dim {
                Dim::Float {
                    name: "fading_factor",
                    spec,
                } => Some(spec.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(fading, FloatSpec::Fixed(0.2));
        let mut kept = defaults();
        kept.clustering_threshold = Some(FloatSpec::Fixed(0.12));
        let space = build_space(Algorithm::Dbstream, &kept).unwrap();
        let threshold = space
            .dims
            .iter()
            .find_map(|dim| match dim {
                Dim::Float {
                    name: "clustering_threshold",
                    spec,
                } => Some(spec.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(threshold, FloatSpec::Fixed(0.12));
    }

    #[test]
    fn clustream_quantiles_follow_n_and_kappa() {
        assert!(build_space(Algorithm::Clustream, &defaults()).is_err());
        let mut cli = defaults();
        cli.n_macro_clusters = Some(UsizeSpec::Fixed(4));
        let space = build_space(Algorithm::Clustream, &cli).unwrap();
        let params = space.pack(vec![4.0, 0.0, 1.0, 2.0, 0.5, 1.0, 0.0, 10.0]);
        let resolved = resolve(&params, 1000, 2).unwrap();
        assert_eq!(resolved.time_window, 10);
        assert_eq!(resolved.max_micro, 40);
        assert_eq!(resolved.n_macro, 4);
        assert_eq!(resolved.time_gap, 10);
        let high = space.pack(vec![4.0, 1.0, 0.0, 2.0, 0.5, 1.0, 0.0, 10.0]);
        let resolved = resolve(&high, 1000, 2).unwrap();
        assert_eq!(resolved.time_window, 100);
        assert_eq!(resolved.max_micro, 10);
    }

    #[test]
    fn algorithm_names() {
        assert!(Algorithm::parse("streamkmeans").is_err());
        assert_eq!(Algorithm::parse("dbstream").unwrap().as_str(), "dbstream");
    }
}
