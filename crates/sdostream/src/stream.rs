use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;

use crate::config::SdoStreamConfig;
use crate::error::{Result, SdoStreamError};
use crate::learn::learn_batch;
use crate::model::SdoStreamModel;
use crate::pipeline::{process_row_with_session, StreamSession};
use crate::score::stream_score_tree;

/// Streaming SDO outlier detector (dSalmon `SDOstream`).
pub struct SdoStream {
    pub(crate) model: SdoStreamModel,
    config: SdoStreamConfig,
    rng: ChaCha8Rng,
    session: StreamSession,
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
            session: StreamSession {
                last_index: 0,
                last_added_index: 0,
                last_added_time: 0.0,
            },
            last_sampled: false,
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

    pub fn last_was_sampled(&self) -> bool {
        self.last_sampled
    }

    pub fn data_points_processed(&self) -> i64 {
        self.session.last_index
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

        let (score, sampled) = process_row_with_session(
            &mut self.model,
            &self.config,
            point,
            now,
            fit_only,
            &mut self.rng,
            self.session.last_index,
            self.session.last_added_index,
            self.session.last_added_time,
        );

        self.last_sampled = sampled;
        self.session.advance_after_row(now, sampled);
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
        let scores = learn_batch(
            &mut self.model,
            &self.config,
            data,
            n_rows,
            n_cols,
            times,
            &mut self.rng,
            &mut self.session,
            &mut self.last_sampled,
        )?;

        Ok(scores)
    }

    pub fn score(&self, point: &[f64]) -> Result<f64> {
        self.check_point(point)?;
        Ok(stream_score_tree(&self.model, point))
    }
}
