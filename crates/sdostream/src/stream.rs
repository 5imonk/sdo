// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;
#[cfg(feature = "profile")]
use sdo::ProfileReport;

use crate::batch::StepOutcome;
use crate::config::SdoStreamConfig;
use crate::error::{Result, SdoStreamError};
use crate::learn::{learn, learn_point};
use crate::model::SdoStreamModel;
use crate::pipeline::{process_point, StreamSession};
use crate::search::{query_and_score, score_chunk};
use crate::StreamBatchMode;

/// Streaming SDO outlier detector (dSalmon `SDOstream`).
pub struct SdoStream {
    pub(crate) model: SdoStreamModel,
    config: SdoStreamConfig,
    rng: ChaCha8Rng,
    session: StreamSession,
}

impl SdoStream {
    pub fn new(config: SdoStreamConfig) -> Result<Self> {
        let seed = config.seed();
        let t0 = config.initial.t0;
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng)?;
        if config.uses_relative_outlier() {
            model.set_cutoff_config(config.density_cutoff_config());
        }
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

    pub fn config(&self) -> &SdoStreamConfig {
        &self.config
    }

    pub fn observer_count(&self) -> usize {
        self.model.len()
    }

    /// Read-only access to the underlying model (e.g. batch predict helpers).
    pub fn stream_model(&self) -> &SdoStreamModel {
        &self.model
    }

    pub fn data_points_processed(&self) -> i64 {
        self.session.last_index
    }

    fn validate_point(&self, point: &[f64]) -> Result<()> {
        if point.len() != self.config.n_features() {
            return Err(SdoStreamError::DimensionMismatch {
                got: point.len(),
                expected: self.config.n_features(),
            });
        }
        Ok(())
    }

    fn step(&mut self, point: &[f64], now: f64, fit_only: bool) -> Result<StepOutcome> {
        self.validate_point(point)?;

        let (scores, sampled) = process_point(
            &mut self.model,
            &self.config,
            point,
            now,
            fit_only,
            &mut self.rng,
            self.session,
        );

        self.session.advance_point(now);
        Ok(StepOutcome { scores, sampled })
    }

    /// Update the model and return the score for a single point.
    pub fn fit_predict(&mut self, point: &[f64], time: f64) -> Result<StepOutcome> {
        self.step(point, time, false)
    }

    /// Update the model without using the score; returns whether sampling replaced an observer.
    pub fn fit(&mut self, point: &[f64], time: f64) -> Result<bool> {
        Ok(self.step(point, time, true)?.sampled)
    }

    pub fn learn(
        &mut self,
        data: &[f64],
        n_rows: usize,
        times: Option<&[f64]>,
    ) -> Result<Vec<StepOutcome>> {
        if n_rows == 0 {
            return Ok(Vec::new());
        }
        let n_cols = data.len() / n_rows;
        if n_cols != self.config.n_features() {
            return Err(SdoStreamError::DimensionMismatch {
                got: n_cols,
                expected: self.config.n_features(),
            });
        }
        if data.len() != n_rows * self.config.n_features() {
            return Err(SdoStreamError::InvalidShape {
                len: data.len(),
                rows: n_rows,
                cols: self.config.n_features(),
            });
        }
        if let Some(ts) = times {
            if ts.len() != n_rows {
                return Err(SdoStreamError::TimesLengthMismatch {
                    got: ts.len(),
                    rows: n_rows,
                });
            }
        }

        let n_cols = self.config.n_features();

        let times_vec: Vec<f64> = match times {
            Some(ts) => ts.to_vec(),
            None => (0..n_rows).map(|i| i as f64).collect(),
        };

        let outcomes = match self.config.batch_mode {
            StreamBatchMode::Incremental => {
                let mut outcomes = Vec::with_capacity(n_rows);
                for i in 0..n_rows {
                    let start = i * n_cols;
                    let row = &data[start..start + n_cols];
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
                n_cols,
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
    /// Requires `--features profile`. Phase breakdown is defined for the parallel chunk
    /// pipeline; incremental mode still runs but sections stay mostly empty.
    #[cfg(feature = "profile")]
    pub fn learn_with_profile(
        &mut self,
        data: &[f64],
        n_rows: usize,
        times: Option<&[f64]>,
    ) -> Result<(Vec<StepOutcome>, ProfileReport)> {
        if n_rows == 0 {
            return Ok((Vec::new(), ProfileReport::default()));
        }
        let n_cols = data.len() / n_rows;
        if n_cols != self.config.n_features() {
            return Err(SdoStreamError::DimensionMismatch {
                got: n_cols,
                expected: self.config.n_features(),
            });
        }
        if data.len() != n_rows * self.config.n_features() {
            return Err(SdoStreamError::InvalidShape {
                len: data.len(),
                rows: n_rows,
                cols: self.config.n_features(),
            });
        }
        if let Some(ts) = times {
            if ts.len() != n_rows {
                return Err(SdoStreamError::TimesLengthMismatch {
                    got: ts.len(),
                    rows: n_rows,
                });
            }
        }

        let times_vec: Vec<f64> = match times {
            Some(ts) => ts.to_vec(),
            None => (0..n_rows).map(|i| i as f64).collect(),
        };

        let mut report = ProfileReport::default();
        let outcomes = match self.config.batch_mode {
            StreamBatchMode::Incremental => {
                let mut outcomes = Vec::with_capacity(n_rows);
                for i in 0..n_rows {
                    let start = i * self.config.n_features();
                    let row = &data[start..start + self.config.n_features()];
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
                self.config.n_features(),
                &times_vec,
                chunk_size,
                &mut self.rng,
                &mut self.session,
                Some(&mut report),
            ),
        };
        Ok((outcomes, report))
    }

    /// Read-only outlier score for a single point (no model update).
    pub fn predict(&mut self, point: &[f64]) -> Result<crate::search::OutlierScores> {
        self.validate_point(point)?;
        self.model.fit(self.session.last_batch_end_time);
        if self.model.outlier_settings().mode != crate::config::OutlierScoreMode::Absolute {
            self.model.ensure_active_outlier_cutoffs();
        }
        Ok(query_and_score(&self.model, point).masked(self.model.outlier_settings().mode))
    }

    /// Read-only outlier scores for a row-major batch (parallel over rows).
    pub fn score(
        &mut self,
        data: &[f64],
        n_rows: usize,
    ) -> Result<Vec<crate::search::OutlierScores>> {
        if n_rows == 0 {
            return Ok(Vec::new());
        }
        let n_cols = data.len() / n_rows;
        if n_cols != self.config.n_features() {
            return Err(SdoStreamError::DimensionMismatch {
                got: n_cols,
                expected: self.config.n_features(),
            });
        }
        if data.len() != n_rows * self.config.n_features() {
            return Err(SdoStreamError::InvalidShape {
                len: data.len(),
                rows: n_rows,
                cols: self.config.n_features(),
            });
        }
        Ok(score_chunk(
            &mut self.model,
            data,
            n_rows,
            n_cols,
            self.session.last_batch_end_time,
        ))
    }
}
