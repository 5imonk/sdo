use numpy::{PyArray1, PyReadonlyArray1, PyReadonlyArray2};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use sdostream::{
    InitialCounts, InitialModelSpec, InitialPoints, SdoStream, SdoStreamConfig, SdoStreamError,
    StreamBatchMode,
};

use crate::sdo_py::map_sdo_error;

/// Streaming Sparse Data Observers outlier detector (dSalmon-style API).
///
/// The model starts with exactly ``k`` observers (full initial model). By default
/// they are random points in ``[0, 1]^n_features`` at ``t0=0`` with random counts
/// in ``[0, 1)``.
///
/// ``batch_mode="parallel"`` runs phase 1 on a per-chunk model snapshot; scores may
/// differ from ``"incremental"`` (the default).
#[pyclass]
pub struct SDOstream {
    model: SdoStream,
}

#[pymethods]
impl SDOstream {
    #[new]
    #[pyo3(signature = (
        k,
        x,
        t,
        *,
        n_features,
        rho=0.1,
        random_state=None,
        t0=0.0,
        initial_points=None,
        initial_counts=None,
        batch_mode="incremental",
        chunk_size=512,
        target_sampling_rate=2.0,
    ))]
    fn new(
        k: usize,
        x: usize,
        t: f64,
        n_features: usize,
        rho: f64,
        random_state: Option<u64>,
        t0: f64,
        initial_points: Option<PyReadonlyArray2<f64>>,
        initial_counts: Option<PyReadonlyArray1<f64>>,
        batch_mode: &str,
        chunk_size: usize,
        target_sampling_rate: f64,
    ) -> PyResult<Self> {
        if n_features == 0 {
            return Err(PyValueError::new_err("n_features must be > 0"));
        }

        let points = match initial_points {
            None => InitialPoints::RandomUnitSquare,
            Some(arr) => {
                let (rows, cols, data) = parse_x(arr)?;
                if rows != k {
                    return Err(PyValueError::new_err(format!(
                        "initial_points must have {k} rows, got {rows}"
                    )));
                }
                if cols != n_features {
                    return Err(PyValueError::new_err(format!(
                        "initial_points has {cols} columns but n_features is {n_features}"
                    )));
                }
                InitialPoints::Given(data)
            }
        };

        let counts = match initial_counts {
            None => InitialCounts::Random,
            Some(arr) => {
                let data = parse_1d(arr, "initial_counts")?;
                if data.len() != k {
                    return Err(PyValueError::new_err(format!(
                        "initial_counts length {} != k {k}",
                        data.len()
                    )));
                }
                InitialCounts::Given(data)
            }
        };

        let mut config = SdoStreamConfig::new(k, x, rho, random_state.unwrap_or(0), t, n_features)
            .with_initial(InitialModelSpec { points, t0, counts })
            .with_target_sampling_rate(target_sampling_rate);

        config = match batch_mode {
            "incremental" => config,
            "parallel" => config.with_batch_mode(StreamBatchMode::Parallel { chunk_size }),
            other => {
                return Err(PyValueError::new_err(format!(
                    "batch_mode must be 'incremental' or 'parallel', got '{other}'"
                )));
            }
        };
        let model = SdoStream::new(config).map_err(map_sdostream_error)?;
        Ok(Self { model })
    }

    #[pyo3(signature = (x, time=None))]
    fn fit_predict<'py>(
        mut slf: PyRefMut<'py, Self>,
        py: Python<'py>,
        x: PyReadonlyArray2<f64>,
        time: Option<PyReadonlyArray1<f64>>,
    ) -> PyResult<(Py<PyArray1<f64>>, Py<PyArray1<bool>>)> {
        let (scores, sampled) = fit_predict_batch(&mut slf.model, py, x, time)?;
        Ok((
            PyArray1::from_vec(py, scores).into(),
            PyArray1::from_vec(py, sampled).into(),
        ))
    }

    #[pyo3(signature = (x, time=None))]
    fn learn<'py>(
        slf: PyRefMut<'py, Self>,
        py: Python<'py>,
        x: PyReadonlyArray2<f64>,
        time: Option<PyReadonlyArray1<f64>>,
    ) -> PyResult<(Py<PyArray1<f64>>, Py<PyArray1<bool>>)> {
        Self::fit_predict(slf, py, x, time)
    }

    fn predict<'py>(
        &self,
        py: Python<'py>,
        x: PyReadonlyArray2<f64>,
    ) -> PyResult<Py<PyArray1<f64>>> {
        let (n_rows, n_cols, data) = parse_x(x)?;
        let n_features = self.model.config().n_features();
        if n_cols != n_features {
            return Err(PyValueError::new_err(format!(
                "X has {n_cols} features but model expects {n_features}"
            )));
        }
        let scores = py.allow_threads(|| {
            let mut out = Vec::with_capacity(n_rows);
            for i in 0..n_rows {
                let start = i * n_cols;
                let row = &data[start..start + n_cols];
                out.push(self.model.score(row).map_err(map_sdostream_error)?);
            }
            PyResult::Ok(out)
        })?;
        Ok(PyArray1::from_vec(py, scores).into())
    }

    #[getter]
    fn k(&self) -> usize {
        self.model.config().k()
    }

    #[getter]
    fn x(&self) -> usize {
        self.model.config().x()
    }

    #[getter]
    #[allow(non_snake_case)]
    fn T(&self) -> f64 {
        self.model.config().t
    }

    #[getter]
    fn rho(&self) -> f64 {
        self.model.config().rho()
    }

    #[getter]
    fn n_features_(&self) -> usize {
        self.model.config().n_features()
    }

    #[getter]
    fn observer_count(&self) -> usize {
        self.model.observer_count()
    }

    #[getter]
    fn data_points_processed(&self) -> i64 {
        self.model.data_points_processed()
    }

    #[getter]
    fn batch_mode_(&self) -> &'static str {
        match self.model.config().batch_mode {
            StreamBatchMode::Incremental => "incremental",
            StreamBatchMode::Parallel { .. } => "parallel",
        }
    }

    #[getter]
    fn chunk_size_(&self) -> Option<usize> {
        match self.model.config().batch_mode {
            StreamBatchMode::Incremental => None,
            StreamBatchMode::Parallel { chunk_size } => Some(chunk_size),
        }
    }

    #[getter]
    fn target_sampling_rate_(&self) -> f64 {
        self.model.config().target_sampling_rate
    }
}

fn fit_predict_batch(
    stream: &mut SdoStream,
    py: Python<'_>,
    x: PyReadonlyArray2<f64>,
    time: Option<PyReadonlyArray1<f64>>,
) -> PyResult<(Vec<f64>, Vec<bool>)> {
    let (n_rows, n_cols, data) = parse_x(x)?;
    if n_cols != stream.config().n_features() {
        return Err(PyValueError::new_err(format!(
            "X has {n_cols} features but model expects {}",
            stream.config().n_features()
        )));
    }
    let times_vec = parse_time(time, n_rows)?;
    py.allow_threads(|| {
        let outcomes = stream
            .learn(&data, n_rows, times_vec.as_deref())
            .map_err(map_sdostream_error)?;
        let scores = outcomes.iter().map(|o| o.score).collect();
        let sampled = outcomes.iter().map(|o| o.sampled).collect();
        Ok((scores, sampled))
    })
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

fn parse_1d(arr: PyReadonlyArray1<f64>, name: &str) -> PyResult<Vec<f64>> {
    let array = arr.as_array();
    if array.ndim() != 1 {
        return Err(PyValueError::new_err(format!("{name} must be a 1D array")));
    }
    array
        .as_slice()
        .map(|s| s.to_vec())
        .ok_or_else(|| {
            PyValueError::new_err(format!(
                "{name} must be C-contiguous float64; use numpy.ascontiguousarray"
            ))
        })
}

fn parse_time(time: Option<PyReadonlyArray1<f64>>, n_rows: usize) -> PyResult<Option<Vec<f64>>> {
    let Some(t) = time else {
        return Ok(None);
    };
    let data = parse_1d(t, "time")?;
    if data.len() != n_rows {
        return Err(PyValueError::new_err(format!(
            "time length {} != number of rows {}",
            data.len(),
            n_rows
        )));
    }
    Ok(Some(data))
}

pub fn map_sdostream_error(err: SdoStreamError) -> PyErr {
    match err {
        SdoStreamError::Sdo(e) => map_sdo_error(e),
        other => PyValueError::new_err(other.to_string()),
    }
}
