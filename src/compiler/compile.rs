use crate::parser::ast::Expr;
use crate::parser::parser::to_ast;
use rust_decimal::{Decimal, MathematicalOps};

use super::bytecode::OpCode;

const UNRESOLVED_JUMP: usize = 0;
pub struct Compiler;

impl Compiler {
    pub fn compile_str(input: &str, max_depth: usize) -> Result<Vec<OpCode>, String> {
        let expr = to_ast(input, max_depth)?;
        Ok(Self::compile_ast(&expr))
    }

    pub fn compile_ast(expr: &Expr) -> Vec<OpCode> {
        let mut out = Vec::new();
        Self::emit(expr, &mut out);
        out
    }

    fn emit(expr: &Expr, out: &mut Vec<OpCode>) {
        match expr {
            Expr::Number(n) => {
                out.push(OpCode::PushConst(*n));
            }

            Expr::Add(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::Add, out) {
                    out.push(OpCode::Add);
                }
            }

            Expr::Sub(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::Sub, out) {
                    out.push(OpCode::Sub);
                }
            }

            Expr::Mul(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::Mul, out) {
                    out.push(OpCode::Mul);
                }
            }

            Expr::Div(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::Div, out) {
                    out.push(OpCode::Div);
                }
            }

            Expr::Neg(a) => {
                Self::emit_neg(a, out);
            }

            Expr::Var(name) => {
                out.push(OpCode::LoadVar(name.clone()));
            }

            Expr::Call(name, args) => {
                if name == "if" && args.len() == 3 {
                    match args.as_slice() {
                        [c, t, f] => Self::emit_ternary_like(c, t, f, out),
                        _ => unreachable!("args.len() == 3 checked above"),
                    }
                } else {
                    for arg in args {
                        Self::emit(arg, out);
                    }
                    out.push(OpCode::Call(name.clone(), args.len()));
                }
            }

            Expr::And(a, b) => {
                // Short-circuit `and`: `a and b` ≡ `a ? (b ? 1 : 0) : 0`.
                // Same normalized 1/0 result the old eager compilation
                // produced, but `b` is evaluated only when `a` is truthy.
                // Reuses the ternary jump pattern.
                let one = Expr::Number(Decimal::ONE);
                let zero = Expr::Number(Decimal::ZERO);
                let b_flag = Expr::Ternary(b.clone(), Box::new(one), Box::new(zero.clone()));
                Self::emit_ternary_like(a, &b_flag, &zero, out);
            }

            Expr::Or(a, b) => {
                // Short-circuit `or`: `a or b` ≡ `a ? 1 : (b ? 1 : 0)`.
                // Same normalized 1/0 result the old eager compilation
                // produced, but `b` is evaluated only when `a` is falsy.
                let one = Expr::Number(Decimal::ONE);
                let zero = Expr::Number(Decimal::ZERO);
                let b_flag =
                    Expr::Ternary(b.clone(), Box::new(one.clone()), Box::new(zero.clone()));
                let one_flag = Expr::Number(Decimal::ONE);
                Self::emit_ternary_like(a, &one_flag, &b_flag, out);
            }

            Expr::Not(a) => {
                Self::emit(a, out);
                out.push(OpCode::Not);
            }

            Expr::Eq(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::Eq, out) {
                    out.push(OpCode::Eq);
                }
            }

            Expr::Ternary(c, t, f) => {
                Self::emit_ternary_like(c, t, f, out);
            }

            Expr::Pow(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::Pow, out) {
                    out.push(OpCode::Pow);
                }
            }

            Expr::FloorDiv(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::FloorDiv, out) {
                    out.push(OpCode::FloorDiv);
                }
            }

            Expr::Mod(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::Mod, out) {
                    out.push(OpCode::Mod);
                }
            }

            Expr::Pos(a) => {
                Self::emit(a, out);
                // VM `Pos` is identity: a folded constant operand needs no
                // extra instruction (decision 3 gas ruling applies).
                if !matches!(out.last(), Some(OpCode::PushConst(_))) {
                    out.push(OpCode::Pos);
                }
            }

            Expr::Ne(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::Ne, out) {
                    out.push(OpCode::Ne);
                }
            }

            Expr::Lt(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::Lt, out) {
                    out.push(OpCode::Lt);
                }
            }

            Expr::Le(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::Le, out) {
                    out.push(OpCode::Le);
                }
            }

            Expr::Gt(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::Gt, out) {
                    out.push(OpCode::Gt);
                }
            }

            Expr::Ge(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                if !Self::try_fold(OpCode::Ge, out) {
                    out.push(OpCode::Ge);
                }
            }
        }
    }

    /// Emits the lazy conditional pattern shared by `cond ? a : b` and
    /// `if(cond, a, b)`: only the selected branch is evaluated.
    fn emit_ternary_like(c: &Expr, t: &Expr, f: &Expr, out: &mut Vec<OpCode>) {
        Self::emit(c, out);
        let jump_if_false = out.len();
        out.push(OpCode::JumpIfFalse(UNRESOLVED_JUMP)); // patch later

        Self::emit(t, out);
        let jump_end = out.len();
        out.push(OpCode::Jump(UNRESOLVED_JUMP));

        let false_start = out.len();
        Self::emit(f, out);

        let end = out.len();

        // patch jumps
        out[jump_if_false] = OpCode::JumpIfFalse(false_start);
        out[jump_end] = OpCode::Jump(end);
    }

    /// Constant-folds a binary op when both operands are already `PushConst`.
    /// Mirrors the exact VM arms in `src/vm/vm.rs` (same checked ops, same
    /// division-by-zero guards). Returns true on fold (two consts replaced by
    /// one); false leaves `op` to be pushed as a runtime instruction.
    fn try_fold(op: OpCode, out: &mut Vec<OpCode>) -> bool {
        if out.len() < 2 {
            return false;
        }
        let idx_b = out.len() - 1;
        let idx_a = out.len() - 2;
        let b = match out[idx_b] {
            OpCode::PushConst(v) => v,
            _ => return false,
        };
        let a = match out[idx_a] {
            OpCode::PushConst(v) => v,
            _ => return false,
        };
        let result = match op {
            OpCode::Add => a.checked_add(b),
            OpCode::Sub => a.checked_sub(b),
            OpCode::Mul => a.checked_mul(b),
            OpCode::Div => {
                if b.is_zero() {
                    return false; // decision 1: keep the runtime error
                }
                a.checked_div(b)
            }
            OpCode::FloorDiv => {
                if b.is_zero() {
                    return false;
                }
                a.checked_div(b).map(|q| q.floor())
            }
            OpCode::Mod => {
                if b.is_zero() {
                    return false;
                }
                a.checked_rem(b)
            }
            OpCode::Pow => {
                // decision 2: compile-time DoS guard — integral |exp| <= 256
                if b.fract() != Decimal::ZERO || b.abs() > Decimal::from(256) {
                    return false;
                }
                a.checked_powd(b)
            }
            OpCode::Eq => Some(if a == b { Decimal::ONE } else { Decimal::ZERO }),
            OpCode::Ne => Some(if a != b { Decimal::ONE } else { Decimal::ZERO }),
            OpCode::Lt => Some(if a < b { Decimal::ONE } else { Decimal::ZERO }),
            OpCode::Le => Some(if a <= b { Decimal::ONE } else { Decimal::ZERO }),
            OpCode::Gt => Some(if a > b { Decimal::ONE } else { Decimal::ZERO }),
            OpCode::Ge => Some(if a >= b { Decimal::ONE } else { Decimal::ZERO }),
            _ => return false, // Not and control ops never fold (decision 4)
        };
        match result {
            Some(v) => {
                out.truncate(idx_a);
                out.push(OpCode::PushConst(v));
                true
            }
            None => false, // overflow stays runtime, like the VM
        }
    }

    /// Unary Neg folds when its operand is a constant (Pos is identity in the
    /// VM, so a folded operand needs no extra instruction at all).
    fn emit_neg(expr: &Expr, out: &mut Vec<OpCode>) {
        Self::emit(expr, out);
        let folded = match out.last() {
            Some(OpCode::PushConst(v)) => Some(-*v),
            _ => None,
        };
        match folded {
            Some(v) => {
                out.pop();
                out.push(OpCode::PushConst(v));
            }
            None => out.push(OpCode::Neg),
        }
    }
}

#[cfg(test)]
mod fold_pins {
    use super::*;
    use crate::parser::ast::VarId;
    use rust_decimal::Decimal;

    #[test]
    fn folds_arithmetic_chain_to_single_const() {
        assert_eq!(
            Compiler::compile_str("2 * 3 + 7 / 2 - 1", 512).unwrap(),
            vec![OpCode::PushConst(Decimal::new(85, 1))] // 8.5
        );
    }

    #[test]
    fn fold_exact_decimal_addition() {
        // Review Focus 1: Decimal exactness — 0.1 + 0.2 must fold to exact 0.3
        assert_eq!(
            Compiler::compile_str("0.1 + 0.2", 512).unwrap(),
            vec![OpCode::PushConst(Decimal::new(3, 1))]
        );
    }

    #[test]
    fn div_by_zero_stays_runtime() {
        // decision 1: `1 / 0` must keep raising at evaluate time
        assert_eq!(
            Compiler::compile_str("1 / 0", 512).unwrap(),
            vec![
                OpCode::PushConst(Decimal::ONE),
                OpCode::PushConst(Decimal::ZERO),
                OpCode::Div
            ]
        );
    }

    #[test]
    fn pow_folds_below_cap_and_keeps_overflow_runtime() {
        // decision 2: fold only integral |exp| <= 256; overflow stays runtime
        assert_eq!(
            Compiler::compile_str("2 ^ 10", 512).unwrap(),
            vec![OpCode::PushConst(Decimal::from(1024))]
        );
        assert_eq!(
            Compiler::compile_str("1 ^ 257", 512).unwrap(),
            vec![
                OpCode::PushConst(Decimal::ONE),
                OpCode::PushConst(Decimal::from(257)),
                OpCode::Pow
            ]
        );
        assert_eq!(
            Compiler::compile_str("2 ^ 256", 512).unwrap(),
            vec![
                OpCode::PushConst(Decimal::from(2)),
                OpCode::PushConst(Decimal::from(256)),
                OpCode::Pow
            ]
        );
    }

    #[test]
    fn comparisons_fold_to_bool_consts() {
        assert_eq!(
            Compiler::compile_str("1 < 2", 512).unwrap(),
            vec![OpCode::PushConst(Decimal::ONE)]
        );
        assert_eq!(
            Compiler::compile_str("2 < 1", 512).unwrap(),
            vec![OpCode::PushConst(Decimal::ZERO)]
        );
    }

    #[test]
    fn neg_folds_var_does_not() {
        assert_eq!(
            Compiler::compile_str("-(-5)", 512).unwrap(),
            vec![OpCode::PushConst(Decimal::from(5))]
        );
        assert_eq!(
            Compiler::compile_str("-a", 512).unwrap(),
            vec![OpCode::LoadVar(VarId::Name("a".into())), OpCode::Neg]
        );
    }

    #[test]
    fn neg_const_folds_to_single_push() {
        // The lexer no longer glues `-` into literals; `-1` must stay one op (gas 1).
        assert_eq!(
            Compiler::compile_str("-1", 512).unwrap(),
            vec![OpCode::PushConst(Decimal::from(-1))]
        );
    }

    #[test]
    fn logic_ops_never_fold() {
        // decision 4: short-circuit semantics stay runtime even on constants.
        // `1 and 1` desugars to `1 ? (1 ? 1 : 0) : 0` — the lazy ternary
        // jump pattern — so no fold happens and no eager logic opcode
        // exists anywhere in the emitted stream.
        assert_eq!(
            Compiler::compile_str("1 and 1", 512).unwrap(),
            vec![
                OpCode::PushConst(Decimal::ONE),  // cond `1`
                OpCode::JumpIfFalse(8),           // falsy → outer false: 0
                OpCode::PushConst(Decimal::ONE),  // inner cond `1`
                OpCode::JumpIfFalse(6),           // falsy → inner false: 0
                OpCode::PushConst(Decimal::ONE),  // inner true: 1
                OpCode::Jump(7),                  // skip inner false
                OpCode::PushConst(Decimal::ZERO), // inner false: 0
                OpCode::Jump(9),                  // skip outer false
                OpCode::PushConst(Decimal::ZERO), // outer false: 0
            ]
        );
    }
}
