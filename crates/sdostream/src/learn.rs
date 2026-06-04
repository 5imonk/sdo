use rand_chacha::ChaCha8Rng;

use crate::config::{SdoStreamConfig, StreamBatchMode};
use crate::error::Result;
use crate::model::SdoStreamModel;
use crate::pipeline::{process_batch, query_chunk, StreamSession};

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
        let batch_times = [session.last_batch_end_time, now];
        let outcomes = process_batch(
            model,
            config,
            &[row],
            &[now],
            None,
            false,
            rng,
            &batch_times,
        );
        let (score, sampled) = outcomes.into_iter().next().unwrap_or((0.0, false));
        *last_sampled = sampled;
        session.advance_after_row(now);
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

    let queries = query_chunk(model, config, data, n_cols, row_indices);
    let chunk_times: Vec<f64> = row_indices.iter().map(|&i| times[i]).collect();

    let points: Vec<&[f64]> = row_indices
        .iter()
        .map(|&i| {
            let start = i * n_cols;
            &data[start..start + n_cols]
        })
        .collect();
    let row_times: Vec<f64> = row_indices.iter().map(|&i| times[i]).collect();

    let outcomes = process_batch(
        model,
        config,
        &points,
        &row_times,
        Some(queries),
        false,
        rng,
        &chunk_times,
    );

    for (idx, (score, sampled)) in row_indices.iter().zip(outcomes.iter()) {
        scores[*idx] = *score;
        *last_sampled = *sampled;
    }

    if let Some(&last_i) = row_indices.last() {
        session.advance_after_batch(times[last_i], row_indices.len());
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
