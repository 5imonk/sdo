// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;
#[cfg(feature = "profile")]
use sdo::ProfileReport;
use sdostream::{query_and_score, score_chunk, ObserverIndex, StreamBatchMode};

use crate::batch::ClustStepOutcome;
use crate::config::SdoStreamClustConfig;
use crate::error::{Result, SdoStreamClustError};
use crate::learn::{learn, learn_point};
use crate::model::{ObserverScatterPoint, SdoStreamClustModel};
use crate::pipeline::{process_point, StreamSession};

/// Compact observer snapshots for scatter viz.
///
/// Incremental mode stores one frame per row. Parallel mode stores one frame
/// per chunk; [`Self::frame_of_row`] maps each stream row onto that frame.
#[derive(Debug, Clone, PartialEq)]
pub struct ObserverScatterTrace {
    /// One snapshot per model update.
    pub frames: Vec<Vec<ObserverScatterPoint>>,
    /// Frame index for each stream row (`frames[frame_of_row[i]]`).
    pub frame_of_row: Vec<usize>,
}

/// Streaming SDOclust detector (cutoffs layer on SDOstream).
pub struct SdoStreamClust {
    model: SdoStreamClustModel,
    config: SdoStreamClustConfig,
    rng: ChaCha8Rng,
    session: StreamSession,
}

impl SdoStreamClust {
    pub fn new(config: SdoStreamClustConfig) -> Result<Self> {
        config.validate()?;
        let seed = config.stream.seed();
        let t0 = config.stream.initial.t0;
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let model = SdoStreamClustModel::from_initial(&config, &mut rng)?;
        Ok(Self {
            model,
            config,
            rng,
            session: StreamSession {
                last_index: 0,
                last_batch_end_time: t0,
            },
        })
    }

    pub fn config(&self) -> &SdoStreamClustConfig {
        &self.config
    }

    pub fn model(&self) -> &SdoStreamClustModel {
        &self.model
    }

    pub fn model_mut(&mut self) -> &mut SdoStreamClustModel {
        &mut self.model
    }

    pub fn observer_count(&self) -> usize {
        self.model.stream().len()
    }

    pub fn data_points_processed(&self) -> i64 {
        self.session.last_index
    }

    fn validate_point(&self, point: &[f64]) -> Result<()> {
        let expected = self.config.stream.n_features();
        if point.len() != expected {
            return Err(SdoStreamClustError::Stream(
                sdostream::SdoStreamError::DimensionMismatch {
                    got: point.len(),
                    expected,
                },
            ));
        }
        Ok(())
    }

    fn step(&mut self, point: &[f64], now: f64, fit_only: bool) -> Result<ClustStepOutcome> {
        self.validate_point(point)?;
        let (scores, sampled, label) = process_point(
            &mut self.model,
            &self.config,
            point,
            now,
            fit_only,
            &mut self.rng,
            self.session,
        );
        self.session.advance_point(now);
        Ok(ClustStepOutcome {
            scores,
            sampled,
            label,
        })
    }

    pub fn fit_predict(&mut self, point: &[f64], time: f64) -> Result<ClustStepOutcome> {
        self.step(point, time, false)
    }

    pub fn fit(&mut self, point: &[f64], time: f64) -> Result<bool> {
        Ok(self.step(point, time, true)?.sampled)
    }

    pub fn learn(
        &mut self,
        data: &[f64],
        n_rows: usize,
        times: Option<&[f64]>,
    ) -> Result<Vec<ClustStepOutcome>> {
        if n_rows == 0 {
            return Ok(Vec::new());
        }
        let n_cols = data.len() / n_rows;
        let n_features = self.config.stream.n_features();
        if n_cols != n_features {
            return Err(SdoStreamClustError::Stream(
                sdostream::SdoStreamError::DimensionMismatch {
                    got: n_cols,
                    expected: n_features,
                },
            ));
        }
        if data.len() != n_rows * n_features {
            return Err(SdoStreamClustError::Stream(
                sdostream::SdoStreamError::InvalidShape {
                    len: data.len(),
                    rows: n_rows,
                    cols: n_features,
                },
            ));
        }
        if let Some(ts) = times {
            if ts.len() != n_rows {
                return Err(SdoStreamClustError::Stream(
                    sdostream::SdoStreamError::TimesLengthMismatch {
                        got: ts.len(),
                        rows: n_rows,
                    },
                ));
            }
        }

        let times_vec: Vec<f64> = match times {
            Some(ts) => ts.to_vec(),
            None => (0..n_rows).map(|i| i as f64).collect(),
        };

        let outcomes = match self.config.stream.batch_mode {
            StreamBatchMode::Incremental => {
                let mut outcomes = Vec::with_capacity(n_rows);
                for i in 0..n_rows {
                    let start = i * n_features;
                    let row = &data[start..start + n_features];
                    outcomes.push(learn_point(
                        &mut self.model,
                        &self.config,
                        row,
                        times_vec[i],
                        &mut self.rng,
                        &mut self.session,
                    ));
                }
                outcomes
            }
            StreamBatchMode::Parallel { chunk_size } => learn(
                &mut self.model,
                &self.config,
                data,
                n_rows,
                n_features,
                &times_vec,
                chunk_size,
                &mut self.rng,
                &mut self.session,
                #[cfg(feature = "profile")]
                None,
            ),
        };
        Ok(outcomes)
    }

    /// Like [`learn`], but accumulates wall-clock time, M-Tree query counts, and visit stats.
    ///
    /// Requires `--features profile`.
    #[cfg(feature = "profile")]
    pub fn learn_with_profile(
        &mut self,
        data: &[f64],
        n_rows: usize,
        times: Option<&[f64]>,
    ) -> Result<(Vec<ClustStepOutcome>, ProfileReport)> {
        if n_rows == 0 {
            return Ok((Vec::new(), ProfileReport::default()));
        }
        let n_cols = data.len() / n_rows;
        let n_features = self.config.stream.n_features();
        if n_cols != n_features {
            return Err(SdoStreamClustError::Stream(
                sdostream::SdoStreamError::DimensionMismatch {
                    got: n_cols,
                    expected: n_features,
                },
            ));
        }
        if data.len() != n_rows * n_features {
            return Err(SdoStreamClustError::Stream(
                sdostream::SdoStreamError::InvalidShape {
                    len: data.len(),
                    rows: n_rows,
                    cols: n_features,
                },
            ));
        }
        if let Some(ts) = times {
            if ts.len() != n_rows {
                return Err(SdoStreamClustError::Stream(
                    sdostream::SdoStreamError::TimesLengthMismatch {
                        got: ts.len(),
                        rows: n_rows,
                    },
                ));
            }
        }

        let times_vec: Vec<f64> = match times {
            Some(ts) => ts.to_vec(),
            None => (0..n_rows).map(|i| i as f64).collect(),
        };

        let mut report = ProfileReport::default();
        let outcomes = match self.config.stream.batch_mode {
            StreamBatchMode::Incremental => {
                let mut outcomes = Vec::with_capacity(n_rows);
                for i in 0..n_rows {
                    let start = i * n_features;
                    let row = &data[start..start + n_features];
                    outcomes.push(learn_point(
                        &mut self.model,
                        &self.config,
                        row,
                        times_vec[i],
                        &mut self.rng,
                        &mut self.session,
                    ));
                }
                outcomes
            }
            StreamBatchMode::Parallel { chunk_size } => learn(
                &mut self.model,
                &self.config,
                data,
                n_rows,
                n_features,
                &times_vec,
                chunk_size,
                &mut self.rng,
                &mut self.session,
                Some(&mut report),
            ),
        };
        Ok((outcomes, report))
    }

    /// Like [`Self::learn`], plus observer snapshots for scatter viz.
    ///
    /// Incremental mode records one frame per row. Parallel chunks share one
    /// snapshot; [`ObserverScatterTrace::frame_of_row`] maps each row to it.
    pub fn learn_with_observer_scatter(
        &mut self,
        data: &[f64],
        n_rows: usize,
        times: Option<&[f64]>,
    ) -> Result<(Vec<ClustStepOutcome>, ObserverScatterTrace)> {
        if n_rows == 0 {
            return Ok((
                Vec::new(),
                ObserverScatterTrace {
                    frames: Vec::new(),
                    frame_of_row: Vec::new(),
                },
            ));
        }
        let n_cols = data.len() / n_rows;
        let n_features = self.config.stream.n_features();
        if n_cols != n_features {
            return Err(SdoStreamClustError::Stream(
                sdostream::SdoStreamError::DimensionMismatch {
                    got: n_cols,
                    expected: n_features,
                },
            ));
        }
        if data.len() != n_rows * n_features {
            return Err(SdoStreamClustError::Stream(
                sdostream::SdoStreamError::InvalidShape {
                    len: data.len(),
                    rows: n_rows,
                    cols: n_features,
                },
            ));
        }
        if let Some(ts) = times {
            if ts.len() != n_rows {
                return Err(SdoStreamClustError::Stream(
                    sdostream::SdoStreamError::TimesLengthMismatch {
                        got: ts.len(),
                        rows: n_rows,
                    },
                ));
            }
        }

        let times_vec: Vec<f64> = match times {
            Some(ts) => ts.to_vec(),
            None => (0..n_rows).map(|i| i as f64).collect(),
        };

        let mut frames = Vec::new();
        let mut frame_of_row = vec![0usize; n_rows];
        let (neutral_ratio, max_weight, agg) = self.config.stream.resolved_observe_curve();
        let snap = |model: &SdoStreamClustModel, now: f64| {
            model.observer_scatter_snapshot(now, neutral_ratio, max_weight, agg)
        };

        let outcomes = match self.config.stream.batch_mode {
            StreamBatchMode::Incremental => {
                let mut outcomes = Vec::with_capacity(n_rows);
                for i in 0..n_rows {
                    let start = i * n_features;
                    let row = &data[start..start + n_features];
                    outcomes.push(learn_point(
                        &mut self.model,
                        &self.config,
                        row,
                        times_vec[i],
                        &mut self.rng,
                        &mut self.session,
                    ));
                    frame_of_row[i] = frames.len();
                    frames.push(snap(&self.model, times_vec[i]));
                }
                outcomes
            }
            StreamBatchMode::Parallel { chunk_size } => {
                let mut outcomes = vec![
                    ClustStepOutcome {
                        scores: sdostream::OutlierScores::EMPTY,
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
                            let start = i * n_features;
                            &data[start..start + n_features]
                        })
                        .collect();
                    let ts: Vec<f64> = indices.iter().map(|&i| times_vec[i]).collect();
                    let batch = crate::pipeline::process(
                        &mut self.model,
                        &self.config,
                        &rows,
                        &ts,
                        false,
                        &mut self.rng,
                        self.session.last_batch_end_time,
                        #[cfg(feature = "profile")]
                        None,
                    );
                    for (idx, (scores, sampled, label)) in indices.iter().zip(batch.iter()) {
                        outcomes[*idx] = ClustStepOutcome {
                            scores: *scores,
                            sampled: *sampled,
                            label: *label,
                        };
                    }
                    let batch_now = indices
                        .last()
                        .map(|&i| times_vec[i])
                        .unwrap_or(self.session.last_batch_end_time);
                    if let Some(&last_i) = indices.last() {
                        self.session.advance(times_vec[last_i], indices.len());
                    }
                    let frame_idx = frames.len();
                    frames.push(snap(&self.model, batch_now));
                    for &i in &indices {
                        frame_of_row[i] = frame_idx;
                    }
                    row = chunk_end;
                }
                outcomes
            }
        };
        Ok((
            outcomes,
            ObserverScatterTrace {
                frames,
                frame_of_row,
            },
        ))
    }

    pub fn predict(&mut self, point: &[f64]) -> Result<sdostream::OutlierScores> {
        self.validate_point(point)?;
        self.model.stream.fit(self.session.last_batch_end_time);
        if self.config.needs_relative_score() {
            self.model.stream_mut().ensure_active_outlier_cutoffs();
        }
        let mode = self.config.stream.outlier_score_mode;
        Ok(query_and_score(&self.model.stream, point).masked(mode))
    }

    pub fn score(&mut self, data: &[f64], n_rows: usize) -> Result<Vec<sdostream::OutlierScores>> {
        if n_rows == 0 {
            return Ok(Vec::new());
        }
        let n_cols = data.len() / n_rows;
        let n_features = self.config.stream.n_features();
        if n_cols != n_features {
            return Err(SdoStreamClustError::Stream(
                sdostream::SdoStreamError::DimensionMismatch {
                    got: n_cols,
                    expected: n_features,
                },
            ));
        }
        if data.len() != n_rows * n_features {
            return Err(SdoStreamClustError::Stream(
                sdostream::SdoStreamError::InvalidShape {
                    len: data.len(),
                    rows: n_rows,
                    cols: n_features,
                },
            ));
        }
        Ok(score_chunk(
            &mut self.model.stream,
            data,
            n_rows,
            n_cols,
            self.session.last_batch_end_time,
        ))
    }

    pub fn graph_cutoff(&mut self, obs: ObserverIndex) -> Option<f64> {
        self.model
            .graph_cutoff(obs, self.session.last_batch_end_time)
    }

    pub fn final_cutoff(&mut self, obs: ObserverIndex) -> Option<f64> {
        self.model
            .final_cutoff(obs, self.session.last_batch_end_time)
    }

    /// Observer connected components from the last cluster refresh.
    pub fn clusters(&self) -> &[Vec<ObserverIndex>] {
        self.model.clusters()
    }

    /// Semantic labels parallel to [`Self::clusters`].
    pub fn cluster_labels(&self) -> &[i64] {
        self.model.cluster_labels()
    }

    /// Semantic cluster label of an observer after the last refresh, if assigned.
    pub fn cluster_of(&self, obs: ObserverIndex) -> Option<i64> {
        self.model.cluster_of(obs)
    }
}
