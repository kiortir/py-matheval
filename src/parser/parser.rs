use super::ast::Expr;
use lalrpop_util::lalrpop_mod;

lalrpop_mod!(grammar, "parser/grammar.rs");

pub fn to_ast(input: &str) -> Result<Expr, String> {
    grammar::ExprParser::new()
        .parse(input)
        .map_err(|e| format!("Parse error: {}", e))
}