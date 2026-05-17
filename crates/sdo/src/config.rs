use crate::error::{Result, SdoError};

/// Hyperparameters for SDO training.
#[derive(Debug, Clone)]
pub struct SdoConfig {
    pub k: usize,
    pub x: usize,
    pub rho: f64,
    pub seed: u64,
}

impl SdoConfig {
    pub fn k_idle(&self) -> usize {
        (self.rho * self.k as f64).floor() as usize
    }

    pub fn n_active(&self) -> usize {
        self.k - self.k_idle()
    }

    /// Shared checks for batch and stream (no dataset size).
    pub fn validate_core(&self) -> Result<()> {
        if self.k == 0 {
            return Err(SdoError::InvalidKZero);
        }
        if self.x == 0 || self.x > self.k {
            return Err(SdoError::InvalidX {
                x: self.x,
                k: self.k,
            });
        }
        if !(0.0..1.0).contains(&self.rho) {
            return Err(SdoError::InvalidRho { rho: self.rho });
        }
        Ok(())
    }

    pub fn validate(&self, n_rows: usize) -> Result<()> {
        self.validate_core()?;
        if self.k > n_rows {
            return Err(SdoError::InvalidK {
                k: self.k,
                m: n_rows,
            });
        }
        let n_active = self.n_active();
        if n_active < self.x {
            return Err(SdoError::TooFewActiveObservers {
                kact: n_active,
                x: self.x,
            });
        }
        Ok(())
    }
}
