use rand_chacha::ChaCha8Rng;

use crate::batch::ClustStepOutcome;
use crate::config::SdoStreamClustConfig;
use crate::model::SdoStreamClustModel;
use crate::pipeline::{process, process_point, PhaseTimings, StreamSession};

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

/// Learn a row-major batch in chunks, optionally accumulating wall-clock phase timings.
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
    mut timings: Option<&mut PhaseTimings>,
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
            timings.as_deref_mut(),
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
