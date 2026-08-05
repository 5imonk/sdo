use std::time::Instant;

use rand_chacha::ChaCha8Rng;

use crate::batch::StepOutcome;
use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;
use crate::pipeline::{process_chunk, process_point, query_chunk, PhaseTimings, StreamSession};

pub(crate) fn learn_point(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
) -> StepOutcome {
    let (score, sampled) = process_point(model, config, point, now, false, rng, *session);
    session.advance_point(now);
    StepOutcome { score, sampled }
}

pub(crate) fn learn_chunk(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
    ts_data: &[f64],
    chunk_size: usize,
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
) -> Vec<StepOutcome> {
    learn_chunk_timed(
        model,
        config,
        data,
        n_rows,
        n_cols,
        ts_data,
        chunk_size,
        rng,
        session,
        None,
    )
}

/// Like [`learn_chunk`], optionally accumulating wall-clock phase timings.
pub(crate) fn learn_chunk_timed(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
    ts_data: &[f64],
    chunk_size: usize,
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
    mut timings: Option<&mut PhaseTimings>,
) -> Vec<StepOutcome> {
    let mut out: Vec<StepOutcome> = vec![
        StepOutcome {
            score: 0.0,
            sampled: false,
        };
        n_rows
    ];
    let mut row = 0usize;

    while row < n_rows {
        let chunk_end = (row + chunk_size).min(n_rows);
        let indices: Vec<usize> = (row..chunk_end).collect();
        if indices.is_empty() {
            break;
        }

        let t_query = timings.is_some().then(Instant::now);
        let queries = query_chunk(model, config, data, n_cols, &indices);
        if let (Some(t), Some(t0)) = (timings.as_deref_mut(), t_query) {
            t.query += t0.elapsed();
        }

        let t_rest = timings.is_some().then(Instant::now);
        let points: Vec<&[f64]> = indices
            .iter()
            .map(|&i| {
                let start = i * n_cols;
                &data[start..start + n_cols]
            })
            .collect();
        let timestamps: Vec<f64> = indices.iter().map(|&i| ts_data[i]).collect();
        if let (Some(t), Some(t0)) = (timings.as_deref_mut(), t_rest) {
            t.rest += t0.elapsed();
        }

        let batch = process_chunk(
            model,
            config,
            &points,
            &timestamps,
            Some(queries),
            false,
            rng,
            session.last_batch_end_time,
            timings.as_deref_mut(),
        );

        for (idx, (score, sampled)) in indices.iter().zip(batch.iter()) {
            out[*idx] = StepOutcome {
                score: *score,
                sampled: *sampled,
            };
        }

        if let Some(&last_i) = indices.last() {
            session.advance(ts_data[last_i], indices.len());
        }

        row = chunk_end;
    }
    out
}

#[cfg(test)]
mod phase_profile {
    use super::*;
    use crate::config::StreamBatchMode;
    use crate::pipeline::PhaseTimings;
    use crate::stream::SdoStream;
    use rand::Rng;
    use rand_chacha::rand_core::SeedableRng;
    use std::fs;
    use std::path::PathBuf;

    fn pct(part: std::time::Duration, total: std::time::Duration) -> f64 {
        if total.as_secs_f64() <= 0.0 {
            return 0.0;
        }
        100.0 * part.as_secs_f64() / total.as_secs_f64()
    }

    fn run_case(k: usize, dim: usize, n: usize, chunk_size: usize, repeats: usize) -> PhaseTimings {
        let config = SdoStreamConfig::new(k, 5, 0.1, 42, 10_000.0, dim)
            .with_batch_mode(StreamBatchMode::Parallel { chunk_size });
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let data: Vec<f64> = (0..n * dim).map(|_| rng.gen::<f64>()).collect();

        let mut acc = PhaseTimings::default();
        for _ in 0..repeats {
            let mut stream = SdoStream::new(config.clone()).unwrap();
            let (_, timings) = stream
                .learn_with_phase_timings(&data, n, None)
                .unwrap();
            acc.query += timings.query;
            acc.sort += timings.sort;
            acc.fit += timings.fit;
            acc.rest += timings.rest;
        }
        acc
    }

    fn format_report(k: usize, dim: usize, t: &PhaseTimings) -> String {
        let total = t.total();
        format!(
            "k={k} dim={dim} chunk_size=512 n=10000 (wall-clock phase timers; release recommended)\n\
             query: {:.3}s ({:.1}%)\n\
             fit:   {:.3}s ({:.1}%)\n\
             sort:  {:.3}s ({:.1}%)\n\
             rest:  {:.3}s ({:.1}%)\n\
             total: {:.3}s\n\
             dominant: {}\n",
            t.query.as_secs_f64(),
            pct(t.query, total),
            t.fit.as_secs_f64(),
            pct(t.fit, total),
            t.sort.as_secs_f64(),
            pct(t.sort, total),
            t.rest.as_secs_f64(),
            pct(t.rest, total),
            total.as_secs_f64(),
            {
                let mut parts = [
                    ("Query", t.query),
                    ("Fit", t.fit),
                    ("Sort", t.sort),
                    ("Rest", t.rest),
                ];
                parts.sort_by(|a, b| b.1.cmp(&a.1));
                parts[0].0
            }
        )
    }

    /// Profiles Query vs Fit vs Sort for learn_parallel (same params as Criterion bench).
    ///
    /// `perf` / `cargo flamegraph` need CAP_PERFMON; this is the fallback attribution.
    #[test]
    fn profile_learn_parallel_phases() {
        let repeats = 3usize;
        let mut report = String::from(
            "# learn_parallel phase profile\n\
             # Method: Instant wall-clock around query_chunk / observers_worst_first / update_observations\n\
             # (cargo flamegraph blocked: kernel.perf_event_paranoid=4, no passwordless sudo)\n\n",
        );

        for &(k, dim) in &[(50usize, 32usize), (200, 32)] {
            let t = run_case(k, dim, 10_000, 512, repeats);
            let block = format_report(k, dim, &t);
            println!("{block}");
            report.push_str(&block);
            report.push('\n');
        }

        let out = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("benches/phase_profile_learn_parallel.txt");
        fs::write(&out, &report).expect("write phase profile report");
        println!("wrote {}", out.display());
    }
}
