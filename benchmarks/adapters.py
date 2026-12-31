"""Adapters: build timed callables for every library/mode and verify them.

Correctness gate: every adapter mode is verified against its expected value
(relative tolerance 1e-9) before its section is timed. A scenario a library
cannot run is a dash ("—"), never excluded from the scenario set.
"""

from __future__ import annotations

from typing import Callable, cast

from fixtures import LIBS, SCENARIOS, Scenario
from py_matheval import CompiledExpression, evaluate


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

    def simpleeval() -> Callable[[], object]:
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

    def simpleeval() -> Callable[[], object]:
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
    return abs(float(cast("float", got)) - expected) <= 1e-9 * max(1.0, abs(expected))


def verify_built(sc: Scenario, oneoff: dict[str, Callable[[], object] | None],
                 compiled: dict[str, Callable[[], object] | None]) -> list[str]:
    """Mismatch messages for one scenario across every mode (prebuilt adapters)."""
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


def verify_sc(sc: Scenario) -> list[str]:
    """Mismatch messages for one scenario: build adapters, verify every mode."""
    return verify_built(sc, build_oneoff(sc), build_compiled(sc))


def verify_all() -> list[str]:
    """Verify every mode of every scenario against its expected value."""
    return [m for sc in SCENARIOS for m in verify_sc(sc)]
