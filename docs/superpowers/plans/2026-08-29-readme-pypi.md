# README + PyPI Metadata Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add English README.md, CHANGELOG.md (Keep a Changelog) and full PyPI metadata (description, readme, authors, urls, drop License classifier per PEP 639).

**Architecture:** Two docs-only tasks: Task 1 creates README.md with executable quickstart snippets (verified by running them); Task 2 edits pyproject.toml metadata + adds CHANGELOG.md, verified by building a wheel and checking METADATA headers.

**Tech Stack:** maturin 1.13.1 (wheel build), python3 zipfile (METADATA check), pytest/cargo for sanity.

## Global Constraints

- Branch: `feature/readme-pypi` from current `main` (head = spec fix commit `4a97433`; verify with `git log --oneline -1 main` before branching).
- Env prefix for any maturin/cargo command: `PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"`.
- Wheel build command (maturin 1.13.1 has NO `--skip-auditwheel`; `--auditwheel warn` does not fail on too-new glibc): `PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH" .venv/bin/maturin build --auditwheel warn --out <DIR>`.
- Test baselines (must not change): `PATH="$HOME/.cargo/bin:$PATH" cargo test` → 18 passed (lib); `.venv/bin/pytest` → 114 passed.
- README.md: English, NO badges, MIT license section referencing LICENSE file.
- Repo URL everywhere: `https://github.com/kiortir/py-matheval` (hyphen).
- pyproject: only `[project]` gains keys and `classifiers` loses the License line; `[build-system]`, `[tool.maturin]`, `[tool.pytest.ini_options]`, `requires-python = ">=3.8"`, `dynamic = ["version"]`, `license = "MIT"` stay untouched.
- No Rust code changes, no CI changes, no test file changes.
- Dialogue with controller in Russian; all committed texts (README/CHANGELOG/pyproject strings) in English exactly as given below.

---

### Task 1: README.md

**Files:**
- Create: `README.md` (repo root)

**Interfaces:**
- Consumes: existing Python API (`py_matheval.evaluate`, `CompiledExpression`, `GasExhaustedError` — already on main, extension built in `.venv`).
- Produces: `README.md` referenced by Task 2's `readme = "README.md"` (Task 2 fails to build a wheel without it).

- [ ] **Step 1: Create branch**

```bash
git checkout -b feature/readme-pypi main
```

Expected: `Switched to a new branch 'feature/readme-pypi'`.

- [ ] **Step 2: Write README.md**

Create `README.md` at repo root with EXACTLY this content:

````markdown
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
- **GIL released** during evaluation, so CPU-bound expressions from multiple
  Python threads run in parallel.

## Installation

Python 3.8+.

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

class CompiledExpression:
    CompiledExpression(expression, max_depth=None)
    evaluate(vars=None, gas=None) -> Decimal
    variables() -> list[str]
    to_bytecode_json() -> str
    @classmethod
    from_bytecode_json(json: str) -> CompiledExpression

exception GasExhaustedError(RuntimeError)
```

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
# Rust tests
cargo test

# Build the extension into .venv (needs cargo and uv on PATH)
PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH" \
    .venv/bin/maturin develop --uv

# Python tests
.venv/bin/pytest

# Regenerate type stubs py_matheval/_lib/__init__.pyi
cargo run --bin stub_gen
```

`cargo` lives in `~/.cargo/bin` and `uv` in `~/.local/bin` — extend `PATH`
as shown above before calling `maturin`.

## License

MIT — see [LICENSE](LICENSE).
````

- [ ] **Step 3: Verify quickstart snippets execute**

Save snippet 1 to `/tmp/opencode/readme_snippet_1.py`:

```python
from py_matheval import evaluate

print(evaluate("1 + 2 * 3"))
print(evaluate("2 ^ 10"))
print(evaluate("a + b", vars={"a": 2, "b": 3}))
```

Save snippet 2 to `/tmp/opencode/readme_snippet_2.py`:

```python
from py_matheval import CompiledExpression, GasExhaustedError

expr = CompiledExpression("a * 2 + b", max_depth=8)
print(expr.variables())
print(expr.evaluate({"a": 5, "b": 1}))

try:
    expr.evaluate({"a": 5, "b": 1}, gas=1)
except GasExhaustedError:
    print("out of gas")
```

Save snippet 3 to `/tmp/opencode/readme_snippet_3.py`:

```python
import pickle
from py_matheval import CompiledExpression

expr = CompiledExpression("min(a, 10) * 2")
print(repr(expr))
print(pickle.loads(pickle.dumps(expr)) == expr)
print(expr.to_bytecode_json()[:1])
```

Run:

```bash
.venv/bin/python /tmp/opencode/readme_snippet_1.py && .venv/bin/python /tmp/opencode/readme_snippet_2.py && .venv/bin/python /tmp/opencode/readme_snippet_3.py
```

Expected output (exact):

```
7
1024
5
['a', 'b']
11
out of gas
CompiledExpression('min(a, 10) * 2')
True
[
```

If any line differs, STOP and report — the README claims something the library does not do.

- [ ] **Step 4: Commit**

```bash
git add README.md
git commit -m "docs: add README"
```

---

### Task 2: pyproject metadata + CHANGELOG.md

**Files:**
- Modify: `pyproject.toml` ([project] section only)
- Create: `CHANGELOG.md` (repo root)

**Interfaces:**
- Consumes: `README.md` from Task 1 (via `readme = "README.md"`).
- Produces: wheel METADATA with description/urls/authors and no License classifier.

- [ ] **Step 1: Edit pyproject.toml**

Replace the `[project]` section so the whole file becomes exactly:

```toml
[build-system]
requires = ["maturin>=1.13,<2.0"]
build-backend = "maturin"

[project]
name = "py_matheval"
description = "Math expression evaluator with exact Decimal arithmetic, gas metering and nesting-depth limits — powered by Rust"
readme = "README.md"
requires-python = ">=3.8"
license = "MIT"
authors = [{ name = "kiortir", email = "kiortir@yandex.ru" }]
classifiers = [
    "Programming Language :: Rust",
    "Programming Language :: Python :: Implementation :: CPython",
    "Programming Language :: Python :: Implementation :: PyPy",
]
dynamic = ["version"]

[project.urls]
Homepage = "https://github.com/kiortir/py-matheval"
Repository = "https://github.com/kiortir/py-matheval"

[tool.maturin]
python-source = "."              # Папка с Python кодом (корень)
module-name = "py_matheval._lib"
manylinux = "manylinux2014"
# pre-build-command = "cargo run --bin stub_gen"

[tool.pytest.ini_options]
testpaths = ["py_matheval/tests"]
```

(`[tool.maturin]` and `[tool.pytest.ini_options]` keep their existing lines byte-for-byte, including the Russian comment.)

- [ ] **Step 2: Write CHANGELOG.md**

Create `CHANGELOG.md` at repo root with EXACTLY this content:

```markdown
# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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
```

- [ ] **Step 3: Build wheel**

```bash
PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH" .venv/bin/maturin build --auditwheel warn --out /tmp/opencode/dist-rp
```

Expected: wheel `py_matheval-0.1.0-*.whl` appears in `/tmp/opencode/dist-rp` (auditwheel warnings about glibc are fine).

- [ ] **Step 4: Check METADATA headers**

```bash
python3 -c "import zipfile,glob; w=sorted(glob.glob('/tmp/opencode/dist-rp/*.whl'))[-1]; m=zipfile.ZipFile(w).read('py_matheval-0.1.0.dist-info/METADATA').decode(); print([l for l in m.splitlines() if l.startswith(('License','Requires-Dist','Project-URL','Author-email','Classifier','Description-Content-Type'))])"
```

Expected output (exact lines, order may vary):

```
['Author-email: kiortir <kiortir@yandex.ru>', 'License-Expression: MIT', 'License-File: LICENSE', 'Classifier: Programming Language :: Rust', 'Classifier: Programming Language :: Python :: Implementation :: CPython', 'Classifier: Programming Language :: Python :: Implementation :: PyPy', 'Project-URL: Homepage, https://github.com/kiortir/py-matheval', 'Project-URL: Repository, https://github.com/kiortir/py-matheval', 'Description-Content-Type: text/markdown']
```

Requirements: `Requires-Dist` absent; NO `Classifier: License :: ...` line; exactly 2 `Project-URL` lines. The `Description-Content-Type` line may carry a suffix (`; charset=UTF-8`, `; variant=GFM`) depending on the maturin version — `text/markdown` as the value is what matters, byte-exact suffix is not required.

Then check the description body starts with the README:

```bash
python3 -c "import zipfile,glob; w=sorted(glob.glob('/tmp/opencode/dist-rp/*.whl'))[-1]; m=zipfile.ZipFile(w).read('py_matheval-0.1.0.dist-info/METADATA').decode(); body=m.split('\n\n',1)[1]; print(body.splitlines()[0])"
```

Expected output: `# py_matheval`

- [ ] **Step 5: Sanity — tests unchanged**

```bash
PATH="$HOME/.cargo/bin:$PATH" cargo test && .venv/bin/pytest
```

Expected: cargo 18 passed (lib; empty doc/bin targets normal), pytest 114 passed.

- [ ] **Step 6: Commit**

```bash
git add pyproject.toml CHANGELOG.md
git commit -m "docs: add changelog and PyPI metadata"
```
