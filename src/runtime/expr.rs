use crate::compiler::{bytecode::OpCode, compile::Compiler};
use crate::vm::context::Context;
use crate::vm::vm::{run, BUILTIN_NAMES};
use crate::vm::errors::VmError;
use crate::parser::ast::VarId;
use crate::parser::parser::{DEFAULT_MAX_DEPTH, MAX_ALLOWED_DEPTH};
use super::var_context::{resolve_vars, Vars};
use pyo3::types::{PyAnyMethods, PyDict, PyDictMethods, PyFloat, PyInt, PyString, PyStringMethods, PyType};
use pyo3::sync::OnceLockExt;
use pyo3::{Bound, Py, PyAny, PyRef, PyResult, Python, pyclass, pyfunction, pymethods};
#[cfg(feature = "stub-gen")]
use pyo3_stub_gen::derive::{gen_stub_pyclass, gen_stub_pyfunction, gen_stub_pymethods};
use rust_decimal::prelude::FromPrimitive;
use rust_decimal::Decimal;
use std::collections::{BTreeSet, HashMap};
use std::str::FromStr;
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

pub(crate) fn key_to_varid(key: &Bound<'_, pyo3::PyAny>) -> PyResult<VarId> {
    if let Ok(u) = key.extract::<Uuid>() {
        return Ok(VarId::Uuid(u));
    }
    if let Ok(s) = key.extract::<String>() {
        // UUID fast-path: every UUID textual form is at least 32 characters,
        // so shorter strings cannot parse as UUIDs — skip the attempt.
        if s.len() < 32 {
            return Ok(VarId::Name(Arc::from(s)));
        }
        if let Ok(u) = Uuid::parse_str(&s) {
            return Ok(VarId::Uuid(u));
        }
        return Ok(VarId::Name(Arc::from(s)));
    }
    Err(pyo3::exceptions::PyTypeError::new_err(
        "Variable keys must be UUID or str",
    ))
}

fn legacy_value_to_decimal(
    value: &Bound<'_, pyo3::PyAny>,
    key_desc: impl Fn() -> String,
) -> PyResult<Decimal> {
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
                key_desc()
            ))
        });
    }
    if let Ok(s) = value.extract::<String>() {
        return Decimal::from_str(&s).map_err(|e| {
            pyo3::exceptions::PyValueError::new_err(format!(
                "Invalid numeric string for key '{}': {}",
                key_desc(),
                e
            ))
        });
    }
    Err(pyo3::exceptions::PyTypeError::new_err(format!(
        "Unsupported value type for key '{}': expected Decimal, int, float or str",
        key_desc()
    )))
}

static DECIMAL_TYPE: OnceLock<Option<Py<PyType>>> = OnceLock::new();

/// The `decimal.Decimal` type, fetched once per process. pyo3 has no
/// `PyDecimal` type; a failure (no decimal module — practically impossible)
/// means the legacy chain handles Decimal values, never a panic.
fn decimal_type(py: Python<'_>) -> Option<Bound<'_, PyType>> {
    DECIMAL_TYPE
        .get_or_init_py_attached(py, || {
            py.import("decimal")
                .and_then(|m| m.getattr("Decimal"))
                .ok()
                .and_then(|t| t.cast_into::<PyType>().ok())
                .map(|t| t.unbind())
        })
        .as_ref()
        .map(|t| t.bind_borrowed(py).to_owned())
}

pub(crate) fn value_to_decimal(
    value: &Bound<'_, pyo3::PyAny>,
    key_desc: impl Fn() -> String,
) -> PyResult<Decimal> {
    // 1. int (bool included): exact i64 (bool → 1/0 via __index__).
    if value.is_instance_of::<PyInt>() {
        if let Ok(i) = value.extract::<i64>() {
            return Ok(Decimal::from(i));
        }
        // int beyond i64 → legacy chain converts via str, exact.
        return legacy_value_to_decimal(value, key_desc);
    }
    // 2./3. Decimal or float: str → parse — the success path pyo3's own
    // Decimal conversion takes, minus the doomed i64 attempt. NOT from_f64
    // (value-changing).
    if value.is_instance_of::<PyFloat>()
        || decimal_type(value.py()).is_some_and(|t| value.is_instance(t.as_any()).unwrap_or(false))
    {
        if let Ok(s) = value.str().and_then(|s| s.to_cow().map(|c| c.into_owned())) {
            if let Ok(d) = Decimal::from_str(&s).or_else(|_| Decimal::from_scientific(&s)) {
                return Ok(d);
            }
        }
        // inf/nan/exotic __str__ → legacy chain keeps today's error text.
        return legacy_value_to_decimal(value, key_desc);
    }
    // 4. exact str: raw data → parse. A str SUBCLASS goes to the legacy
    // chain, whose obj.str() honors a __str__ override even when the raw
    // data parses.
    if value.is_exact_instance_of::<PyString>() {
        if let Some(s) = value.cast::<PyString>().ok().and_then(|s| s.to_cow().ok()) {
            if let Ok(d) = Decimal::from_str(&s).or_else(|_| Decimal::from_scientific(&s)) {
                return Ok(d);
            }
        }
        return legacy_value_to_decimal(value, key_desc);
    }
    legacy_value_to_decimal(value, key_desc)
}

/// Collect the distinct variable references used by a bytecode program,
/// preserving first-use order. `LoadVar` carries the `VarId` itself, so no
/// string parsing happens here.
fn used_var_ids(bytecode: &[OpCode]) -> Vec<VarId> {
    let mut needed: Vec<VarId> = Vec::new();
    for op in bytecode {
        if let OpCode::LoadVar(name) = op {
            if !needed.contains(name) {
                needed.push(name.clone());
            }
        }
    }
    needed
}

/// Collect the distinct function names a program calls, preserving
/// first-use order. `Call` stores the callee as plain text, so the
/// bind-time `functions` table matches against exactly what will run.
fn used_calls(bytecode: &[OpCode]) -> Vec<String> {
    let mut needed: Vec<String> = Vec::new();
    for op in bytecode {
        if let OpCode::Call(name, _) = op {
            if !needed.contains(name) {
                needed.push(name.clone());
            }
        }
    }
    needed
}

/// Grammar-shaped identifier: `[A-Za-z_][A-Za-z0-9_]*`. A `functions` key
/// outside this shape can never match a call site; such entries are inert
/// unless an expression actually calls them (lazy shape check, mirroring
/// `vars`' lazy binding).
fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Build the per-call user-function table.
///
/// Only names the expression actually calls are required (lazy binding,
/// same policy as `bind_vars`): entries for other names are neither
/// validated nor inserted, so inert keys — non-string keys, wrong shapes —
/// are ignored. A name that shadows a built-in is rejected ALWAYS, even
/// when nothing calls it: letting one call override the builtin set would
/// make a program's meaning depend on the caller's dict (determinism over
/// laziness). Missing `needed` names are skipped here and surface at
/// runtime as `FunctionNotFound`.
fn bind_functions(
    dict: &Bound<'_, PyDict>,
    needed: &[String],
) -> PyResult<HashMap<String, Py<PyAny>>> {
    let needed_set: std::collections::HashSet<&str> = needed.iter().map(String::as_str).collect();
    let mut table = HashMap::with_capacity(needed.len());
    for (key, value) in dict.iter() {
        let Ok(name) = key.extract::<&str>() else {
            continue; // non-str keys can never match a call site
        };
        if BUILTIN_NAMES.contains(&name) {
            return Err(pyo3::exceptions::PyValueError::new_err(format!(
                "function name '{}' collides with a built-in",
                name
            )));
        }
        if needed_set.contains(name) {
            if !is_identifier(name) {
                return Err(pyo3::exceptions::PyValueError::new_err(format!(
                    "function name '{}' is not a valid identifier",
                    name
                )));
            }
            table.insert(name.to_string(), value.unbind());
        }
    }
    Ok(table)
}

/// Build a `Context` holding only the variables an expression actually uses.
///
/// Small dicts (relative to the number of needed names) are scanned with the
/// fast-path `key_to_varid`; larger dicts are probed with one `get_item` per
/// needed name. Keys that are not needed are neither validated nor converted,
/// so unused entries can carry values that would otherwise fail conversion.
fn bind_vars(dict: &Bound<'_, PyDict>, needed: &[VarId]) -> PyResult<Context> {
    let mut ctx = Context::with_capacity(needed.len());
    if dict.len() <= needed.len() {
        // Hash-set membership keeps this branch linear in `dict.len()`; a
        // linear scan over `needed` made batches with thousands of distinct
        // variables quadratic (see `evaluate_batch`'s union dedup).
        let needed_set: std::collections::HashSet<&VarId> = needed.iter().collect();
        for (key, value) in dict.iter() {
            let varid = key_to_varid(&key)?;
            if needed_set.contains(&varid) {
                let value_dec = value_to_decimal(&value, || varid.to_string())?;
                ctx.vars.insert(varid, value_dec);
            }
        }
    } else {
        for vid in needed {
            let value = match vid {
                VarId::Name(s) => dict.get_item(&**s)?,
                VarId::Uuid(u) => {
                    // `VarId::Uuid` displays as the braced canonical form,
                    // which is the string key shape a user would have used;
                    // bare hyphenated spellings are accepted before the
                    // uuid-object scan.
                    match dict.get_item(vid.to_string())? {
                        Some(v) => Some(v),
                        None => match dict.get_item(u.to_string())? {
                            Some(v) => Some(v),
                            None => {
                                let mut found = None;
                                for (key, value) in dict.iter() {
                                    if matches!(key.extract::<Uuid>(), Ok(v) if v == *u) {
                                        found = Some(value);
                                        break;
                                    }
                                }
                                found
                            }
                        },
                    }
                }
            };
            if let Some(value) = value {
                let value_dec = value_to_decimal(&value, || vid.to_string())?;
                ctx.vars.insert(vid.clone(), value_dec);
            }
        }
    }
    Ok(ctx)
}

/// Bind via the expression's interned key strings (see `key_cache`).
/// Same observable behavior as `bind_vars`: missing needed keys are left to
/// the VM's `VariableNotFound`, non-string UUID keys fall back to a scan,
/// unused dict entries are ignored.
fn bind_vars_cached<'py>(
    py: Python<'py>,
    dict: &Bound<'py, PyDict>,
    cache: &[(VarId, Py<PyString>)],
) -> PyResult<Context> {
    let mut ctx = Context::with_capacity(cache.len());
    for (vid, key) in cache {
        let value = match vid {
            VarId::Name(_) => dict.get_item(key.bind_borrowed(py))?,
            VarId::Uuid(_) => match dict.get_item(key.bind_borrowed(py))? {
                Some(v) => Some(v),
                // Cached key is the braced canonical form; dict keys may use
                // the bare hyphenated spelling — try that before the
                // uuid-object scan.
                None => {
                    let mut found = None;
                    if let VarId::Uuid(target) = vid {
                        if let Some(v) = dict.get_item(target.to_string())? {
                            found = Some(v);
                        } else {
                            for (k, v) in dict.iter() {
                                if matches!(k.extract::<Uuid>(), Ok(u) if u == *target) {
                                    found = Some(v);
                                    break;
                                }
                            }
                        }
                    }
                    found
                }
            },
        };
        if let Some(value) = value {
            let value_dec = value_to_decimal(&value, || vid.to_string())?;
            ctx.vars.insert(vid.clone(), value_dec);
        }
    }
    Ok(ctx)
}

fn map_vm_error(e: VmError) -> pyo3::PyErr {
    match e {
        VmError::Overflow(msg) => pyo3::exceptions::PyOverflowError::new_err(msg),
        VmError::DivisionByZero => {
            pyo3::exceptions::PyZeroDivisionError::new_err("Division by zero")
        }
        VmError::OutOfGas { .. } => crate::GasExhaustedError::new_err(e.to_string()),
        // A user callable's exception propagates verbatim — same type and
        // traceback the callable raised, never wrapped in a RuntimeError.
        VmError::PythonError(err) => err,
        other => pyo3::exceptions::PyRuntimeError::new_err(other.to_string()),
    }
}

fn gas_limit_of(gas: Option<i64>) -> PyResult<Option<u64>> {
    match gas {
        None => Ok(None),
        Some(g) if g >= 0 => Ok(Some(g as u64)),
        Some(_) => Err(pyo3::exceptions::PyValueError::new_err(
            "gas must be non-negative",
        )),
    }
}

/// Release the GIL only when one run is expected to be worth the hand-off.
///
/// Per-call `py.detach` on a ~1 µs work unit is a pessimization under thread
/// contention (measured 2026-12-29: each hand-off costs ~24 µs of wall time
/// at 6 threads; amortization is exactly 1/chunk-size). `est_ops` upper-bounds
/// executed ops (no loops in the language; gas only ends a run early).
/// Calibration at 2000 ops: bench pricing workload (~15 ops) threaded ×6
/// 26.5 → 1.32 µs/op, x12 28.1 → 1.67, single-call 2.06 → 1.14 µs/op
/// (the unconditional detach itself cost ~0.9 µs even uncontended).
const GIL_RELEASE_MIN_OPS: usize = 2000;

fn should_release_gil(est_ops: usize, min_ops: usize, release_gil: Option<bool>) -> bool {
    match release_gil {
        Some(v) => v,
        None => est_ops >= min_ops,
    }
}

/// A compiled math expression evaluated with exact `Decimal` arithmetic.
///
/// The expression is compiled once; the resulting bytecode can then be
/// evaluated repeatedly with different variables and gas limits.
///
/// Create with `CompiledExpression(expression, max_depth=None)`, where
/// `max_depth` bounds expression nesting depth (1..=1024, default 15).
///
/// Pass `functions={"name": callable}` to any `evaluate` call to supply
/// user callables for names outside the builtin set — lazy binding,
/// `Decimal` args, built-in names rejected at bind time.
/// Raises `ValueError` on parse failure, exceeded depth or out-of-range
/// `max_depth`.
///
/// Example:
///     >>> from py_matheval import CompiledExpression
///     >>> expr = CompiledExpression("a + b * 2")
///     >>> expr.evaluate({"a": 1, "b": 5})
///     Decimal('11')
#[pyclass(module = "py_matheval._lib")]
#[cfg_attr(feature = "stub-gen", gen_stub_pyclass)]
pub struct CompiledExpression {
    pub bytecode: Vec<OpCode>,
    source: Option<String>,
    max_depth: usize,
    /// Interned Python key strings, built lazily on first `evaluate` with
    /// vars: `dict.get_item` on a reused `PyString` skips re-hashing and the
    /// temp-string allocation a fresh `&str` key would pay on every call.
    key_cache: OnceLock<Vec<(VarId, Py<PyString>)>>,
    /// LoadVar targets, computed once on first `evaluate`. Binding paths
    /// clone from this slice (refcount bumps on `VarId::Name`) instead of
    /// rescanning the bytecode per call.
    needed: OnceLock<Vec<VarId>>,
}

impl CompiledExpression {
    fn needed_varids(&self) -> &[VarId] {
        self.needed.get_or_init(|| used_var_ids(&self.bytecode))
    }
}

#[cfg_attr(feature = "stub-gen", gen_stub_pymethods)]
#[pymethods]
impl CompiledExpression {
    /// Create a compiled expression from a source string.
    ///
    /// Args:
    ///     expression: The expression source, e.g. `"a + b * 2"`.
    ///     max_depth: Maximum expression nesting depth, 1..=1024.
    ///         Defaults to 15.
    ///
    /// Raises:
    ///     ValueError: If the expression fails to parse or exceeds
    ///         `max_depth`, or `max_depth` is out of range.
    ///
    /// Example:
    ///     >>> CompiledExpression("2 ^ 10").evaluate()
    ///     Decimal('1024')
    #[new]
    #[pyo3(signature = (expression, max_depth = None))]
    fn new(py: Python<'_>, expression: &str, max_depth: Option<i64>) -> PyResult<Self> {
        let max_depth = max_depth.unwrap_or(DEFAULT_MAX_DEPTH as i64);
        if !(1..=MAX_ALLOWED_DEPTH as i64).contains(&max_depth) {
            return Err(pyo3::exceptions::PyValueError::new_err(format!(
                "max_depth must be between 1 and {}",
                MAX_ALLOWED_DEPTH
            )));
        }
        let bytecode = py
            .detach(|| Compiler::compile_str(expression, max_depth as usize))
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e))?;
        Ok(CompiledExpression {
            bytecode,
            source: Some(expression.to_string()),
            max_depth: max_depth as usize,
            key_cache: OnceLock::new(),
            needed: OnceLock::new(),
        })
    }

    /// Rebuild a compiled expression from JSON produced by
    /// `to_bytecode_json()`.
    ///
    /// The original source is not retained, so `repr()` falls back to an
    /// op count and `max_depth` resets to the default.
    ///
    /// Raises:
    ///     ValueError: If the JSON does not match the bytecode schema.
    ///
    /// Example:
    ///     >>> expr = CompiledExpression("1 + 2")
    ///     >>> clone = CompiledExpression.from_bytecode_json(
    ///     ...     expr.to_bytecode_json())
    ///     >>> clone.evaluate()
    ///     Decimal('3')
    #[classmethod]
    fn from_bytecode_json(
        _cls: &Bound<'_, PyType>,
        py: Python<'_>,
        json_str: String,
    ) -> PyResult<Self> {
        let bytecode: Vec<OpCode> = py
            .detach(|| serde_json::from_str(&json_str))
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;
        Ok(CompiledExpression {
            bytecode,
            source: None,
            max_depth: DEFAULT_MAX_DEPTH,
            key_cache: OnceLock::new(),
            needed: OnceLock::new(),
        })
    }

    /// Rebuild many compiled expressions from JSON strings in one call.
    ///
    /// Equivalent to calling `from_bytecode_json()` on each string, but
    /// parses the whole list in a single GIL-free pass. The first invalid
    /// JSON raises `ValueError` and discards the whole batch. Rebuilt
    /// objects have no source (see `from_bytecode_json()`).
    ///
    /// Args:
    ///     json_strs: JSON strings produced by `to_bytecode_json()`.
    ///
    /// Raises:
    ///     ValueError: If any JSON does not match the bytecode schema.
    ///
    /// Example:
    ///     >>> expr = CompiledExpression("1 + 2")
    ///     >>> clones = CompiledExpression.from_bytecode_json_batch(
    ///     ...     [expr.to_bytecode_json()])
    ///     >>> clones[0].evaluate()
    ///     Decimal('3')
    #[classmethod]
    fn from_bytecode_json_batch(
        _cls: &Bound<'_, PyType>,
        py: Python<'_>,
        json_strs: Vec<String>,
    ) -> PyResult<Vec<Self>> {
        let bytecodes = py
            .detach(|| -> Result<Vec<Vec<OpCode>>, serde_json::Error> {
                json_strs
                    .iter()
                    .map(|s| serde_json::from_str(s))
                    .collect()
            })
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;
        Ok(bytecodes
            .into_iter()
            .map(|bytecode| CompiledExpression {
                bytecode,
                source: None,
                max_depth: DEFAULT_MAX_DEPTH,
                key_cache: OnceLock::new(),
                needed: OnceLock::new(),
            })
            .collect())
    }

    /// Serialize the compiled bytecode to a JSON string.
    ///
    /// Example:
    ///     >>> CompiledExpression("1 + 2").to_bytecode_json()
    ///     '[{"PushConst":"1"},{"PushConst":"2"},"Add"]'
    fn to_bytecode_json(&self) -> PyResult<String> {
        serde_json::to_string(&self.bytecode)
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))
    }

    /// Return the sorted, unique variable names used by the expression.
    ///
    /// UUID variables appear in canonical braced form `"{...}"` and can be
    /// used directly as keys in `evaluate()`.
    ///
    /// Example:
    ///     >>> CompiledExpression("b + a + a").variables()
    ///     ['a', 'b']
    fn variables(&self) -> Vec<String> {
        let mut names = BTreeSet::new();
        for op in &self.bytecode {
            if let OpCode::LoadVar(id) = op {
                names.insert(id.to_string());
            }
        }
        names.into_iter().collect()
    }

    fn __repr__(&self) -> String {
        match &self.source {
            Some(src) if self.max_depth == DEFAULT_MAX_DEPTH => {
                format!("CompiledExpression('{}')", src)
            }
            Some(src) => format!("CompiledExpression('{}', max_depth={})", src, self.max_depth),
            None => format!("<CompiledExpression ({} ops)>", self.bytecode.len()),
        }
    }

    fn __eq__(&self, other: &Self) -> bool {
        self.bytecode == other.bytecode
    }

    fn __reduce__<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<(Bound<'py, PyAny>, (String,), (Option<String>, usize))> {
        let callable = py.get_type::<Self>().getattr("from_bytecode_json")?;
        Ok((
            callable,
            (self.to_bytecode_json()?,),
            (self.source.clone(), self.max_depth),
        ))
    }

    fn __setstate__(&mut self, state: (Option<String>, usize)) {
        self.source = state.0;
        self.max_depth = state.1;
    }

    /// Evaluate the compiled expression.
    ///
    /// Args:
    ///     vars: A `dict` or `VarContext` mapping variable names (or
    ///         `"{uuid}"` keys) to values (`Decimal`, `int`, `float` or
    ///         numeric `str`); `None` for an empty context.
    ///     gas: Optional gas limit. Light operations cost 1, arithmetic and
    ///         function calls cost 3, `a ^ b` costs 1 + ceil(|b|).
    ///
    /// Returns:
    ///     The result as a `decimal.Decimal`.
    ///
    /// Raises:
    ///     GasExhaustedError: If the gas limit is exceeded.
    ///     ZeroDivisionError: On division by zero.
    ///     OverflowError: On decimal overflow.
    ///     RuntimeError: If a variable is not found.
    ///     ValueError: If `gas` is negative.
    ///
    /// Args:
    ///     vars: A `dict` or `VarContext`; the expression reads what it
    ///         needs and extra keys are ignored.
    ///     gas: Gas budget (default unmetered).
    ///     functions: User callables for names outside the builtin set;
    ///         lazy binding, unused entries inert, built-in names rejected.
    ///
    /// Raises:
    ///     GasExhaustedError: If `gas` runs out mid-expression.
    ///     ValueError: If `gas` is negative, or a `functions` name shadows
    ///         a built-in or is not a valid identifier.
    /// Example:
    ///     >>> expr = CompiledExpression("a + b * 2")
    ///     >>> expr.evaluate({"a": 1, "b": 5}, gas=100)
    ///     Decimal('11')
    ///     >>> expr = CompiledExpression("double(a)")
    ///     >>> expr.evaluate({"a": 21}, functions={"double": lambda x: x * 2})
    ///     Decimal('42')
    ///
    /// Pass `release_gil=False` to always run under the GIL, or
    /// `release_gil=True` to always release it, even for small expressions.
    #[pyo3(signature = (vars = None, gas = None, functions = None, release_gil = None))]
    fn evaluate(
        &self,
        py: Python<'_>,
        vars: Option<Bound<'_, PyAny>>,
        gas: Option<i64>,
        functions: Option<Bound<'_, PyDict>>,
        release_gil: Option<bool>,
    ) -> PyResult<Decimal> {
        let gas_limit = gas_limit_of(gas)?;

        let needed = self.needed_varids();
        let mut ctx = match resolve_vars(vars.as_ref())? {
            Some(Vars::Snapshot(snap)) => snap,
            Some(Vars::Dict(dict)) => {
                let cache = self.key_cache.get_or_init(|| {
                    needed
                        .iter()
                        .map(|vid| {
                            let name = match vid {
                                VarId::Name(s) => s.clone(),
                                // Braced canonical form matches VarId's
                                // Display (variables(), evaluate_batch).
                                VarId::Uuid(_) => vid.to_string().into(),
                            };
                            (vid.clone(), PyString::new(py, &name).unbind())
                        })
                        .collect()
                });
                bind_vars_cached(py, &dict, cache)?
            }
            None => Context::with_capacity(needed.len()),
        };
        if let Some(functions) = functions {
            let called = used_calls(&self.bytecode);
            ctx.functions = bind_functions(&functions, &called)?;
        }

        let result = if should_release_gil(
            self.bytecode
                .len()
                .min(gas_limit.map(|g| g as usize).unwrap_or(usize::MAX)),
            GIL_RELEASE_MIN_OPS,
            release_gil,
        ) {
            py.detach(|| run(&self.bytecode, &ctx, gas_limit))
        } else {
            run(&self.bytecode, &ctx, gas_limit)
        }
        .map_err(map_vm_error)?;

        Ok(result)
    }
}

/// Compile and evaluate an expression in one step.
///
/// Shortcut for `CompiledExpression(expression, max_depth).evaluate(vars,
/// gas, functions, release_gil)`; the compiled form is not retained. The
/// same adaptive GIL release and `release_gil=` override apply.
///
/// Example:
///     >>> import py_matheval
///     >>> py_matheval.evaluate("2 ^ 10")
///     Decimal('1024')
#[pyfunction]
#[cfg_attr(feature = "stub-gen", gen_stub_pyfunction)]
#[pyo3(signature = (expression, vars = None, gas = None, max_depth = None, functions = None, release_gil = None))]
pub(crate) fn evaluate(
    py: Python<'_>,
    expression: &str,
    vars: Option<Bound<'_, PyAny>>,
    gas: Option<i64>,
    max_depth: Option<i64>,
    functions: Option<Bound<'_, PyDict>>,
    release_gil: Option<bool>,
) -> PyResult<Decimal> {
    let compiled = CompiledExpression::new(py, expression, max_depth)?;
    compiled.evaluate(py, vars, gas, functions, release_gil)
}

/// Evaluate many compiled expressions against a single shared variable
/// context.
///
/// Builds the variable context once, then runs every expression in one
/// call, releasing the GIL for the whole batch. Semantics match calling
/// `.evaluate(vars, gas, functions)` on each expression in order; the first
/// failing expression raises and discards the whole batch.
///
/// Args:
///     expressions: A list of `CompiledExpression` objects.
///     vars: A `dict` or `VarContext` shared by all expressions.
///     gas: Gas limit renewed for each expression.
///     functions: User callables shared by all expressions; every name any
///         expression calls must be present, unused entries are inert.
///
/// Raises:
///     GasExhaustedError: If any expression exceeds `gas`.
///     RuntimeError: If any expression fails (e.g. unknown variable).
///     ValueError: If `gas` is negative or a function name shadows a built-in.
///
/// Example:
///     >>> exprs = [CompiledExpression("a + 1"), CompiledExpression("a * 2")]
///     >>> py_matheval.evaluate_shared(exprs, {"a": 2})
///     [Decimal('3'), Decimal('4')]
#[pyfunction]
#[cfg_attr(feature = "stub-gen", gen_stub_pyfunction)]
#[pyo3(signature = (expressions, vars = None, gas = None, functions = None))]
pub(crate) fn evaluate_shared(
    py: Python<'_>,
    expressions: Vec<PyRef<CompiledExpression>>,
    vars: Option<Bound<'_, PyAny>>,
    gas: Option<i64>,
    functions: Option<Bound<'_, PyDict>>,
) -> PyResult<Vec<Decimal>> {
    let gas_limit = gas_limit_of(gas)?;

    let bytecodes: Vec<&Vec<OpCode>> = expressions.iter().map(|e| &e.bytecode).collect();

    // Bind the union of variables used across all expressions; keys that no
    // expression needs are neither validated nor converted. Hash-set dedup
    // keeps this linear: a `Vec::contains` scan made the cost per expression
    // grow with the number of names already accumulated, so a batch of N
    // distinct-name expressions paid O(N²) name comparisons before any
    // evaluation started.
    let ctx = {
        let mut needed: Vec<VarId> = Vec::new();
        let mut seen: std::collections::HashSet<VarId> = std::collections::HashSet::new();
        for e in &expressions {
            for id in e.needed_varids() {
                if seen.insert(id.clone()) {
                    needed.push(id.clone());
                }
            }
        }
        let mut fn_needed: Vec<String> = Vec::new();
        let mut fn_seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for bytecode in &bytecodes {
            for name in used_calls(bytecode) {
                if fn_seen.insert(name.clone()) {
                    fn_needed.push(name);
                }
            }
        }
        let mut ctx = match resolve_vars(vars.as_ref())? {
            Some(Vars::Snapshot(snap)) => snap,
            Some(Vars::Dict(dict)) => bind_vars(&dict, &needed)?,
            None => Context::with_capacity(needed.len()),
        };
        if let Some(functions) = functions {
            ctx.functions = bind_functions(&functions, &fn_needed)?;
        }
        ctx
    };

    py.detach(|| {
        let mut results = Vec::with_capacity(bytecodes.len());
        for bytecode in &bytecodes {
            results.push(run(bytecode, &ctx, gas_limit)?);
        }
        Ok::<_, VmError>(results)
    })
    .map_err(map_vm_error)
}

/// Evaluate many `(expression, vars)` pairs in one call.
///
/// Each pair binds its own context against that expression's cached needed
/// names — no union, no bytecode rescan. All contexts are bound while the
/// GIL is held, then every run executes in a single GIL-free pass.
///
/// Args:
///     pairs: A list of `(expression, vars)` tuples; `vars` is a dict,
///         `VarContext` or `None` for an empty context.
///     gas: Gas limit, renewed for each pair.
///
/// Raises:
///     GasExhaustedError: If any run exceeds `gas`.
///     RuntimeError: If any run fails (e.g. unknown variable).
///     TypeError: If any vars value cannot be converted to Decimal.
///     ValueError: If `gas` is negative.
///
/// Note:
///     All N contexts are alive during the run phase (O(N) memory).
///
/// Example:
///     >>> expr = CompiledExpression("a + b * 2")
///     >>> py_matheval.evaluate_batch([(expr, {"a": 1, "b": 5})])
///     [Decimal('11')]
#[pyfunction]
#[cfg_attr(feature = "stub-gen", gen_stub_pyfunction)]
#[pyo3(signature = (pairs, gas = None))]
pub(crate) fn evaluate_batch(
    py: Python<'_>,
    pairs: Vec<(PyRef<'_, CompiledExpression>, Option<Bound<'_, PyAny>>)>,
    gas: Option<i64>,
) -> PyResult<Vec<Decimal>> {
    let gas_limit = gas_limit_of(gas)?;

    // Phase 1 — bind every pair's context under the GIL; any bind failure
    // aborts before a single run executes.
    let mut contexts = Vec::with_capacity(pairs.len());
    for (expr, vars) in &pairs {
        let needed = expr.needed_varids();
        let ctx = match resolve_vars(vars.as_ref())? {
            Some(Vars::Snapshot(snap)) => snap,
            Some(Vars::Dict(dict)) => {
                let cache = expr.key_cache.get_or_init(|| {
                    needed
                        .iter()
                        .map(|vid| {
                            let name = match vid {
                                VarId::Name(s) => s.clone(),
                                // Braced canonical form matches VarId's
                                // Display.
                                VarId::Uuid(_) => vid.to_string().into(),
                            };
                            (vid.clone(), PyString::new(py, &name).unbind())
                        })
                        .collect()
                });
                bind_vars_cached(py, &dict, cache)?
            }
            None => Context::with_capacity(needed.len()),
        };
        contexts.push(ctx);
    }

    // Phase 2 — one GIL-free pass over all runs.
    let bytecodes: Vec<&Vec<OpCode>> = pairs.iter().map(|(e, _)| &e.bytecode).collect();
    py.detach(|| {
        let mut results = Vec::with_capacity(bytecodes.len());
        for (bytecode, ctx) in bytecodes.iter().zip(&contexts) {
            results.push(run(bytecode, ctx, gas_limit)?);
        }
        Ok::<_, VmError>(results)
    })
    .map_err(map_vm_error)
}

/// Evaluate one expression against many variable dicts in one call.
///
/// Every context is bound while the GIL is held, then every run executes in
/// a single GIL-free pass — one GIL release per batch instead of one per
/// dict. Semantics match calling `.evaluate(vars, gas)` on each dict in
/// order; the first failure raises and discards the whole batch.
///
/// Args:
///     expr: The `CompiledExpression` to evaluate.
///     dicts: One variables argument per result entry (`dict`,
///         `VarContext` or `None`); `None` entries evaluate with an empty
///         context.
///     gas: Gas limit, renewed for each dict.
///
/// Raises:
///     GasExhaustedError: If any run exceeds `gas`.
///     RuntimeError: If any run fails (e.g. unknown variable).
///     TypeError: If any dict value cannot be converted to Decimal.
///     ValueError: If `gas` is negative.
///
/// Note:
///     All N contexts are alive during the run phase (O(N) memory).
///
/// Example:
///     >>> expr = CompiledExpression("a + b * 2")
///     >>> py_matheval.evaluate_many(expr, [{"a": 1, "b": 5}, {"a": 2, "b": 5}])
///     [Decimal('11'), Decimal('12')]
#[pyfunction]
#[cfg_attr(feature = "stub-gen", gen_stub_pyfunction)]
#[pyo3(signature = (expr, dicts, gas = None))]
pub(crate) fn evaluate_many(
    py: Python<'_>,
    expr: PyRef<'_, CompiledExpression>,
    dicts: Vec<Option<Bound<'_, PyAny>>>,
    gas: Option<i64>,
) -> PyResult<Vec<Decimal>> {
    let gas_limit = gas_limit_of(gas)?;

    let needed = expr.needed_varids();
    let cache = expr.key_cache.get_or_init(|| {
        needed
            .iter()
            .map(|vid| {
                let name = match vid {
                    VarId::Name(s) => s.clone(),
                    // Braced canonical form matches VarId's Display.
                    VarId::Uuid(_) => vid.to_string().into(),
                };
                (vid.clone(), PyString::new(py, &name).unbind())
            })
            .collect()
    });

    // Phase 1 — bind every context under the GIL; any bind failure aborts
    // before a single run executes.
    let mut contexts = Vec::with_capacity(dicts.len());
    for dict in &dicts {
        match resolve_vars(dict.as_ref())? {
            Some(Vars::Dict(dict)) => contexts.push(bind_vars_cached(py, &dict, cache)?),
            Some(Vars::Snapshot(snap)) => contexts.push(snap),
            None => contexts.push(Context::with_capacity(needed.len())),
        }
    }

    // Phase 2 — one GIL-free pass over all runs.
    let bytecode = &expr.bytecode;
    py.detach(|| {
        let mut results = Vec::with_capacity(contexts.len());
        for ctx in &contexts {
            results.push(run(bytecode, ctx, gas_limit)?);
        }
        Ok::<_, VmError>(results)
    })
    .map_err(map_vm_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::compile::Compiler;
    use pyo3::types::PyList;
    use pyo3::IntoPyObject;

    // --- Characterization pins (compiler-optimizations track, Task 1) ---

    fn py_keys(py: Python<'_>, key: &Bound<'_, PyAny>) -> VarId {
        let dict = PyDict::new(py);
        dict.set_item(key, 0i64).unwrap();
        let (k, _) = dict.iter().next().unwrap();
        key_to_varid(&k).unwrap()
    }

    #[test]
    fn key_pin_plain_name_stays_name() {
        Python::initialize();
        Python::attach(|py| {
            let key = "a".into_pyobject(py).unwrap().into_any();
            assert_eq!(py_keys(py, &key), VarId::Name(Arc::from("a")));
        });
    }

    #[test]
    fn key_pin_bare_uuid_string_becomes_uuid() {
        Python::initialize();
        Python::attach(|py| {
            let u = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000").unwrap();
            let key = "550e8400-e29b-41d4-a716-446655440000".into_pyobject(py).unwrap().into_any();
            assert_eq!(py_keys(py, &key), VarId::Uuid(u));
        });
    }

    #[test]
    fn key_pin_braced_uuid_string_becomes_uuid() {
        Python::initialize();
        Python::attach(|py| {
            let u = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000").unwrap();
            let key = "{550e8400-e29b-41d4-a716-446655440000}".into_pyobject(py).unwrap().into_any();
            assert_eq!(py_keys(py, &key), VarId::Uuid(u));
        });
    }

    // --- Task 4 pins: needed-names binding + uuid fast-path (RED first) ---

    #[test]
    fn bind_ignores_unused_keys() {
        Python::initialize();
        Python::attach(|py| {
            let dict = PyDict::new(py);
            dict.set_item("a", 1i64).unwrap();
            dict.set_item("junk", "xx").unwrap();
            let needed = vec![VarId::Name(Arc::from("a"))];
            let ctx = bind_vars(&dict, &needed).unwrap();
            assert_eq!(ctx.vars.len(), 1);
            let a = VarId::Name(Arc::from("a"));
            assert_eq!(ctx.vars.get(&a), Some(&Decimal::from(1)));
        });
    }

    #[test]
    fn bind_missing_variable_error_unchanged() {
        Python::initialize();
        Python::attach(|py| {
            let dict = PyDict::new(py);
            dict.set_item("b", 1i64).unwrap();
            let compiled = CompiledExpression::new(py, "a + 1", None).unwrap();
            let err = compiled
                .evaluate(py, Some(dict.clone().into_any()), None, None, None)
                .unwrap_err()
                .to_string();
            assert!(err.contains("Variable not found: a"), "got: {err}");
        });
    }

    /// Pin `evaluate_shared` union binding: variables used by different
    /// expressions in one batch all resolve from the shared vars dict
    /// ([3, 5, 4] = a+b, b+c, c+a with a=1, b=2, c=3).
    #[test]
    fn evaluate_shared_binds_union_across_expressions() {
        Python::initialize();
        Python::attach(|py| {
            let mut objs: Vec<Py<CompiledExpression>> = Vec::new();
            let mut exprs: Vec<PyRef<CompiledExpression>> = Vec::new();
            for src in ["a + b", "b + c", "c + a"] {
                let compiled = CompiledExpression::new(py, src, None).unwrap();
                objs.push(Py::new(py, compiled).unwrap());
            }
            for obj in &objs {
                exprs.push(obj.borrow(py));
            }
            let dict = PyDict::new(py);
            dict.set_item("a", 1i64).unwrap();
            dict.set_item("b", 2i64).unwrap();
            dict.set_item("c", 3i64).unwrap();
            let results = evaluate_shared(py, exprs, Some(dict.into_any()), None, None).unwrap();
            assert_eq!(
                results,
                vec![Decimal::from(3), Decimal::from(5), Decimal::from(4)]
            );
        });
    }

    #[test]
    fn bind_uuid_object_and_braced_string_keys() {
        Python::initialize();
        Python::attach(|py| {
            let u = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000").unwrap();
            let dict = PyDict::new(py);
            dict.set_item(u, 7i64).unwrap();
            let needed = vec![VarId::Uuid(u)];
            let ctx = bind_vars(&dict, &needed).unwrap();
            assert_eq!(ctx.vars.get(&VarId::Uuid(u)), Some(&Decimal::from(7)));

            let dict2 = PyDict::new(py);
            dict2
                .set_item("{550e8400-e29b-41d4-a716-446655440000}", 8i64)
                .unwrap();
            let ctx2 = bind_vars(&dict2, &needed).unwrap();
            assert_eq!(ctx2.vars.get(&VarId::Uuid(u)), Some(&Decimal::from(8)));
        });
    }

    #[test]
    fn bind_needed_key_invalid_value_still_errors() {
        Python::initialize();
        Python::attach(|py| {
            let dict = PyDict::new(py);
            dict.set_item("a", "xx").unwrap();
            let needed = vec![VarId::Name(Arc::from("a"))];
            let err = bind_vars(&dict, &needed).unwrap_err().to_string();
            assert!(
                err.contains("Invalid numeric string for key 'a'"),
                "got: {err}"
            );
        });
    }

    #[test]
    fn bind_const_expr_ignores_whole_dict() {
        Python::initialize();
        Python::attach(|py| {
            let dict = PyDict::new(py);
            dict.set_item("a", PyList::empty(py)).unwrap();
            let needed: Vec<VarId> = Vec::new();
            let ctx = bind_vars(&dict, &needed).unwrap();
            assert_eq!(ctx.vars.len(), 0);
        });
    }

    #[test]
    fn key_pin_non_string_key_is_type_error() {
        Python::initialize();
        Python::attach(|py| {
            let dict = PyDict::new(py);
            dict.set_item(5i64, 0i64).unwrap();
            let (k, _) = dict.iter().next().unwrap();
            let err = key_to_varid(&k).unwrap_err();
            assert_eq!(err.to_string(), "TypeError: Variable keys must be UUID or str");
        });
    }

    #[test]
    fn value_pin_supported_types_convert() {
        Python::initialize();
        Python::attach(|py| {
            let decimal_cls = py.import("decimal").unwrap().getattr("Decimal").unwrap();
            let cases: Vec<(Bound<'_, PyAny>, Decimal)> = vec![
                (
                    decimal_cls.call1(("3.5",)).unwrap(),
                    Decimal::new(35, 1),
                ),
                (
                    2i64.into_pyobject(py).unwrap().into_any(),
                    Decimal::from(2),
                ),
                (
                    0.5f64.into_pyobject(py).unwrap().into_any(),
                    Decimal::new(5, 1),
                ),
                (
                    "1.5".into_pyobject(py).unwrap().into_any(),
                    Decimal::new(15, 1),
                ),
            ];
            for (value, expected) in cases {
                assert_eq!(
                    value_to_decimal(&value, || "a".to_string()).unwrap(),
                    expected
                );
            }
        });
    }

    #[test]
    fn value_pin_bad_numeric_string_is_value_error() {
        Python::initialize();
        Python::attach(|py| {
            let value = "xx".into_pyobject(py).unwrap().into_any();
            let err = value_to_decimal(&value, || "a".to_string()).unwrap_err();
            assert!(
                err.to_string().starts_with("ValueError: Invalid numeric string for key 'a':"),
                "got: {err}"
            );
        });
    }

    #[test]
    fn value_pin_unsupported_type_is_type_error() {
        Python::initialize();
        Python::attach(|py| {
            let value = PyList::empty(py).into_any();
            let err = value_to_decimal(&value, || "a".to_string()).unwrap_err();
            assert!(
                err.to_string().starts_with(
                    "TypeError: Unsupported value type for key 'a': expected Decimal, int, float or str"
                ),
                "got: {err}"
            );
        });
    }

    #[test]
    fn evaluate_uuid_key_forms_all_bind() {
        // Braced string, unbraced string and uuid-object dict keys must all
        // bind to the same VarId::Uuid — end-to-end through evaluate()
        // (covers the lazy key-cache build AND the cached lookup fallbacks).
        Python::initialize();
        Python::attach(|py| {
            let u = "550e8400-e29b-41d4-a716-446655440000";
            let forms = [
                ("{550e8400-e29b-41d4-a716-446655440000}".to_string(), "braced"),
                (u.to_string(), "unbraced"),
            ];
            for (key, label) in &forms {
                let expr = CompiledExpression {
                    bytecode: Compiler::compile_str(&format!("{{{u}}} + 1"), 16).unwrap(),
                    source: None,
                    max_depth: 16,
                    key_cache: OnceLock::new(),
                    needed: OnceLock::new(),
                };
                let dict = PyDict::new(py);
                dict.set_item(key, 10).unwrap();
                assert_eq!(expr.evaluate(py, Some(dict.clone().into_any()), None, None, None).unwrap(), Decimal::from(11), "{label} string key must bind");
            }
            // uuid-object key binds through the object-scan fallback.
            let expr = CompiledExpression {
                bytecode: Compiler::compile_str(&format!("{{{u}}} + 1"), 16).unwrap(),
                source: None,
                max_depth: 16,
                key_cache: OnceLock::new(),
                needed: OnceLock::new(),
            };
            let uuid_mod = py.import("uuid").unwrap();
            let obj = uuid_mod.getattr("UUID").unwrap().call1((u,)).unwrap();
            let dict = PyDict::new(py);
            dict.set_item(obj, 10).unwrap();
            assert_eq!(expr.evaluate(py, Some(dict.clone().into_any()), None, None, None).unwrap(), Decimal::from(11));
        });
    }

    #[test]
    fn evaluate_threads_share_key_cache_safely() {
        // Two threads race the lazy key-cache build while evaluating the
        // same compiled expression; results must stay correct throughout.
        Python::initialize();
        let expr = CompiledExpression {
            bytecode: Compiler::compile_str("a + 1", 16).unwrap(),
            source: None,
            max_depth: 16,
            key_cache: OnceLock::new(),
            needed: OnceLock::new(),
        };
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    Python::attach(|py| {
                        let dict = PyDict::new(py);
                        dict.set_item("a", 41).unwrap();
                        for _ in 0..100 {
                            let got = expr
                                .evaluate(py, Some(dict.clone().into_any()), None, None, None)
                                .unwrap();
                            assert_eq!(got, Decimal::from(42));
                        }
                    });
                });
            }
        });
    }

    #[test]
    fn variables_sorted_unique() {
        let expr = CompiledExpression {
            key_cache: OnceLock::new(),
            needed: OnceLock::new(),
            bytecode: vec![
                OpCode::LoadVar(VarId::Name(Arc::from("b"))),
                OpCode::PushConst(Decimal::from(1)),
                OpCode::LoadVar(VarId::Name(Arc::from("a"))),
                OpCode::LoadVar(VarId::Name(Arc::from("a"))),
                OpCode::LoadVar(VarId::Uuid(
                    Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000").unwrap(),
                )),
                OpCode::Add,
            ],
            source: None,
            max_depth: DEFAULT_MAX_DEPTH,
        };
        assert_eq!(
            expr.variables(),
            vec![
                "a".to_string(),
                "b".to_string(),
                "{550e8400-e29b-41d4-a716-446655440000}".to_string(),
            ]
        );
    }

    #[test]
    fn variables_empty() {
        let expr = CompiledExpression {
            key_cache: OnceLock::new(),
            needed: OnceLock::new(),
            bytecode: vec![OpCode::PushConst(Decimal::from(2))],
            source: None,
            max_depth: DEFAULT_MAX_DEPTH,
        };
        assert!(expr.variables().is_empty());
    }

    #[test]
    fn bind_functions_rejects_builtin_collision_eagerly() {
        Python::initialize();
        Python::attach(|py| {
            let dict = PyDict::new(py);
            dict.set_item("sqrt", py.import("math").unwrap().getattr("sqrt").unwrap()).unwrap();
            let err = bind_functions(&dict, &[]).unwrap_err();
            assert!(err.to_string().contains("collides with a built-in"), "{err}");
        });
    }

    #[test]
    fn bind_functions_is_lazy_about_missing_names() {
        Python::initialize();
        Python::attach(|py| {
            let dict = PyDict::new(py);
            let table = bind_functions(&dict, &["nosuch".to_string()]).unwrap();
            assert!(table.is_empty());
        });
    }

    // --- Characterization pins (binding-perf track, Task 1): the three
    // value_to_decimal fall-through cases + the LoadVar wire format ---

    #[test]
    fn value_pin_big_int_is_exact_decimal() {
        // int > i64::MAX: today's chain Decimal-extract converts via str — exact.
        Python::initialize();
        Python::attach(|py| {
            let value = py.eval(c"2 ** 63", None, None).unwrap();
            let got = value_to_decimal(&value, || "a".to_string()).unwrap();
            assert_eq!(got, Decimal::from_str("9223372036854775808").unwrap());
        });
    }

    #[test]
    fn value_pin_non_finite_float_is_value_error() {
        Python::initialize();
        Python::attach(|py| {
            for src in [c"float('inf')", c"float('nan')"] {
                let value = py.eval(src, None, None).unwrap();
                let err = value_to_decimal(&value, || "a".to_string()).unwrap_err().to_string();
                assert!(err.contains("not finite"), "{}: got {}", src.to_str().unwrap(), err);
            }
        });
    }

    #[test]
    fn value_pin_str_subclass_lying_str_honored() {
        // Raw data "xx" doesn't parse, but today's Decimal-extract calls
        // obj.str() → the override wins. The fast-path rewrite must keep this.
        Python::initialize();
        Python::attach(|py| {
            py.run(c"class S(str):\n    def __str__(self):\n        return '1.5'", None, None).unwrap();
            let value = py.eval(c"S('xx')", None, None).unwrap();
            let got = value_to_decimal(&value, || "a".to_string()).unwrap();
            assert_eq!(got, Decimal::new(15, 1)); // 1.5
        });
    }

    #[test]
    fn value_pin_str_subclass_raw_data_parses_override_wins() {
        // Raw data "2" parses, but pre-rewrite behavior (Decimal-extract →
        // obj.str()) honors the __str__ override → 3. A raw-data fast path on
        // str subclasses would silently return 2 instead.
        Python::initialize();
        Python::attach(|py| {
            py.run(c"class S(str):\n    def __str__(self):\n        return '3'", None, None).unwrap();
            let value = py.eval(c"S('2')", None, None).unwrap();
            let got = value_to_decimal(&value, || "a".to_string()).unwrap();
            assert_eq!(got, Decimal::from(3));
        });
    }

    #[test]
    fn bytecode_json_pin_var_wire_format() {
        let expr = CompiledExpression {
            key_cache: OnceLock::new(),
            needed: OnceLock::new(),
            bytecode: Compiler::compile_str("b + {550e8400-e29b-41d4-a716-446655440000}", 16)
                .unwrap(),
            source: None,
            max_depth: 16,
        };
        assert_eq!(
            expr.to_bytecode_json().unwrap(),
            "[{\"LoadVar\":{\"Name\":\"b\"}},{\"LoadVar\":{\"Uuid\":\"550e8400-e29b-41d4-a716-446655440000\"}},\"Add\"]"
        );
    }

    #[test]
    fn should_release_gil_truth_table() {
        // Some(true) forces a release regardless of size.
        assert!(should_release_gil(0, 2000, Some(true)));
        assert!(should_release_gil(1, 2000, Some(true)));
        assert!(should_release_gil(usize::MAX, 2000, Some(true)));
        // Some(false) never releases.
        assert!(!should_release_gil(0, 2000, Some(false)));
        assert!(!should_release_gil(usize::MAX, 2000, Some(false)));
        // None = auto: release iff est_ops >= min_ops, boundary inclusive.
        assert!(!should_release_gil(1999, 2000, None));
        assert!(should_release_gil(2000, 2000, None));
        assert!(should_release_gil(2001, 2000, None));
    }

    #[test]
    fn release_gil_false_keeps_result_and_gas() {
        Python::initialize();
        Python::attach(|py| {
            // Hand-built: a0 + a1 + ... + a59 (LoadVars defeat constant folding).
            let mut bytecode: Vec<OpCode> = (0..60)
                .map(|i| OpCode::LoadVar(VarId::Name(Arc::from(format!("a{i}")))))
                .collect();
            bytecode.extend(std::iter::repeat_n(OpCode::Add, 59));
            let expr = CompiledExpression {
                key_cache: OnceLock::new(),
                needed: OnceLock::new(),
                bytecode,
                source: None,
                max_depth: 100,
            };
            let dict = PyDict::new(py);
            for i in 0..60 {
                dict.set_item(format!("a{i}"), 1).unwrap();
            }
            // Forced under-GIL run still enforces gas.
            let err = expr
                .evaluate(py, Some(dict.clone().into_any()), Some(10), None, Some(false))
                .unwrap_err();
            assert!(err.to_string().contains("Gas"), "{err}");
            // Forced under-GIL run returns the same exact result.
            let got = expr
                .evaluate(py, Some(dict.into_any()), Some(10_000), None, Some(false))
                .unwrap();
            assert_eq!(got, Decimal::from(60u8));
        });
    }
}
