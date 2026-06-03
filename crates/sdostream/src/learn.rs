use rand_chacha::ChaCha8Rng;

use crate::batch::RowFit;
use crate::config::{SdoStreamConfig, StreamBatchMode};
use crate::error::Result;
use crate::model::SdoStreamModel;
use crate::pipeline::{predict_chunk, process_row, sample_row, StreamSession};

pub(crate) fn learn_incremental(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
    times: &[f64],
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
    last_sampled: &mut bool,
) -> Vec<f64> {
    let mut scores = Vec::with_capacity(n_rows);
    for i in 0..n_rows {
        let start = i * n_cols;
        let row = &data[start..start + n_cols];
        let now = times[i];
        let (score, sampled) = process_row(model, config, row, now, false, rng, *session);
        *last_sampled = sampled;
        session.advance_after_row(now, sampled);
        scores.push(score);
    }
    scores
}

fn process_chunk(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    data: &[f64],
    n_cols: usize,
    row_indices: &[usize],
    times: &[f64],
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
    scores: &mut [f64],
    last_sampled: &mut bool,
) {
    if row_indices.is_empty() {
        return;
    }

    let predicts = predict_chunk(model, config, data, n_cols, row_indices, times, false);

    let mut fit_inputs = Vec::with_capacity(row_indices.len());
    for (idx, predict) in row_indices.iter().zip(predicts.iter()) {
        let i = *idx;
        let start = i * n_cols;
        let row = &data[start..start + n_cols];
        let now = times[i];
        scores[i] = predict.score;

        let sampled = sample_row(model, config, predict, row, now, rng, *session);
        *last_sampled = sampled;
        session.advance_after_row(now, sampled);
        fit_inputs.push(RowFit {
            time: now,
            nearest: predict.nearest.clone(),
        });
    }

    for fit in fit_inputs {
        model.apply_fit_nearest(&fit.nearest, fit.time);
    }
}

pub(crate) fn learn_parallel_chunks(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
    times: &[f64],
    chunk_size: usize,
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
    last_sampled: &mut bool,
) -> Vec<f64> {
    let mut scores = vec![0.0; n_rows];
    let mut row = 0usize;

    while row < n_rows {
        if model.is_empty() {
            let start = row * n_cols;
            let point = &data[start..start + n_cols];
            let now = times[row];
            let (score, sampled) = process_row(model, config, point, now, false, rng, *session);
            scores[row] = score;
            *last_sampled = sampled;
            session.advance_after_row(now, sampled);
            row += 1;
            continue;
        }

        let chunk_end = (row + chunk_size).min(n_rows);
        let indices: Vec<usize> = (row..chunk_end).collect();
        process_chunk(
            model,
            config,
            data,
            n_cols,
            &indices,
            times,
            rng,
            session,
            &mut scores,
            last_sampled,
        );
        row = chunk_end;
    }

    scores
}

pub(crate) fn learn_batch(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
    times: Option<&[f64]>,
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
    last_sampled: &mut bool,
) -> Result<Vec<f64>> {
    let times_vec: Vec<f64> = match times {
        Some(ts) => ts.to_vec(),
        None => (0..n_rows).map(|i| i as f64).collect(),
    };

    let scores = match config.batch_mode {
        StreamBatchMode::Incremental => learn_incremental(
            model,
            config,
            data,
            n_rows,
            n_cols,
            &times_vec,
            rng,
            session,
            last_sampled,
        ),
        StreamBatchMode::Parallel { chunk_size } => learn_parallel_chunks(
            model,
            config,
            data,
            n_rows,
            n_cols,
            &times_vec,
            chunk_size,
            rng,
            session,
            last_sampled,
        ),
    };

    Ok(scores)
}
