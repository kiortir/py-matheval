use crate::compiler::{bytecode::OpCode, compile::Compiler};
use crate::vm::context::Context;
use crate::vm::vm::run;
use crate::vm::errors::VmError;
use crate::parser::ast::VarId;
use pyo3::types::{PyAnyMethods, PyDict, PyDictMethods, PyType};
use pyo3::{Bound, PyResult, pyclass, pymethods};
use pyo3_stub_gen::derive::{gen_stub_pyclass, gen_stub_pymethods};
use rust_decimal::Decimal;
use uuid::Uuid;

#[pyclass]
#[gen_stub_pyclass]
pub struct CompiledExpression {
    pub bytecode: Vec<OpCode>,
}

#[gen_stub_pymethods]
#[pymethods]
impl CompiledExpression {
    #[new]
    fn new(expression: &str) -> PyResult<Self> {
        let bytecode = Compiler::compile_str(expression)
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e))?;
        Ok(CompiledExpression { bytecode })
    }

    #[classmethod]
    fn from_bytecode_json(_cls: &Bound<'_, PyType>, json_str: String) -> PyResult<Self> {
        let bytecode: Vec<OpCode> = serde_json::from_str(&json_str)
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;
        Ok(CompiledExpression { bytecode })
    }

    fn to_bytecode_json(&self) -> PyResult<String> {
        serde_json::to_string(&self.bytecode)
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))
    }

    #[pyo3(signature = (vars=None))]
    fn evaluate(&self, vars: Option<Bound<'_, PyDict>>) -> PyResult<Decimal> {
        let mut ctx = Context::new();

        if let Some(dict) = vars {
            for (key, value) in dict.iter() {
                let key_uuid = match key.extract::<Uuid>() {
                    Ok(uuid) => uuid,
                    Err(_) => {
                        // Fallback: пробуем как строку и конвертируем в UUID
                        let key_str = key.extract::<String>()?;
                        Uuid::parse_str(&key_str).map_err(|e| {
                            pyo3::exceptions::PyValueError::new_err(format!(
                                "Invalid UUID format for key '{}': {}",
                                key_str, e
                            ))
                        })?
                    }
                };
                let value_dec = match value.extract::<Decimal>() {
                    Ok(dec) => dec,
                    Err(e) => {
                        return Err(pyo3::exceptions::PyTypeError::new_err(format!(
                            "Failed to convert value for key '{}' to Decimal: {}",
                            key_uuid, e
                        )));
                    }
                };
                ctx.vars.insert(VarId::Uuid(key_uuid), value_dec);
            }
        }

        let result = run(&self.bytecode, &ctx).map_err(|e| match e {
            VmError::Overflow(msg) => pyo3::exceptions::PyOverflowError::new_err(msg),
            VmError::DivisionByZero => pyo3::exceptions::PyZeroDivisionError::new_err("Division by zero"),
            other => pyo3::exceptions::PyRuntimeError::new_err(other.to_string()),
        })?;

        Ok(result)
    }
}
