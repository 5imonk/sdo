mod sdostream_py;

use numpy::{PyArray1, PyArrayMethods, PyReadonlyArray2};
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyModule;
use ::sdo::{fit, score_samples, FitConfig, SdoError, SdoModel};

pub use sdostream_py::SDOstream;

/// Sparse Data Observers outlier detector (sklearn-style API).
#[pyclass]
struct SDO {
    k: usize,
    x: usize,
    rho: f64,
    seed: u64,
    model: Option<SdoModel>,
    training_scores_: Option<Vec<f64>>,
    threshold_: Option<f64>,
    threshold_quantile: Option<f64>,
}

#[pymethods]
impl SDO {
    #[new]
    #[pyo3(signature = (k, x, rho=0.3, random_state=None))]
    fn new(k: usize, x: usize, rho: f64, random_state: Option<u64>) -> PyResult<Self> {
        if k == 0 {
            return Err(PyValueError::new_err("k must be > 0"));
        }
        if x == 0 || x > k {
            return Err(PyValueError::new_err("x must be in 1..=k"));
        }
        if !(0.0..1.0).contains(&rho) {
            return Err(PyValueError::new_err("rho must be in [0, 1)"));
        }
        Ok(Self {
            k,
            x,
            rho,
            seed: random_state.unwrap_or(0),
            model: None,
            training_scores_: None,
            threshold_: None,
            threshold_quantile: None,
        })
    }

    fn fit<'py>(
        mut slf: PyRefMut<'py, Self>,
        py: Python<'py>,
        x: PyReadonlyArray2<f64>,
    ) -> PyResult<PyRefMut<'py, Self>> {
        let array = x.as_array();
        if array.ndim() != 2 {
            return Err(PyValueError::new_err("X must be a 2D array"));
        }
        if !array.is_standard_layout() {
            return Err(PyValueError::new_err(
                "X must be C-contiguous float64; use numpy.ascontiguousarray(X)",
            ));
        }

        let n_rows = array.nrows();
        let n_cols = array.ncols();
        let data = array.as_slice().ok_or_else(|| {
            PyValueError::new_err("X must be a readable contiguous float64 buffer")
        })?;

        let config = FitConfig {
            k: slf.k,
            x: slf.x,
            rho: slf.rho,
            seed: slf.seed,
        };

        let model = py
            .allow_threads(|| fit(data, n_rows, n_cols, &config))
            .map_err(map_sdo_error)?;

        let training_scores = py
            .allow_threads(|| score_samples(&model, data, n_rows, n_cols))
            .map_err(map_sdo_error)?;

        slf.threshold_ = None;
        slf.threshold_quantile = None;
        slf.training_scores_ = Some(training_scores);
        slf.model = Some(model);
        Ok(slf)
    }

    fn score_samples(&self, py: Python<'_>, x: PyReadonlyArray2<f64>) -> PyResult<Py<PyArray1<f64>>> {
        let model = self
            .model
            .as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("SDO is not fitted yet"))?;

        let array = x.as_array();
        if array.ndim() != 2 {
            return Err(PyValueError::new_err("X must be a 2D array"));
        }
        if !array.is_standard_layout() {
            return Err(PyValueError::new_err(
                "X must be C-contiguous float64; use numpy.ascontiguousarray(X)",
            ));
        }
        if array.ncols() != model.n_features() {
            return Err(PyValueError::new_err(format!(
                "X has {} features, model expects {}",
                array.ncols(),
                model.n_features()
            )));
        }

        let n_rows = array.nrows();
        let n_cols = array.ncols();
        let data = array.as_slice().ok_or_else(|| {
            PyValueError::new_err("X must be a readable contiguous float64 buffer")
        })?;

        let scores = py
            .allow_threads(|| score_samples(model, data, n_rows, n_cols))
            .map_err(map_sdo_error)?;

        Ok(PyArray1::from_vec(py, scores).into())
    }

    #[pyo3(signature = (x, quantile=0.95))]
    fn predict(
        &mut self,
        py: Python<'_>,
        x: PyReadonlyArray2<f64>,
        quantile: f64,
    ) -> PyResult<Py<PyArray1<i8>>> {
        if !(0.0..=1.0).contains(&quantile) {
            return Err(PyValueError::new_err("quantile must be in [0, 1]"));
        }

        let training = self.training_scores_.as_ref().ok_or_else(|| {
            PyRuntimeError::new_err("SDO is not fitted yet; call fit before predict")
        })?;

        let threshold = match (self.threshold_, self.threshold_quantile) {
            (Some(t), Some(q)) if (q - quantile).abs() < 1e-12 => t,
            _ => {
                let t = score_percentile(training, quantile);
                self.threshold_ = Some(t);
                self.threshold_quantile = Some(quantile);
                t
            }
        };

        let scores = self.score_samples(py, x)?;
        let scores_ro = scores.bind(py).readonly();
        let scores_slice = scores_ro.as_slice()?;

        let labels: Vec<i8> = scores_slice
            .iter()
            .map(|&s| if s > threshold { -1 } else { 1 })
            .collect();

        Ok(PyArray1::from_vec(py, labels).into())
    }

    #[getter]
    fn training_scores_<'py>(&self, py: Python<'py>) -> PyResult<Option<Py<PyArray1<f64>>>> {
        match &self.training_scores_ {
            Some(s) => Ok(Some(PyArray1::from_vec(py, s.clone()).into())),
            None => Ok(None),
        }
    }

    #[getter]
    fn n_observers_(&self) -> PyResult<usize> {
        self.model
            .as_ref()
            .map(|m| m.n_observers())
            .ok_or_else(|| PyRuntimeError::new_err("SDO is not fitted yet"))
    }

    #[getter]
    fn n_active_observers_(&self) -> PyResult<usize> {
        self.model
            .as_ref()
            .map(|m| m.n_active_observers())
            .ok_or_else(|| PyRuntimeError::new_err("SDO is not fitted yet"))
    }

    #[getter]
    fn threshold_observer_index_(&self) -> PyResult<Option<usize>> {
        self.model
            .as_ref()
            .map(|m| {
                if m.k_idle() == 0 {
                    None
                } else {
                    Some(m.threshold_observer_idx())
                }
            })
            .ok_or_else(|| PyRuntimeError::new_err("SDO is not fitted yet"))
    }

    #[getter]
    fn observation_counts_<'py>(&self, py: Python<'py>) -> PyResult<Py<PyArray1<f64>>> {
        let model = self
            .model
            .as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("SDO is not fitted yet"))?;
        Ok(PyArray1::from_vec(py, model.observation_counts()).into())
    }
}

fn score_percentile(scores: &[f64], quantile: f64) -> f64 {
    let mut sorted: Vec<f64> = scores.to_vec();
    sorted.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n == 1 {
        return sorted[0];
    }
    let pos = (n - 1) as f64 * quantile;
    let lower = pos.floor() as usize;
    let upper = pos.ceil() as usize;
    if lower == upper {
        sorted[lower]
    } else {
        let w = pos - lower as f64;
        sorted[lower] * (1.0 - w) + sorted[upper] * w
    }
}

fn map_sdo_error(err: SdoError) -> PyErr {
    PyValueError::new_err(err.to_string())
}

#[pymodule]
fn _sdo_native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<SDO>()?;
    m.add_class::<SDOstream>()?;
    Ok(())
}
