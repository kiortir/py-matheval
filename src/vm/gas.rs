use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, MathematicalOps};

use super::errors::VmError;
use crate::compiler::bytecode::OpCode;

pub struct GasMeter {
    limit: u64,
    spent: u64,
}

impl GasMeter {
    pub fn new(limit: u64) -> Self {
        GasMeter { limit, spent: 0 }
    }

    pub fn charge(&mut self, cost: u64) -> Result<(), VmError> {
        let remaining = self.limit - self.spent;
        if cost > remaining {
            return Err(VmError::OutOfGas { limit: self.limit, cost, remaining });
        }
        self.spent += cost;
        Ok(())
    }
}

pub fn opcode_cost(op: &OpCode, stack: &[Decimal]) -> u64 {
    match op {
        OpCode::Add
        | OpCode::Sub
        | OpCode::Mul
        | OpCode::Div
        | OpCode::FloorDiv
        | OpCode::Mod
        | OpCode::Call(..) => 3,
        OpCode::Pow => {
            let exponent = stack
                .last()
                .map(|b| b.abs().ceil().to_u64().unwrap_or(u64::MAX))
                .unwrap_or(0);
            1u64.saturating_add(exponent)
        }
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_ops_cost_one() {
        assert_eq!(opcode_cost(&OpCode::PushConst(Decimal::ONE), &[]), 1);
        assert_eq!(opcode_cost(&OpCode::Jump(0), &[]), 1);
        assert_eq!(opcode_cost(&OpCode::JumpIfFalse(0), &[]), 1);
        assert_eq!(opcode_cost(&OpCode::Eq, &[]), 1);
        assert_eq!(opcode_cost(&OpCode::Not, &[]), 1);
        assert_eq!(opcode_cost(&OpCode::Neg, &[]), 1);
    }

    #[test]
    fn arithmetic_and_call_cost_three() {
        assert_eq!(opcode_cost(&OpCode::Add, &[]), 3);
        assert_eq!(opcode_cost(&OpCode::Sub, &[]), 3);
        assert_eq!(opcode_cost(&OpCode::Mul, &[]), 3);
        assert_eq!(opcode_cost(&OpCode::Div, &[]), 3);
        assert_eq!(opcode_cost(&OpCode::FloorDiv, &[]), 3);
        assert_eq!(opcode_cost(&OpCode::Mod, &[]), 3);
        assert_eq!(opcode_cost(&OpCode::Call("max".to_string(), 2), &[]), 3);
    }

    #[test]
    fn pow_cost_scales_with_exponent() {
        let s = vec![Decimal::from(2), Decimal::from(1000)];
        assert_eq!(opcode_cost(&OpCode::Pow, &s), 1001);
    }

    #[test]
    fn pow_cost_fractional_and_negative() {
        let s = vec![Decimal::from(2), Decimal::new(5, 1)];
        assert_eq!(opcode_cost(&OpCode::Pow, &s), 2);
        let s = vec![Decimal::from(2), Decimal::from(-5)];
        assert_eq!(opcode_cost(&OpCode::Pow, &s), 6);
    }

    #[test]
    fn pow_cost_empty_stack_is_one() {
        assert_eq!(opcode_cost(&OpCode::Pow, &[]), 1);
    }

    #[test]
    fn meter_exact_boundary() {
        let mut m = GasMeter::new(9);
        assert!(m.charge(9).is_ok());
        assert!(matches!(m.charge(1), Err(VmError::OutOfGas { limit: 9, cost: 1, remaining: 0 })));
    }

    #[test]
    fn meter_accumulates() {
        let mut m = GasMeter::new(10);
        assert!(m.charge(3).is_ok());
        assert!(m.charge(3).is_ok());
        assert!(matches!(m.charge(5), Err(VmError::OutOfGas { limit: 10, cost: 5, remaining: 4 })));
    }

    #[test]
    fn meter_limit_zero() {
        let mut m = GasMeter::new(0);
        assert!(matches!(m.charge(1), Err(VmError::OutOfGas { limit: 0, cost: 1, remaining: 0 })));
    }
}