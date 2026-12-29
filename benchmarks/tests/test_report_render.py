"""Golden test: render_report must reproduce benchmarks/REPORT.md byte-exactly.

Canned inputs are the committed report's numbers (REPORT.md dated 2026-12-29).
Any change to rendering, prose, or the capability matrix breaks this test
loudly; measurement code is exercised by the real run, not here.
"""

from pathlib import Path

from report import render_report
from sections import HeteroResult, PatternRow, PatternsResult, SurfacesResult
from timing import Row

REPO_ROOT = Path(__file__).resolve().parents[2]

# scenario -> (py one-off, py compiled, eval one-off, eval compiled,
#              simpleeval one-off, simpleeval preparsed, asteval one-off,
#              asteval preparsed), µs/op — from the committed REPORT.md.
TIMING: dict[str, tuple[float, ...]] = {
    "arith": (1.46, 0.28, 5.50, 0.08, 7.85, 1.55, 19.33, 3.95),
    "arith_vars": (2.12, 0.59, 5.79, 0.13, 7.62, 1.44, 21.56, 4.80),
    "funcs": (3.37, 0.80, 13.23, 0.20, 18.35, 4.10, 40.48, 9.35),
    "power": (0.92, 0.29, 3.91, 0.08, 4.57, 0.61, 10.41, 1.95),
    "cond": (2.36, 0.39, 7.36, 0.10, 8.84, 1.19, 22.61, 3.97),
    "logic": (2.93, 0.49, 9.74, 0.11, 11.45, 1.76, 29.42, 5.14),
    "chain60": (12.45, 0.29, 33.00, 0.08, 92.80, 40.77, 207.61, 56.04),
    "deep100": (33.19, 0.29, 137.52, 0.08, 250.52, 77.12, 457.59, 107.97),
    "frac": (4.44, 2.04, 8.85, 0.16, 12.32, 2.44, 34.40, 7.78),
    "pricing": (3.02, 1.12, 8.74, 0.14, 11.89, 1.95, 27.91, 5.61),
    "tiered": (3.22, 0.48, 17.07, 0.15, 20.50, 2.75, 45.93, 7.23),
    "scoring": (3.64, 1.35, 11.93, 0.34, 15.53, 3.23, 33.87, 7.40),
    "validation": (2.84, 0.54, 9.17, 0.12, 10.64, 1.72, 25.69, 5.49),
}

# arith_vars compile row (parse only), µs/op.
COMPILE: dict[str, float] = {
    "py_matheval": 1.18, "eval": 5.36, "simpleeval": 5.80, "asteval": 15.87,
}

# Heterogeneous batch100, µs/expr, LIBS order.
HETERO = [("py_matheval", 3.75), ("eval", 13.16),
          ("simpleeval", 16.16), ("asteval", 40.77)]

# lib -> (compiled, threaded ×6, batch1000, batch ×6, batch1000 shared).
PATTERNS: dict[str, tuple[float, ...]] = {
    "py_matheval": (1.12, 1.96, 2.36, 2.73, 0.57),
    "eval": (0.14, 0.69, 0.21, 0.85, 0.15),
    "simpleeval": (1.95, 2.73, 2.39, 3.45, 3.00),
    "asteval": (5.61, 6.67, 6.24, 7.20, 7.79),
}

# Batch surfaces, µs/item, runner order.
SURFACES = [("evaluate_many 1×100 dicts", 0.41),
            ("evaluate_shared 100 exprs × 1 dict", 0.28),
            ("evaluate_shared 100 exprs × 1 VarContext", 0.29),
            ("evaluate_batch 100 pairs", 0.39)]

ENV_LINES = [
    "- Date: 2026-12-29",
    "- Machine: Linux-6.6.114.1-microsoft-standard-WSL2-x86_64-with-glibc2.36,"
    " CPU: 12th Gen Intel(R) Core(TM) i5-12400F",
    "- Logical CPUs: 12",
    "- Python: 3.14.2",
    "- Libraries: py_matheval 0.6.1 simpleeval 1.0.8 asteval 1.0.10",
]


def _canned_rows() -> list[Row]:
    mode_pairs = [("py_matheval", "one-off"), ("py_matheval", "compiled"),
                  ("eval", "one-off"), ("eval", "compiled"),
                  ("simpleeval", "one-off"), ("simpleeval", "compiled"),
                  ("asteval", "one-off"), ("asteval", "compiled")]
    rows = [Row(sc, lib, mode, v)
            for sc, vals in TIMING.items()
            for (lib, mode), v in zip(mode_pairs, vals)]
    rows += [Row("arith_vars", lib, "compile", v,
                 note="parse/compile only, no evaluation")
             for lib, v in COMPILE.items()]
    return rows


def test_render_report_matches_committed_report() -> None:
    patterns = PatternsResult(rows=[PatternRow(library=lib, compiled=v[0],
                                               threaded=v[1], batch1000=v[2],
                                               batch_x6=v[3], batch_shared=v[4])
                                    for lib, v in PATTERNS.items()])
    rendered = render_report(rows=_canned_rows(),
                             hetero=HeteroResult(rows=HETERO),
                             patterns=patterns,
                             surfaces=SurfacesResult(rows=SURFACES),
                             env_lines=ENV_LINES)
    # Frozen golden snapshot: pins the renderer, not the latest measurement.
    # REPORT.md is regenerated (with new numbers) by every benchmarks run;
    # this file must only change when the template or renderer changes.
    committed = (Path(__file__).resolve().parent / "golden_report.md").read_text(encoding="utf-8")
    assert rendered == committed
