//! `VarContext` — a pre-converted variable table.
//!
//! Construction and `update()` eagerly convert every entry through the same
//! `key_to_varid` / `value_to_decimal` pipeline the dict path uses, so a
//! context costs no per-call conversion: run entry points clone the inner
//! [`Context`] at the call boundary and hand the clone to the VM.
//!
//! The class is `#[pyclass(frozen)]` around a `Mutex<Context>`: snapshots
//! are taken under a short lock, never held across the detached phase, and
//! a concurrent `update()` during an in-flight `evaluate()` is never
//! reflected in that run — and never raises a borrow-conflict error, even
//! on free-threaded CPython.

use std::sync::Mutex;

#[cfg(feature = "stub-gen")]
use pyo3_stub_gen::derive::{gen_stub_pyclass, gen_stub_pymethods};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::PyDict;

use crate::vm::context::Context;

use super::expr::{key_to_varid, value_to_decimal};

/// A pre-converted variable table for repeated evaluation.
///
/// Constructing or `update()`-ing converts every entry eagerly — values the
/// dict path would silently ignore as unused are rejected here. Evaluation
/// clones the converted table instead of re-reading Python values, so a
/// rule engine reusing one table skips conversion entirely.
///
/// A `VarContext` is accepted anywhere a vars `dict` is accepted
/// (`CompiledExpression.evaluate`, `evaluate`, `evaluate_shared`,
/// `evaluate_batch`, `evaluate_many`). It is deliberately not a mapping and
/// is not picklable — the `dict` remains the portable form.
///
/// Examples
/// --------
/// >>> from py_matheval import CompiledExpression, VarContext
/// >>> ctx = VarContext({"a": 1, "b": 5})
/// >>> CompiledExpression("a + b * 2").evaluate(ctx)
/// Decimal('11')
#[pyclass(frozen)]
#[cfg_attr(feature = "stub-gen", gen_stub_pyclass)]
#[derive(Debug)]
pub(crate) struct VarContext {
    ctx: Mutex<Context>,
}

#[pymethods]
#[cfg_attr(feature = "stub-gen", gen_stub_pymethods)]
impl VarContext {
    #[new]
    #[pyo3(signature = (data = None))]
    fn new(data: Option<&Bound<'_, PyDict>>) -> PyResult<Self> {
        let ctx = match data {
            Some(dict) => convert_all(dict)?,
            None => Context::new(),
        };
        Ok(Self {
            ctx: Mutex::new(ctx),
        })
    }

    /// Merge `data` into the table, converting every entry eagerly.
    ///
    /// The update is atomic: if any entry fails to convert, the table is
    /// left unchanged.
    fn update(&self, data: &Bound<'_, PyDict>) -> PyResult<()> {
        let converted = convert_all(data)?;
        // A poisoned lock (a thread panicked while holding it) makes this a
        // silent no-op; practically unreachable — the lock scope is plain
        // inserts. All fallbacks keep the API total instead of panicking.
        if let Ok(mut guard) = self.ctx.lock() {
            for (vid, dec) in converted.vars {
                guard.vars.insert(vid, dec);
            }
        }
        Ok(())
    }

    /// Remove every entry.
    fn clear(&self) {
        // Poisoned-lock fallback: no-op (see `update`).
        if let Ok(mut guard) = self.ctx.lock() {
            guard.vars.clear();
        }
    }

    fn __len__(&self) -> usize {
        // Poisoned-lock fallback: reports 0 (see `update`).
        self.ctx.lock().map(|g| g.vars.len()).unwrap_or(0)
    }

    fn __repr__(&self) -> String {
        match self.ctx.lock() {
            Ok(guard) => {
                // VarId's Display is the canonical key text: bare name for
                // Name, braced form for Uuid — render every entry so repr
                // agrees with __len__.
                let mut entries: Vec<(String, rust_decimal::Decimal)> = guard
                    .vars
                    .iter()
                    .map(|(vid, dec)| (vid.to_string(), *dec))
                    .collect();
                entries.sort_by(|a, b| a.0.cmp(&b.0));
                let body: Vec<String> = entries
                    .into_iter()
                    .map(|(key, dec)| format!("'{key}': Decimal('{dec}')"))
                    .collect();
                format!("VarContext({{{}}})", body.join(", "))
            }
            // A poisoned lock means a thread panicked while holding it —
            // practically unreachable (all lock scopes are plain inserts and
            // clones); the fallbacks keep the API total instead of panicking.
            Err(_) => "VarContext(<poisoned>)".to_string(),
        }
    }
}

/// A resolved vars argument: a dict still to bind, or an already-converted
/// snapshot taken from a `VarContext`.
pub(crate) enum Vars<'py> {
    Dict(Bound<'py, PyDict>),
    Snapshot(Context),
}

/// Resolve a vars-shaped argument at a run entry point.
///
/// A `VarContext` is snapshotted (clone under its lock, no per-value
/// conversion); a `dict` is passed through for the caller's bind path;
/// `None` resolves to no context; anything else is the contract TypeError.
pub(crate) fn resolve_vars<'py>(
    arg: Option<&Bound<'py, PyAny>>,
) -> PyResult<Option<Vars<'py>>> {
    let Some(any) = arg else {
        return Ok(None);
    };
    if let Ok(vc) = any.downcast::<VarContext>() {
        return Ok(Some(Vars::Snapshot(snapshot(&vc.borrow()))));
    }
    if let Ok(dict) = any.cast::<PyDict>() {
        return Ok(Some(Vars::Dict(dict.clone())));
    }
    Err(PyTypeError::new_err(
        "vars must be a dict, VarContext or None",
    ))
}

/// Clone the converted table (call-boundary snapshot).
// Dead code until the run entry points consume it (next task); the cdylib
// build cannot see that consumer, same as Context::new.
#[allow(dead_code)]
pub(crate) fn snapshot(vc: &VarContext) -> Context {
    vc.ctx
        .lock()
        .map(|guard| Context {
            vars: guard.vars.clone(),
            functions: std::collections::HashMap::new(),
        })
        // Poisoned-lock fallback: an empty table (see `update`).
        .unwrap_or_else(|_| Context::new())
}

/// Convert every `(key, value)` of `dict` into the VM's context map.
///
/// Eager and total: every entry converts or the whole call fails, so a
/// partially built table is never observable. Keys route through the same
/// `key_to_varid` rules as dict binding (strings, `"{uuid}"` forms, UUID
/// objects); values through the same `value_to_decimal` dispatch and error
/// texts, which name the offending key.
fn convert_all(dict: &Bound<'_, PyDict>) -> PyResult<Context> {
    let mut ctx = Context::with_capacity(dict.len());
    for (key, value) in dict.iter() {
        let vid = key_to_varid(&key)?;
        let key_desc = || key.to_string();
        let dec = value_to_decimal(&value, key_desc)?;
        ctx.vars.insert(vid, dec);
    }
    Ok(ctx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::ast::VarId;
    use std::sync::Arc;

    fn vc_from(py: Python<'_>, items: &[(&str, f64)]) -> VarContext {
        let dict = PyDict::new(py);
        for (k, v) in items {
            dict.set_item(*k, *v).unwrap();
        }
        VarContext::new(Some(&dict)).unwrap()
    }

    fn vc_from_any(dict: &Bound<'_, PyDict>) -> PyResult<VarContext> {
        VarContext::new(Some(dict))
    }

    /// Eager rejection: a junk value fails at construction, where the dict
    /// path would silently ignore the unused key.
    #[test]
    fn varcontext_eager_rejection() {
        Python::initialize();
        Python::attach(|py| {
            let dict = PyDict::new(py);
            dict.set_item("good", 1).unwrap();
            dict.set_item("junk", "xx").unwrap();
            let err = vc_from_any(&dict).unwrap_err();
            assert!(
                err.to_string().contains("Invalid numeric string"),
                "{err}"
            );

            let bad_key = PyDict::new(py);
            bad_key.set_item(5, 1).unwrap();
            let err = vc_from_any(&bad_key).unwrap_err();
            assert!(!err.to_string().is_empty(), "{err}");
        });
    }

    /// Snapshot equals the dict path's context for the same data.
    #[test]
    fn varcontext_snapshot_matches_dict_path() {
        Python::initialize();
        Python::attach(|py| {
            let vc = vc_from(py, &[("a", 1.0), ("b", 2.5)]);
            let snap = snapshot(&vc);
            let a = VarId::Name(Arc::from("a"));
            let b = VarId::Name(Arc::from("b"));
            assert_eq!(snap.vars.get(&a), Some(&rust_decimal::Decimal::from(1)));
            assert_eq!(snap.vars.get(&b), Some(&rust_decimal::Decimal::new(25, 1)));
        });
    }

    /// A failed update is atomic: the table keeps exactly its prior entries.
    #[test]
    fn varcontext_failed_update_leaves_context_unchanged() {
        Python::initialize();
        Python::attach(|py| {
            let vc = vc_from(py, &[("a", 1.0)]);
            let bad = PyDict::new(py);
            bad.set_item("c", [1]).unwrap();
            let err = vc.update(&bad).unwrap_err();
            assert!(!err.to_string().is_empty(), "{err}");
            let snap = snapshot(&vc);
            assert_eq!(snap.vars.len(), 1, "failed update must not mutate");
            assert!(snap.vars.contains_key(&VarId::Name(Arc::from("a"))));
        });
    }

    /// A successful update merges and is visible in the next snapshot.
    #[test]
    fn varcontext_update_merges() {
        Python::initialize();
        Python::attach(|py| {
            let vc = vc_from(py, &[("a", 1.0)]);
            let more = PyDict::new(py);
            more.set_item("b", 2.5).unwrap();
            vc.update(&more).unwrap();
            let snap = snapshot(&vc);
            assert_eq!(snap.vars.len(), 2);
            assert_eq!(
                snap.vars.get(&VarId::Name(Arc::from("b"))),
                Some(&rust_decimal::Decimal::new(25, 1))
            );
        });
    }
}
