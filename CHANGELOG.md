# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Free-threaded CPython support (3.14t): CI builds a `cp314t` wheel and
  runs the pytest suite under a GIL-free interpreter; evaluation scales
  across threads for real on free-threaded builds. The trove classifier
  `Programming Language :: Python :: Free Threading` is declared.
- `VarContext(data=None)`: a pre-converted variable table. Every entry
  converts eagerly at construction/`update()` (same rules and error
  texts as dict binding; the update is atomic on failure). Accepted
  anywhere a vars dict is accepted; evaluation clones the table instead
  of re-reading Python values. Not a mapping, not picklable.
- `evaluate_shared(expressions, vars=None, gas=None, functions=None)`:
  evaluate many expressions against one shared variable context — the
  former `evaluate_batch()` behavior (union binding, one GIL-free run
  loop).
- `evaluate_many(expr, dicts, gas=None)`: evaluate one expression against
  many variable dicts in one call. All contexts bind on the GIL, then every
  run executes in a single GIL-free pass (O(N) contexts alive during the run
  phase); gas renews per dict; `None` entries mean an empty context; the
  first failure aborts the batch.
- User-registered functions: `functions={name: callable}` on `evaluate()`,
  `evaluate_shared()`, and `CompiledExpression.evaluate()`. Lazy binding
  (only called names must be present, unused entries inert), `Decimal`
  args, return values converted like variable values, user exceptions
  propagate unchanged; a name shadowing a built-in raises `ValueError`
  at bind time; each call costs 3 gas before the callable runs;
  bytecode serialization unchanged.
- `**` as a synonym of the power operator `^`: same precedence
  (right-associative), same gas cost (`1 + ⌈|exponent|⌉`), same
  bytecode. `2 ** 3 ** 2 == 512`, mixed spellings chain freely
  (`2 ** 3 ^ 2 == 512`).
- `basedpyright` type checking for the benchmarks package: run via
  `uv run --group typing basedpyright benchmarks`; enforced by a new
  `bench-typecheck` CI job (installs the `bench` and `typing`
  dependency groups — no Rust build, py_matheval resolves through the
  in-tree `py.typed` + `_lib` stub).

### Changed

- **Changed:** every vars-shaped parameter (`CompiledExpression.evaluate`,
  `evaluate`, `evaluate_shared`, `evaluate_batch`, `evaluate_many`) now
  accepts a `VarContext` alongside a `dict`. A wrong-typed argument
  raises `TypeError: vars must be a dict, VarContext or None` (previously
  pyo3's generic signature error).
- **Breaking:** `evaluate_batch(pairs, gas=None)` now takes a list of
  `(expression, vars)` pairs and binds each pair against its own context
  (two-phase: all binds on the GIL, then one GIL-free pass; gas renews per
  pair). The shared-dict form moved to `evaluate_shared()`.
- **Breaking:** the GIL policy for single runs is now explicit: `evaluate`
  and `CompiledExpression.evaluate` hold the GIL unless called with
  `release_gil=True` (the previous op-count heuristic, threshold 2000,
  is removed; `release_gil=None` now means the same as `False`). Pass
  `True` for long-running single work (huge exponents) so threads stay
  live. Construction paths (`CompiledExpression(...)`,
  `from_bytecode_json[_batch]`) no longer release the GIL. Batch APIs
  (`evaluate_batch`, `evaluate_shared`, `evaluate_many`) keep their
  documented two-phase contract: bind on the GIL, run the whole batch in
  one GIL-free pass — the adaptive release heuristic is gone, and
  whether the GIL is held is decided explicitly at each call site.
- **Perf:** variable binding dispatches on the Python value type before any
  conversion attempt (`Decimal`/`float` no longer pay a doomed `i64`
  extraction), the needed-variable list is computed once per
  `CompiledExpression`, and `VarId` names are `Arc<str>` (clones are
  refcount bumps; bytecode JSON unchanged).
- **Breaking:** unary minus now binds looser than power, matching
  Python: `-2^2` and `-2 ** 2` are `-4` (previously `4`); a unary
  minus in the exponent works in any spelling (`2 ** -2 == 0.25`).
- **Breaking:** number literals no longer swallow a leading minus:
  `2-3` parses as `2 - 3` (was a parse error), and spacing no longer
  affects semantics (`2^-2^2` == `2 ^ -2 ^ 2`, both `0.0625`).
- **Breaking:** `not` now binds looser than power (Python semantics):
  `not 2 ^ 2` / `not 2 ** 2` are `not(2^2)` == `0` (previously
  `(not 2) ^ 2`). `not -x` now parses — `not`'s operand accepts unary
  `+`/`-`.
- **Breaking (depth):** negative literals are now `Neg` AST nodes
  instead of glued constants, so they nest one level deeper: `-1`
  needs `max_depth >= 2` and `1--1` needs `>= 3` (was `2`); the
  default `max_depth=15` is unaffected.
- **Benchmarks:** `benchmarks/run_bench.py` (1000+ lines, monolith) is
  split into focused modules — `fixtures.py` (scenarios, batch
  workloads), `adapters.py` (per-library runners + verification gate),
  `timing.py` (timing harness), `sections.py` (hetero batch, throughput
  patterns, batch surfaces), `report.py` + `report_template.md`
  (Jinja2-rendered REPORT.md). The CLI is unchanged and a golden test
  pins the rendered report byte-exactly; the capability matrix is
  synced to the README (Power `^`/`**`, VarContext, `functions=`
  user callables, GIL and security-model wording).

## [0.6.1] - 2026-12-17

### Changed

- Packaging only: declared the `Programming Language :: Python :: 3.10`
  – `3.14` classifiers so PyPI and the pyversions badge report supported
  Python versions. The 0.6.0 upload went out without them (its metadata
  is immutable on PyPI). No code changes.

## [0.6.0] - 2026-12-17

### Added

- Benchmark suite extended with realistic measurements
  (`benchmarks/run_bench.py` / `benchmarks/REPORT.md`): 5 business
  scenarios (fractional money, pricing, tiered tax, capped scoring,
  validation), a heterogeneous batch100 section (100 distinct
  expressions, one-off), and a "Throughput patterns" section comparing
  compiled, 6-thread, batch1000, batch-over-6-threads and
  shared-context batch1000 usage patterns across all four libraries.

### Changed

- `and` / `or` now short-circuit: the right-hand side is evaluated only
  when the left-hand side does not already decide the outcome (`0 and
  1/0` is `0`, `1 or 1/0` is `1`). Results keep the historical normalized
  `Decimal` 1/0 values. Compilation reuses the ternary jump pattern — no
  new opcodes — so bytecode JSON shapes for `and` / `or` expressions
  change; bytecode JSON that still contains the eager `And` / `Or`
  opcodes no longer deserializes.

### Fixed

- `evaluate_batch()` no longer pays quadratic cost when the batch's
  expressions use many distinct variables. The union of needed names was
  deduplicated with a linear `Vec::contains` scan and the small-dict
  binding path probed `needed.contains()` per dict key, so a batch of
  1,000 pricing-shape expressions over 4,000 distinct names spent
  ~24 ms per batch in name comparisons before evaluating anything
  (24.6 µs/expr). Both scans are now hash-set lookups: the same batch
  runs at ~3.4 µs/expr, and the remaining cost is the one-time binding
  of the names the expressions genuinely use. Results, error behavior
  and binding semantics are unchanged (pinned by a new
  `evaluate_batch_binds_union_across_expressions` Rust test).

### Changed

- The runtime regex lexer was replaced with a compile-time logos DFA
  feeding LALRPOP through external tokens. Parsing falls from ~7 µs to
  ~0.8 µs per expression and one-off `evaluate()` from ~130 µs to ~1–3 µs,
  making one-off evaluation the fastest of the benchmarked engines; no
  per-call or per-process matcher compilation remains. Tokenization
  errors keep their exact wording (`Invalid token at <pos>`).
- `CompiledExpression.evaluate()` and `evaluate_batch()` now bind only
  the variables an expression actually uses. Unused or extra keys in the
  `vars` dict are no longer validated or converted, so they may carry
  values of any type; dict keys shorter than 32 characters skip UUID
  parsing. Error behavior for needed variables is unchanged.
- UUID variable keys accept all previously supported forms: braced
  and bare hyphenated strings as well as `uuid.UUID` objects,
  in both `evaluate()` and `evaluate_batch()`; the compiled key
  cache uses the braced canonical form and falls back per form.
- Constant subexpressions are now folded at compile time, so compiled
  expressions execute fewer VM operations; constant-only expressions
  collapse to a single constant and consequently consume less gas
  (gas charges executed operations). Division by zero stays a runtime
  error, and exponent folding is capped at integral |exponent| <= 256.
- Built-in function calls dispatch through a static match over the
  compile-time function set instead of a hash-table lookup, and call
  arguments no longer allocate on the heap; `Function not found:`
  errors keep their exact wording.

## [0.5.0] - 2026-10-07

### Added

- Lazy functional conditional `if(cond, a, b)` as a synonym for the ternary
  `cond ? a : b`: only the selected branch is evaluated, and the result is
  compiled to the same jump bytecode (no new opcodes). `if()` with an arity
  other than 3 is rejected at parse time.

### Added

- `CompiledExpression.from_bytecode_json_batch(json_strs)`: deserialize many
  bytecode JSON strings in one call (fail-fast on the first invalid JSON).

### Fixed

- Additive and multiplicative operators (`+ - * / // %`) are now
  left-associative as in standard arithmetic; previously `-` and `/` chains
  grouped right-associatively, giving wrong results (e.g. `10 - 2 + 3`
  evaluated to 5 instead of 11).

## [0.3.0] - 2026-08-29

### Added

- `evaluate_batch(expressions, vars=None, gas=None)`: evaluate many
  `CompiledExpression` objects in one call with the variable context
  built once and the GIL released for the whole batch.

### Changed

- Built-in function table is now built once (static) instead of per
  `evaluate()` call; variable-key descriptions allocate only on error.

## [0.2.3] - 2026-08-29

### Changed

- Parsing, compilation and `from_bytecode_json()` now release the GIL:
  constructing a `CompiledExpression` from a large expression no longer
  blocks other Python threads.

## [0.2.2] - 2026-08-29

### Added

- Docstrings for the public API: `CompiledExpression` and its methods,
  module-level `evaluate()` and `GasExhaustedError` now document usage with
  examples via `help()` and the shipped type stub.

## [0.2.1] - 2026-08-29

### Changed

- Requires Python 3.10+ (3.8/3.9 are EOL and had no mainstream wheels).

### Fixed

- Type stub: module-level `evaluate()` parameters now declare their
  `None` defaults, `dict` parameters carry type arguments, and `__eq__`
  accepts `object` — the generated stub passes `mypy --strict`.
- `stub_gen` tool source is now tracked in git (previously caught by an
  over-broad `bin/` ignore pattern).

## [0.2.0] - 2026-08-29

### Added

- `CompiledExpression` class: compiles a math expression to bytecode and
  evaluates it with a stack VM.
- Module-level shortcut `evaluate(expression, vars=None, gas=None,
  max_depth=None)`.
- Exact `decimal.Decimal` arithmetic with overflow protection.
- Gas metering: per-operation costs, `GasExhaustedError` (subclass of
  `RuntimeError`) when the budget is spent.
- Nesting-depth limit: `max_depth` constructor argument (default 15,
  hard cap 1024). Note: passing `max_depth=None` selects the default.
- Named variables (`a`, `price_2`) and UUID-keyed variables
  (`{550e8400-e29b-41d4-a716-446655440000}`).
- Built-in functions: `min`, `max`, `sqrt`, `abs`, `floor`, `ceil`, `sum`,
  `average`, `add`, `mul`, `round`.
- Operators: `+ - * / // % ^`, unary `- +`, comparisons
  `== != < <= > >=`, logic `not and or`, ternary `? :`.
- `variables()` returning the sorted list of variable names.
- Eval-style `repr()` and equality by bytecode (`__eq__`).
- Pickle support (bytecode + source round-trip).
- Bytecode JSON serialization: `to_bytecode_json()` /
  `from_bytecode_json()`.
