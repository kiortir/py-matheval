"""Markdown report rendering for the benchmark suite.

This module formats every table cell and feeds report_template.md (which
carries the prose) via jinja2; render_report() must reproduce
benchmarks/REPORT.md byte-exactly — pinned by
benchmarks/tests/test_report_render.py.
"""

from __future__ import annotations

import importlib.metadata
import os
import platform
from collections.abc import Sequence
from datetime import date
from pathlib import Path

from jinja2 import Environment, FileSystemLoader

from fixtures import LIBS, SCENARIOS
from sections import HeteroResult, PatternsResult, SurfacesResult
from timing import Row

REPORT_PATH = Path(__file__).resolve().parent / "REPORT.md"

# Static template; cells verified against the installed library versions
# (live probes + upstream READMEs). "—" = absent. Cell order follows LIBS:
# (py_matheval, eval, simpleeval, asteval).
CAPABILITY_MATRIX: list[tuple[str, str, str, str, str]] = [
    ("Operators `+ - * / // %`", "✓", "✓", "✓", "✓"),
    ("Power", "`^` or `**`", "`**`", "`**`", "`**`"),
    ("Comparisons `< <= == != >= >`", "✓", "✓", "✓", "✓"),
    ("Short-circuit logic `and` / `or` / `not`", "✓", "✓", "✓", "✓"),
    ("Conditional",
     "`if(c, a, b)` / `c ? a : b` (lazy)",
     "`a if c else b`", "`a if c else b`", "`a if c else b`"),
    ("Variables", "`vars` dict or `VarContext`", "globals dict", "`names` dict", "symtable"),
    ("Function set",
     "fixed built-ins (`min`, `max`, `sqrt`, `abs`, `floor`, `ceil`, `sum`, `average`, `add`, `mul`, `round`)"
     " + per-call user functions (`functions=`)",
     "any Python callable", "user whitelist dict", "built-ins + symtable injection"),
    ("Loops & assignments", "—", "— (expression-only; `exec` would)", "—", "✓ (`for`, `while`)"),
    ("Exact Decimal arithmetic", "✓", "— (float)", "— (float)", "— (float)"),
    ("Gas & depth limits", "`gas=`, `max_depth=`", "—", "—", "—"),
    ("Compile once", "`CompiledExpression`", "`compile()`",
     "`parse()` + `previously_parsed`", "`parse()` + `eval(node)`"),
    ("Serialization", "pickle + bytecode JSON", "— (code objects unpicklable on 3.14)", "—", "—"),
    ("Batch API", "`evaluate_batch` / `evaluate_shared` / `evaluate_many`", "—", "—", "—"),
    ("GIL released", "✓ (all batch APIs; single runs via explicit `release_gil=True`)", "—", "—", "—"),
    ("Security model",
     "no Python object access without `functions=` (user callables run arbitrary Python code); "
     "fixed builtin set; resource limits",
     "none — empty `__builtins__` is escapable",
     "whitelist; no attribute access or imports",
     "symtable-based; unsafe names blocked"),
    ("Error reporting",
     "`ValueError` (parse), `RuntimeError` (unknown function), `GasExhaustedError`",
     "Python traceback",
     "typed exceptions (`InvalidExpression`, …)",
     "collected in `interp.err`, returns `None`"),
]

_ENV = Environment(loader=FileSystemLoader(str(Path(__file__).resolve().parent)),
                   autoescape=False, trim_blocks=True, lstrip_blocks=True,
                   keep_trailing_newline=True)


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


def _bold_best(cells: list[str], values: Sequence[float | None]) -> list[str]:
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


def render_report(*, rows: list[Row], hetero: HeteroResult,
                  patterns: PatternsResult, surfaces: SurfacesResult,
                  env_lines: list[str]) -> str:
    """Render the full REPORT.md from timed rows + the measured sections
    (hetero batch, throughput patterns, batch surfaces) + env header."""
    by_key = {(r.scenario_id, r.library, r.mode): r for r in rows}

    missing = sum(1 for r in rows if r.us_per_op is None)
    support_tail = (f"none here — all four libraries run all {len(SCENARIOS)}"
                    if missing == 0 else "dashes mark a mode a library cannot run")
    support_rows = []
    for sc in SCENARIOS:
        cells = [f"`{sc.py_matheval_expr}`"] + [f"`{sc.shared}`"] * (len(LIBS) - 1)
        support_rows.append(f"| {sc.id} — {sc.title} | " + " | ".join(cells) + " |")

    cols = [(lib, m) for lib in LIBS for m in ("one-off", "compiled")]
    timing_header = " | ".join(f"{lib} {_mode_label(lib, m)}" for lib, m in cols)
    timing_rows = []
    for sc in SCENARIOS:
        vals = [by_key[(sc.id, lib, m)].us_per_op for lib, m in cols]
        cells = _bold_best([_fmt(v) for v in vals], vals)
        timing_rows.append(f"| {sc.id} | " + " | ".join(cells) + " |")

    compile_vals = [by_key[("arith_vars", lib, "compile")].us_per_op for lib in LIBS]
    compile_cells = _bold_best([_fmt(v) for v in compile_vals], compile_vals)
    compile_rows = [f"| {lib} | {cell} |" for lib, cell in zip(LIBS, compile_cells)]

    hetero_vals = [us for _, us in hetero.rows]
    hetero_cells = _bold_best([_fmt(v) for v in hetero_vals], hetero_vals)
    hetero_rows = [f"| {lib} | {cell} |"
                   for (lib, _), cell in zip(hetero.rows, hetero_cells)]

    patterns_rows = [f"| {r.library} | {_fmt(r.compiled)} | {_fmt(r.threaded)} | "
                     f"{_fmt(r.batch1000)} | {_fmt(r.batch_x6)} | {_fmt(r.batch_shared)} |"
                     for r in patterns.rows]

    surfaces_rows = [f"| {label} | {_fmt(us)} |" for label, us in surfaces.rows]

    matrix_rows = [f"| {feature} | " + " | ".join(cells) + " |"
                   for feature, *cells in CAPABILITY_MATRIX]

    return _ENV.get_template("report_template.md").render(
        env_lines=env_lines, support_tail=support_tail, support_rows=support_rows,
        timing_header=timing_header, timing_rows=timing_rows,
        compile_rows=compile_rows, hetero_rows=hetero_rows,
        patterns_rows=patterns_rows, surfaces_rows=surfaces_rows,
        matrix_rows=matrix_rows)
