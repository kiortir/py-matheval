use std::collections::HashMap;

use rust_decimal::Decimal;
use crate::parser::ast::VarId;

/// The variable half of an evaluation context. Functions are resolved by
/// static dispatch in the VM (`vm::dispatch`) — the builtin set is
/// compile-time static, so there is nothing to store per context.
#[derive(Debug)]
pub struct Context {
    pub vars: HashMap<VarId, Decimal>,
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
            vars: HashMap::with_capacity(n),
        }
    }
}
