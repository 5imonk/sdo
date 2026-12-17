//! Microbench helpers for one replace and cutoff refresh on a model of size `k`.
//!
//! The All-Live kNN graph is built with the model (`k_max = x`). Clustering also enables
//! Active-RkNN at `chi = 0.15`. `replace` discovers the affected set through that graph.
//! Density / graph cutoffs are read from the materialised lists when the cache is cold;
//! the forward-kNN loop is the comparison path.

use std::time::Instant;

use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;
use sdostream::{SdoStreamConfig, SdoStreamModel};
use sdostream_clust::{SdoStreamClustConfig, SdoStreamClustModel};

use crate::{BASE_CHI, BASE_ZETA, RHO, T};

pub const RKNN_KS: [usize; 3] = [50, 200, 500];
pub const RKNN_XS: [usize; 2] = [5, 10];
pub const RKNN_CHI: f64 = BASE_CHI;
pub const RKNN_DIM: usize = 32;
pub const RKNN_SEED: u64 = 42;

const WARMUP_ROUNDS: usize = 1;
const TIMED_ROUNDS: usize = 5;
const REPLACE_NOW: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RknnKind {
    Stream,
    Clust,
}

impl RknnKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RknnKind::Stream => "stream",
            RknnKind::Clust => "clust",
        }
    }

    pub fn all() -> [RknnKind; 2] {
        [RknnKind::Stream, RknnKind::Clust]
    }
}

#[derive(Clone, Debug)]
pub struct RknnRow {
    pub kind: &'static str,
    pub k: usize,
    pub x: usize,
    pub chi: f64,
    pub replace_us: f64,
    pub stale_density: f64,
    pub stale_graph: f64,
    pub refresh_graph_us: f64,
    pub refresh_knn_us: f64,
}

enum Inner {
    Stream(SdoStreamModel),
    Clust(SdoStreamClustModel),
}

pub struct PreparedRknn {
    kind: RknnKind,
    chi_rank: usize,
    inner: Inner,
}

impl PreparedRknn {
    fn stream(&self) -> &SdoStreamModel {
        match &self.inner {
            Inner::Stream(model) => model,
            Inner::Clust(model) => model.stream(),
        }
    }

    fn stream_mut(&mut self) -> &mut SdoStreamModel {
        match &mut self.inner {
            Inner::Stream(model) => model,
            Inner::Clust(model) => model.stream_mut(),
        }
    }

    /// Replace the current worst observer. Includes RkNN affected-set maintenance.
    pub fn replace_once(&mut self) -> usize {
        let model = self.stream_mut();
        let worst = model
            .worst_index(REPLACE_NOW)
            .expect("model has a replaceable observer");
        let point = vec![1.5; model.n_features()];
        model
            .replace(worst, &point, REPLACE_NOW)
            .expect("replace")
            .0
            .observer_index
    }

    /// Observers whose cached density / graph cutoff is missing after a selective invalidate.
    pub fn stale(&self) -> (usize, usize) {
        let model = self.stream();
        let cache = model.density_cache().expect("cutoff cache");
        let graph = cache.config().chi.is_some();
        let observers = model.observer_indices();
        let mut density = 0;
        let mut graph_n = 0;
        for obs in observers {
            if cache.cached_density(obs).is_none() {
                density += 1;
            }
            if graph && cache.cached_graph(obs).is_none() {
                graph_n += 1;
            }
        }
        (density, graph_n)
    }

    /// Recompute cutoffs from the materialised graph (cache must be cold to do real work).
    pub fn refresh_graph(&mut self) {
        match self.kind {
            RknnKind::Stream => {
                let model = self.stream_mut();
                model.refresh_density();
                let obs = model.observer_indices().into_iter().next();
                if let Some(obs) = obs {
                    std::hint::black_box(model.model_density(obs));
                }
            }
            RknnKind::Clust => {
                let model = self.stream_mut();
                model.ensure_active_graph_cutoffs();
                let obs = model.active_observer_indices().into_iter().next();
                if let Some(obs) = obs {
                    std::hint::black_box(model.model_graph_cutoff(obs));
                }
            }
        }
    }

    /// Same ranks via forward kNN instead of the materialised graph.
    pub fn refresh_knn(&self) {
        let model = self.stream();
        match self.kind {
            RknnKind::Stream => {
                let x = model.x();
                for obs in model.observer_indices() {
                    std::hint::black_box(model.knn_from_observer(obs, x, false));
                }
            }
            RknnKind::Clust => {
                let chi = self.chi_rank;
                for obs in model.active_observer_indices() {
                    std::hint::black_box(model.knn_active_from_observer(obs, chi, false));
                }
            }
        }
    }
}

/// Model with a warm cutoff cache (production state before a replace).
pub fn prepare_warm(kind: RknnKind, k: usize, x: usize) -> PreparedRknn {
    let mut prepared = prepare_cold(kind, k, x);
    prepared.stream_mut().refresh_density();
    if kind == RknnKind::Clust {
        prepared.stream_mut().ensure_active_graph_cutoffs();
    }
    prepared
}

/// Model with live (and, for clust, active) graph, but empty cutoff values.
pub fn prepare_cold(kind: RknnKind, k: usize, x: usize) -> PreparedRknn {
    let mut rng = ChaCha8Rng::seed_from_u64(RKNN_SEED);
    match kind {
        RknnKind::Stream => {
            let config = SdoStreamConfig::new(k, x, RHO, RKNN_SEED, T, RKNN_DIM);
            let model = SdoStreamModel::from_initial(&config, &mut rng).expect("stream model");
            PreparedRknn {
                kind,
                chi_rank: 0,
                inner: Inner::Stream(model),
            }
        }
        RknnKind::Clust => {
            let config =
                SdoStreamClustConfig::new(k, x, RHO, RKNN_SEED, T, RKNN_DIM, RKNN_CHI, BASE_ZETA);
            let chi_rank = config.effective_chi();
            let mut model =
                SdoStreamClustModel::from_initial(&config, &mut rng).expect("clust model");
            model.stream_mut().fit(0.0);
            PreparedRknn {
                kind,
                chi_rank,
                inner: Inner::Clust(model),
            }
        }
    }
}

/// Median over a short warmup + timed rounds. Independent samples for replace, graph refresh, and forward kNN.
pub fn measure_case(kind: RknnKind, k: usize, x: usize) -> RknnRow {
    let mut replace_us = Vec::with_capacity(TIMED_ROUNDS);
    let mut stale_density = Vec::with_capacity(TIMED_ROUNDS);
    let mut stale_graph = Vec::with_capacity(TIMED_ROUNDS);
    let mut refresh_graph_us = Vec::with_capacity(TIMED_ROUNDS);
    let mut refresh_knn_us = Vec::with_capacity(TIMED_ROUNDS);

    for round in 0..(WARMUP_ROUNDS + TIMED_ROUNDS) {
        let mut warm = prepare_warm(kind, k, x);
        let started = Instant::now();
        std::hint::black_box(warm.replace_once());
        let replace = elapsed_us(started);
        let (density, graph) = warm.stale();

        let mut cold = prepare_cold(kind, k, x);
        let started = Instant::now();
        cold.refresh_graph();
        let graph_us = elapsed_us(started);

        let cold = prepare_cold(kind, k, x);
        let started = Instant::now();
        cold.refresh_knn();
        let knn_us = elapsed_us(started);

        if round >= WARMUP_ROUNDS {
            replace_us.push(replace);
            stale_density.push(density as f64);
            stale_graph.push(graph as f64);
            refresh_graph_us.push(graph_us);
            refresh_knn_us.push(knn_us);
        }
    }

    RknnRow {
        kind: kind.as_str(),
        k,
        x,
        chi: if kind == RknnKind::Clust { RKNN_CHI } else { 0.0 },
        replace_us: median(&mut replace_us),
        stale_density: median(&mut stale_density),
        stale_graph: median(&mut stale_graph),
        refresh_graph_us: median(&mut refresh_graph_us),
        refresh_knn_us: median(&mut refresh_knn_us),
    }
}

fn elapsed_us(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1e6
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = values.len();
    if n == 0 {
        return 0.0;
    }
    if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    }
}
