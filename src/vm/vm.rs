use rust_decimal::{Decimal, MathematicalOps};

use super::context::Context;
use crate::compiler::bytecode::OpCode;

pub fn run(bytecode: &[OpCode], ctx: &Context) -> Result<Decimal, String> {
    let mut stack: Vec<Decimal> = Vec::new();
    let mut ip = 0;

    while ip < bytecode.len() {
        match &bytecode[ip] {
            OpCode::PushConst(v) => {
                stack.push(*v);
                ip += 1;
            }

            OpCode::Add => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                stack.push(a + b);
                ip += 1;
            }

            OpCode::Sub => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                stack.push(a - b);
                ip += 1;
            }

            OpCode::Mul => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                stack.push(a * b);
                ip += 1;
            }

            OpCode::Pow => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                stack.push(a.powd(b));
                ip += 1;
            }

            OpCode::Div => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                if b == Decimal::ZERO {
                    return Err("Division by zero".to_string());
                }
                stack.push(a / b);
                ip += 1;
            }

            OpCode::FloorDiv => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                if b == Decimal::ZERO {
                    return Err("Division by zero".to_string());
                }
                let div_result = a / b;
                stack.push(div_result.floor());
                ip += 1;
            }

            OpCode::Neg => {
                let a = stack.pop().ok_or("Stack underflow")?;
                stack.push(-a);
                ip += 1;
            }

            OpCode::LoadVar(name) => {
                let value = ctx
                    .vars
                    .get(name)
                    .ok_or_else(|| format!("Variable not found: {}", name))?;
                stack.push(*value);
                ip += 1;
            }

            OpCode::Call(name, argc) => {
                let mut args = Vec::new();
                for _ in 0..*argc {
                    args.push(stack.pop().ok_or("Stack underflow")?);
                }
                args.reverse();

                let func = ctx
                    .functions
                    .get(name)
                    .ok_or_else(|| format!("Function not found: {}", name))?;
                let result = func(args).map_err(|e| e.to_string())?;
                stack.push(result);
                ip += 1;
            }

            OpCode::And => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                let result = if a != Decimal::ZERO && b != Decimal::ZERO {
                    Decimal::ONE
                } else {
                    Decimal::ZERO
                };
                stack.push(result);
                ip += 1;
            }

            OpCode::Or => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                let result = if a != Decimal::ZERO || b != Decimal::ZERO {
                    Decimal::ONE
                } else {
                    Decimal::ZERO
                };
                stack.push(result);
                ip += 1;
            }

            OpCode::Not => {
                let a = stack.pop().ok_or("Stack underflow")?;
                let result = if a == Decimal::ZERO {
                    Decimal::ONE
                } else {
                    Decimal::ZERO
                };
                stack.push(result);
                ip += 1;
            }

            OpCode::Eq => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                let result = if a == b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }

            OpCode::Jump(addr) => {
                ip = *addr;
            }

            OpCode::JumpIfFalse(addr) => {
                let cond = stack.pop().ok_or("Stack underflow")?;
                if cond == Decimal::ZERO {
                    ip = *addr;
                } else {
                    ip += 1;
                }
            }
            OpCode::Mod => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                stack.push(a % b);
                ip += 1;
            }
            OpCode::Pos => {
                let a = stack.pop().ok_or("Stack underflow")?;
                stack.push(a);
                ip += 1;
            }
            OpCode::Ne => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                let result = if a != b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
            OpCode::Lt => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                let result = if a < b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
            OpCode::Le => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                let result = if a <= b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
            OpCode::Gt => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                let result = if a > b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
            OpCode::Ge => {
                let b = stack.pop().ok_or("Stack underflow")?;
                let a = stack.pop().ok_or("Stack underflow")?;
                let result = if a >= b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
        }
    }

    if stack.len() != 1 {
        return Err(format!("Invalid stack size at end: {}", stack.len()));
    }

    Ok(stack.pop().unwrap())
}
