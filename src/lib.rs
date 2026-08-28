use crate::runtime::expr::CompiledExpression;
use pyo3::prelude::*;
use pyo3_stub_gen::define_stub_info_gatherer;

mod compiler;
mod parser;
mod runtime;
mod vm;
// mod stubs;

// #[gen_stub_pyfunction]
// #[pyfunction]
// fn sum_as_string(a: usize, b: usize) -> PyResult<String> {
//     Ok((a + b).to_string())
// }

#[pymodule]
fn _lib(m: &Bound<'_, PyModule>) -> PyResult<()> {
    // m.add_function(wrap_pyfunction!(sum_as_string, m)?)?;
    m.add_class::<CompiledExpression>()?;
    Ok(())
}

define_stub_info_gatherer!(stub_info);
