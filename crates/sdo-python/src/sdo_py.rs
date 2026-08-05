use ::sdo::{fit, score_samples, SdoConfig, SdoError, SdoModel};
use numpy::{PyArray1, PyReadonlyArray2};
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;

/// Sparse Data Observers outlier detector.
#[pyclass]
pub struct SDO {
    config: SdoConfig,
    model: Option<SdoModel>,
}

#[pymethods]
impl SDO {
    #[new]
    #[pyo3(signature = (k, x, n_features, rho=0.3, random_state=None))]
    fn new(
        k: usize,
        x: usize,
        n_features: usize,
        rho: f64,
        random_state: Option<u64>,
    ) -> PyResult<Self> {
        if k == 0 {
            return Err(PyValueError::new_err("k must be > 0"));
        }
        if x == 0 || x > k {
            return Err(PyValueError::new_err("x must be in 1..=k"));
        }
        if n_features == 0 {
            return Err(PyValueError::new_err("n_features must be > 0"));
        }
        if !(0.0..1.0).contains(&rho) {
            return Err(PyValueError::new_err("rho must be in [0, 1)"));
        }
        Ok(Self {
            config: SdoConfig::new(k, x, rho, n_features, random_state.unwrap_or(0)),
            model: None,
        })
    }

    fn fit<'py>(
        &mut self,
        py: Python<'py>,
        x: PyReadonlyArray2<f64>,
    ) -> PyResult<Py<PyArray1<f64>>> {
        let (n_rows, n_cols, data) = parse_x(x)?;
        let mut model = py
            .allow_threads(|| fit(&data, n_rows, n_cols, &self.config))
            .map_err(map_sdo_error)?;
        let scores = py
            .allow_threads(|| score_samples(&mut model, &data, n_rows, n_cols))
            .map_err(map_sdo_error)?;
        self.model = Some(model);
        Ok(PyArray1::from_vec(py, scores).into())
    }

    fn predict<'py>(
        &mut self,
        py: Python<'py>,
        x: PyReadonlyArray2<f64>,
    ) -> PyResult<Py<PyArray1<f64>>> {
        let model = self
            .model
            .as_mut()
            .ok_or_else(|| PyRuntimeError::new_err("SDO is not fitted yet; call fit first"))?;
        let (n_rows, n_cols, data) = parse_x(x)?;
        if n_cols != model.n_features() {
            return Err(PyValueError::new_err(format!(
                "X has {n_cols} features, model expects {}",
                model.n_features()
            )));
        }
        let scores = py
            .allow_threads(|| score_samples(model, &data, n_rows, n_cols))
            .map_err(map_sdo_error)?;
        Ok(PyArray1::from_vec(py, scores).into())
    }

    #[getter]
    fn k(&self) -> usize {
        self.config.k
    }

    #[getter]
    fn x(&self) -> usize {
        self.config.x
    }

    #[getter]
    fn rho(&self) -> f64 {
        self.config.rho
    }

    #[getter]
    fn n_features(&self) -> usize {
        self.config.n_features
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

fn parse_x(x: PyReadonlyArray2<f64>) -> PyResult<(usize, usize, Vec<f64>)> {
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
    let data = array
        .as_slice()
        .ok_or_else(|| PyValueError::new_err("X must be a readable contiguous float64 buffer"))?
        .to_vec();
    Ok((n_rows, n_cols, data))
}

pub(crate) fn map_sdo_error(err: SdoError) -> PyErr {
    PyValueError::new_err(err.to_string())
}
