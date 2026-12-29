"""Measurement-only section builders for the benchmark report.

Each function times one report section and returns a frozen result
dataclass; all markdown rendering lives in report.py + report_template.md.
Verification gates, plausible bands and SystemExit semantics are kept
verbatim from the pre-split run_bench.py.
"""

from __future__ import annotations

import math
from collections.abc import Callable
from dataclasses import dataclass
from decimal import Decimal
from typing import cast

from py_matheval import (CompiledExpression, VarContext, evaluate,
                         evaluate_batch, evaluate_many, evaluate_shared)

from adapters import _matches
from fixtures import FUNCS, LIBS, SCENARIOS, batch_expressions, hetero_expressions
from timing import _run_pool, time_callable


@dataclass(frozen=True)
class HeteroResult:
    """Heterogeneous batch100: (library, µs/expr), LIBS order."""

    rows: list[tuple[str, float]]


@dataclass(frozen=True)
class SurfacesResult:
    """Batch surfaces: (API label, µs/item), runner order."""

    rows: list[tuple[str, float]]


@dataclass(frozen=True)
class PatternRow:
    """One library's five throughput-pattern values, µs/op or µs/expr."""

    library: str
    compiled: float | None
    threaded: float
    batch1000: float
    batch_x6: float
    batch_shared: float


@dataclass(frozen=True)
class PatternsResult:
    """Throughput patterns: one PatternRow per library, LIBS order."""

    rows: list[PatternRow]


def measure_hetero() -> HeteroResult:
    """Heterogeneous batch100: 100 distinct expressions, one-off, µs/expr."""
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
        return math.fsum([float(cast("float", interp.eval(interp.parse(s))))
                          for s in sh_exprs])

    runners = {"py_matheval": run_py_matheval, "eval": run_eval,
               "simpleeval": run_simpleeval, "asteval": run_asteval}
    for lib, fn in runners.items():
        got = fn()
        if not _matches(got, expected):
            raise SystemExit(f"hetero batch100 [{lib}]: got {got!r}, expected {expected!r}")

    per_expr = {lib: time_callable(fn) / 100.0 for lib, fn in runners.items()}
    return HeteroResult(rows=[(lib, per_expr[lib]) for lib in LIBS])


def measure_surfaces() -> SurfacesResult:
    """Batch surfaces: the batch APIs (plus the VarContext variant of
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

    return SurfacesResult(rows=[(label, per_item[label]) for label in runners])


def measure_patterns(compiled_us: dict[str, float | None]) -> PatternsResult:
    """Throughput patterns: one table, five usage patterns.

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
        "asteval": lambda: math.fsum([float(cast("float", interp.eval(nd)))
                                      for nd in ae_nodes]),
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
        "asteval": [(lambda interp_i=interp_i, cn=cn:
                     math.fsum([float(cast("float", interp_i.eval(nd))) for nd in cn]))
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
        "asteval": lambda: math.fsum([float(cast("float", interp_shared.eval(nd)))
                                      for nd in ae_shared_nodes]),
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

    rows = [PatternRow(library=lib, compiled=compiled_us.get(lib),
                       threaded=threaded_us[lib], batch1000=batch_us[lib],
                       batch_x6=bx6_us[lib], batch_shared=shared_us[lib])
            for lib in LIBS]
    return PatternsResult(rows=rows)
