use super::ast::Expr;
use super::tokens::TokenStream;
use lalrpop_util::lalrpop_mod;

lalrpop_mod!(grammar, "parser/grammar.rs");

pub const DEFAULT_MAX_DEPTH: usize = 15;
pub const MAX_ALLOWED_DEPTH: usize = 1024;

pub fn to_ast(input: &str, max_depth: usize) -> Result<Expr, String> {
    // The logos lexer gives the parser a compile-time DFA, so constructing
    // the parser is a no-op (zero-sized struct) — no per-process caching.
    let expr = grammar::ExprParser::new()
        .parse(TokenStream::new(input))
        .map_err(|e| format!("Parse error: {}", e))?;
    let depth = measure_depth(&expr);
    if depth > max_depth {
        destroy(expr);
        return Err(format!(
            "Parse error: expression nesting depth {} exceeds max_depth {}",
            depth, max_depth
        ));
    }
    if let Err(msg) = validate_call_arity(&expr) {
        destroy(expr);
        return Err(msg);
    }
    Ok(expr)
}

/// Rejects `if(...)` calls with an arity other than 3 — `if` is compiled as a
/// lazy conditional, not a regular function call.
fn validate_call_arity(expr: &Expr) -> Result<(), String> {
    let mut stack = vec![expr];
    while let Some(e) = stack.pop() {
        match e {
            Expr::Number(_) | Expr::Var(_) => {}
            Expr::Call(name, args) => {
                if name == "if" && args.len() != 3 {
                    return Err("Parse error: if() requires exactly 3 arguments".to_string());
                }
                for arg in args {
                    stack.push(arg);
                }
            }
            Expr::Add(a, b)
            | Expr::Sub(a, b)
            | Expr::Mul(a, b)
            | Expr::Div(a, b)
            | Expr::FloorDiv(a, b)
            | Expr::Mod(a, b)
            | Expr::Pow(a, b)
            | Expr::Eq(a, b)
            | Expr::Ne(a, b)
            | Expr::Lt(a, b)
            | Expr::Le(a, b)
            | Expr::Gt(a, b)
            | Expr::Ge(a, b)
            | Expr::And(a, b)
            | Expr::Or(a, b) => {
                stack.push(a.as_ref());
                stack.push(b.as_ref());
            }
            Expr::Pos(a) | Expr::Neg(a) | Expr::Not(a) => stack.push(a.as_ref()),
            Expr::Ternary(a, b, c) => {
                stack.push(a.as_ref());
                stack.push(b.as_ref());
                stack.push(c.as_ref());
            }
        }
    }
    Ok(())
}

fn measure_depth(expr: &Expr) -> usize {
    let mut max = 0;
    let mut stack = vec![(expr, 1usize)];
    while let Some((e, d)) = stack.pop() {
        if d > max {
            max = d;
        }
        match e {
            Expr::Number(_) | Expr::Var(_) => {}
            Expr::Call(_, args) => {
                for arg in args {
                    stack.push((arg, d + 1));
                }
            }
            Expr::Add(a, b)
            | Expr::Sub(a, b)
            | Expr::Mul(a, b)
            | Expr::Div(a, b)
            | Expr::FloorDiv(a, b)
            | Expr::Mod(a, b)
            | Expr::Pow(a, b)
            | Expr::Eq(a, b)
            | Expr::Ne(a, b)
            | Expr::Lt(a, b)
            | Expr::Le(a, b)
            | Expr::Gt(a, b)
            | Expr::Ge(a, b)
            | Expr::And(a, b)
            | Expr::Or(a, b) => {
                stack.push((a.as_ref(), d + 1));
                stack.push((b.as_ref(), d + 1));
            }
            Expr::Pos(a) | Expr::Neg(a) | Expr::Not(a) => stack.push((a.as_ref(), d + 1)),
            Expr::Ternary(a, b, c) => {
                stack.push((a.as_ref(), d + 1));
                stack.push((b.as_ref(), d + 1));
                stack.push((c.as_ref(), d + 1));
            }
        }
    }
    max
}

fn destroy(expr: Expr) {
    let mut stack = vec![expr];
    while let Some(e) = stack.pop() {
        match e {
            Expr::Number(_) | Expr::Var(_) => {}
            Expr::Call(_, args) => stack.extend(args),
            Expr::Add(a, b)
            | Expr::Sub(a, b)
            | Expr::Mul(a, b)
            | Expr::Div(a, b)
            | Expr::FloorDiv(a, b)
            | Expr::Mod(a, b)
            | Expr::Pow(a, b)
            | Expr::Eq(a, b)
            | Expr::Ne(a, b)
            | Expr::Lt(a, b)
            | Expr::Le(a, b)
            | Expr::Gt(a, b)
            | Expr::Ge(a, b)
            | Expr::And(a, b)
            | Expr::Or(a, b) => {
                stack.push(*a);
                stack.push(*b);
            }
            Expr::Pos(a) | Expr::Neg(a) | Expr::Not(a) => stack.push(*a),
            Expr::Ternary(a, b, c) => {
                stack.push(*a);
                stack.push(*b);
                stack.push(*c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;

    fn unary_chain(n: usize) -> String {
        format!("{}1{}", "-(".repeat(n), ")".repeat(n))
    }

    #[test]
    fn depth_exactly_at_limit_accepted() {
        assert!(to_ast(&unary_chain(DEFAULT_MAX_DEPTH - 1), DEFAULT_MAX_DEPTH).is_ok());
    }

    #[test]
    fn depth_over_limit_rejected() {
        let result = to_ast(&unary_chain(DEFAULT_MAX_DEPTH), DEFAULT_MAX_DEPTH);
        assert!(result.is_err());
    }

    #[test]
    fn deep_input_returns_error_not_crash() {
        let input = format!("1{}", "+1".repeat(200_000));
        assert!(to_ast(&input, DEFAULT_MAX_DEPTH).is_err());
    }

    #[test]
    fn custom_max_depth_respected() {
        assert!(to_ast("1+1", 2).is_ok());
        assert!(to_ast("1+1+1", 2).is_err());
    }

    #[test]
    fn measure_depth_known_shapes() {
        assert_eq!(measure_depth(&to_ast("1", 1024).unwrap()), 1);
        assert_eq!(measure_depth(&to_ast("1+1", 1024).unwrap()), 2);
        assert_eq!(measure_depth(&to_ast("-(-(1))", 1024).unwrap()), 3);
        assert_eq!(measure_depth(&to_ast("1+1+1", 1024).unwrap()), 3);
        assert_eq!(measure_depth(&to_ast("1 ? 2 : 3", 1024).unwrap()), 2);
        assert_eq!(measure_depth(&to_ast("min(1, 1+1)", 1024).unwrap()), 3);
    }

    #[test]
    fn sub_add_chains_are_left_associative() {
        let ast = to_ast("10 - 2 + 3", 1024).unwrap();
        assert_eq!(
            ast,
            Expr::Add(
                Box::new(Expr::Sub(
                    Box::new(Expr::Number(Decimal::from(10))),
                    Box::new(Expr::Number(Decimal::from(2)))
                )),
                Box::new(Expr::Number(Decimal::from(3)))
            )
        );
    }

    #[test]
    fn div_chains_are_left_associative() {
        let ast = to_ast("10 / 2 / 5", 1024).unwrap();
        assert_eq!(
            ast,
            Expr::Div(
                Box::new(Expr::Div(
                    Box::new(Expr::Number(Decimal::from(10))),
                    Box::new(Expr::Number(Decimal::from(2)))
                )),
                Box::new(Expr::Number(Decimal::from(5)))
            )
        );
    }

    #[test]
    fn to_ast_is_fast_after_warmup() {
        // Wall-clock gate calibrated for the debug profile (`cargo test`):
        // the logos DFA is built at compile time, so there is no per-call
        // parser construction anymore. Release measures ≈ 0.76 µs/op
        // (5_000 parses ≈ 4 ms); debug stays well under 100 ms. The 2 s
        // threshold sits far above the green time to stay flake-free under
        // load and guards against accidental regressions (e.g. reintroduced
        // runtime matcher compilation or a slow tokenizer path).
        let start = std::time::Instant::now();
        for _ in 0..5_000 {
            assert!(to_ast("2 * 3 + 7 / 2 - 1", DEFAULT_MAX_DEPTH).is_ok());
        }
        let elapsed = start.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(2_000),
            "5_000 parses took {elapsed:?}; parsing regressed"
        );
    }

    #[test]
    fn to_ast_is_thread_safe() {
        // Barrier maximizes contention: all threads hit their first to_ast
        // call (and, on a fresh process, the OneLock init race) together.
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    for _ in 0..500 {
                        assert!(to_ast("min(1, 2) + a * b", DEFAULT_MAX_DEPTH).is_ok());
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
    }
}
/// Characterization pins for the lexer/parser. Originally written against
/// the built-in LALRPOP matcher before the logos swap (2026-12-17); the
/// glued-minus pins were rewritten for the 2026-12-28 Python-style change
/// (`**` synonym of `^`, `-` always a separate token, no glued negative
/// literals). The "Expected one of ..." suffix of parse-stage errors
/// renders matcher internals and is never pinned.
#[cfg(test)]
mod lex_pins {
    use super::*;
    use crate::parser::ast::Expr;
    use rust_decimal::Decimal;

    fn n(v: i64) -> Box<Expr> {
        Box::new(Expr::Number(Decimal::from(v)))
    }

    // --- minus is always a separate token (2026-12-28): no glued literals ---

    #[test]
    fn pin_subtraction_without_spaces_parses() {
        assert_eq!(to_ast("2-3", 1024).unwrap(), Expr::Sub(n(2), n(3)));
        assert_eq!(to_ast("100-50", 1024).unwrap(), Expr::Sub(n(100), n(50)));
    }

    #[test]
    fn pin_spaced_subtraction_ok() {
        assert_eq!(
            to_ast("2 - 3", 1024).unwrap(),
            Expr::Sub(n(2), n(3))
        );
    }

    #[test]
    fn pin_minus_minus_number_parses() {
        // `1--1` is Sub(1, Neg(1)): the second `-` is unary, not a glued literal.
        assert_eq!(to_ast("1--1", 1024).unwrap(), Expr::Sub(n(1), Box::new(Expr::Neg(n(1)))));
    }

    #[test]
    fn pin_double_minus_chain() {
        assert_eq!(
            to_ast("3--4--5", 1024).unwrap(),
            Expr::Sub(
                Box::new(Expr::Sub(n(3), Box::new(Expr::Neg(n(4))))),
                Box::new(Expr::Neg(n(5)))
            )
        );
    }

    #[test]
    fn pin_leading_minus_is_unary() {
        // Unary negation instead of glued negative literals.
        assert_eq!(to_ast("-1", 1024).unwrap(), Expr::Neg(n(1)));
        assert_eq!(to_ast("(-1)", 1024).unwrap(), Expr::Neg(n(1)));
        assert_eq!(
            to_ast("min(1,-2)", 1024).unwrap(),
            Expr::Call(
                "min".to_string(),
                vec![Expr::Number(Decimal::from(1)), Expr::Neg(n(2))]
            )
        );
    }

    #[test]
    fn pin_neg_wrapped_negative_literal() {
        assert_eq!(to_ast("-(-1)", 1024).unwrap(), Expr::Neg(Box::new(Expr::Neg(n(1)))));
    }

    // `1--1` is Sub(1, Neg(1)) — depth 3 now; was Sub(1, Number(-1)), depth 2.
    #[test]
    fn pin_minus_minus_depth_is_three() {
        assert!(to_ast("1--1", 3).is_ok());
        assert!(to_ast("1--1", 2).is_err());
    }

    // --- numbers ---

    #[test]
    fn pin_scientific_notation() {
        assert_eq!(to_ast("1e3", 1024).unwrap(), Expr::Number(Decimal::from(1000)));
        assert_eq!(to_ast("1.5E+2", 1024).unwrap(), Expr::Number(Decimal::from(150)));
    }

    #[test]
    fn pin_uuid_var() {
        assert_eq!(
            to_ast("{550e8400-e29b-41d4-a716-446655440000}", 1024).unwrap(),
            Expr::Var(crate::parser::ast::VarId::Uuid(
                "550e8400-e29b-41d4-a716-446655440000".parse().unwrap()
            ))
        );
    }

    #[test]
    fn pin_call_no_space() {
        assert_eq!(
            to_ast("min(1,2)", 1024).unwrap(),
            Expr::Call("min".to_string(), vec![Expr::Number(Decimal::from(1)), Expr::Number(Decimal::from(2))])
        );
    }

    // --- errors ---
    // Parse-stage error: prefix + token text are stable; the "Expected one of"
    // suffix renders the CURRENT matcher's raw regex literals and is expected
    // to change under the logos swap (token names instead).

    // Post-2026-12-28 grammar: `**` is a synonym of `^` (same Pow node).
    #[test]
    fn pin_double_star_is_power() {
        assert_eq!(to_ast("2 ** 10", 1024).unwrap(), Expr::Pow(n(2), n(10)));
    }

    // `not` rides the Factor level above Pow (Python parity):
    // `not 2 ^ 2` is Not(Pow(2, 2)), previously Pow(Not(2), 2).
    #[test]
    fn pin_not_binds_looser_than_power() {
        assert_eq!(
            to_ast("not 2 ^ 2", 1024).unwrap(),
            Expr::Not(Box::new(Expr::Pow(n(2), n(2))))
        );
    }

    // Malformed `**` must stay a parse error, never a silent misparse
    // (`2***3` lexes StarStar Star; the grammar rejects the stray Star).
    #[test]
    fn pin_malformed_triple_star_is_parse_error() {
        let err = to_ast("2***3", 1024).unwrap_err();
        assert!(
            err.starts_with("Parse error: Unrecognized token `*` found at 3:4\nExpected one of "),
            "{err}"
        );
    }

    // Tokenization-stage errors: exact, stable strings.

    #[test]
    fn pin_invalid_token_trailing_number() {
        assert_eq!(to_ast("1.2.3", 1024).unwrap_err(), "Parse error: Invalid token at 3");
    }

    #[test]
    fn pin_invalid_token_dollar() {
        assert_eq!(to_ast("$", 1024).unwrap_err(), "Parse error: Invalid token at 0");
    }

    #[test]
    fn pin_invalid_token_single_eq() {
        assert_eq!(to_ast("=", 1024).unwrap_err(), "Parse error: Invalid token at 0");
    }
}
