//! Instruction counts for one fixed stream prefix.
//!
//! `cargo bench --bench instructions` runs this under Valgrind/Callgrind.
//! The printed `Ir` column is the instruction count of the function body.
//! Setup (the shared point prefix) is outside that count. Parsing, reports,
//! and the search grid are not part of this bench.
//!
//! SDOstreamclust is `learn` (incremental, the eval default). The baselines are
//! the eval's prequential step: predict, then `learn_one`. Model size is `k`
//! for SDO and `max_micro_clusters` for CluStream. DenStream and DBSTREAM have
//! no hard cap, so their micro-cluster count follows the prefix.

use rand::Rng;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use sdostream_clust::{SdoStreamClust, SdoStreamClustConfig};
use sdostream_clust_eval::baselines::{prequential, CluStream, DbStream, DenStream};

/// Rows in the shared prefix. Long enough for several samples at the default
/// rate, short enough that Callgrind stays in minutes rather than hours.
const N_ROWS: usize = 1000;
const N_FEATURES: usize = 2;
/// Shared model size: SDO observers and CluStream's micro-cluster cap.
const MODEL_SIZE: usize = 40;
const SEED: u64 = 1;

struct Prefix {
    features: Vec<f64>,
}

fn prefix() -> Prefix {
    let mut rng = ChaCha8Rng::seed_from_u64(SEED);
    let mut features = Vec::with_capacity(N_ROWS * N_FEATURES);
    for i in 0..N_ROWS {
        let shift = if i < N_ROWS / 2 { 0.0 } else { 3.0 };
        for _ in 0..N_FEATURES {
            features.push(rng.gen::<f64>() + shift);
        }
    }
    Prefix { features }
}

fn setup_sdo() -> (SdoStreamClust, Vec<f64>) {
    let mut config = SdoStreamClustConfig::new(MODEL_SIZE, 8, 0.1, SEED, 200.0, N_FEATURES, 0.2, 1.0);
    config.stream = config.stream.with_target_sampling_rate(2.0);
    let model = SdoStreamClust::new(config).expect("sdo config");
    (model, prefix().features)
}

fn setup_clustream() -> (CluStream, Vec<f64>) {
    (
        CluStream::new(4, MODEL_SIZE, 2.0, 100, 50, SEED, 0.5, 0.0, 1.0),
        prefix().features,
    )
}

fn setup_denstream() -> (DenStream, Vec<f64>) {
    (
        DenStream::try_new(0.25, 0.2, 20.0, 0.15, 40, 50).expect("denstream config"),
        prefix().features,
    )
}

fn setup_dbstream() -> (DbStream, Vec<f64>) {
    (DbStream::new(0.3, 0.05, 50, 0.3, 1.0), prefix().features)
}

#[iai_callgrind::library_benchmark]
#[bench::prefix(setup_sdo())]
fn sdostreamclust((mut model, features): (SdoStreamClust, Vec<f64>)) -> usize {
    model
        .learn(&features, N_ROWS, None)
        .expect("sdo learn")
        .len()
}

#[iai_callgrind::library_benchmark]
#[bench::prefix(setup_clustream())]
fn clustream((mut model, features): (CluStream, Vec<f64>)) -> usize {
    prequential(&mut model, &features, N_FEATURES).len()
}

#[iai_callgrind::library_benchmark]
#[bench::prefix(setup_denstream())]
fn denstream((mut model, features): (DenStream, Vec<f64>)) -> usize {
    prequential(&mut model, &features, N_FEATURES).len()
}

#[iai_callgrind::library_benchmark]
#[bench::prefix(setup_dbstream())]
fn dbstream((mut model, features): (DbStream, Vec<f64>)) -> usize {
    prequential(&mut model, &features, N_FEATURES).len()
}

iai_callgrind::library_benchmark_group!(
    name = stream;
    benchmarks = sdostreamclust, clustream, denstream, dbstream
);

fn main() {
    iai_callgrind::main!(library_benchmark_groups = stream);
}
