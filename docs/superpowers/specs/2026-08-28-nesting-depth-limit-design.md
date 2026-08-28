# Nesting Depth Limit — Design

Date: 2026-08-28
Status: Approved (brainstorming complete)

## Problem

`CompiledExpression('1' + '+1'*200000)` segfaults (exit 139, verified on current build).
The LALRPOP parser is table-driven (heap-allocated stack, safe), but two places recurse
on the resulting `Expr` tree and blow the native stack:

1. `Compiler::emit` in `src/compiler/compile.rs:21` — recursive AST walk
2. Recursive drop glue for `Box`-based `Expr` in `src/parser/ast.rs`

Left-associative chains (`1+1+1...`), right-associative chains (`or`/`and`/`^`), and
unary chains (`--1`) all create deep ASTs. Parentheses are transparent in the grammar
(`grammar.lalrpop` `"(" <e:Expr> ")" => e`) and do not add depth.

This is the same threat class as gas metering and Decimal overflow, but worse: a hard
process crash instead of an exception.

## Decisions

- **Configurable limit, default 15**: `CompiledExpression(expression, max_depth=15)`.
  Parsing happens in the constructor, so the error surfaces at construction time.
- **Hard cap 1024** on the configurable range: larger values would reintroduce the
  stack overflow in `emit` (recursive by design in this approach). `1 <= max_depth <= 1024`.
- **Approach**: post-parse iterative check in `to_ast` (chosen over iterative-compile +
  custom `Drop` and grammar-level tracking; see Rejected Alternatives).
- **Depth definition**: number of `Expr` nodes on the longest root-to-leaf path,
  root = 1. Example: `1+1` → depth 2 (`Add(Number, Number)`); `'-'*14 + '1'` → depth 15.
- **Error surface**: depth exceeded → `ValueError` (same path as other compile errors,
  `src/runtime/expr.rs:70`), message prefix `Parse error:` for consistency.

## API

```python
CompiledExpression(expression: str, max_depth: int = 15)  # max_depth: 1..=1024
```

- `max_depth` not an int → `TypeError` (pyo3 extraction)
- `max_depth < 1` or `> 1024` → `ValueError("max_depth must be between 1 and 1024")`
- Nesting exceeds limit → `ValueError("Parse error: expression nesting depth N exceeds max_depth M")`

## Implementation

1. `src/parser/parser.rs`:
   - `pub const DEFAULT_MAX_DEPTH: usize = 15;`
   - `pub const MAX_ALLOWED_DEPTH: usize = 1024;`
   - `to_ast(input: &str, max_depth: usize) -> Result<Expr, String>`:
     LALRPOP parse → iterative `measure_depth(&Expr) -> usize` (explicit stack of
     `(&Expr, depth)`, track max) → if exceeded, iterative teardown of the owned tree
     (explicit `Vec<Expr>` stack, children moved out of `Box` by value, no recursion)
     and return `Err`; else `Ok(expr)`.
2. `src/compiler/compile.rs`: `compile_str(input: &str, max_depth: usize)` — thread through.
3. `src/runtime/expr.rs`: constructor signature `(expression, max_depth=15)` via
   `#[pyo3(signature = ...)]`; validate range; pass to `compile_str`.
4. `src/vm/vm.rs` tests: pass an explicit depth (e.g. 1024).

## Testing

Rust (inline `#[cfg(test)]` in `parser.rs`, project convention):

- depth exactly `max_depth` accepted; `max_depth + 1` rejected
- segfault repro `'1' + '+1'*200000` → `Err(...)`, no crash
- `measure_depth` correctness on known shapes (chains, ternary)
- teardown path exercised by every rejection test (the tree is destroyed)

Python (`py_matheval/tests/`):

- default 15: `'-'*14 + '1'` ok, `'-'*15 + '1'` → `ValueError`
- `max_depth=2`: `1+1` ok, `1+1+1` → `ValueError`
- `max_depth=0` and `max_depth=2000` → `ValueError`
- `'1' + '+1'*200000` → `ValueError` (not a crash)
- `from_bytecode_json` unaffected (flat bytecode, no AST)

## Non-Goals

- `.pyi` stub refresh — handled by `pyo3_stub_gen` regeneration in subproject 2
- Parse error positions/formatting — subproject 3
- Iterative compile / custom `Drop` for `Expr` — rejected as invasive (E0509 surface,
  regression risk) for no practical benefit within the 1024 cap

## Rejected Alternatives

1. **Iterative compile + manual `Drop` for `Expr`**: safe at any limit, but a custom
   `Drop` prevents moving fields out during destructuring (E0509) across all existing
   pattern matches, and touches every path for a limit nobody needs past 1024. YAGNI.
2. **Depth tracking inside the LALRPOP grammar**: grammar actions are pure and cannot
   thread mutable depth state; would require restructuring productions. Not practical.
3. **Fixed (non-configurable) limit**: rejected by user decision — configurable with
   default 15 chosen instead.

## Verification

- `cargo test` (baseline 11 + new tests) passes
- `pytest` (baseline 83 + new tests) passes
- Deep-input scripts exit cleanly with `ValueError`, exit code 0/1, never 139
