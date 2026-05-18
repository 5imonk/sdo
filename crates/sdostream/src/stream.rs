use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;

use crate::config::SdoStreamConfig;
use crate::error::{Result, SdoStreamError};
use crate::model::SdoStreamModel;
use crate::score::score_at_time;
use crate::train::fit_predict_impl;

/// Streaming SDO outlier detector (dSalmon `SDOstream`).
pub struct SdoStream {
    pub(crate) model: SdoStreamModel,
    config: SdoStreamConfig,
    rng: ChaCha8Rng,
    last_index: i64,
    last_added_index: i64,
    last_added_time: f64,
    last_sampled: bool,
}

impl SdoStream {
    pub fn new(config: SdoStreamConfig) -> Result<Self> {
        config.validate()?;
        let fading = config.fading();
        let seed = config.seed();
        let n_features = config.n_features.max(1);
        Ok(Self {
            model: SdoStreamModel::new_empty(
                config.k(),
                config.x(),
                config.rho(),
                n_features,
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

    fn ensure_n_features(&mut self, dim: usize) -> Result<()> {
        if self.config.n_features == 0 {
            self.config.n_features = dim;
            self.model.core.n_features = dim;
        } else if self.config.n_features != dim {
            return Err(SdoStreamError::DimensionMismatch {
                got: dim,
                expected: self.config.n_features,
            });
        }
        Ok(())
    }

    fn check_point(&self, point: &[f64]) -> Result<()> {
        if self.config.n_features == 0 {
            return Err(SdoStreamError::DimensionUnset);
        }
        if point.len() != self.config.n_features {
            return Err(SdoStreamError::DimensionMismatch {
                got: point.len(),
                expected: self.config.n_features,
            });
        }
        Ok(())
    }

    fn step(&mut self, point: &[f64], now: f64, fit_only: bool) -> Result<f64> {
        self.ensure_n_features(point.len())?;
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

    pub fn fit_predict(&mut self, point: &[f64], time: f64) -> Result<f64> {
        self.step(point, time, false)
    }

    pub fn fit(&mut self, point: &[f64], time: f64) -> Result<()> {
        self.step(point, time, true)?;
        Ok(())
    }

    pub fn learn(
        &mut self,
        data: &[f64],
        n_rows: usize,
        times: Option<&[f64]>,
    ) -> Result<Vec<f64>> {
        if n_rows == 0 {
            return Ok(Vec::new());
        }
        let n_cols = data.len() / n_rows;
        self.ensure_n_features(n_cols)?;
        if data.len() != n_rows * self.config.n_features {
            return Err(SdoStreamError::InvalidShape {
                len: data.len(),
                rows: n_rows,
                cols: self.config.n_features,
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

        let n_cols = self.config.n_features;
        let mut scores = Vec::with_capacity(n_rows);
        for i in 0..n_rows {
            let start = i * n_cols;
            let row = &data[start..start + n_cols];
            let t = times.map(|ts| ts[i]).unwrap_or(i as f64);
            scores.push(self.fit_predict(row, t)?);
        }
        Ok(scores)
    }

    pub fn score(&self, point: &[f64]) -> Result<f64> {
        self.check_point(point)?;
        let now = self.last_index as f64;
        Ok(score_at_time(&self.model, &self.config, point, now))
    }
}
