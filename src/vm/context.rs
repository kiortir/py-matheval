use std::collections::HashMap;
use std::sync::OnceLock;

use rust_decimal::Decimal;
use crate::parser::ast::VarId;

use crate::vm::errors::VmError;

use super::functions;

type BuiltinFn = fn(Vec<Decimal>) -> Result<Decimal, VmError>;

#[derive(Debug)]
pub struct Context {
    pub vars: HashMap<VarId, Decimal>,
    pub functions: &'static HashMap<&'static str, BuiltinFn>,
}

static DEFAULT_FUNCTIONS: OnceLock<HashMap<&'static str, BuiltinFn>> = OnceLock::new();

fn default_functions() -> &'static HashMap<&'static str, BuiltinFn> {
    DEFAULT_FUNCTIONS.get_or_init(|| {
        let mut functions: HashMap<&'static str, BuiltinFn> = HashMap::new();

        functions.insert("add", functions::add);
        functions.insert("mul", functions::multiply);
        functions.insert("max", functions::max);
        functions.insert("round", functions::round);
        functions.insert("sqrt", functions::sqrt);
        functions.insert("min", functions::min);
        functions.insert("abs", functions::abs);
        functions.insert("floor", functions::floor);
        functions.insert("ceil", functions::ceil);
        functions.insert("sum", functions::sum);
        functions.insert("average", functions::average);

        functions
    })
}

impl Context {
    pub fn new() -> Self {
        Self {
            vars: HashMap::new(),
            functions: default_functions(),
        }
    }

    /// Build a context whose variable map is pre-sized for `n` entries,
    /// avoiding rehash growth during binding.
    pub fn with_capacity(n: usize) -> Self {
        Self {
            vars: HashMap::with_capacity(n),
            functions: default_functions(),
        }
    }
}
