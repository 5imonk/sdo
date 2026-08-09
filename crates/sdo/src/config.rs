use crate::error::{Result, SdoError};

/// Hyperparameters for SDO training.
#[derive(Debug, Clone)]
pub struct SdoConfig {
    pub k: usize,
    pub x: usize,
    pub rho: f64,
    pub n_features: usize,
    pub seed: u64,
    /// When true, maintain a second M-Tree of SDO-active observers for exact active kNN.
    pub maintain_active_tree: bool,
}

impl SdoConfig {
    pub fn new(k: usize, x: usize, rho: f64, n_features: usize, seed: u64) -> Self {
        Self {
            k,
            x,
            rho,
            n_features,
            seed,
            maintain_active_tree: false,
        }
    }

    pub fn with_maintain_active_tree(mut self, maintain: bool) -> Self {
        self.maintain_active_tree = maintain;
        self
    }

    pub fn set_n_features(&mut self, n_features: usize) -> &mut Self {
        self.n_features = n_features;
        self
    }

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

    /// Ensure `n_features` is set and matches the data width.
    pub fn validate_n_features(&self, n_cols: usize) -> Result<()> {
        if self.n_features == 0 || self.n_features != n_cols {
            return Err(SdoError::FeatureMismatch {
                expected: self.n_features,
                got: n_cols,
            });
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
