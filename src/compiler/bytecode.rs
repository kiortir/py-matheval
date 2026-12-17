use serde::{Serialize, Deserialize};
use rust_decimal::Decimal;
use crate::parser::ast::VarId;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum OpCode {
    PushConst(Decimal),
    LoadVar(VarId),

    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Mod,
    Pow,

    Neg,
    Pos,
    Not,

    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,

    Jump(usize),
    JumpIfFalse(usize),

    Call(String, usize),
}