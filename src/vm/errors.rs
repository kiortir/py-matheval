use std::fmt;
use std::error::Error;

#[derive(Debug)]
pub enum VmError {
    RuntimeError(String),
    StackUnderflow,
    DivisionByZero,
    InvalidArgumentCount { expected: usize, got: usize },
    VariableNotFound(String),
    FunctionNotFound(String),
    InvalidDecimalConversion(String),
    Overflow(String),
    OutOfGas { limit: u64, cost: u64, remaining: u64 },
}

impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VmError::RuntimeError(err) => write!(f, "Runtime error: {}", err),
            VmError::StackUnderflow => write!(f, "Stack underflow: not enough values on stack"),
            VmError::DivisionByZero => write!(f, "Division by zero"),
            VmError::InvalidArgumentCount { expected, got } => {
                write!(f, "Invalid argument count: expected {}, got {}", expected, got)
            }
            VmError::VariableNotFound(name) => write!(f, "Variable not found: {}", name),
            VmError::FunctionNotFound(name) => write!(f, "Function not found: {}", name),
            VmError::InvalidDecimalConversion(msg) => write!(f, "Invalid Decimal conversion: {}", msg),
            VmError::Overflow(msg) => write!(f, "Overflow: {}", msg),
            VmError::OutOfGas { limit, cost, remaining } => write!(
                f,
                "Out of gas: instruction cost {} exceeds remaining {} (limit {})",
                cost, remaining, limit
            ),
        }
    }
}

impl Error for VmError {}