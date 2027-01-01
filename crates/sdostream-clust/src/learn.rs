// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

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
    let (scores, sampled, label) = process_point(model, config, point, now, false, rng, *session);
    session.advance_point(now);
    ClustStepOutcome {
        scores,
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
            scores: sdostream::OutlierScores::EMPTY,
            sampled: false,
            label: crate::batch::UNASSIGNED_LABEL,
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

        for (i, (scores, sampled, label)) in (row..chunk_end).zip(batch.iter()) {
            out[i] = ClustStepOutcome {
                scores: *scores,
                sampled: *sampled,
                label: *label,
            };
        }

        session.advance(timestamps[chunk_end - 1], chunk_end - row);
        row = chunk_end;
    }
    out
}
