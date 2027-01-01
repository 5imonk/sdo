// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use rayon::prelude::*;

use crate::error::{Result, SdoError};
use crate::model::SdoModel;

pub use crate::search::score_row;

/// Median of distance slice (caller ensures sorted order not required for small m).
pub fn median_distances(distances: &mut [f64]) -> f64 {
    distances.sort_unstable_by(|a, b| crate::cmp_f64(*a, *b));
    let n = distances.len();
    if n == 0 {
        return 0.0;
    }
    if n % 2 == 1 {
        distances[n / 2]
    } else {
        (distances[n / 2 - 1] + distances[n / 2]) / 2.0
    }
}

/// Score all rows in row-major `data` (`n_rows` × `n_cols`).
pub fn score_samples(
    model: &mut SdoModel,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
) -> Result<Vec<f64>> {
    validate_shape(data, n_rows, n_cols)?;
    if n_cols != model.n_features {
        return Err(SdoError::InvalidShape {
            rows: n_rows,
            cols: n_cols,
            len: data.len(),
        });
    }

    model.fit();
    let model = &*model;

    let scores: Vec<f64> = (0..n_rows)
        .into_par_iter()
        .map(|i| {
            let start = i * n_cols;
            let row = &data[start..start + n_cols];
            score_row(model, row)
        })
        .collect::<Result<Vec<_>>>()?;

    Ok(scores)
}

pub(crate) fn validate_shape(data: &[f64], n_rows: usize, n_cols: usize) -> Result<()> {
    if n_rows == 0 || n_cols == 0 {
        return Err(SdoError::EmptyData);
    }
    if data.len() != n_rows * n_cols {
        return Err(SdoError::InvalidShape {
            rows: n_rows,
            cols: n_cols,
            len: data.len(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_odd_and_even() {
        let mut odd = vec![3.0, 1.0, 2.0];
        assert_eq!(median_distances(&mut odd), 2.0);

        let mut even = vec![4.0, 1.0, 3.0, 2.0];
        assert_eq!(median_distances(&mut even), 2.5);
    }
}
