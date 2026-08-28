use crate::compiler::{bytecode::OpCode, compile::Compiler};
use crate::vm::context::Context;
use crate::vm::vm::run;
use crate::vm::errors::VmError;
use crate::parser::ast::VarId;
use pyo3::types::{PyAnyMethods, PyDict, PyDictMethods, PyType};
use pyo3::{Bound, PyResult, pyclass, pymethods};
use pyo3_stub_gen::derive::{gen_stub_pyclass, gen_stub_pymethods};
use rust_decimal::prelude::FromPrimitive;
use rust_decimal::Decimal;
use std::str::FromStr;
use uuid::Uuid;

fn key_to_varid(key: &Bound<'_, pyo3::PyAny>) -> PyResult<VarId> {
    if let Ok(u) = key.extract::<Uuid>() {
        return Ok(VarId::Uuid(u));
    }
    if let Ok(s) = key.extract::<String>() {
        if let Ok(u) = Uuid::parse_str(&s) {
            return Ok(VarId::Uuid(u));
        }
        return Ok(VarId::Name(s));
    }
    Err(pyo3::exceptions::PyTypeError::new_err(
        "Variable keys must be UUID or str",
    ))
}

fn value_to_decimal(value: &Bound<'_, pyo3::PyAny>, key: &str) -> PyResult<Decimal> {
    if let Ok(d) = value.extract::<Decimal>() {
        return Ok(d);
    }
    if let Ok(i) = value.extract::<i64>() {
        return Ok(Decimal::from(i));
    }
    if let Ok(f) = value.extract::<f64>() {
        return Decimal::from_f64(f).ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err(format!(
                "Invalid float value for key '{}': not finite",
                key
            ))
        });
    }
    if let Ok(s) = value.extract::<String>() {
        return Decimal::from_str(&s).map_err(|e| {
            pyo3::exceptions::PyValueError::new_err(format!(
                "Invalid numeric string for key '{}': {}",
                key, e
            ))
        });
    }
    Err(pyo3::exceptions::PyTypeError::new_err(format!(
        "Unsupported value type for key '{}': expected Decimal, int, float or str",
        key
    )))
}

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

    #[pyo3(signature = (vars=None, gas=None))]
    fn evaluate(&self, vars: Option<Bound<'_, PyDict>>, gas: Option<i64>) -> PyResult<Decimal> {
        let gas_limit = match gas {
            None => None,
            Some(g) if g >= 0 => Some(g as u64),
            Some(_) => {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "gas must be non-negative",
                ))
            }
        };

        let mut ctx = Context::new();

        if let Some(dict) = vars {
            for (key, value) in dict.iter() {
                let varid = key_to_varid(&key)?;
                let key_desc = varid.to_string();
                let value_dec = value_to_decimal(&value, &key_desc)?;
                ctx.vars.insert(varid, value_dec);
            }
        }

        let result = run(&self.bytecode, &ctx, gas_limit).map_err(|e| match e {
            VmError::Overflow(msg) => pyo3::exceptions::PyOverflowError::new_err(msg),
            VmError::DivisionByZero => pyo3::exceptions::PyZeroDivisionError::new_err("Division by zero"),
            VmError::OutOfGas { .. } => crate::GasExhaustedError::new_err(e.to_string()),
            other => pyo3::exceptions::PyRuntimeError::new_err(other.to_string()),
        })?;

        Ok(result)
    }
}
