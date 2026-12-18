//! Instant wall-clock phase profile for parallel `learn`.
//!
//! mtree 2.1 graph maintenance is inside sample/replace and density; there is no
//! separate RkNN profile section. See `rknn_report` for that split.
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
    let mut config = SdoStreamClustConfig::new(k, x, RHO, seed, T, dim, chi, BASE_ZETA);
    config.stream = config
        .stream
        .with_target_sampling_rate(rate)
        .with_batch_mode(StreamBatchMode::Parallel { chunk_size: chunk });
    config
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

fn total_routing(t: &ProfileReport) -> u64 {
    t.sections.iter().map(|s| s.routing_nodes).sum()
}

fn total_leaves(t: &ProfileReport) -> u64 {
    t.sections.iter().map(|s| s.leaves).sum()
}

fn write_tsv(path: &PathBuf, rows: &[Row]) -> std::io::Result<()> {
    let mut out = String::from(
        "kind\tgroup\tk\trate\tchunk\tdim\tx\tchi\tseed\trepeat\ttotal_s\t\
         query_s\tdensity_s\tsample_s\tsort_s\trequery_s\tobserve_s\tpredict_s\tage_s\tclust_fit_s\t\
         query_calls\ttotal_query_calls\ttotal_routing\ttotal_leaves\n",
    );
    for r in rows {
        let t = &r.report;
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{}\t{}\t{}\t{}\n",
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
            total_routing(t),
            total_leaves(t),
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
    out.push('\n');

    // Phase shares + M-Tree visits for primary stream/clust at rate=0.2
    out.push_str("## k_rate phase shares + visits (rate=0.2, mean over seeds×repeats)\n\n");
    out.push_str(
        "| kind | k | total_s | query% | density% | sample% | sort% | requery% | observe% | predict% | age% | clust_fit% | q+req% | queries | routing | leaves |\n\
         |---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    let sections = [
        ProfileSection::Query,
        ProfileSection::Density,
        ProfileSection::Sample,
        ProfileSection::Sort,
        ProfileSection::Requery,
        ProfileSection::Observe,
        ProfileSection::Predict,
        ProfileSection::Age,
        ProfileSection::ClustFit,
    ];
    for kind in [Kind::Stream, Kind::Clust] {
        for &k in &KS {
            let sel: Vec<&Row> = rows
                .iter()
                .filter(|r| {
                    r.group == "k_rate"
                        && r.kind.as_str() == kind.as_str()
                        && r.k == k
                        && (r.rate - 0.2).abs() < 1e-12
                })
                .collect();
            if sel.is_empty() {
                continue;
            }
            let n = sel.len() as f64;
            let mean_total: f64 = sel.iter().map(|r| secs(r.report.total_duration())).sum::<f64>() / n;
            let mut pcts = [0.0f64; 9];
            for (i, &sec) in sections.iter().enumerate() {
                let mean_sec: f64 = sel
                    .iter()
                    .map(|r| secs(r.report.section(sec).duration))
                    .sum::<f64>()
                    / n;
                pcts[i] = if mean_total > 0.0 {
                    100.0 * mean_sec / mean_total
                } else {
                    0.0
                };
            }
            let mean_q: f64 = sel.iter().map(|r| r.report.total_query_calls() as f64).sum::<f64>() / n;
            let mean_r: f64 = sel.iter().map(|r| total_routing(&r.report) as f64).sum::<f64>() / n;
            let mean_l: f64 = sel.iter().map(|r| total_leaves(&r.report) as f64).sum::<f64>() / n;
            out.push_str(&format!(
                "| {} | {} | {:.3} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.0} | {:.0} | {:.0} |\n",
                kind.as_str(),
                k,
                mean_total,
                pcts[0],
                pcts[1],
                pcts[2],
                pcts[3],
                pcts[4],
                pcts[5],
                pcts[6],
                pcts[7],
                pcts[8],
                pcts[0] + pcts[4],
                mean_q,
                mean_r,
                mean_l,
            ));
        }
    }
    out.push('\n');

    out.push_str("## dim / x / chi mean total seconds (seed 42)\n\n");
    out.push_str("| kind | group | param | mean_total_s |\n|---|---|---|---:|\n");
    for kind in [Kind::Stream, Kind::Clust] {
        for &dim in &DIMS_CHECK {
            let mut sum = 0.0;
            let mut n = 0usize;
            for r in rows.iter().filter(|r| {
                r.group == "dim" && r.kind.as_str() == kind.as_str() && r.dim == dim
            }) {
                sum += secs(r.report.total_duration());
                n += 1;
            }
            if n > 0 {
                out.push_str(&format!(
                    "| {} | dim | {} | {:.3} |\n",
                    kind.as_str(),
                    dim,
                    sum / n as f64
                ));
            }
        }
        for &x in &XS {
            let mut sum = 0.0;
            let mut n = 0usize;
            for r in rows.iter().filter(|r| {
                r.group == "x" && r.kind.as_str() == kind.as_str() && r.x == x
            }) {
                sum += secs(r.report.total_duration());
                n += 1;
            }
            if n > 0 {
                out.push_str(&format!(
                    "| {} | x | {} | {:.3} |\n",
                    kind.as_str(),
                    x,
                    sum / n as f64
                ));
            }
        }
    }
    for &k in &KS {
        for &chi in &CHIS {
            let mut sum = 0.0;
            let mut n = 0usize;
            for r in rows.iter().filter(|r| {
                r.group == "chi"
                    && r.kind.as_str() == Kind::Clust.as_str()
                    && r.k == k
                    && (r.chi - chi).abs() < 1e-12
            }) {
                sum += secs(r.report.total_duration());
                n += 1;
            }
            if n > 0 {
                out.push_str(&format!(
                    "| {} | chi | k{} χ{} | {:.3} |\n",
                    Kind::Clust.as_str(),
                    k,
                    fmt_chi(chi),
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
