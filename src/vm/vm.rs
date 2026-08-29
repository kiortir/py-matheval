use rust_decimal::{Decimal, MathematicalOps};

use super::context::Context;
use super::gas::{opcode_cost, GasMeter};
use super::errors::VmError;
use crate::compiler::bytecode::OpCode;

fn checked_op(v: Option<Decimal>, op: &str) -> Result<Decimal, VmError> {
    v.ok_or_else(|| VmError::Overflow(format!("{} overflow: result out of Decimal range", op)))
}

pub fn run(bytecode: &[OpCode], ctx: &Context, gas: Option<u64>) -> Result<Decimal, VmError> {
    let mut stack: Vec<Decimal> = Vec::new();
    let mut ip = 0;
    let mut meter = gas.map(GasMeter::new);

    while ip < bytecode.len() {
        if let Some(m) = meter.as_mut() {
            m.charge(opcode_cost(&bytecode[ip], &stack))?;
        }
        match &bytecode[ip] {
            OpCode::PushConst(v) => {
                stack.push(*v);
                ip += 1;
            }

            OpCode::Add => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                stack.push(checked_op(a.checked_add(b), "Addition")?);
                ip += 1;
            }

            OpCode::Sub => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                stack.push(checked_op(a.checked_sub(b), "Subtraction")?);
                ip += 1;
            }

            OpCode::Mul => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                stack.push(checked_op(a.checked_mul(b), "Multiplication")?);
                ip += 1;
            }

            OpCode::Pow => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                stack.push(a.checked_powd(b).ok_or_else(|| {
                    VmError::Overflow(format!(
                        "Pow overflow: {}^{} exceeds Decimal range (max ~7.9e28)",
                        a, b
                    ))
                })?);
                ip += 1;
            }

            OpCode::Div => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                if b == Decimal::ZERO {
                    return Err(VmError::DivisionByZero);
                }
                stack.push(checked_op(a.checked_div(b), "Division")?);
                ip += 1;
            }

            OpCode::FloorDiv => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                if b == Decimal::ZERO {
                    return Err(VmError::DivisionByZero);
                }
                let q = checked_op(a.checked_div(b), "Division")?;
                stack.push(q.floor());
                ip += 1;
            }

            OpCode::Neg => {
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                stack.push(-a);
                ip += 1;
            }

            OpCode::LoadVar(name) => {
                let value = ctx
                    .vars
                    .get(name)
                    .ok_or_else(|| VmError::VariableNotFound(name.to_string()))?;
                stack.push(*value);
                ip += 1;
            }

            OpCode::Call(name, argc) => {
                let mut args = Vec::new();
                for _ in 0..*argc {
                    args.push(stack.pop().ok_or(VmError::StackUnderflow)?);
                }
                args.reverse();

                let func = ctx
                    .functions
                    .get(name.as_str())
                    .ok_or_else(|| VmError::FunctionNotFound(name.clone()))?;
                let result = func(args)?;
                stack.push(result);
                ip += 1;
            }

            OpCode::And => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a != Decimal::ZERO && b != Decimal::ZERO {
                    Decimal::ONE
                } else {
                    Decimal::ZERO
                };
                stack.push(result);
                ip += 1;
            }

            OpCode::Or => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a != Decimal::ZERO || b != Decimal::ZERO {
                    Decimal::ONE
                } else {
                    Decimal::ZERO
                };
                stack.push(result);
                ip += 1;
            }

            OpCode::Not => {
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a == Decimal::ZERO {
                    Decimal::ONE
                } else {
                    Decimal::ZERO
                };
                stack.push(result);
                ip += 1;
            }

            OpCode::Eq => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a == b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }

            OpCode::Jump(addr) => {
                ip = *addr;
            }

            OpCode::JumpIfFalse(addr) => {
                let cond = stack.pop().ok_or(VmError::StackUnderflow)?;
                if cond == Decimal::ZERO {
                    ip = *addr;
                } else {
                    ip += 1;
                }
            }
            OpCode::Mod => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                if b == Decimal::ZERO {
                    return Err(VmError::DivisionByZero);
                }
                stack.push(checked_op(a.checked_rem(b), "Modulo")?);
                ip += 1;
            }
            OpCode::Pos => {
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                stack.push(a);
                ip += 1;
            }
            OpCode::Ne => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a != b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
            OpCode::Lt => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a < b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
            OpCode::Le => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a <= b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
            OpCode::Gt => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a > b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
            OpCode::Ge => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a >= b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
        }
    }

    if stack.len() != 1 {
        return Err(VmError::RuntimeError(format!(
            "Invalid stack size at end: {}",
            stack.len()
        )));
    }

    Ok(stack.pop().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::compile::Compiler;
    use crate::vm::errors::VmError;

    #[test]
    fn gas_limit_nine_allows_exact_expression() {
        let bytecode = Compiler::compile_str("1+2*3", 1024).unwrap();
        let ctx = Context::new();
        assert_eq!(run(&bytecode, &ctx, Some(9)).unwrap(), Decimal::from(7));
    }

    #[test]
    fn gas_limit_eight_stops_expression() {
        let bytecode = Compiler::compile_str("1+2*3", 1024).unwrap();
        let ctx = Context::new();
        assert!(matches!(run(&bytecode, &ctx, Some(8)), Err(VmError::OutOfGas { .. })));
    }

    #[test]
    fn gas_none_is_unmetered() {
        let bytecode = Compiler::compile_str("1+1", 1024).unwrap();
        let ctx = Context::new();
        assert_eq!(run(&bytecode, &ctx, None).unwrap(), Decimal::from(2));
    }
}
