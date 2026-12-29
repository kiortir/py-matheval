"""Benchmark fixtures: libraries, shared vars/functions, scenarios and batch generators.

Pure data module — imports no evaluator library, so report rendering tests
can use it without simpleeval/asteval/py_matheval installed.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Callable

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
            vars_: dict[str, float] = {"age" + n: 18 + i % 50, "min_age" + n: 18,
                     "income" + n: 2000 + (i * 313) % 8000, "min_income" + n: 3000,
                     "blocked" + n: 1 if i % 5 == 4 else 0}
            expr = f"age{n} >= min_age{n} and income{n} >= min_income{n} and not blocked{n}"
            out.append((expr, expr, vars_))
    return out
