use std::collections::HashMap;

use rust_decimal::Decimal;
use pyo3::types::PyAny;
use pyo3::Py;
use crate::parser::ast::VarId;

/// Evaluation context: the variable map plus the per-call table of
/// user-registered callables (`functions=` kwarg). Builtins stay resolved
/// by static dispatch in the VM (`vm::dispatch`); entries here shadow them
/// only for names present in the table.
#[derive(Debug)]
pub struct Context {
    pub vars: HashMap<VarId, Decimal, ahash::RandomState>,
    pub functions: HashMap<String, Py<PyAny>>,
}

impl Context {
    /// Empty context. Kept as a thin wrapper for external constructors
    /// (the crate's own paths use `with_capacity`).
    // The cdylib build cannot see external Rust consumers, so the lint
    // cannot know this pub item is API.
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    /// Build a context whose variable map is pre-sized for `n` entries,
    /// avoiding rehash growth during binding.
    pub fn with_capacity(n: usize) -> Self {
        Self {
            vars: HashMap::with_capacity_and_hasher(n, ahash::RandomState::new()),
            functions: HashMap::new(),
        }
    }
}
