use super::ast::Expr;
use lalrpop_util::lalrpop_mod;
use std::sync::OnceLock;

lalrpop_mod!(grammar, "parser/grammar.rs");

pub const DEFAULT_MAX_DEPTH: usize = 15;
pub const MAX_ALLOWED_DEPTH: usize = 1024;

/// The generated parser is stateless and thread-safe (`parse(&self)`), but its
/// constructor compiles the terminal regex matcher, which is expensive. Build
/// it once per process and reuse it for every `to_ast` call.
static EXPR_PARSER: OnceLock<grammar::ExprParser> = OnceLock::new();

pub fn to_ast(input: &str, max_depth: usize) -> Result<Expr, String> {
    let parser = EXPR_PARSER.get_or_init(grammar::ExprParser::new);
    let expr = parser
        .parse(input)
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
        // red (parser rebuilt per call) ≈ 6.8 s, green (cached) ≈ 0.5 s.
        // A release-profile red would be ~0.66 s and would pass this gate —
        // the regression signal assumes a debug run. The threshold sits ≥4×
        // above the observed green time to stay flake-free under load.
        let start = std::time::Instant::now();
        for _ in 0..5_000 {
            assert!(to_ast("2 * 3 + 7 / 2 - 1", DEFAULT_MAX_DEPTH).is_ok());
        }
        let elapsed = start.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(2_000),
            "5_000 parses took {elapsed:?}; parser is being rebuilt per call"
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
