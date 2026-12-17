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

## Installation

Python 3.10+.

From PyPI:

```bash
pip install py_matheval
```

With [uv](https://docs.astral.sh/uv/):

```bash
uv pip install py_matheval    # into the active venv
# or in a uv-managed project:
uv add py_matheval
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

## Performance

Constant subexpressions fold at compile time, so compiled expressions
evaluate in ~0.27 µs regardless of size; one-off evaluation (full parse
per call) is fast too. Full methodology, all scenarios and the capability
matrix: [benchmarks/REPORT.md](benchmarks/REPORT.md).

| Scenario (µs/op)          | py_matheval | eval | simpleeval | asteval |
|---------------------------|------------:|-----:|-----------:|--------:|
| one-off arithmetic        | 1.39        | 5.43 | 7.51       | 18.78   |
| compiled arithmetic       | 0.27        | 0.08 | 1.45       | 3.83    |
| function calls (compiled) | 1.18        | 0.17 | 3.79       | 8.30    |
| compiled pricing          | 1.55        | 0.13 | 1.82       | 4.94    |
| threaded ×6 (eff. µs/op)  | 20.87       | 0.65 | 2.48       | 6.06    |
| batch of 1000 (µs/expr)   | 2.71        | 0.18 | 2.16       | 5.53    |
| threaded batch ×6 (µs/expr) | 3.42      | 0.79 | 2.99       | 6.58   |
| batch of 1000, shared ctx (µs/expr) | 0.59 | 0.12 | 2.72    | 6.95    |

Three patterns worth reading out of these numbers:

- Threads do not help per-call evaluation: splitting 1000 pricing calls
  over 6 worker threads slows every library down — per-call hand-off and
  the GIL detach dominate µs-scale work.
- Batching is where the GIL release pays off, and it is a capability
  difference: one `evaluate_batch` call evaluates 1000 distinct
  expressions in a single Rust crossing, while every other library's best
  batch is a plain Python loop over prebuilt expressions.
- Splitting a batch over threads does not help either — each chunk still
  converts its variables to `Decimal` while holding the GIL, so the
  boundary work serializes.

### When to reach for py_matheval

Choose it when exactness and bounds are the point: exact `Decimal`
arithmetic, gas metering and nesting-depth limits, a fixed function set
with no Python object access. `evaluate_batch` adds the rule-engine
pattern — many expressions against one shared variable context (pricing
tables, line items, per-customer rules) evaluated at a single Rust
crossing per batch; batches that reuse a small context run at the batch
API's fast end — in the report, a 1000-expression batch over one shared
4-name context runs at 0.59 µs/expr, about 4.6× faster than simpleeval's
best batch loop (2.72 µs/expr). For float-tolerant workloads the
float-based alternatives are fine — py_matheval is the exact-and-bounded
one.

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
