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
- **GIL released** during evaluation, so CPU-bound expressions from multiple
  Python threads run in parallel.

## Performance

Constant subexpressions are folded at compile time, so compiled
py_matheval expressions evaluate in ~0.3 µs regardless of expression size —
about 5× faster than simpleeval and 13× faster than asteval on arithmetic;
Python's `eval` on a precompiled code object stays the raw-speed ceiling.
One-off evaluation (full parse on every call) is fast too: about 4× faster
than `eval`, 5× faster than simpleeval and 13× faster than asteval.

| Scenario (µs/op)          | py_matheval | eval | simpleeval | asteval |
|---------------------------|------------:|-----:|-----------:|--------:|
| one-off arithmetic        | 1.41        | 5.26 | 7.23       | 18.37   |
| compiled arithmetic       | 0.27        | 0.08 | 1.42       | 3.53    |
| function calls (compiled) | 1.25        | 0.17 | 3.74       | 8.13    |
| compiled pricing          | 1.61        | 0.12 | 1.71       | 4.85    |
| threaded ×6 (eff. µs/op)  | 18.96       | 0.64 | 2.71       | 6.51    |
| batch of 1000 (µs/expr)   | 0.25        | —    | —          | —       |

Realistic business formulas keep the same shape: on the pricing, tiered-tax,
capped-scoring, validation and fractional-money scenarios one-off py_matheval
is about 2× faster than `eval`, 3× faster than simpleeval and 7× faster than
asteval, while precompiled `eval` stays the raw-speed ceiling on these small
expressions (0.12 µs vs 1.61 µs per compiled pricing evaluation). Threads do
not help at this granularity: splitting 1000 pricing evaluations over 6
worker threads slows every library down (py_matheval: 18.96 µs/op effective,
0.1× its single-thread speed) — per-call hand-off and the GIL detach dominate
µs-scale work; py_matheval's GIL release pays off at batch granularity
instead (`evaluate_batch`: 1000 expressions in one call at 0.25 µs/expr).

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
