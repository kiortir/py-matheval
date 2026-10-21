use crate::parser::ast::Expr;
use crate::parser::parser::to_ast;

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
                out.push(OpCode::Add);
            }

            Expr::Sub(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::Sub);
            }

            Expr::Mul(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::Mul);
            }

            Expr::Div(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::Div);
            }

            Expr::Neg(a) => {
                Self::emit(a, out);
                out.push(OpCode::Neg);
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
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::And);
            }

            Expr::Or(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::Or);
            }

            Expr::Not(a) => {
                Self::emit(a, out);
                out.push(OpCode::Not);
            }

            Expr::Eq(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::Eq);
            }

            Expr::Ternary(c, t, f) => {
                Self::emit_ternary_like(c, t, f, out);
            }

            Expr::Pow(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::Pow);
            }

            Expr::FloorDiv(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::FloorDiv);
            }

            Expr::Mod(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::Mod);
            }

            Expr::Pos(a) => {
                Self::emit(a, out);
                out.push(OpCode::Pos);
            }

            Expr::Ne(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::Ne);
            }

            Expr::Lt(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::Lt);
            }

            Expr::Le(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::Le);
            }

            Expr::Gt(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::Gt);
            }

            Expr::Ge(a, b) => {
                Self::emit(a, out);
                Self::emit(b, out);
                out.push(OpCode::Ge);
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
}
