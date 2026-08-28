use std::collections::HashMap;

use rust_decimal::Decimal;
use crate::parser::ast::VarId;

use crate::vm::errors::VmError;

use super::functions;

pub struct Context {
    pub vars: HashMap<VarId, Decimal>,
    pub functions: HashMap<String, fn(Vec<Decimal>) -> Result<Decimal, VmError>>,
}

impl Context {
    pub fn new() -> Self {
        Self {
            vars: HashMap::new(),
            functions: Self::default_functions(),
        }
    }

    fn default_functions() -> HashMap<String, fn(Vec<Decimal>) -> Result<Decimal, VmError>> {
        let mut functions: HashMap<String, fn(Vec<Decimal>) -> Result<Decimal, VmError>> =
            HashMap::new();

        functions.insert("add".to_string(), functions::add);
        functions.insert("mul".to_string(), functions::multiply);
        functions.insert("max".to_string(), functions::max);
        functions.insert("round".to_string(), functions::round);
        functions.insert("sqrt".to_string(), functions::sqrt);
        functions.insert("min".to_string(), functions::min);
        functions.insert("abs".to_string(), functions::abs);
        functions.insert("floor".to_string(), functions::floor);
        functions.insert("ceil".to_string(), functions::ceil);
        functions.insert("sum".to_string(), functions::sum);
        functions.insert("average".to_string(), functions::average);

        functions
    }
}
