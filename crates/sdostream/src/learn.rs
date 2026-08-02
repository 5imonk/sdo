use rand_chacha::ChaCha8Rng;

use crate::batch::StepOutcome;
use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;
use crate::pipeline::{process_chunk, process_point, query_chunk, StreamSession};

pub(crate) fn learn_point(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
    times: &[f64],
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
) -> Vec<StepOutcome> {
    let mut outcomes = Vec::with_capacity(n_rows);
    for i in 0..n_rows {
        let start = i * n_cols;
        let row = &data[start..start + n_cols];
        let now = times[i];
        let (score, sampled) = process_point(model, config, row, now, false, rng, *session);
        session.advance_point(now);
        outcomes.push(StepOutcome { score, sampled });
    }
    outcomes
}

pub(crate) fn learn_chunk(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
    times: &[f64],
    chunk_size: usize,
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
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

        let queries = query_chunk(model, config, data, n_cols, &indices);
        let points: Vec<&[f64]> = indices
            .iter()
            .map(|&i| {
                let start = i * n_cols;
                &data[start..start + n_cols]
            })
            .collect();
        let row_times: Vec<f64> = indices.iter().map(|&i| times[i]).collect();

        let batch = process_chunk(
            model,
            config,
            &points,
            &row_times,
            Some(queries),
            false,
            rng,
            &row_times,
        );

        for (idx, (score, sampled)) in indices.iter().zip(batch.iter()) {
            out[*idx] = StepOutcome {
                score: *score,
                sampled: *sampled,
            };
        }

        if let Some(&last_i) = indices.last() {
            session.advance(times[last_i], indices.len());
        }

        row = chunk_end;
    }
    out
}
