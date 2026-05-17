use numpy::{PyArray1, PyReadonlyArray1, PyReadonlyArray2};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use sdostream::{SdoStream, SdoStreamConfig, SdoStreamError};

/// Streaming Sparse Data Observers outlier detector (dSalmon-style API).
#[pyclass]
pub struct SDOstream {
    inner: SdoStream,
    k: usize,
    x: usize,
    t: f64,
    rho: f64,
    n_features: usize,
}

#[pymethods]
impl SDOstream {
    #[new]
    #[pyo3(signature = (k, x, t, n_features, *, rho=0.1, random_state=None))]
    fn new(
        k: usize,
        x: usize,
        t: f64,
        n_features: usize,
        rho: f64,
        random_state: Option<u64>,
    ) -> PyResult<Self> {
        let config = SdoStreamConfig {
            k,
            x,
            t,
            rho_idle: rho,
            n_features,
        };
        let inner =
            SdoStream::new(config, random_state.unwrap_or(0)).map_err(map_sdostream_error)?;
        Ok(Self {
            inner,
            k,
            x,
            t,
            rho,
            n_features,
        })
    }

    #[pyo3(signature = (x, time=None))]
    fn fit_predict<'py>(
        mut slf: PyRefMut<'py, Self>,
        py: Python<'py>,
        x: PyReadonlyArray2<f64>,
        time: Option<PyReadonlyArray1<f64>>,
    ) -> PyResult<Py<PyArray1<f64>>> {
        let scores = fit_predict_batch(&mut slf.inner, py, x, time)?;
        Ok(PyArray1::from_vec(py, scores).into())
    }

    #[pyo3(signature = (x, time=None))]
    fn learn<'py>(
        slf: PyRefMut<'py, Self>,
        py: Python<'py>,
        x: PyReadonlyArray2<f64>,
        time: Option<PyReadonlyArray1<f64>>,
    ) -> PyResult<Py<PyArray1<f64>>> {
        Self::fit_predict(slf, py, x, time)
    }

    fn predict<'py>(
        &self,
        py: Python<'py>,
        x: PyReadonlyArray2<f64>,
    ) -> PyResult<Py<PyArray1<f64>>> {
        let (n_rows, n_cols, data) = parse_x(self.n_features, x)?;
        let scores = py.allow_threads(|| {
            let mut out = Vec::with_capacity(n_rows);
            for i in 0..n_rows {
                let start = i * n_cols;
                let row = &data[start..start + n_cols];
                out.push(self.inner.score(row).map_err(map_sdostream_error)?);
            }
            PyResult::Ok(out)
        })?;
        Ok(PyArray1::from_vec(py, scores).into())
    }

    #[getter]
    fn k(&self) -> usize {
        self.k
    }

    #[getter]
    fn x(&self) -> usize {
        self.x
    }

    #[getter]
    #[allow(non_snake_case)]
    fn T(&self) -> f64 {
        self.t
    }

    #[getter]
    fn rho(&self) -> f64 {
        self.rho
    }

    #[getter]
    fn n_features(&self) -> usize {
        self.n_features
    }

    #[getter]
    fn observer_count(&self) -> usize {
        self.inner.observer_count()
    }

    #[getter]
    fn last_was_sampled(&self) -> bool {
        self.inner.last_was_sampled()
    }

    #[getter]
    fn data_points_processed(&self) -> i64 {
        self.inner.data_points_processed()
    }
}

fn fit_predict_batch(
    stream: &mut SdoStream,
    py: Python<'_>,
    x: PyReadonlyArray2<f64>,
    time: Option<PyReadonlyArray1<f64>>,
) -> PyResult<Vec<f64>> {
    let (n_rows, _n_cols, data) = parse_x(stream.config().n_features, x)?;
    let times_vec = parse_time(time, n_rows)?;
    py.allow_threads(|| {
        stream
            .learn(&data, n_rows, times_vec.as_deref())
            .map_err(map_sdostream_error)
    })
}

fn parse_x(n_features: usize, x: PyReadonlyArray2<f64>) -> PyResult<(usize, usize, Vec<f64>)> {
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
    if n_cols != n_features {
        return Err(PyValueError::new_err(format!(
            "X has {n_cols} features but n_features is {n_features}"
        )));
    }
    let data = array
        .as_slice()
        .ok_or_else(|| PyValueError::new_err("X must be a readable contiguous float64 buffer"))?
        .to_vec();
    Ok((n_rows, n_cols, data))
}

fn parse_time(time: Option<PyReadonlyArray1<f64>>, n_rows: usize) -> PyResult<Option<Vec<f64>>> {
    let Some(t) = time else {
        return Ok(None);
    };
    let arr = t.as_array();
    if arr.ndim() != 1 {
        return Err(PyValueError::new_err("time must be a 1D array"));
    }
    if arr.len() != n_rows {
        return Err(PyValueError::new_err(format!(
            "time length {} != number of rows {}",
            arr.len(),
            n_rows
        )));
    }
    let slice = arr
        .as_slice()
        .ok_or_else(|| PyValueError::new_err("time must be C-contiguous float64"))?;
    Ok(Some(slice.to_vec()))
}

pub fn map_sdostream_error(err: SdoStreamError) -> PyErr {
    PyValueError::new_err(err.to_string())
}
