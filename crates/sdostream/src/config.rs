use crate::error::{Result, SdoStreamError};

/// Hyperparameters for SDOstream (dSalmon-compatible naming).
#[derive(Debug, Clone)]
pub struct SdoStreamConfig {
    /// Target number of observers (model size at capacity).
    pub k: usize,
    /// Number of nearest observers for scoring and observation updates.
    pub x: usize,
    /// Memory length `T`; fading factor `f = exp(-1/T)`.
    pub t: f64,
    /// Fraction of **idle** observers (`q_id` in the paper).
    pub rho_idle: f64,
    /// Feature dimension (fixed for the stream).
    pub n_features: usize,
}

impl SdoStreamConfig {
    pub fn validate(&self) -> Result<()> {
        if self.k == 0 {
            return Err(SdoStreamError::InvalidK);
        }
        if self.x == 0 || self.x > self.k {
            return Err(SdoStreamError::InvalidX {
                x: self.x,
                k: self.k,
            });
        }
        if self.t <= 0.0 || !self.t.is_finite() {
            return Err(SdoStreamError::InvalidT { t: self.t });
        }
        if !(0.0..1.0).contains(&self.rho_idle) {
            return Err(SdoStreamError::InvalidRhoIdle {
                rho: self.rho_idle,
            });
        }
        if self.n_features == 0 {
            return Err(SdoStreamError::InvalidDimension);
        }
        Ok(())
    }

    /// `f = exp(-1/T)`.
    pub fn fading(&self) -> f64 {
        (-1.0 / self.t).exp()
    }

    /// Fraction of **active** observers (`1 - rho_idle`), dSalmon `active_observers`.
    pub fn active_fraction(&self) -> f64 {
        1.0 - self.rho_idle
    }

    /// `k² / x / T` — dSalmon `sampling_prefactor`.
    pub fn sampling_prefactor(&self) -> f64 {
        (self.k * self.k) as f64 / self.x as f64 / self.t
    }
}
