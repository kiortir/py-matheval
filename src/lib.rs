use crate::runtime::expr::{
    CompiledExpression, evaluate, evaluate_batch, evaluate_many, evaluate_shared,
};
use crate::runtime::var_context::VarContext;
use pyo3::prelude::*;
#[cfg(feature = "stub-gen")]
use pyo3_stub_gen::{create_exception, define_stub_info_gatherer};
#[cfg(not(feature = "stub-gen"))]
use pyo3::create_exception;

mod compiler;
mod parser;
mod runtime;
mod vm;
create_exception!(py_matheval._lib, GasExhaustedError, pyo3::exceptions::PyRuntimeError, "Raised when an evaluation exceeds its gas limit.");
// mod stubs;

// #[gen_stub_pyfunction]
// #[pyfunction]
// fn sum_as_string(a: usize, b: usize) -> PyResult<String> {
//     Ok((a + b).to_string())
// }

#[pymodule]
fn _lib(m: &Bound<'_, PyModule>) -> PyResult<()> {
    // m.add_function(wrap_pyfunction!(sum_as_string, m)?)?;
    m.add_function(wrap_pyfunction!(evaluate, m)?)?;
    m.add_function(wrap_pyfunction!(evaluate_batch, m)?)?;
    m.add_function(wrap_pyfunction!(evaluate_shared, m)?)?;
    m.add_function(wrap_pyfunction!(evaluate_many, m)?)?;
    m.add_class::<CompiledExpression>()?;
    m.add_class::<VarContext>()?;
    m.add("GasExhaustedError", m.py().get_type::<GasExhaustedError>())?;
    Ok(())
}

#[cfg(feature = "stub-gen")]
define_stub_info_gatherer!(stub_info);
