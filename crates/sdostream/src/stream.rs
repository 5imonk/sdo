use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;
use sdo::SdoModel;

use crate::config::SdoStreamConfig;
use crate::error::{Result, SdoStreamError};
use crate::score::score_at_time;
use crate::train::fit_predict_impl;

/// Streaming SDO outlier detector (dSalmon `SDOstream`).
pub struct SdoStream {
    pub(crate) model: SdoModel,
    config: SdoStreamConfig,
    rng: ChaCha8Rng,
    last_index: i64,
    last_added_index: i64,
    last_added_time: f64,
    last_sampled: bool,
}

impl SdoStream {
    pub fn new(config: SdoStreamConfig, seed: u64) -> Result<Self> {
        config.validate()?;
        let fading = config.fading();
        Ok(Self {
            model: SdoModel::stream_empty(
                config.k,
                config.x,
                config.rho_idle,
                config.n_features,
                fading,
            ),
            config,
            rng: ChaCha8Rng::seed_from_u64(seed),
            last_index: 0,
            last_added_index: 0,
            last_added_time: 0.0,
            last_sampled: false,
        })
    }

    pub fn config(&self) -> &SdoStreamConfig {
        &self.config
    }

    pub fn observer_count(&self) -> usize {
        self.model.len()
    }

    pub fn last_was_sampled(&self) -> bool {
        self.last_sampled
    }

    pub fn data_points_processed(&self) -> i64 {
        self.last_index
    }

    fn check_point(&self, point: &[f64]) -> Result<()> {
        if point.len() != self.config.n_features {
            return Err(SdoStreamError::DimensionMismatch {
                got: point.len(),
                expected: self.config.n_features,
            });
        }
        Ok(())
    }

    fn step(&mut self, point: &[f64], now: f64, fit_only: bool) -> Result<f64> {
        self.check_point(point)?;
        let last_index = self.last_index;
        let last_added_index = self.last_added_index;
        let last_added_time = self.last_added_time;

        let (score, sampled) = fit_predict_impl(
            &mut self.model,
            &self.config,
            point,
            now,
            fit_only,
            &mut self.rng,
            last_index,
            last_added_index,
            last_added_time,
        );

        if sampled {
            self.last_added_index = self.last_index;
            self.last_added_time = now;
        }
        self.last_sampled = sampled;
        self.last_index += 1;
        Ok(score)
    }

    /// Update model and return outlier score.
    pub fn fit_predict(&mut self, point: &[f64], time: f64) -> Result<f64> {
        self.step(point, time, false)
    }

    /// Update model without scoring.
    pub fn fit(&mut self, point: &[f64], time: f64) -> Result<()> {
        self.step(point, time, true)?;
        Ok(())
    }

    /// Process a stream batch; `times[i]` or `i as f64` when `times` is `None`.
    pub fn learn(
        &mut self,
        data: &[f64],
        n_rows: usize,
        times: Option<&[f64]>,
    ) -> Result<Vec<f64>> {
        let n_cols = self.config.n_features;
        if data.len() != n_rows * n_cols {
            return Err(SdoStreamError::InvalidShape {
                len: data.len(),
                rows: n_rows,
                cols: n_cols,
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

        let mut scores = Vec::with_capacity(n_rows);
        for i in 0..n_rows {
            let start = i * n_cols;
            let row = &data[start..start + n_cols];
            let t = times.map(|ts| ts[i]).unwrap_or(i as f64);
            scores.push(self.fit_predict(row, t)?);
        }
        Ok(scores)
    }

    /// Score without updating the model (uses current observers only).
    pub fn score(&self, point: &[f64]) -> Result<f64> {
        self.check_point(point)?;
        let now = self.last_index as f64;
        Ok(score_at_time(&self.model, &self.config, point, now))
    }
}
