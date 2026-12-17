# py_matheval

Math expression evaluator for Python with exact `Decimal` arithmetic, gas
metering and nesting-depth limits — powered by Rust.

## Features

- **Exact arithmetic** — every number is a `decimal.Decimal`; no binary
  floating-point surprises (`0.1 + 0.2 == 0.3`).
- **Gas metering** — each evaluation runs under a configurable gas budget;
  runaway computations raise `GasExhaustedError` instead of hanging.
- **Nesting-depth limit** — deeply nested expressions are rejected up front
  with a clear error (default 15, configurable up to 1024) instead of
  crashing the interpreter.
- **Compile once, evaluate many times** — expressions compile to bytecode
  for a stack VM; `evaluate()` reuses the compiled form.
- **Variables** — named variables (`a`, `price_2`) and UUID-keyed variables
  (`{550e8400-e29b-41d4-a716-446655440000}`), both passable per call.
- **Serialization** — pickle round-trips, eval-style `repr()`, equality by
  bytecode, and bytecode JSON export/import.
- **Lazy conditionals** — the ternary `cond ? a : b` and its functional
  synonym `if(cond, a, b)` evaluate only the selected branch (compiled to
  jump bytecode, no new opcodes).
- **GIL released** during evaluation — the Rust VM runs outside the GIL, so
  expressions from multiple Python threads can evaluate concurrently
  (per-call granularity is dominated by thread hand-off overhead; see
  [benchmarks/REPORT.md](benchmarks/REPORT.md)).

## Performance

Constant subexpressions are folded at compile time, so compiled
py_matheval expressions evaluate in ~0.3 µs regardless of expression size —
about 5× faster than simpleeval and 13× faster than asteval on arithmetic;
Python's `eval` on a precompiled code object stays the raw-speed ceiling.
One-off evaluation (full parse on every call) is fast too: about 4× faster
than `eval`, 5× faster than simpleeval and 12× faster than asteval.

| Scenario (µs/op)          | py_matheval | eval | simpleeval | asteval |
|---------------------------|------------:|-----:|-----------:|--------:|
| one-off arithmetic        | 1.41        | 5.08 | 7.00       | 17.30   |
| compiled arithmetic       | 0.28        | 0.07 | 1.40       | 3.58    |
| function calls (compiled) | 1.18        | 0.17 | 3.72       | 8.29    |
| compiled pricing          | 1.58        | 0.12 | 1.69       | 5.04    |
| threaded ×6 (eff. µs/op)  | 17.40       | 0.64 | 2.41       | 5.92    |
| batch of 1000 (µs/expr)   | 2.68        | 0.23 | 3.19       | 7.56    |
| threaded batch ×6 (µs/expr) | 3.49      | 0.86 | 4.89       | 8.97    |

Realistic business formulas keep the same shape: on the pricing, tiered-tax,
capped-scoring, validation and fractional-money scenarios one-off py_matheval
is about 2× faster than `eval`, 3× faster than simpleeval and 7× faster than
asteval, while precompiled `eval` stays the raw-speed ceiling on these small
expressions (0.12 µs vs 1.58 µs per compiled pricing evaluation). Threads do
not help at this granularity: splitting 1000 pricing evaluations over 6
worker threads slows every library down (py_matheval: 17.40 µs/op effective,
0.09× its single-thread speed) — per-call hand-off and the GIL detach dominate
µs-scale work. Batching goes the other way: one `evaluate_batch` call
evaluates 1000 distinct pricing expressions in a single Rust crossing at
2.68 µs/expr, while the competitors' best batch is a plain Python loop over
prebuilt expressions (eval 0.23, simpleeval 3.19, asteval 7.56 µs/expr) —
batching is a capability difference, not just a speed one. Splitting the
same batch over 6 threads (one batch call per thread) does not help either —
it lands at or above the serial number for every library (py_matheval
3.49 vs 2.68 µs/expr): each thread still converts its chunk's variables to
`Decimal` while holding the GIL, so the boundary work serializes.

When to reach for py_matheval: the capability matrix above names the
boundaries — exact `Decimal` arithmetic, gas and depth limits, a fixed
function set with no Python object access. `evaluate_batch` adds the
rule-engine pattern: many expressions evaluated against one shared variable
context (pricing tables, line items, per-customer rules) at a single Rust
crossing per batch. Each distinct variable converts to `Decimal` once per
call, so batches that reuse a small context run at the batch API's fast end;
the union-recipe benchmark above is deliberately its worst case, with every
expression carrying private variables.

Unlike the float-based competitors, py_matheval computes in exact `Decimal`
arithmetic with configurable gas and nesting-depth limits — differentiators,
not just speed. Full methodology, all scenarios and the capability matrix:
[benchmarks/REPORT.md](benchmarks/REPORT.md).

## Installation

Python 3.10+.

From PyPI:

```bash
pip install py_matheval
```

From source:

```bash
git clone https://github.com/kiortir/py-matheval
cd py-matheval
pip install maturin
maturin develop --release
```

## Quickstart

One-off evaluation via the module-level shortcut:

```python
from py_matheval import evaluate

evaluate("1 + 2 * 3")                    # Decimal('7')
evaluate("2 ^ 10")                       # Decimal('1024')
evaluate("a + b", vars={"a": 2, "b": 3}) # Decimal('5')

# Lazy conditionals — only the selected branch runs:
evaluate("if(1 > 0, 10, 20)")            # Decimal('10')
evaluate("1 > 0 ? 10 : 20")              # Decimal('10')
evaluate("if(x == 0, 0, 100 / x)", vars={"x": 0})  # Decimal('0')
```

Compile once, evaluate repeatedly with a gas budget:

```python
from py_matheval import CompiledExpression, GasExhaustedError

expr = CompiledExpression("a * 2 + b", max_depth=8)
expr.variables()                          # ['a', 'b']
expr.evaluate({"a": 5, "b": 1})           # Decimal('11')

try:
    expr.evaluate({"a": 5, "b": 1}, gas=1)
except GasExhaustedError:
    print("out of gas")                   # out of gas
```

Serialization:

```python
import pickle
from py_matheval import CompiledExpression

expr = CompiledExpression("min(a, 10) * 2")
repr(expr)                                # "CompiledExpression('min(a, 10) * 2')"
pickle.loads(pickle.dumps(expr)) == expr  # True
expr.to_bytecode_json()                   # JSON array of bytecode ops
```

## API overview

```python
evaluate(expression, vars=None, gas=None, max_depth=None) -> Decimal
evaluate_batch(expressions, vars=None, gas=None) -> list[Decimal]

class CompiledExpression:
    CompiledExpression(expression, max_depth=None)
    evaluate(vars=None, gas=None) -> Decimal
    variables() -> list[str]
    to_bytecode_json() -> str
    @classmethod
    from_bytecode_json(json: str) -> CompiledExpression
    @classmethod
    from_bytecode_json_batch(json_strs: list[str]) -> list[CompiledExpression]

exception GasExhaustedError(RuntimeError)
```

`evaluate_batch()` builds the variable context once and evaluates many
`CompiledExpression` objects in a single call with the GIL released —
the fast path for bulk workloads. Gas is renewed for each expression.
`from_bytecode_json_batch()` deserializes many JSON strings in one
GIL-free call — use it instead of a loop of `from_bytecode_json()`
(especially from threads).

### Operators

| Operator | Meaning | Notes |
|---|---|---|
| `+` `-` `*` | add, subtract, multiply | |
| `/` | division | `Decimal` division |
| `//` `%` | floor division, modulo | |
| `^` | power | right-associative |
| `-x` `+x` | unary minus, plus | |
| `==` `!=` `<` `<=` `>` `>=` | comparisons | |
| `not` `and` `or` | logic | short-circuit, lowest precedence |
| `c ? t : f` | ternary | lowest precedence |
| `if(c, t, f)` | lazy conditional | synonym for the ternary; exactly 3 arguments |

Comparison and logic operators return `Decimal` `1`/`0`.

### Functions

`min`, `max`, `sqrt`, `abs`, `floor`, `ceil`, `sum`, `average`, `add`,
`mul`, `round` — all variadic where it makes sense, e.g.
`min(3, 1, 2)`, `sum(1, 2, 3)`, `average(2, 4)`.

### Errors

| Error | Raised when |
|---|---|
| `ValueError` | parse error, nesting depth exceeded, invalid `max_depth`/`gas` |
| `RuntimeError` | unknown variable (`Variable not found: name`) |
| `GasExhaustedError` | gas budget exhausted (subclass of `RuntimeError`) |
| `OverflowError` | `Decimal` overflow |
| `ZeroDivisionError` | division or modulo by zero |

## Safety

### Gas metering

Every operation has a gas cost; evaluation aborts with `GasExhaustedError`
once the budget is spent:

| Operation | Cost |
|---|---|
| Push const, load var, jumps, comparisons, logic, `not`, `neg` | 1 |
| `+` `-` `*` `/` `//` `%` and function calls | 3 |
| `^` | `1 + ⌈|exponent|⌉` |

`gas` is a non-negative integer; `None` means no limit.

### Nesting depth

`max_depth` limits how deeply an expression may nest (number of nodes on
the longest path, root = 1). Default `15`, hard cap `1024`; values outside
`1..=1024` raise `ValueError`. `max_depth=None` means the default.
Over-deep expressions raise
`ValueError: Parse error: expression nesting depth N exceeds max_depth M`
at construction time — before any evaluation.

## Local development

```bash
# Rust tests — built without the extension-module default feature,
# because the test binary links libpython instead of deferring to the
# interpreter's symbols. Point pyo3 at the venv interpreter (same ABI
# reasoning as the build below) and add its lib dir for runtime lookup.
LD_LIBRARY_PATH="$("$PWD/.venv/bin/python" -c 'import sysconfig; print(sysconfig.get_config_var("LIBDIR"))')" \
    PYO3_PYTHON="$PWD/.venv/bin/python" \
    cargo test --release --no-default-features

# Build the extension into .venv (needs cargo and uv on PATH).
# PYO3_PYTHON must point at the venv interpreter: without the pin pyo3
# resolves PATH python3 (system 3.11) and compiles the .so against the
# wrong ABI — it segfaults when loaded into the venv's Python 3.14.
PYO3_PYTHON="$PWD/.venv/bin/python" \
    PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH" \
    .venv/bin/maturin develop --uv

# Python tests
.venv/bin/pytest

# Regenerate type stubs py_matheval/_lib/__init__.pyi
cargo run --bin stub_gen --features stub-gen
```

`cargo` lives in `~/.cargo/bin` and `uv` in `~/.local/bin` — extend `PATH`
as shown above before calling `maturin`.

## License

MIT — see [LICENSE](LICENSE).
