use rand_chacha::ChaCha8Rng;
#[cfg(feature = "profile")]
use sdo::ProfileReport;

use crate::batch::ClustStepOutcome;
use crate::config::SdoStreamClustConfig;
use crate::model::SdoStreamClustModel;
use crate::pipeline::{process, process_point, StreamSession};

/// Learn one point (fit + predict + stub label), advancing the session.
pub fn learn_point(
    model: &mut SdoStreamClustModel,
    config: &SdoStreamClustConfig,
    point: &[f64],
    now: f64,
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
) -> ClustStepOutcome {
    let (score, sampled, label) = process_point(model, config, point, now, false, rng, *session);
    session.advance_point(now);
    ClustStepOutcome {
        score,
        sampled,
        label,
    }
}

/// Learn a row-major batch in chunks.
///
/// With `--features profile`, optionally accumulate a [`ProfileReport`].
pub fn learn(
    model: &mut SdoStreamClustModel,
    config: &SdoStreamClustConfig,
    points: &[f64],
    n_rows: usize,
    n_cols: usize,
    timestamps: &[f64],
    chunk_size: usize,
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
    #[cfg(feature = "profile")] mut report: Option<&mut ProfileReport>,
) -> Vec<ClustStepOutcome> {
    let mut out: Vec<ClustStepOutcome> = vec![
        ClustStepOutcome {
            score: 0.0,
            sampled: false,
            label: crate::batch::UNASSIGNED_LABEL,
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

        let rows: Vec<&[f64]> = indices
            .iter()
            .map(|&i| {
                let start = i * n_cols;
                &points[start..start + n_cols]
            })
            .collect();
        let ts: Vec<f64> = indices.iter().map(|&i| timestamps[i]).collect();

        let batch = process(
            model,
            config,
            &rows,
            &ts,
            false,
            rng,
            session.last_batch_end_time,
            #[cfg(feature = "profile")]
            report.as_deref_mut(),
        );

        for (idx, (score, sampled, label)) in indices.iter().zip(batch.iter()) {
            out[*idx] = ClustStepOutcome {
                score: *score,
                sampled: *sampled,
                label: *label,
            };
        }

        if let Some(&last_i) = indices.last() {
            session.advance(timestamps[last_i], indices.len());
        }

        row = chunk_end;
    }
    out
}

#[cfg(all(test, feature = "profile"))]
mod phase_profile {
    use super::*;
    use crate::stream::SdoStreamClust;
    use rand::Rng;
    use rand_chacha::rand_core::SeedableRng;
    use sdo::{ProfileReport, ProfileSection};
    use sdostream::StreamBatchMode;
    use std::fs;
    use std::path::PathBuf;

    fn run_case(
        k: usize,
        dim: usize,
        n: usize,
        chunk_size: usize,
        repeats: usize,
    ) -> ProfileReport {
        // Disable complementarity IPW so density refresh does not dominate the profile.
        let config = SdoStreamClustConfig::new(k, 5, 0.1, 42, 10_000.0, dim, 3.0, 0.5)
            .with_batch_mode(StreamBatchMode::Parallel { chunk_size })
            .with_importance_weighted_sampling(false);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let data: Vec<f64> = (0..n * dim).map(|_| rng.gen::<f64>()).collect();

        let mut acc = ProfileReport::default();
        for _ in 0..repeats {
            let mut stream = SdoStreamClust::new(config.clone()).unwrap();
            let (_, report) = stream.learn_with_profile(&data, n, None).unwrap();
            acc.merge(&report);
        }
        acc
    }

    fn format_block(k: usize, dim: usize, chunk_size: usize, t: &ProfileReport) -> String {
        format!(
            "k={k} dim={dim} chunk_size={chunk_size} n=10000 (profile feature; release recommended)\n\
             {}\n",
            t.format_report().trim_end()
        )
    }

    /// Profiles pipeline + ClustFit for parallel learn (sdostream-clust counterpart).
    #[test]
    fn profile_learn_parallel_phases() {
        let repeats = 3usize;
        let mut report = String::from(
            "# learn_parallel phase profile (sdostream-clust)\n\
             # Method: Instant wall-clock + M-Tree query/visit counters per ProfileSection\n\
             # cargo test -p sdostream-clust --features profile --release profile_learn_parallel_phases -- --nocapture\n\n",
        );

        let chunk_size = 128usize;
        for &(k, dim) in &[(50usize, 32usize), (200, 32)] {
            let t = run_case(k, dim, 10_000, chunk_size, repeats);
            let block = format_block(k, dim, chunk_size, &t);
            println!("{block}");
            report.push_str(&block);
            report.push('\n');

            assert!(
                t.section(ProfileSection::Query).query_calls > 0,
                "expected Query section to record M-Tree calls"
            );
            assert!(
                !t.section(ProfileSection::ClustFit).duration.is_zero()
                    || t.section(ProfileSection::ClustFit).query_calls > 0,
                "expected ClustFit section to record time or M-Tree calls"
            );
        }

        let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("benches");
        fs::create_dir_all(&out_dir).expect("create benches dir");
        let out = out_dir.join("phase_profile_learn_parallel.txt");
        fs::write(&out, &report).expect("write phase profile report");
        println!("wrote {}", out.display());
    }
}
