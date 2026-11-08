//! Instant wall-clock phase profile for parallel `learn`.
//!
//! ```bash
//! cargo run --release --features profile --bin phase_profile
//! # → out/phase_profile.tsv  and  out/phase_profile.md
//! ```
//!
//! Primary matrix A uses 3 seeds × 3 repeats; secondary groups use seed 42 × 3 repeats.

use sdo::{ProfileReport, ProfileSection};
use sdo_benches::{
    fmt_chi, fmt_rate, synth_data, BASE_CHI, BASE_CHUNK, BASE_DIM, BASE_K, BASE_RATE, BASE_X,
    BASE_ZETA, CHIS, CHUNK_SIZES, DIMS_CHECK, KS, N, PRIMARY_SEEDS, RATES, RHO, SECONDARY_SEED, T,
    XS,
};
use sdostream::{SdoStream, SdoStreamConfig, StreamBatchMode};
use sdostream_clust::{SdoStreamClust, SdoStreamClustConfig};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

const REPEATS: usize = 3;

#[derive(Clone, Copy)]
enum Kind {
    Stream,
    Clust,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Stream => "sdostream",
            Kind::Clust => "sdostream-clust",
        }
    }
}

struct Row {
    kind: Kind,
    group: &'static str,
    k: usize,
    rate: f64,
    chunk: usize,
    dim: usize,
    x: usize,
    chi: f64,
    seed: u64,
    repeat: usize,
    report: ProfileReport,
}

fn stream_config(
    k: usize,
    x: usize,
    dim: usize,
    seed: u64,
    rate: f64,
    chunk: usize,
) -> SdoStreamConfig {
    SdoStreamConfig::new(k, x, RHO, seed, T, dim)
        .with_target_sampling_rate(rate)
        .with_batch_mode(StreamBatchMode::Parallel { chunk_size: chunk })
}

fn clust_config(
    k: usize,
    x: usize,
    dim: usize,
    seed: u64,
    rate: f64,
    chunk: usize,
    chi: f64,
) -> SdoStreamClustConfig {
    SdoStreamClustConfig::new(k, x, RHO, seed, T, dim, chi, BASE_ZETA)
        .with_target_sampling_rate(rate)
        .with_batch_mode(StreamBatchMode::Parallel { chunk_size: chunk })
}

fn run_stream(
    k: usize,
    x: usize,
    dim: usize,
    seed: u64,
    rate: f64,
    chunk: usize,
) -> ProfileReport {
    let config = stream_config(k, x, dim, seed, rate, chunk);
    let data = synth_data(N, dim, seed);
    let mut stream = SdoStream::new(config).unwrap();
    stream.learn_with_profile(&data, N, None).unwrap().1
}

fn run_clust(
    k: usize,
    x: usize,
    dim: usize,
    seed: u64,
    rate: f64,
    chunk: usize,
    chi: f64,
) -> ProfileReport {
    let config = clust_config(k, x, dim, seed, rate, chunk, chi);
    let data = synth_data(N, dim, seed);
    let mut stream = SdoStreamClust::new(config).unwrap();
    stream.learn_with_profile(&data, N, None).unwrap().1
}

fn push_repeats(
    rows: &mut Vec<Row>,
    kind: Kind,
    group: &'static str,
    k: usize,
    rate: f64,
    chunk: usize,
    dim: usize,
    x: usize,
    chi: f64,
    seed: u64,
) {
    for repeat in 0..REPEATS {
        let report = match kind {
            Kind::Stream => run_stream(k, x, dim, seed, rate, chunk),
            Kind::Clust => run_clust(k, x, dim, seed, rate, chunk, chi),
        };
        rows.push(Row {
            kind,
            group,
            k,
            rate,
            chunk,
            dim,
            x,
            chi,
            seed,
            repeat,
            report,
        });
    }
}

fn collect_matrix() -> Vec<Row> {
    let mut rows = Vec::new();

    // A — primary k × rate × seed (both crates)
    for kind in [Kind::Stream, Kind::Clust] {
        for &k in &KS {
            for &rate in &RATES {
                for &seed in &PRIMARY_SEEDS {
                    push_repeats(
                        &mut rows,
                        kind,
                        "k_rate",
                        k,
                        rate,
                        BASE_CHUNK,
                        BASE_DIM,
                        BASE_X,
                        BASE_CHI,
                        seed,
                    );
                }
            }
        }
    }

    // B — chunk scaling
    for kind in [Kind::Stream, Kind::Clust] {
        for &chunk in &CHUNK_SIZES {
            push_repeats(
                &mut rows,
                kind,
                "chunk",
                BASE_K,
                BASE_RATE,
                chunk,
                BASE_DIM,
                BASE_X,
                BASE_CHI,
                SECONDARY_SEED,
            );
        }
    }

    // C — relative chi (clust only)
    for &k in &KS {
        for &chi in &CHIS {
            push_repeats(
                &mut rows,
                Kind::Clust,
                "chi",
                k,
                BASE_RATE,
                BASE_CHUNK,
                BASE_DIM,
                BASE_X,
                chi,
                SECONDARY_SEED,
            );
        }
    }

    // D — dim
    for kind in [Kind::Stream, Kind::Clust] {
        for &dim in &DIMS_CHECK {
            push_repeats(
                &mut rows,
                kind,
                "dim",
                BASE_K,
                BASE_RATE,
                BASE_CHUNK,
                dim,
                BASE_X,
                BASE_CHI,
                SECONDARY_SEED,
            );
        }
    }

    // E — x
    for kind in [Kind::Stream, Kind::Clust] {
        for &x in &XS {
            push_repeats(
                &mut rows,
                kind,
                "x",
                BASE_K,
                BASE_RATE,
                BASE_CHUNK,
                BASE_DIM,
                x,
                BASE_CHI,
                SECONDARY_SEED,
            );
        }
    }

    rows
}

fn secs(d: Duration) -> f64 {
    d.as_secs_f64()
}

fn write_tsv(path: &PathBuf, rows: &[Row]) -> std::io::Result<()> {
    let mut out = String::from(
        "kind\tgroup\tk\trate\tchunk\tdim\tx\tchi\tseed\trepeat\ttotal_s\t\
         query_s\tdensity_s\tsample_s\tsort_s\trequery_s\tobserve_s\tpredict_s\tage_s\tclust_fit_s\t\
         query_calls\ttotal_query_calls\n",
    );
    for r in rows {
        let t = &r.report;
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{}\t{}\n",
            r.kind.as_str(),
            r.group,
            r.k,
            fmt_rate(r.rate),
            r.chunk,
            r.dim,
            r.x,
            fmt_chi(r.chi),
            r.seed,
            r.repeat,
            secs(t.total_duration()),
            secs(t.section(ProfileSection::Query).duration),
            secs(t.section(ProfileSection::Density).duration),
            secs(t.section(ProfileSection::Sample).duration),
            secs(t.section(ProfileSection::Sort).duration),
            secs(t.section(ProfileSection::Requery).duration),
            secs(t.section(ProfileSection::Observe).duration),
            secs(t.section(ProfileSection::Predict).duration),
            secs(t.section(ProfileSection::Age).duration),
            secs(t.section(ProfileSection::ClustFit).duration),
            t.section(ProfileSection::Query).query_calls,
            t.total_query_calls(),
        ));
    }
    fs::write(path, out)
}

fn write_md(path: &PathBuf, rows: &[Row]) -> std::io::Result<()> {
    let mut out = String::from(
        "# Phase profile\n\n\
         Instant wall-clock + M-Tree counters via `--features profile`.\n\n\
         - Unit timestamps (`times = None`) → `target_sampling_rate` ≈ sample fraction.\n\
         - IPW sampling on (library default).\n\
         - Primary `k_rate`: seeds {42,43,44} × 3 repeats; other groups: seed 42 × 3 repeats.\n\
         - Machine-readable: `phase_profile.tsv`.\n\n",
    );

    // Compact means for k_rate stream/clust at seed average
    out.push_str("## k_rate mean total seconds (over seeds×repeats)\n\n");
    out.push_str("| kind | k | rate | mean_total_s |\n|---|---:|---:|---:|\n");
    for kind in [Kind::Stream, Kind::Clust] {
        for &k in &KS {
            for &rate in &RATES {
                let mut sum = 0.0;
                let mut n = 0usize;
                for r in rows.iter().filter(|r| {
                    r.group == "k_rate"
                        && r.kind.as_str() == kind.as_str()
                        && r.k == k
                        && (r.rate - rate).abs() < 1e-12
                }) {
                    sum += secs(r.report.total_duration());
                    n += 1;
                }
                if n > 0 {
                    out.push_str(&format!(
                        "| {} | {} | {} | {:.3} |\n",
                        kind.as_str(),
                        k,
                        fmt_rate(rate),
                        sum / n as f64
                    ));
                }
            }
        }
    }
    out.push('\n');

    out.push_str("## chunk mean total seconds (seed 42)\n\n");
    out.push_str("| kind | chunk | mean_total_s |\n|---|---:|---:|\n");
    for kind in [Kind::Stream, Kind::Clust] {
        for &chunk in &CHUNK_SIZES {
            let mut sum = 0.0;
            let mut n = 0usize;
            for r in rows.iter().filter(|r| {
                r.group == "chunk" && r.kind.as_str() == kind.as_str() && r.chunk == chunk
            }) {
                sum += secs(r.report.total_duration());
                n += 1;
            }
            if n > 0 {
                out.push_str(&format!(
                    "| {} | {} | {:.3} |\n",
                    kind.as_str(),
                    chunk,
                    sum / n as f64
                ));
            }
        }
    }

    fs::write(path, out)
}

fn main() {
    eprintln!(
        "phase_profile: n={N} dim_base={BASE_DIM} chunk_base={BASE_CHUNK} repeats={REPEATS}"
    );
    let rows = collect_matrix();
    let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out");
    fs::create_dir_all(&out_dir).expect("create out/");
    let tsv = out_dir.join("phase_profile.tsv");
    let md = out_dir.join("phase_profile.md");
    write_tsv(&tsv, &rows).expect("write tsv");
    write_md(&md, &rows).expect("write md");
    eprintln!("wrote {} ({} rows)", tsv.display(), rows.len());
    eprintln!("wrote {}", md.display());
}
