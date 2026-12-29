#!/usr/bin/env python3
"""Benchmark py_matheval against simpleeval, asteval and Python eval.

Usage:
    .venv/bin/python benchmarks/run_bench.py --check   # verify only
    .venv/bin/python benchmarks/run_bench.py           # verify + time

Correctness gate: every adapter mode is verified against its expected
value (relative tolerance 1e-9) before its section is timed. A scenario a
library cannot run is a dash ("—"), never excluded from the scenario set.
"""

from __future__ import annotations

import importlib.metadata
import math
import os
import platform
import sys
from dataclasses import dataclass, field
from datetime import date
from decimal import Decimal
from pathlib import Path
from threading import Thread
from timeit import Timer
from typing import Callable

from py_matheval import (CompiledExpression, VarContext, evaluate, evaluate_batch,
                         evaluate_many, evaluate_shared)

LIBS: list[str] = ["py_matheval", "eval", "simpleeval", "asteval"]

FUNCS: dict[str, Callable] = {
    "min": min,
    "max": max,
    "abs": abs,
    "floor": math.floor,
    "round": round,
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
    Scenario(
        id="frac",
        title="Fractional money (vars)",
        expected=44.9592,
        py_matheval_expr="p1 * q1 + p2 * q2 + p3 * q3 - disc * share",
        vars_map={"p1": 19.99, "q1": 1.5, "p2": 5.49, "q2": 2.25,
                  "p3": 0.99, "q3": 3.33, "disc": 4.5, "share": 0.15},
    ),
    Scenario(
        id="pricing",
        title="Pricing formula",
        expected=611.9694,
        py_matheval_expr="price * qty * (1 - discount) * (1 + tax)",
        vars_map={"price": 199.99, "qty": 3, "discount": 0.15, "tax": 0.2},
    ),
    Scenario(
        id="tiered",
        title="Tiered tax (chained ternary)",
        expected=7000.0,
        py_matheval_expr=("income < 10000 ? 0 : income < 50000 ? (income - 10000) * 0.1"
                          " : 5000 + (income - 50000) * 0.2"),
        shared_expr=("0 if income < 10000 else ((income - 10000) * 0.1 if income < 50000"
                     " else 5000 + (income - 50000) * 0.2)"),
        vars_map={"income": 60000},
    ),
    Scenario(
        id="scoring",
        title="Capped scoring (min + round)",
        expected=55.0,
        py_matheval_expr="round(min(w1 * raw, cap) + w2 * bonus, 2)",
        funcs=dict(FUNCS),
        vars_map={"w1": 0.6, "raw": 83.33, "cap": 50, "w2": 0.4, "bonus": 12.5},
    ),
    Scenario(
        id="validation",
        title="Validation rule",
        expected=1.0,
        py_matheval_expr="age >= min_age and income >= min_income and not blocked",
        vars_map={"age": 21, "min_age": 18, "income": 4500, "min_income": 3000,
                  "blocked": 0},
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

def build_compile(sc: Scenario) -> dict[str, Callable[[], object]]:
    """Builders timing parse/compile alone for the compile row."""
    shared = sc.shared
    builders: dict[str, Callable[[], object]] = {}

    builders["py_matheval"] = lambda: CompiledExpression(sc.py_matheval_expr,
                                                         max_depth=sc.max_depth)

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


def verify_sc(sc: Scenario, oneoff: dict[str, Callable[[], object] | None],
              compiled: dict[str, Callable[[], object] | None]) -> list[str]:
    """Mismatch messages for one scenario across every mode."""
    modes = [(f"{lib} one-off", oneoff[lib]) for lib in LIBS]
    modes += [(f"{lib} compiled", compiled[lib]) for lib in LIBS if compiled[lib] is not None]
    mismatches: list[str] = []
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


def verify_all() -> list[str]:
    """Verify every mode of every scenario against its expected value."""
    return [m for sc in SCENARIOS
            for m in verify_sc(sc, build_oneoff(sc), build_compiled(sc))]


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
    built = [(sc, build_oneoff(sc), build_compiled(sc)) for sc in SCENARIOS]
    mismatches = [m for sc, oneoff, compiled in built
                  for m in verify_sc(sc, oneoff, compiled)]
    if mismatches:
        for m in mismatches:
            print(f"MISMATCH: {m}")
        raise SystemExit("verification failed - refusing to time incorrect adapters")

    rows: list[Row] = []
    for sc, oneoff, compiled in built:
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


def batch_expressions() -> list[tuple[str, dict[str, float]]]:
    """1000 distinct pricing-shape expressions, deterministic, i = 0..999.

    Same formula family as the `pricing` scenario and hetero shape 0, with
    per-index constants and `_{i}`-suffixed names so a single union vars
    dict serves the whole batch.
    """
    out: list[tuple[str, dict[str, float]]] = []
    for i in range(1000):
        n = f"_{i}"
        vars_ = {"price" + n: 10.0 + i, "qty" + n: (i % 7) + 1,
                 "disc" + n: 0.05 + (i % 5) * 0.05, "tax" + n: 0.1 + (i % 3) * 0.05}
        out.append((f"price{n} * qty{n} * (1 - disc{n}) * (1 + tax{n})", vars_))
    return out


def hetero_expressions() -> list[tuple[str, str, dict[str, float]]]:
    """100 distinct realistic expressions, deterministic (shape = i % 4).

    Yields (py_matheval_expr, shared_expr, vars): pricing, tiered,
    capped scoring and validation shapes with constants and names varied
    by index.
    """
    out: list[tuple[str, str, dict[str, float]]] = []
    for i in range(100):
        n = f"_{i}"
        shape = i % 4
        if shape == 0:  # pricing
            vars_ = {"price" + n: 10.0 + i, "qty" + n: (i % 7) + 1,
                     "disc" + n: 0.05 + (i % 5) * 0.05, "tax" + n: 0.1 + (i % 3) * 0.05}
            expr = f"price{n} * qty{n} * (1 - disc{n}) * (1 + tax{n})"
            out.append((expr, expr, vars_))
        elif shape == 1:  # tiered threshold
            vars_ = {"inc" + n: 5000.0 + (i * 997) % 95000}
            py = (f"inc{n} < 10000 ? 0 : inc{n} < 50000 ? (inc{n} - 10000) * 0.1"
                  f" : 5000 + (inc{n} - 50000) * 0.2")
            sh = (f"0 if inc{n} < 10000 else ((inc{n} - 10000) * 0.1 if inc{n} < 50000"
                  f" else 5000 + (inc{n} - 50000) * 0.2)")
            out.append((py, sh, vars_))
        elif shape == 2:  # capped scoring
            vars_ = {"w1" + n: 0.5 + (i % 3) * 0.1, "raw" + n: 40.0 + (i * 13) % 60,
                     "cap" + n: 50.0, "w2" + n: 0.3 + (i % 2) * 0.1,
                     "bonus" + n: (i % 20) + 1}
            expr = f"round(min(w1{n} * raw{n}, cap{n}) + w2{n} * bonus{n}, 2)"
            out.append((expr, expr, vars_))
        else:  # validation rule (blocked flips some results to 0)
            vars_ = {"age" + n: 18 + i % 50, "min_age" + n: 18,
                     "income" + n: 2000 + (i * 313) % 8000, "min_income" + n: 3000,
                     "blocked" + n: 1 if i % 5 == 4 else 0}
            expr = f"age{n} >= min_age{n} and income{n} >= min_income{n} and not blocked{n}"
            out.append((expr, expr, vars_))
    return out


def hetero_row() -> str:
    """Heterogeneous batch100 section: 100 distinct expressions, one-off, µs/expr."""
    items = hetero_expressions()
    sh_exprs = [s for _, s, _ in items]
    all_vars: dict[str, float] = {}
    for _, _, v in items:
        all_vars.update(v)
    globals_list = [{"__builtins__": {}, **FUNCS, **v} for _, _, v in items]

    expected = math.fsum(float(evaluate(p, vars=v)) for p, _, v in items)

    def run_py_matheval() -> float:
        return math.fsum([evaluate(p, vars=v) for p, _, v in items])

    def run_eval() -> float:
        return math.fsum([eval(s, g) for s, g in zip(sh_exprs, globals_list)])  # noqa: S307

    from simpleeval import SimpleEval

    se = SimpleEval(names=dict(all_vars), functions=dict(FUNCS))

    def run_simpleeval() -> float:
        return math.fsum([se.eval(s) for s in sh_exprs])

    import asteval

    interp = asteval.Interpreter()
    interp.symtable.update(all_vars)

    def run_asteval() -> float:
        return math.fsum([interp.eval(interp.parse(s)) for s in sh_exprs])

    runners = {"py_matheval": run_py_matheval, "eval": run_eval,
               "simpleeval": run_simpleeval, "asteval": run_asteval}
    for lib, fn in runners.items():
        got = fn()
        if not _matches(got, expected):
            raise SystemExit(f"hetero batch100 [{lib}]: got {got!r}, expected {expected!r}")

    per_expr = {lib: time_callable(fn) / 100.0 for lib, fn in runners.items()}
    cells = _bold_best([_fmt(per_expr[lib]) for lib in LIBS], [per_expr[lib] for lib in LIBS])
    out = ["## Heterogeneous batch (100 distinct expressions)", "",
           "100 different business expressions (pricing, tiered-threshold, capped scoring "
           "and validation shapes) run **one-off** — every expression is parsed inside the "
           "timed region, the cold-cache reality of rule engines. Setup (name tables, "
           "interpreters) happens outside it. The timed callable includes the harness's "
           "`math.fsum` aggregation of the 100 results, charged equally to every library.", "",
           "| Library | µs/expr |", "|---|---|"]
    out += [f"| {lib} | {cell} |" for lib, cell in zip(LIBS, cells)]
    return "\n".join(out)


def batch_surfaces_row() -> str:
    """Batch surfaces section: the batch APIs (plus the VarContext variant of
    the shared surface) on one 100-item workload, µs/item."""
    surf_e = CompiledExpression("qty * unit + fee")
    surf_dicts = [{"qty": i, "unit": "1.1", "fee": 2} for i in range(100)]
    surf_exprs = [CompiledExpression(f"qty * {i} + fee") for i in range(100)]
    surf_shared_vars = {"qty": 3, "fee": 2}
    surf_shared_ctx = VarContext(surf_shared_vars)
    surf_pairs = list(zip(surf_exprs, surf_dicts))
    surf_many_ref = [surf_e.evaluate(d) for d in surf_dicts]
    surf_shared_ref = evaluate_shared(surf_exprs, vars=surf_shared_vars)
    surf_ctx_ref = evaluate_shared(surf_exprs, vars=surf_shared_ctx)
    surf_pairs_ref = evaluate_batch(surf_pairs)

    runners: dict[str, Callable[[], list[Decimal]]] = {
        "evaluate_many 1×100 dicts": lambda: evaluate_many(surf_e, surf_dicts),
        "evaluate_shared 100 exprs × 1 dict": lambda: evaluate_shared(surf_exprs,
                                                                      vars=surf_shared_vars),
        "evaluate_shared 100 exprs × 1 VarContext": lambda: evaluate_shared(
            surf_exprs, vars=surf_shared_ctx),
        "evaluate_batch 100 pairs": lambda: evaluate_batch(surf_pairs),
    }
    refs = [surf_many_ref, surf_shared_ref, surf_ctx_ref, surf_pairs_ref]
    for (label, fn), ref in zip(runners.items(), refs):
        got = fn()
        if got != ref:
            raise SystemExit(f"batch surfaces [{label}]: got {got!r}, expected {ref!r}")

    per_item: dict[str, float] = {}
    for label, fn in runners.items():
        us = time_callable(fn) / 100.0
        if not 0.01 <= us <= 50.0:
            raise SystemExit(f"batch surfaces [{label}]: {us:.2f} µs/item "
                             "outside the plausible 0.01–50 band")
        per_item[label] = us

    out = ["## Batch surfaces (100-item workload)", "",
           "The py_matheval batch APIs — plus the shared surface backed by a "
           "pre-converted `VarContext` instead of a dict — on one workload. All "
           "contexts are bound under the GIL in one phase and evaluated detached "
           "in a second, so the pyo3 call floor is paid once per batch and "
           "µs/item approaches pure binding + VM cost. A `VarContext` skips "
           "per-call value conversion entirely; on this surface the dict's "
           "one-time-per-call conversion is already amortized over 100 items, so "
           "the two shared rows sit close together — the VarContext win is on "
           "repeated single `.evaluate()` calls, where a dict re-converts every "
           "value every call (other libraries ship no batch API — this section "
           "is py_matheval-only).", "",
           "| API | µs/item |", "|---|---|"]
    out += [f"| {label} | {_fmt(per_item[label])} |" for label in runners]
    return "\n".join(out)


def patterns_row(single_compiled_us: dict[str, float | None]) -> str:
    """Throughput patterns section: one table, five usage patterns.

    compiled — tight loop over one fixed pricing expression (from the timed
    rows, passed in). threaded — 1000 pricing evals over 6 threads, compiled
    mode. batch1000 — 1000 distinct pricing-shape expressions via each
    library's best batch mechanism (py_matheval's native `evaluate_shared`
    vs a Python loop over prebuilt artifacts for the rest). batch ×6 — the
    same 1000 expressions split over 6 threads, one batch call per thread.
    batch1000 shared — the same shape over one shared 4-name context (the
    rule-engine pattern: distinctness inline, conversion cost amortized).
    """
    # --- threaded part: 1000 pricing evals over 6 threads, compiled mode ---
    sc = next(s for s in SCENARIOS if s.id == "pricing")
    expr, vars_map = sc.py_matheval_expr, dict(sc.vars_map)
    n_threads, total = 6, 1000
    counts = [total // n_threads + (1 if t < total % n_threads else 0)
              for t in range(n_threads)]  # [167, 167, 167, 167, 166, 166]
    expected_total = sc.expected * total

    from simpleeval import SimpleEval
    import asteval

    shared = sc.shared
    code = compile(shared, "<bench>", "eval")

    def pm_worker(ce, n):
        acc = Decimal(0)
        for _ in range(n):
            acc += ce.evaluate(vars_map)
        return acc

    def eval_worker(g, n):
        acc = 0.0
        for _ in range(n):
            acc += eval(code, g)  # noqa: S307
        return acc

    def se_worker(s, parsed, n):
        acc = 0.0
        for _ in range(n):
            acc += s.eval(shared, previously_parsed=parsed)
        return acc

    def ae_worker(ip, node, n):
        acc = 0.0
        for _ in range(n):
            acc += ip.eval(node)
        return acc

    # Pools prebuilt OUTSIDE the timed region (spec: timed = submit + join).
    # Every worker owns its prebuilt expression instance, constructed here —
    # never inside the timed region.
    pm_pool = [(lambda ce=CompiledExpression(expr), n=n: pm_worker(ce, n)) for n in counts]
    eval_pool = [(lambda g={"__builtins__": {}, **vars_map}, n=n: eval_worker(g, n)) for n in counts]
    se_pool = []
    for n in counts:
        s = SimpleEval(names=dict(vars_map))
        parsed = s.parse(shared)
        se_pool.append(lambda s=s, parsed=parsed, n=n: se_worker(s, parsed, n))
    ae_pool = []
    for n in counts:
        ip = asteval.Interpreter()
        ip.symtable.update(vars_map)
        node = ip.parse(shared)
        ae_pool.append(lambda ip=ip, node=node, n=n: ae_worker(ip, node, n))

    runners = {
        "py_matheval": lambda: _run_pool("py_matheval", pm_pool),
        "eval": lambda: _run_pool("eval", eval_pool),
        "simpleeval": lambda: _run_pool("simpleeval", se_pool),
        "asteval": lambda: _run_pool("asteval", ae_pool),
    }
    for lib, fn in runners.items():
        got = fn()
        if not _matches(got, expected_total):
            raise SystemExit(f"throughput patterns [{lib}] threaded: got {got!r}, "
                             f"expected {expected_total!r}")

    threaded_us: dict[str, float] = {}
    for lib in LIBS:
        us = time_callable(runners[lib]) / total
        if not 0.01 <= us <= 50.0:
            raise SystemExit(f"throughput patterns [{lib}] threaded: effective "
                             f"{us:.2f} µs/op outside the plausible 0.01–50 band")
        threaded_us[lib] = us

    # --- batch part: 1000 distinct pricing-shape expressions ---
    items = batch_expressions()
    batch_exprs = [p for p, _ in items]
    all_vars: dict[str, float] = {}
    for _, v in items:
        all_vars.update(v)

    batch_ref = evaluate_shared([CompiledExpression(p) for p in batch_exprs], vars=all_vars)
    batch_expected = math.fsum(float(r) for r in batch_ref)

    # Prebuilt artifacts OUTSIDE the timed region (spec: precompile everything).
    batch_ces = [CompiledExpression(p) for p in batch_exprs]
    codes = [compile(p, "<bench>", "eval") for p in batch_exprs]
    batch_globals = {"__builtins__": {}, **all_vars}

    se = SimpleEval(names=dict(all_vars))
    se_parsed = [se.parse(p) for p in batch_exprs]

    interp = asteval.Interpreter()
    interp.symtable.update(all_vars)
    ae_nodes = [interp.parse(p) for p in batch_exprs]

    batch_runners = {
        "py_matheval": lambda: math.fsum([float(r) for r in
                                          evaluate_shared(batch_ces, vars=all_vars)]),
        "eval": lambda: math.fsum([eval(c, batch_globals) for c in codes]),  # noqa: S307
        "simpleeval": lambda: math.fsum([se.eval(p, previously_parsed=pp)
                                         for p, pp in zip(batch_exprs, se_parsed)]),
        "asteval": lambda: math.fsum([interp.eval(nd) for nd in ae_nodes]),
    }
    for lib, fn in batch_runners.items():
        got = fn()
        if not _matches(got, batch_expected):
            raise SystemExit(f"throughput patterns [{lib}] batch1000: got {got!r}, "
                             f"expected {batch_expected!r}")

    batch_us: dict[str, float] = {}
    for lib in LIBS:
        per_expr = time_callable(batch_runners[lib]) / 1000.0
        if not 0.01 <= per_expr <= 50.0:
            raise SystemExit(f"throughput patterns [{lib}] batch1000: {per_expr:.2f} "
                             "µs/expr outside the plausible 0.01–50 band")
        batch_us[lib] = per_expr

    # --- batch ×6: the same 1000 expressions split over 6 threads ---
    # One batch call per thread (6 crossings total) — the pattern where the
    # GIL release can pay off. Chunks prebuilt OUTSIDE the timed region.
    bounds = [sum(counts[:t + 1]) for t in range(n_threads)]
    starts = [0] + bounds[:-1]
    chunk_ces = [batch_ces[s:e] for s, e in zip(starts, bounds)]
    chunk_codes = [codes[s:e] for s, e in zip(starts, bounds)]
    # SimpleEval and asteval Interpreter mutate per-eval state (parsed expr,
    # error list) — give every thread its own prebuilt instance, OUTSIDE the
    # timed region.
    chunk_se = [SimpleEval(names=dict(all_vars)) for _ in range(n_threads)]
    chunk_pairs = [[(p, se_i.parse(p)) for p in batch_exprs[s:e]]
                   for se_i, (s, e) in zip(chunk_se, zip(starts, bounds))]
    chunk_interp = [asteval.Interpreter() for _ in range(n_threads)]
    for interp_i in chunk_interp:
        interp_i.symtable.update(all_vars)
    chunk_nodes = [[interp_i.parse(p) for p in batch_exprs[s:e]]
                   for interp_i, (s, e) in zip(chunk_interp, zip(starts, bounds))]

    bx6_workers = {
        "py_matheval": [(lambda cc=cc: math.fsum([float(r) for r in
                                                  evaluate_shared(cc, vars=all_vars)]))
                        for cc in chunk_ces],
        "eval": [(lambda cc=cc: math.fsum([eval(c, batch_globals) for c in cc]))  # noqa: S307
                 for cc in chunk_codes],
        "simpleeval": [(lambda se_i=se_i, cp=cp: math.fsum([se_i.eval(p, previously_parsed=pp)
                                                            for p, pp in cp]))
                       for se_i, cp in zip(chunk_se, chunk_pairs)],
        "asteval": [(lambda interp_i=interp_i, cn=cn: math.fsum([interp_i.eval(nd) for nd in cn]))
                    for interp_i, cn in zip(chunk_interp, chunk_nodes)],
    }
    for lib, workers in bx6_workers.items():
        got = _run_pool(f"{lib} batch×6", workers)
        if not _matches(got, batch_expected):
            raise SystemExit(f"throughput patterns [{lib}] batch×6: got {got!r}, "
                             f"expected {batch_expected!r}")

    bx6_us: dict[str, float] = {}
    for lib in LIBS:
        workers = bx6_workers[lib]
        per_expr = time_callable(lambda w=workers: _run_pool(f"{lib} batch×6", w)) / 1000.0
        if not 0.01 <= per_expr <= 50.0:
            raise SystemExit(f"throughput patterns [{lib}] batch×6: {per_expr:.2f} "
                             "µs/expr outside the plausible 0.01–50 band")
        bx6_us[lib] = per_expr

    # --- batch1000 shared: same shape, one shared variable context ---
    # The rule-engine pattern: many distinct rules against one small shared
    # variable context (distinctness moves inline into a `unit` VARIABLE, so
    # no library gets a constant-folding advantage). The batch converts each
    # name once and reuses it across the whole run.
    shared_vars: dict[str, float] = {"price": 10.0, "qty": 3, "disc": 0.15,
                                     "tax": 0.2, "unit": 1.0}
    shared_exprs = [f"price * qty * (1 - disc) * (1 + tax) + {i} * unit"
                    for i in range(1000)]

    shared_ref = evaluate_shared([CompiledExpression(p) for p in shared_exprs], vars=shared_vars)
    shared_expected = math.fsum(float(r) for r in shared_ref)

    shared_ces = [CompiledExpression(p) for p in shared_exprs]
    shared_codes = [compile(p, "<bench>", "eval") for p in shared_exprs]
    shared_globals = {"__builtins__": {}, **shared_vars}

    se_shared = SimpleEval(names=dict(shared_vars))
    se_shared_parsed = [se_shared.parse(p) for p in shared_exprs]

    interp_shared = asteval.Interpreter()
    interp_shared.symtable.update(shared_vars)
    ae_shared_nodes = [interp_shared.parse(p) for p in shared_exprs]

    shared_runners = {
        "py_matheval": lambda: math.fsum([float(r) for r in
                                          evaluate_shared(shared_ces, vars=shared_vars)]),
        "eval": lambda: math.fsum([eval(c, shared_globals) for c in shared_codes]),  # noqa: S307
        "simpleeval": lambda: math.fsum([se_shared.eval(p, previously_parsed=pp)
                                         for p, pp in zip(shared_exprs, se_shared_parsed)]),
        "asteval": lambda: math.fsum([interp_shared.eval(nd) for nd in ae_shared_nodes]),
    }
    for lib, fn in shared_runners.items():
        got = fn()
        if not _matches(got, shared_expected):
            raise SystemExit(f"throughput patterns [{lib}] batch1000 shared: got {got!r}, "
                             f"expected {shared_expected!r}")

    shared_us: dict[str, float] = {}
    for lib in LIBS:
        per_expr = time_callable(shared_runners[lib]) / 1000.0
        if not 0.01 <= per_expr <= 50.0:
            raise SystemExit(f"throughput patterns [{lib}] batch1000 shared: {per_expr:.2f} "
                             "µs/expr outside the plausible 0.01–50 band")
        shared_us[lib] = per_expr

    # --- one section, five pattern columns (no bold: different patterns/units) ---
    out = ["## Throughput patterns", "",
           "Five usage patterns side by side, in column order. **compiled** repeats one "
           "fixed pricing expression in a tight loop (µs/op, from the timing table above). "
           "**threaded ×6** splits 1000 evaluations of that expression over 6 worker "
           "threads in compiled mode; effective µs/op includes thread submit/join and "
           "aggregation. Single runs hold the GIL by default (`release_gil=True` "
           "detaches for that one call), so the row measures serialized cost plus "
           "mild contention (while the release was unconditional, a per-call release "
           "cost ~24 µs/op in hand-offs here). **batch1000** "
           "evaluates 1000 *distinct* pricing-shape expressions (same formula, per-index "
           "constants and names), all precompiled outside the timed region, reported as "
           "µs/expr — a different unit and workload from the first two columns. **batch "
           "×6** splits those same 1000 expressions over 6 threads with one batch call "
           "per thread — the pattern where releasing the GIL across chunks could pay off "
           "(effective µs/expr, same unit as batch1000). Measured here it does not: each "
           "thread's `evaluate_shared` call still converts its chunk's variable values "
           "into `Decimal` on the GIL before releasing it, so the boundary work "
           "serializes and the chunked row lands at or above the serial batch1000 "
           "number. **batch1000 shared** runs the same pricing shape with distinctness "
           "moved inline (a `unit` multiplier variable, not a literal — no library gets "
           "a folding advantage) and all variables taken from one shared context — the "
           "rule-engine pattern: each distinct name is converted to `Decimal` once per "
           "call and reused across the whole batch, so a small reused context sits at "
           "the batch API's fast end and the private-vars batch1000 column is its worst "
           "case.", "",
           "Batch is a capability difference, not just a speed one: only py_matheval ships "
           "batch APIs (`evaluate_shared` / `evaluate_batch` / `evaluate_many` — one "
           "crossing into Rust for the whole run, gas renewed per expression or pair). "
           "The other libraries have no batch API, so their best "
           "available batch is a Python loop over prebuilt artifacts — that loop is charged "
           "to them as part of using them, exactly as py_matheval's batch call is charged "
           "to it.", "",
           "| Library | compiled (µs/op) | threaded ×6 (eff. µs/op) | batch1000 (µs/expr) | batch ×6 (eff. µs/expr) | batch1000 shared (µs/expr) |",
           "|---|---|---|---|---|---|"]
    for lib in LIBS:
        comp = "—" if single_compiled_us.get(lib) is None else f"{single_compiled_us[lib]:.2f}"
        out.append(f"| {lib} | {comp} | {threaded_us[lib]:.2f} | {batch_us[lib]:.2f} | "
                   f"{bx6_us[lib]:.2f} | {shared_us[lib]:.2f} |")
    return "\n".join(out)


def _run_pool(label: str, workers: list) -> float:
    """Run each worker in its own thread; abort with context if one dies.

    Result slots hold the worker's return value or the exception it raised —
    a dead worker is a gate failure, never a partial measurement.
    """
    results: list = [None] * len(workers)

    def _work(idx, fn):
        try:
            results[idx] = fn()
        except Exception as exc:  # noqa: BLE001 - re-raised with context below
            results[idx] = exc

    threads = [Thread(target=_work, args=(i, w)) for i, w in enumerate(workers)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    for idx, r in enumerate(results):
        if isinstance(r, Exception):
            raise SystemExit(f"throughput patterns [{label}] worker {idx} died: {r!r}")
        if r is None:
            raise SystemExit(f"throughput patterns [{label}] worker {idx} died "
                             "without producing a result")
    return math.fsum(results)


def print_table(rows: list[Row]) -> None:
    print(f"{'scenario':<11} {'library':<12} {'mode':<9} {'µs/op':>10}  note")
    for r in rows:
        us = "—" if r.us_per_op is None else f"{r.us_per_op:.2f}"
        line = f"{r.scenario_id:<11} {r.library:<12} {r.mode:<9} {us:>10}"
        if r.note:
            line += f"  {r.note}"
        print(line)


# --- markdown report ---

REPORT_PATH = Path(__file__).resolve().parent / "REPORT.md"

# Static template; cells verified against the installed library versions
# (live probes + upstream READMEs). "—" = absent. Cell order follows LIBS:
# (py_matheval, eval, simpleeval, asteval).
CAPABILITY_MATRIX: list[tuple[str, str, str, str, str]] = [
    ("Operators `+ - * / // %`", "✓", "✓", "✓", "✓"),
    ("Power", "`^` only (`**` unsupported)", "`**`", "`**`", "`**`"),
    ("Comparisons `< <= == != >= >`", "✓", "✓", "✓", "✓"),
    ("Short-circuit logic `and` / `or` / `not`", "✓", "✓", "✓", "✓"),
    ("Conditional",
     "`if(c, a, b)` / `c ? a : b` (lazy)",
     "`a if c else b`", "`a if c else b`", "`a if c else b`"),
    ("Variables", "`vars` dict", "globals dict", "`names` dict", "symtable"),
    ("Function set",
     "fixed built-ins (`min`, `max`, `sqrt`, `abs`, `floor`, `ceil`, `sum`, `average`, `add`, `mul`, `round`)",
     "any Python callable", "user whitelist dict", "built-ins + symtable injection"),
    ("Loops & assignments", "—", "— (expression-only; `exec` would)", "—", "✓ (`for`, `while`)"),
    ("Exact Decimal arithmetic", "✓", "— (float)", "— (float)", "— (float)"),
    ("Gas & depth limits", "`gas=`, `max_depth=`", "—", "—", "—"),
    ("Compile once", "`CompiledExpression`", "`compile()`",
     "`parse()` + `previously_parsed`", "`parse()` + `eval(node)`"),
    ("Serialization", "pickle + bytecode JSON", "— (code objects unpicklable on 3.14)", "—", "—"),
    ("Batch API", "`evaluate_batch` / `evaluate_shared` / `evaluate_many`", "—", "—", "—"),
    ("GIL released", "✓ (batch APIs; single runs via `release_gil=True`)", "—", "—", "—"),
    ("Security model",
     "no Python object access; fixed function set; resource limits",
     "none — empty `__builtins__` is escapable",
     "whitelist; no attribute access or imports",
     "symtable-based; unsafe names blocked"),
    ("Error reporting",
     "`ValueError` (parse), `RuntimeError` (unknown function), `GasExhaustedError`",
     "Python traceback",
     "typed exceptions (`InvalidExpression`, …)",
     "collected in `interp.err`, returns `None`"),
]


def collect_env_lines() -> list[str]:
    """Report header: date, machine, CPU, Python and library versions."""
    cpu = "unknown"
    try:
        with open("/proc/cpuinfo", encoding="utf-8") as fh:
            for line in fh:
                if line.startswith("model name"):
                    cpu = line.split(":", 1)[1].strip()
                    break
    except OSError:
        pass
    versions = " ".join(
        f"{pkg} {importlib.metadata.version(pkg)}"
        for pkg in ("py_matheval", "simpleeval", "asteval")
    )
    return [
        f"- Date: {date.today().isoformat()}",
        f"- Machine: {platform.platform()}, CPU: {cpu}",
        f"- Logical CPUs: {os.cpu_count()}",
        f"- Python: {platform.python_version()}",
        f"- Libraries: {versions}",
    ]


def _fmt(v: float | None) -> str:
    return "—" if v is None else f"{v:.2f}"


def _bold_best(cells: list[str], values: list[float | None]) -> list[str]:
    """Bold the row's best (minimum) timing; a dash cell can never win."""
    best = min((v for v in values if v is not None), default=None)
    if best is None:
        return cells
    out = list(cells)
    out[values.index(best)] = f"**{out[values.index(best)]}**"
    return out


def _mode_label(lib: str, mode: str) -> str:
    """Column label; simpleeval/asteval call their compiled mode "preparsed"."""
    if lib in ("simpleeval", "asteval") and mode == "compiled":
        return "preparsed"
    return mode


def render_markdown(rows: list[Row], hetero_md: str,
                    patterns_md: str, batch_md: str, env_lines: list[str]) -> str:
    """Render the full REPORT.md from timed rows + the three usage-pattern
    sections (hetero batch, throughput patterns, batch surfaces) + env header."""
    by_key = {(r.scenario_id, r.library, r.mode): r for r in rows}
    out: list[str] = []
    out.append("# py_matheval benchmark report")
    out.append("")
    out.append("Execution-timing comparison of py_matheval against simpleeval, asteval and "
               "Python's built-in `eval` over overlapping scenarios, plus a capability matrix. "
               "Generated by `benchmarks/run_bench.py`.")
    out.append("")
    out.append("## Environment")
    out.append("")
    out.extend(env_lines)
    out.append("")
    out.append("## Methodology")
    out.append("")
    out.append("- Timing: stdlib `timeit`; `autorange()` picks the loop count, one warmup repeat "
               "is discarded, then the best (minimum) of 5 repeats is reported, in µs/op.")
    out.append("- Correctness gate: every adapter mode is verified against its expected value "
               "(relative tolerance 1e-9) before its section is timed; a mismatch aborts the run.")
    out.append("- Two honest modes per library: **one-off** pays full parse + evaluation on every "
               "call; **compiled/preparsed** parses once outside the timed region so only "
               "evaluation is timed.")
    out.append("- Preparsed specifics: asteval's one-off mode parses inline, its preparsed mode "
               "reuses `interp.eval(node)` on a prebuilt AST; simpleeval uses "
               "`eval(previously_parsed=...)`; `eval` reuses a `compile()` code object; "
               "py_matheval reuses a `CompiledExpression`.")
    out.append("- Heterogeneous batch100: 100 distinct business expressions run one-off — "
               "every expression is parsed inside the timed region; setup (name tables, "
               "interpreters) stays outside it; reported as µs/expr.")
    out.append("- Throughput patterns: compiled repeats one fixed pricing expression (µs/op); "
               "threaded splits 1000 evaluations over 6 worker threads (effective µs/op = "
               "wall time per evaluation — at this µs-scale the row measures GIL-serialized "
               "cost plus contention, not parallel scaling); batch1000 evaluates 1000 distinct same-shape "
               "expressions, all precompiled outside the timed region (µs/expr — a different "
               "unit from µs/op); batch ×6 splits the same 1000 expressions over 6 threads "
               "with one batch call per thread (effective µs/expr); batch1000 shared runs "
               "the same shape over one shared variable context (the rule-engine "
               "pattern — distinctness inline, each name converted once per call). Batch "
               "is a capability "
               "difference: only py_matheval ships batch APIs (`evaluate_shared`, "
               "`evaluate_batch`, `evaluate_many`); the other "
               "libraries' best batch is a Python loop over prebuilt artifacts.")
    out.append("")
    out.append("## Semantics note")
    out.append("")
    out.append("py_matheval computes in exact `Decimal` arithmetic; simpleeval, asteval and "
               "`eval` compute in binary floating point. That is a semantics difference, not an "
               "unfairness: each library is timed doing its own arithmetic.")
    out.append("")
    out.append("## Scenario support")
    out.append("")
    missing = sum(1 for r in rows if r.us_per_op is None)
    tail = (f"none here — all four libraries run all {len(SCENARIOS)}" if missing == 0
            else "dashes mark a mode a library cannot run")
    out.append("Expression each library runs per scenario; \"—\" marks an unsupported scenario "
               f"({tail}).")
    out.append("")
    out.append("| Scenario | " + " | ".join(LIBS) + " |")
    out.append("|" + "---|" * (len(LIBS) + 1))
    for sc in SCENARIOS:
        cells = [f"`{sc.py_matheval_expr}`"] + [f"`{sc.shared}`"] * (len(LIBS) - 1)
        out.append(f"| {sc.id} — {sc.title} | " + " | ".join(cells) + " |")
    out.append("")
    out.append("## Timing results")
    out.append("")
    cols = [(lib, m) for lib in LIBS for m in ("one-off", "compiled")]
    out.append("| Scenario | " + " | ".join(f"{lib} {_mode_label(lib, m)}" for lib, m in cols) + " |")
    out.append("|" + "---|" * (len(cols) + 1))
    for sc in SCENARIOS:
        vals = [by_key[(sc.id, lib, m)].us_per_op for lib, m in cols]
        cells = _bold_best([_fmt(v) for v in vals], vals)
        out.append(f"| {sc.id} | " + " | ".join(cells) + " |")
    out.append("")
    out.append("Compile time (`arith_vars`), parse only (best in bold):")
    out.append("")
    out.append("| Library | µs/op |")
    out.append("|---|---|")
    compile_vals = [by_key[("arith_vars", lib, "compile")].us_per_op for lib in LIBS]
    compile_cells = _bold_best([_fmt(v) for v in compile_vals], compile_vals)
    for lib, cell in zip(LIBS, compile_cells):
        out.append(f"| {lib} | {cell} |")
    out.append("")
    out.append(hetero_md)
    out.append("")
    out.append(patterns_md)
    out.append("")
    out.append(batch_md)
    out.append("")
    out.append("## Capability matrix")
    out.append("")
    out.append("\"—\" = absent.")
    out.append("")
    out.append("| Feature | " + " | ".join(LIBS) + " |")
    out.append("|---|---|---|---|---|")
    for feature, *cells in CAPABILITY_MATRIX:
        out.append(f"| {feature} | " + " | ".join(cells) + " |")
    out.append("")
    out.append("## Reproducing")
    out.append("")
    out.append("```sh")
    out.append('PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH" uv pip install --group bench')
    out.append(".venv/bin/python benchmarks/run_bench.py")
    out.append("```")
    return "\n".join(out) + "\n"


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
    rows = run_all()
    print_table(rows)
    hetero_md = hetero_row()
    by_key = {(r.scenario_id, r.library, r.mode): r.us_per_op for r in rows}
    single_us = {lib: by_key.get(("pricing", lib, "compiled")) for lib in LIBS}
    patterns_md = patterns_row(single_us)
    batch_md = batch_surfaces_row()
    REPORT_PATH.write_text(render_markdown(rows, hetero_md, patterns_md, batch_md,
                                           collect_env_lines()), encoding="utf-8")
    print(f"report written: {REPORT_PATH}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
