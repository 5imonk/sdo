mod sdo_py;
mod sdostream_py;

pub use sdo_py::SDO;
pub use sdostream_py::SDOstream;

use pyo3::prelude::*;

#[pymodule]
fn _sdo_native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<SDO>()?;
    m.add_class::<SDOstream>()?;
    Ok(())
}
