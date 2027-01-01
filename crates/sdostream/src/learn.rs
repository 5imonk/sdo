// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use rand_chacha::ChaCha8Rng;
#[cfg(feature = "profile")]
use sdo::ProfileReport;

use crate::batch::StepOutcome;
use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;
use crate::pipeline::{process, process_point, StreamSession};

/// Learn one point (fit + predict), advancing the session.
pub fn learn_point(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
) -> StepOutcome {
    let (scores, sampled) = process_point(model, config, point, now, false, rng, *session);
    session.advance_point(now);
    StepOutcome { scores, sampled }
}

/// Learn a row-major batch in chunks.
///
/// With `--features profile`, optionally accumulate a [`ProfileReport`].
#[allow(clippy::too_many_arguments)]
pub fn learn(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    points: &[f64],
    n_rows: usize,
    n_cols: usize,
    timestamps: &[f64],
    chunk_size: usize,
    rng: &mut ChaCha8Rng,
    session: &mut StreamSession,
    #[cfg(feature = "profile")] mut report: Option<&mut ProfileReport>,
) -> Vec<StepOutcome> {
    let mut out: Vec<StepOutcome> = vec![
        StepOutcome {
            scores: crate::search::OutlierScores::EMPTY,
            sampled: false,
        };
        n_rows
    ];
    let mut rows: Vec<&[f64]> = Vec::with_capacity(chunk_size.min(n_rows));
    let mut row = 0usize;

    while row < n_rows {
        let chunk_end = (row + chunk_size).min(n_rows);
        if row >= chunk_end {
            break;
        }

        rows.clear();
        rows.extend((row..chunk_end).map(|i| {
            let start = i * n_cols;
            &points[start..start + n_cols]
        }));
        let ts = &timestamps[row..chunk_end];

        let batch = process(
            model,
            config,
            &rows,
            ts,
            false,
            rng,
            session.last_batch_end_time,
            #[cfg(feature = "profile")]
            report.as_deref_mut(),
        );

        for (i, (scores, sampled)) in (row..chunk_end).zip(batch.iter()) {
            out[i] = StepOutcome {
                scores: *scores,
                sampled: *sampled,
            };
        }

        session.advance(timestamps[chunk_end - 1], chunk_end - row);
        row = chunk_end;
    }
    out
}
