use serde::{Serialize, Deserialize};
use rust_decimal::Decimal;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum OpCode {
    PushConst(Decimal),
    LoadVar(Uuid),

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

    And,
    Or,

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