#!/usr/bin/env python3
"""Benchmark py_matheval against simpleeval, asteval and Python eval.

Usage:
    .venv/bin/python benchmarks/run_bench.py --check   # verify only
    .venv/bin/python benchmarks/run_bench.py           # verify + time

Correctness gate: every adapter mode is verified against its expected
value (relative tolerance 1e-9) before any timing happens. A scenario a
library cannot run is a dash ("—"), never excluded from the scenario set.
"""

from __future__ import annotations

import math
import sys
from dataclasses import dataclass, field
from timeit import Timer
from typing import Callable

from py_matheval import CompiledExpression, evaluate, evaluate_batch

LIBS: list[str] = ["py_matheval", "eval", "simpleeval", "asteval"]

FUNCS: dict[str, Callable] = {
    "min": min,
    "max": max,
    "abs": abs,
    "floor": math.floor,
}

VARS: dict[str, float] = {"a": 2, "b": 7, "c": 10, "d": 3, "e": -5, "f": 3.7}

CHAIN60: str = " + ".join(str(i) for i in range(1, 61))
DEEP100: str = "1" + " + (1" * 100 + ")" * 100


@dataclass(frozen=True)
class Scenario:
    id: str
    title: str
    expected: float
    py_matheval_expr: str
    shared_expr: str | None = None  # None = same as py_matheval_expr
    funcs: dict[str, Callable] = field(default_factory=dict)
    vars_map: dict[str, float] = field(default_factory=dict)
    max_depth: int | None = None

    @property
    def shared(self) -> str:
        """Expression for every library except py_matheval's own syntax."""
        return self.shared_expr if self.shared_expr is not None else self.py_matheval_expr


SCENARIOS: list[Scenario] = [
    Scenario(
        id="arith",
        title="Arithmetic, no vars",
        expected=8.5,
        py_matheval_expr="2 * 3 + 7 / 2 - 1",
    ),
    Scenario(
        id="arith_vars",
        title="Arithmetic with vars",
        expected=72.6,
        py_matheval_expr="a + b * c - d / e",
        vars_map=dict(VARS),
    ),
    Scenario(
        id="funcs",
        title="Function calls",
        expected=20.0,
        py_matheval_expr="min(a, b) + max(c, d) + abs(e) + floor(f)",
        funcs=dict(FUNCS),
        vars_map=dict(VARS),
    ),
    Scenario(
        id="power",
        title="Power",
        expected=1024.0,
        py_matheval_expr="2 ^ 10",
        shared_expr="2 ** 10",
    ),
    Scenario(
        id="cond",
        title="Conditional",
        expected=5.0,
        py_matheval_expr="if(a > b, a - b, b - a)",
        shared_expr="a - b if a > b else b - a",
        vars_map=dict(VARS),
    ),
    Scenario(
        id="logic",
        title="Boolean logic",
        expected=1.0,
        py_matheval_expr="a > b and c > d or not (a == e)",
        vars_map=dict(VARS),
    ),
    Scenario(
        id="chain60",
        title="Long chain (60 terms)",
        expected=1830.0,
        py_matheval_expr=CHAIN60,
        max_depth=512,
    ),
    Scenario(
        id="deep100",
        title="Deep nesting (100 levels)",
        expected=101.0,
        py_matheval_expr=DEEP100,
        max_depth=512,
    ),
]


# --- one-off mode: full parse+eval per call (each library at its honest worst) ---

def build_oneoff(sc: Scenario) -> dict[str, Callable[[], object] | None]:
    """Timed callables for the one-off mode, keyed by library. None = dash."""
    builders = _oneoff_builders(sc)
    return {lib: (builder() if builder is not None else None) for lib, builder in builders.items()}


def _oneoff_builders(sc: Scenario) -> dict[str, Callable[[], Callable[[], object]] | None]:
    """Per-library factory of the timed one-off callable (setup outside the timed fn)."""
    shared = sc.shared
    vars_map = dict(sc.vars_map)

    def py_matheval() -> Callable[[], object]:
        return lambda: evaluate(sc.py_matheval_expr, vars=vars_map, max_depth=sc.max_depth)

    def py_eval() -> Callable[[], object]:
        globals_d: dict[str, object] = {"__builtins__": {}, **sc.funcs, **vars_map}
        return lambda: eval(shared, globals_d)  # noqa: S307 - benchmark, sandboxed globals

    def simpleeval() -> Callable[[], object] | None:
        from simpleeval import SimpleEval

        s = SimpleEval(names=dict(sc.vars_map), functions=dict(sc.funcs))
        return lambda: s.eval(shared)

    def asteval() -> Callable[[], object]:
        import asteval

        interp = asteval.Interpreter()
        interp.symtable.update(vars_map)
        for name, fn in sc.funcs.items():
            if name not in interp.symtable:
                interp.symtable[name] = fn
        return lambda: interp.eval(shared)

    return {
        "py_matheval": py_matheval,
        "eval": py_eval,
        "simpleeval": simpleeval,
        "asteval": asteval,
    }


# --- compiled/preparsed mode: parse once outside the timed region ---

def build_compiled(sc: Scenario) -> dict[str, Callable[[], object] | None]:
    """Timed callables for the compiled/preparsed mode. None = dash (no such mode)."""
    builders = _compiled_builders(sc)
    return {lib: (builder() if builder is not None else None) for lib, builder in builders.items()}


def _compiled_builders(sc: Scenario) -> dict[str, Callable[[], Callable[[], object]] | None]:
    shared = sc.shared
    vars_map = dict(sc.vars_map)

    def py_matheval() -> Callable[[], object]:
        ce = CompiledExpression(sc.py_matheval_expr, max_depth=sc.max_depth)
        return lambda: ce.evaluate(vars_map)

    def py_eval() -> Callable[[], object]:
        globals_d: dict[str, object] = {"__builtins__": {}, **sc.funcs, **vars_map}
        code = compile(shared, "<bench>", "eval")
        return lambda: eval(code, globals_d)  # noqa: S307

    def simpleeval() -> Callable[[], object] | None:
        from simpleeval import SimpleEval

        s = SimpleEval(names=dict(sc.vars_map), functions=dict(sc.funcs))
        parsed = s.parse(shared)
        return lambda: s.eval(shared, previously_parsed=parsed)

    def asteval() -> Callable[[], object]:
        import asteval

        interp = asteval.Interpreter()
        interp.symtable.update(dict(sc.vars_map))
        for name, fn in sc.funcs.items():
            if name not in interp.symtable:
                interp.symtable[name] = fn
        node = interp.parse(shared)
        return lambda: interp.eval(node)

    return {
        "py_matheval": py_matheval,
        "eval": py_eval,
        "simpleeval": simpleeval,
        "asteval": asteval,
    }


# --- compile-only row: time to parse/compile once (no evaluation) ---

def build_compile(sc: Scenario) -> dict[str, Callable[[], object] | None] | None:
    """Builders timing parse/compile alone for the compile row. None = no row."""
    shared = sc.shared
    builders: dict[str, Callable[[], object]] = {}

    if sc.id == "arith_vars":  # flagship compile scenario
        builders["py_matheval"] = lambda: CompiledExpression(sc.py_matheval_expr)

    builders["eval"] = lambda: compile(shared, "<bench>", "eval")

    from simpleeval import SimpleEval

    s = SimpleEval(names=dict(sc.vars_map), functions=dict(sc.funcs))
    builders["simpleeval"] = lambda: s.parse(shared)

    import asteval

    interp = asteval.Interpreter()
    builders["asteval"] = lambda: interp.parse(shared)  # prebuilt AST feeds interp.eval(node)
    return builders


def _matches(got: object, expected: float) -> bool:
    return abs(float(got) - expected) <= 1e-9 * max(1.0, abs(expected))


def verify_all() -> list[str]:
    """Verify every mode of every scenario against its expected value."""
    mismatches: list[str] = []
    for sc in SCENARIOS:
        modes: list[tuple[str, Callable[[], object] | None]] = []
        oneoff = build_oneoff(sc)
        compiled = build_compiled(sc)
        modes += [(f"{lib} one-off", oneoff[lib]) for lib in LIBS]
        modes += [(f"{lib} compiled", compiled[lib]) for lib in LIBS if compiled[lib] is not None]
        for mode, fn in modes:
            if fn is None:
                continue
            try:
                got = fn()
            except Exception as exc:  # noqa: BLE001 - report, do not hide
                mismatches.append(f"{sc.id} [{mode}]: raised {type(exc).__name__}: {exc}")
                continue
            if not _matches(got, sc.expected):
                mismatches.append(f"{sc.id} [{mode}]: got {got!r}, expected {sc.expected!r}")
    return mismatches


# --- timing engine ---

@dataclass(frozen=True)
class Row:
    scenario_id: str
    library: str
    mode: str  # "one-off" | "compiled" (parse once, eval repeatedly) | "compile" (parse alone)
    us_per_op: float | None
    note: str = ""


def time_callable(fn: Callable[[], object]) -> float:
    """µs/op per the Global Constraints policy: autorange, one discarded
    warmup repeat, then best (min) of 5 repeats."""
    timer = Timer(fn)
    number, _ = timer.autorange()
    timer.repeat(repeat=1, number=number)  # warmup, discarded
    best = min(timer.repeat(repeat=5, number=number))
    return best / number * 1e6


def run_all() -> list[Row]:
    """Verify first, then time every scenario x mode plus the compile row."""
    mismatches = verify_all()
    if mismatches:
        for m in mismatches:
            print(f"MISMATCH: {m}")
        raise SystemExit("verification failed - refusing to time incorrect adapters")

    rows: list[Row] = []
    for sc in SCENARIOS:
        oneoff = build_oneoff(sc)
        compiled = build_compiled(sc)
        for lib in LIBS:
            fn = oneoff[lib]
            rows.append(Row(sc.id, lib, "one-off", None if fn is None else time_callable(fn)))
            fn = compiled[lib]
            rows.append(Row(sc.id, lib, "compiled", None if fn is None else time_callable(fn)))

    compile_sc = next(sc for sc in SCENARIOS if sc.id == "arith_vars")
    compile_fns = build_compile(compile_sc)
    for lib in LIBS:
        fn = compile_fns.get(lib)
        rows.append(Row(compile_sc.id, lib, "compile", None if fn is None else time_callable(fn),
                        note="parse/compile only, no evaluation"))
    return rows


def batch_row() -> str:
    """Informational batch line: 1000 prebuilt expressions, compile excluded."""
    exprs = [CompiledExpression(f"a * {i} + b") for i in range(1000)]
    batch_us = time_callable(lambda: evaluate_batch(exprs, vars={"a": 3, "b": 7}))
    total_ms = batch_us / 1000.0
    per_expr_us = batch_us / 1000.0
    return (f"batch1000: {total_ms:.3f} ms total ({per_expr_us:.2f} µs/expr) "
            f"— py_matheval only (compile excluded from timed region)")


def print_table(rows: list[Row]) -> None:
    print(f"{'scenario':<11} {'library':<12} {'mode':<9} {'µs/op':>10}  note")
    for r in rows:
        us = "—" if r.us_per_op is None else f"{r.us_per_op:.2f}"
        line = f"{r.scenario_id:<11} {r.library:<12} {r.mode:<9} {us:>10}"
        if r.note:
            line += f"  {r.note}"
        print(line)


def main(argv: list[str]) -> int:
    if "--check" in argv:
        mismatches = verify_all()
        for sc in SCENARIOS:
            ok = not any(m.startswith(f"{sc.id} ") for m in mismatches)
            print(f"check: {sc.id:<11} {'OK' if ok else 'FAIL'}")
        if mismatches:
            print()
            for m in mismatches:
                print(f"MISMATCH: {m}")
            print("check: FAILED")
            return 1
        print("check: all scenarios verified")
        return 0
    print_table(run_all())
    print(batch_row())
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
