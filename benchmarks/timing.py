"""Timing engine: verify gate, µs/op measurement policy, thread pools, console table.

Policy (unchanged): timeit.Timer.autorange, one discarded warmup repeat,
then best (min) of 5 repeats. The verify gate refuses to time incorrect
adapters; a dead pool worker aborts the measurement, never a partial result.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from threading import Thread
from timeit import Timer
from typing import Callable

from adapters import build_compile, build_compiled, build_oneoff, verify_built
from fixtures import LIBS, SCENARIOS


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
                  for m in verify_built(sc, oneoff, compiled)]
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


def compiled_pricing_us(rows: list[Row]) -> dict[str, float | None]:
    """Compiled-mode pricing µs/op per library — feeds the patterns' single-expr column."""
    return {r.library: r.us_per_op for r in rows
            if r.scenario_id == "pricing" and r.mode == "compiled"}


def print_table(rows: list[Row]) -> None:
    print(f"{'scenario':<11} {'library':<12} {'mode':<9} {'µs/op':>10}  note")
    for r in rows:
        us = "—" if r.us_per_op is None else f"{r.us_per_op:.2f}"
        line = f"{r.scenario_id:<11} {r.library:<12} {r.mode:<9} {us:>10}"
        if r.note:
            line += f"  {r.note}"
        print(line)
