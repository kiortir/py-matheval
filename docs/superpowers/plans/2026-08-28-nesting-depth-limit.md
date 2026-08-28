# Nesting Depth Limit Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Eliminate the segfault on deeply nested expressions by adding a configurable AST depth limit (`max_depth`, default 15, range 1..=1024) enforced iteratively in `to_ast`.

**Architecture:** Post-parse iterative depth check in `src/parser/parser.rs` (explicit stack, no recursion) + iterative teardown of the rejected tree (avoids recursive `Box` drop glue). `max_depth` threads through `compile_str` into the `CompiledExpression` constructor, extracted as `i64` so out-of-range values (incl. negatives) raise `ValueError`, not `TypeError`.

**Tech Stack:** Rust (LALRPOP AST, pyo3), pytest.

## Global Constraints

- Work in `/home/kiortir/projects/py_matheval` on a new branch `feature/depth-limit` created from `main` (currently `09295e8`). Never commit on `main`.
- Cargo needs PATH prefix: `PATH=$HOME/.cargo/bin:$PATH cargo test`
- Python tooling lives in `.venv`: rebuild ext module after Rust changes with `PATH=$HOME/.cargo/bin:$PATH .venv/bin/maturin develop --uv` (local maturin 1.13.1 rejects `--skip-auditwheel`; `--uv` because the venv has no pip), run tests with `.venv/bin/pytest`
- Test baselines: `cargo test` = 11 passed → 16 after Task 1; `.venv/bin/pytest` = 83 passed → 93 after Task 2
- No code comments in any file (project convention)
- Error message strings, verbatim:
  - `Parse error: expression nesting depth {} exceeds max_depth {}` (N, M)
  - `max_depth must be between 1 and 1024` (built via `format!("max_depth must be between 1 and {}", MAX_ALLOWED_DEPTH)` — renders identically)
- Constants: `DEFAULT_MAX_DEPTH: usize = 15`, `MAX_ALLOWED_DEPTH: usize = 1024`, both `pub` in `src/parser/parser.rs`
- Depth definition: number of `Expr` nodes on the longest root-to-leaf path, root = 1. Parens are transparent (`"(" <e:Expr> ")" => e`), they add no depth.
- Spec: `docs/superpowers/specs/2026-08-28-nesting-depth-limit-design.md`

---

### Task 1: Rust core — depth check, teardown, threading

**Files:**
- Modify: `src/parser/parser.rs` (rewrite, 10 lines → ~110)
- Modify: `src/compiler/compile.rs:10-13` (signature)
- Modify: `src/runtime/expr.rs:1-12,64-72` (import + constructor)
- Modify: `src/vm/vm.rs:237,244,251` (test call sites)

**Interfaces:**
- Consumes: existing `Expr` enum (`src/parser/ast.rs`), `grammar::ExprParser`
- Produces: `to_ast(input: &str, max_depth: usize) -> Result<Expr, String>`, `pub const DEFAULT_MAX_DEPTH: usize = 15`, `pub const MAX_ALLOWED_DEPTH: usize = 1024`, `Compiler::compile_str(input: &str, max_depth: usize) -> Result<Vec<OpCode>, String>` — Task 2's Python tests rely on constructor `CompiledExpression(expression, max_depth=15)` raising `ValueError` with the exact strings above.

- [ ] **Step 1: Create branch and write the failing tests in `src/parser/parser.rs`**

```bash
git checkout -b feature/depth-limit
```

Append to `src/parser/parser.rs` (after the existing `to_ast`):

```rust
#[cfg(test)]
mod tests {
    use super::*;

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
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `PATH=$HOME/.cargo/bin:$PATH cargo test`
Expected: FAIL — compile errors E0425/E0432 (`DEFAULT_MAX_DEPTH`, `MAX_ALLOWED_DEPTH`, `measure_depth` not found; tests call `to_ast` with 2 args but it takes 1)

- [ ] **Step 3: Implement — replace `src/parser/parser.rs` with the full new content**

```rust
use super::ast::Expr;
use lalrpop_util::lalrpop_mod;

lalrpop_mod!(grammar, "parser/grammar.rs");

pub const DEFAULT_MAX_DEPTH: usize = 15;
pub const MAX_ALLOWED_DEPTH: usize = 1024;

pub fn to_ast(input: &str, max_depth: usize) -> Result<Expr, String> {
    let expr = grammar::ExprParser::new()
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
    Ok(expr)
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
}
```

Note: Step 3 produces the complete final file (tests from Step 1 included verbatim). Perform the edits in order — tests first, red check, then the full rewrite — so the red state of Step 2 is actually observed.

- [ ] **Step 4: Thread the signature through the callers**

`src/compiler/compile.rs` — replace lines 10-13:

```rust
    pub fn compile_str(input: &str, max_depth: usize) -> Result<Vec<OpCode>, String> {
        let expr = to_ast(input, max_depth)?;
        Ok(Self::compile_ast(&expr))
    }
```

`src/runtime/expr.rs` — add import at line 5 (after the `ast::VarId` import):

```rust
use crate::parser::parser::{DEFAULT_MAX_DEPTH, MAX_ALLOWED_DEPTH};
```

Replace the constructor (lines 67-72):

```rust
    #[new]
    #[pyo3(signature = (expression, max_depth = None))]
    fn new(expression: &str, max_depth: Option<i64>) -> PyResult<Self> {
        let max_depth = max_depth.unwrap_or(DEFAULT_MAX_DEPTH as i64);
        if !(1..=MAX_ALLOWED_DEPTH as i64).contains(&max_depth) {
            return Err(pyo3::exceptions::PyValueError::new_err(format!(
                "max_depth must be between 1 and {}",
                MAX_ALLOWED_DEPTH
            )));
        }
        let bytecode = Compiler::compile_str(expression, max_depth as usize)
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e))?;
        Ok(CompiledExpression { bytecode })
    }
```

`src/vm/vm.rs` tests — change the three `Compiler::compile_str(...)` calls (lines 237, 244, 251) to pass `1024`:

```rust
        let bytecode = Compiler::compile_str("1+2*3", 1024).unwrap();
```

```rust
        let bytecode = Compiler::compile_str("1+2*3", 1024).unwrap();
```

```rust
        let bytecode = Compiler::compile_str("1+1", 1024).unwrap();
```

(Keep each call on its own original test function; only the argument list changes.)

- [ ] **Step 5: Run the full Rust suite**

Run: `PATH=$HOME/.cargo/bin:$PATH cargo test`
Expected: PASS — `test result: ok. 16 passed` (baseline 11 + 5 new in `parser::parser::tests`), 0 failed. No warnings about unused code.

- [ ] **Step 6: Commit**

```bash
git add src/parser/parser.rs src/compiler/compile.rs src/runtime/expr.rs src/vm/vm.rs
git commit -m "feat: limit expression nesting depth (configurable max_depth)"
```

---

### Task 2: Python API tests

**Files:**
- Create: `py_matheval/tests/test_depth_limit.py`

**Interfaces:**
- Consumes: `CompiledExpression(expression, max_depth=15)` from Task 1; error strings from Global Constraints.
- Produces: pytest coverage proving the Python-visible contract.

- [ ] **Step 1: Rebuild the extension module**

Run: `PATH=$HOME/.cargo/bin:$PATH .venv/bin/maturin develop --uv`
Expected: build succeeds, ends with a line like `Built py_matheval to ...` / no error; the rebuilt `_lib` extension is installed into the venv/source tree.

- [ ] **Step 2: Write the tests — create `py_matheval/tests/test_depth_limit.py`**

```python
import pytest

from py_matheval import CompiledExpression


def test_default_limit_accepts_depth_15():
    expr = CompiledExpression("-(" * 14 + "1" + ")" * 14)
    assert expr.evaluate() == 1


def test_default_limit_rejects_depth_16():
    with pytest.raises(ValueError, match="nesting depth 16 exceeds max_depth 15"):
        CompiledExpression("-(" * 15 + "1" + ")" * 15)


def test_custom_max_depth():
    assert CompiledExpression("1+1", max_depth=2).evaluate() == 2
    with pytest.raises(ValueError, match="nesting depth 3 exceeds max_depth 2"):
        CompiledExpression("1+1+1", max_depth=2)


@pytest.mark.parametrize("bad", [0, -1, 1025, 2000])
def test_invalid_max_depth(bad):
    with pytest.raises(ValueError, match="max_depth must be between 1 and 1024"):
        CompiledExpression("1", max_depth=bad)


def test_non_int_max_depth_is_type_error():
    with pytest.raises(TypeError):
        CompiledExpression("1", max_depth="15")


def test_huge_input_is_value_error_not_crash():
    with pytest.raises(ValueError, match="nesting depth"):
        CompiledExpression("1" + "+1" * 200_000)


def test_from_bytecode_json_unaffected():
    expr = CompiledExpression("1+2", max_depth=2)
    restored = CompiledExpression.from_bytecode_json(expr.to_bytecode_json())
    assert restored.evaluate() == 3
```

- [ ] **Step 3: Run the Python suite**

Run: `.venv/bin/pytest`
Expected: PASS — `93 passed` (baseline 83 + 10 new)

Count check: 6 non-parametrized functions + 4 parametrized cases of `test_invalid_max_depth` = 10 new tests.

- [ ] **Step 4: Verify the crash is gone at process level**

Run: `.venv/bin/python -c "import py_matheval; py_matheval.CompiledExpression('1' + '+1'*200000)"; echo "exit=$?"`
Expected: a Python `ValueError: Parse error: expression nesting depth ... exceeds max_depth 15` traceback and `exit=1` — NOT a silent crash with exit 139.

- [ ] **Step 5: Commit**

```bash
git add py_matheval/tests/test_depth_limit.py
git commit -m "test: cover max_depth from python API"
```
