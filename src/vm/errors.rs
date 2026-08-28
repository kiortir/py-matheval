use std::fmt;
use std::error::Error;

// Базовый тип ошибки для всей VM
#[derive(Debug)]
pub enum VmError {
    CompileError(String),
    RuntimeError(String),
    StackUnderflow,
    DivisionByZero,
    InvalidArgumentCount { expected: usize, got: usize },
    VariableNotFound(String),
    FunctionNotFound(String),
    InvalidDecimalConversion(String),
    Overflow(String),
}

#[derive(Debug)]
pub struct RuntimeError {
    pub opcode: String,
    pub message: String,
    pub stack_trace: Option<String>,
}

    impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VmError::CompileError(msg) => write!(f, "Compilation error: {}", msg),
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
        }
    }
}

impl Error for VmError {}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at opcode '{}'", self.message, self.opcode)?;
        if let Some(trace) = &self.stack_trace {
            write!(f, "\nStack trace:\n{}", trace)?;
        }
        Ok(())
    }
}

impl Error for RuntimeError {}