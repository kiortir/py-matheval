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

import sys
from collections.abc import Sequence

from adapters import verify_all
from fixtures import SCENARIOS
from report import REPORT_PATH, collect_env_lines, render_report
from sections import measure_hetero, measure_patterns, measure_surfaces
from timing import compiled_pricing_us, print_table, run_all


def main(argv: Sequence[str] | None = None) -> int:
    args = list(sys.argv[1:]) if argv is None else list(argv)
    if "--check" in args:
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
    hetero = measure_hetero()
    patterns = measure_patterns(compiled_pricing_us(rows))
    surfaces = measure_surfaces()
    report = render_report(rows=rows, hetero=hetero, patterns=patterns,
                           surfaces=surfaces, env_lines=collect_env_lines())
    REPORT_PATH.write_text(report, encoding="utf-8")
    print(f"report written: {REPORT_PATH}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
