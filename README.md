# py_matheval

[![PyPI](https://img.shields.io/pypi/v/py_matheval)](https://pypi.org/project/py-matheval/)
[![CI](https://github.com/kiortir/py-matheval/actions/workflows/CI.yml/badge.svg)](https://github.com/kiortir/py-matheval/actions)
[![Python](https://img.shields.io/pypi/pyversions/py_matheval?v=2)](https://pypi.org/project/py-matheval/)
[![License](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

Safely evaluate untrusted math expressions in Python — exact `Decimal`
arithmetic, gas metering, and nesting-depth limits, powered by Rust.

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
- **Explicit GIL policy** — all batch APIs release the GIL and run the
  whole batch outside it. Single runs hold the GIL
  unless you pass `release_gil=True` for that call — no size heuristic.
  Pass `True` for long-running work (huge exponents like `x ^ 10000000`)
  so threads stay live while it computes. On free-threaded CPython
  (3.14t) evaluation scales across threads for real.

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
evaluate(expression, vars=None, gas=None, max_depth=None, functions=None,
         release_gil=None) -> Decimal
evaluate_many(expr, dicts, gas=None) -> list[Decimal]
evaluate_shared(expressions, vars=None, gas=None, functions=None) -> list[Decimal]
evaluate_batch(pairs, gas=None) -> list[Decimal]

class CompiledExpression:
    CompiledExpression(expression, max_depth=None)
    evaluate(vars=None, gas=None, functions=None, release_gil=None) -> Decimal
    variables() -> list[str]
    to_bytecode_json() -> str
    @classmethod
    from_bytecode_json(json: str) -> CompiledExpression
    @classmethod
    from_bytecode_json_batch(json_strs: list[str]) -> list[CompiledExpression]

class VarContext:
    VarContext(data=None)   # eager conversion, atomic on failure
    update(data)            # merge, eager, atomic
    clear()

exception GasExhaustedError(RuntimeError)
```

The three batch forms all bind every variable context on the GIL and then
run the whole batch in a single GIL-free pass — one Python→Rust call and
one GIL release per batch. Gas is renewed per item; the first failure
aborts the batch.

- `evaluate_many(expr, dicts)` — one expression against many variable
  dicts; `None` entries mean an empty context. Keeps one context alive per
  dict, so a very large batch is O(N) memory during the run phase.
- `evaluate_shared(expressions, vars=...)` — many expressions against one
  shared context; the context holds the union of all expressions' needed
  names (the rule-engine pattern).
- `evaluate_batch(pairs)` — `(expression, vars)` pairs, each bound against
  its own context; per-pair binding reuses each expression's cached needed
  names. Same O(N) contexts note as `evaluate_many()`.

Every vars-shaped argument accepts a `dict` **or a `VarContext`** — a
pre-converted variable table:

```python
from py_matheval import CompiledExpression, VarContext

ctx = VarContext({"price": "10.10", "qty": 3})   # converts eagerly, once
expr = CompiledExpression("price * qty")
expr.evaluate(ctx)        # Decimal('30.30') — no per-call conversion
ctx.update({"qty": 4})    # eager, atomic on failure
ctx.clear()
```

A `VarContext` validates every entry at construction/`update()` with the
same rules and error texts as dict binding — values a dict call would
silently ignore as unused are rejected here. Evaluation clones the
converted table instead of re-reading Python values, so a rule engine
reusing one table skips conversion entirely (the win shows on repeated
single `.evaluate()` calls — a batch already converts its dict once per
call). It is deliberately not a mapping and is not picklable; the `dict`
remains the portable form.

`from_bytecode_json_batch()` deserializes many JSON strings in one
call — one Python→Rust crossing instead of N. It runs with the GIL
held, so use it for call overhead, not for GIL-free concurrency.

### Operators

| Operator | Meaning | Notes |
|---|---|---|
| `+` `-` `*` | add, subtract, multiply | |
| `/` | division | `Decimal` division |
| `//` `%` | floor division, modulo | |
| `^` `**` | power | synonyms; right-associative |
| `-x` `+x` | unary minus, plus | binds looser than power (`-2^2 == -4`) |
| `==` `!=` `<` `<=` `>` `>=` | comparisons | |
| `not` `and` `or` | logic | short-circuit; `and`/`or` lowest precedence; `not` binds tighter than `*` but looser than `^` (`not 2 ^ 2 == not(2^2)`) |
| `c ? t : f` | ternary | lowest precedence |
| `if(c, t, f)` | lazy conditional | synonym for the ternary; exactly 3 arguments |

Comparison and logic operators return `Decimal` `1`/`0`.

### Functions

`min`, `max`, `sqrt`, `abs`, `floor`, `ceil`, `sum`, `average`, `add`,
`mul`, `round` — all variadic where it makes sense, e.g.
`min(3, 1, 2)`, `sum(1, 2, 3)`, `average(2, 4)`.

### User functions

Callables passed per call via `functions={name: callable}` on `evaluate()`,
`evaluate_shared()`, and `CompiledExpression.evaluate()`:

```python
>>> from py_matheval import evaluate
>>> evaluate("clamp(score, 0, 100)", vars={"score": 104}, functions={"clamp": lambda x, lo, hi: min(max(x, lo), hi)})
Decimal('100')
```

Binding is lazy like `vars`: only names the expression actually calls must
be present, unused entries are ignored. Arguments arrive as
`decimal.Decimal`; the return value is converted like a variable value
(`Decimal`, `int`, `float`, numeric `str`). Exceptions raised by your
callable propagate unchanged. Each call costs 3 gas, deducted before the
callable runs (its wall time is unmetered). A name that shadows a built-in
(`sqrt`, `min`, …) raises `ValueError` at bind time even if never called.
No keyword arguments or defaults — positional `Decimal` args only.

> **Trusted code only:** a `functions=` callable executes with full Python
> capabilities. `gas` meters the call itself (3 per call), not the
> callable's wall time, and side effects are yours to manage. Never pass
> untrusted callables.

### Errors

| Error | Raised when |
|---|---|
| `ValueError` | parse error, nesting depth exceeded, invalid `max_depth`/`gas`, a `functions` name that shadows a built-in or has an invalid shape |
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
| Push const, load var, jumps, comparisons, `not`, `neg` | 1 |
| `+` `-` `*` `/` `//` `%` and function calls | 3 |
| `^` `**` | `1 + ⌈|exponent|⌉` |

`gas` is a non-negative integer; `None` means no limit.

### Nesting depth

`max_depth` limits how deeply an expression may nest (number of nodes on
the longest path, root = 1). Default `15`, hard cap `1024`; values outside
`1..=1024` raise `ValueError`. `max_depth=None` means the default.
Over-deep expressions raise
`ValueError: Parse error: expression nesting depth N exceeds max_depth M`
at construction time — before any evaluation.

## Comparison

Capability matrix from the [benchmark report](benchmarks/REPORT.md);
"—" = absent.

| Feature | py_matheval | eval | simpleeval | asteval |
|---|---|---|---|---|
| Operators `+ - * / // %` | ✓ | ✓ | ✓ | ✓ |
| Power | `^` or `**` | `**` | `**` | `**` |
| Comparisons `< <= == != >= >` | ✓ | ✓ | ✓ | ✓ |
| Short-circuit logic `and` / `or` / `not` | ✓ | ✓ | ✓ | ✓ |
| Conditional | `if(c, a, b)` / `c ? a : b` (lazy) | `a if c else b` | `a if c else b` | `a if c else b` |
| Variables | `vars` dict or `VarContext` | globals dict | `names` dict | symtable |
| Function set | fixed built-ins (`min`, `max`, `sqrt`, `abs`, `floor`, `ceil`, `sum`, `average`, `add`, `mul`, `round`) + per-call user functions (`functions=`) | any Python callable | user whitelist dict | built-ins + symtable injection |
| Loops & assignments | — | — (expression-only; `exec` would) | — | ✓ (`for`, `while`) |
| Exact Decimal arithmetic | ✓ | — (float) | — (float) | — (float) |
| Gas & depth limits | `gas=`, `max_depth=` | — | — | — |
| Compile once | `CompiledExpression` | `compile()` | `parse()` + `previously_parsed` | `parse()` + `eval(node)` |
| Serialization | pickle + bytecode JSON | — (code objects unpicklable on 3.14) | — | — |
| Batch API | `evaluate_batch` / `evaluate_shared` / `evaluate_many` | — | — | — |
| GIL released | ✓ (all batch APIs; single runs via explicit `release_gil=True`) | — | — | — |
| Security model | no Python object access without `functions=` (user callables run arbitrary Python code); fixed builtin set; resource limits | none — empty `__builtins__` is escapable | whitelist; no attribute access or imports | symtable-based; unsafe names blocked |
| Error reporting | `ValueError` (parse), `RuntimeError` (unknown function), `GasExhaustedError` | Python traceback | typed exceptions (`InvalidExpression`, …) | collected in `interp.err`, returns `None` |

## Performance

Constant subexpressions fold at compile time, so compiled expressions
evaluate in ~0.3 µs regardless of size; one-off evaluation (full parse
per call) is fast too. Full methodology, all scenarios and the capability
matrix: [benchmarks/REPORT.md](benchmarks/REPORT.md).

| Scenario (µs/op)          | py_matheval | eval | simpleeval | asteval |
|---------------------------|------------:|-----:|-----------:|--------:|
| one-off arithmetic        | 1.62        | 6.84 | 9.58       | 19.64   |
| compiled arithmetic       | 0.34        | 0.09 | 2.18       | 4.24    |
| function calls (compiled) | 0.82        | 0.22 | 4.36       | 10.12   |
| compiled pricing          | 1.11        | 0.14 | 1.89       | 5.65    |
| threaded ×6 (eff. µs/op)  | 2.12        | 0.74 | 2.72       | 6.61    |
| batch of 1000, private vars (µs/expr) | 2.34 | 0.21 | 2.62    | 6.18    |
| threaded batch ×6 (µs/expr) | 3.13      | 1.01 | 3.84       | 7.91   |
| batch of 1000, shared ctx (µs/expr) | 0.57 | 0.17 | 3.09    | 8.00    |

`eval` is faster on raw throughput because it compiles to CPython bytecode
with no safety layer — no `Decimal` exactness, no gas budget, no depth
limit, arbitrary object access. The comparison is about capability
trade-offs, not raw speed.

Three patterns worth reading out of these numbers:

- Threads are roughly neutral for per-call evaluation at default settings:
  single runs hold the GIL unless you pass `release_gil=True` explicitly,
  so threaded small-expression loops serialize under the GIL by choice.
  The explicit opt-in is what buys parallelism for heavier per-call work
  (the per-call hand-off cost is measured in
  [benchmarks/REPORT.md](benchmarks/REPORT.md)).
- Batching is a capability difference, and it is where the GIL release
  can pay off: one `evaluate_shared` call evaluates 1000 distinct
  expressions in a single Rust crossing, while every other library's best
  batch is a plain Python loop over prebuilt expressions. The speed
  payoff depends on the variable pattern — with a small shared context
  py_matheval pulls clearly ahead (batch1000 shared); with private
  per-expression variables it does not.
- Splitting a batch over threads does not help either — py_matheval still
  converts its chunk's variables to `Decimal` while holding the GIL, and
  the other libraries serialize on their GIL-held Python loops, so the
  boundary work serializes for everyone.

### When to reach for py_matheval

Choose it when exactness and bounds are the point: exact `Decimal`
arithmetic, gas metering and nesting-depth limits, a fixed builtin set
with no Python object access (`functions=` callables are the documented
exception — trusted code, arbitrary capabilities). `evaluate_shared` adds
the rule-engine
pattern — many expressions against one shared variable context (pricing
tables, line items, per-customer rules) evaluated at a single Rust
crossing per batch; batches that reuse a small context run at the batch
API's fast end — in the report, a 1000-expression batch over one shared
variable context runs at 0.57 µs/expr, about 5.4× faster than simpleeval's
batch loop over the same shared context (3.09 µs/expr). For
float-tolerant workloads the float-based alternatives are fine —
py_matheval is the exact-and-bounded one.

## Free-threaded Python (3.14t)

py_matheval is free-threading ready: on CPython 3.14t (PEP 703, GIL-free)
evaluation scales across threads for real — the Rust VM never touches
Python objects while it runs. Measured on the pricing workload (6 worker
threads, 1000 calls, 3.14.4t): py_matheval runs at 1.07 µs/op effective
(down from 2.28 µs single-threaded), while CPython's `eval` does not
scale at all (0.81 → 0.89 µs/op) — py_matheval is the only library in
the comparison whose threads actually run in parallel. Single-threaded
3.14t runs are ~10% slower than the GIL build.

CI builds a `cp314t` wheel (Linux x86_64) and runs the full pytest suite
under a free-threaded interpreter on every push; the suite is green under
`sys._is_gil_enabled() == False`. Install with a free-threaded
interpreter, e.g. `uv pip install py_matheval --python 3.14t`, or build
locally with `maturin build --release -i 3.14t --manylinux off` (a
test/local wheel; PyPI uploads need the manylinux build from CI).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for local development setup, build instructions, and testing.

To re-run the benchmark report: `uv pip install --group bench` (once), then
`.venv/bin/python benchmarks/run_bench.py` — it re-verifies every adapter,
re-times all scenarios and rewrites `benchmarks/REPORT.md`; `--check`
verifies adapter correctness without timing.

## License

MIT — see [LICENSE](LICENSE).
