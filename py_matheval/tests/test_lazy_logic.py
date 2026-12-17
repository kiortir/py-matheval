"""Short-circuit (`lazy`) semantics for `and` / `or`.

Both operators keep the historical normalized `Decimal` 1/0 result, but
the right-hand side must not be evaluated once the left-hand side decides
the outcome — `and` skips it when the left side is falsy, `or` skips it
when the left side is truthy.
"""

from decimal import Decimal

import pytest

from py_matheval import CompiledExpression


def evaluate(expr: str, vars=None) -> Decimal:
    return CompiledExpression(expr).evaluate(vars)


class TestLazyAnd:
    def test_skips_div_by_zero_literal(self):
        assert evaluate("0 and 1/0") == Decimal("0")

    def test_skips_unknown_variable(self):
        assert evaluate("0 and missing_var + 1") == Decimal("0")

    def test_result_is_normalized(self):
        assert evaluate("2 and 3") == Decimal("1")
        assert evaluate("2 and 0") == Decimal("0")


class TestLazyOr:
    def test_skips_div_by_zero_literal(self):
        assert evaluate("1 or 1/0") == Decimal("1")

    def test_skips_unknown_variable(self):
        assert evaluate("5 or missing_var + 1") == Decimal("1")

    def test_result_is_normalized(self):
        assert evaluate("5 or 0") == Decimal("1")
        assert evaluate("0 or 0") == Decimal("0")
        assert evaluate("0 or 5") == Decimal("1")


class TestOldBytecodeCompat:
    def test_eager_and_or_opcodes_rejected(self):
        # The eager `And` / `Or` opcodes were removed from the ISA when
        # and/or became short-circuit; old bytecode JSON carrying them
        # must raise instead of deserializing into dead instructions.
        with pytest.raises(ValueError):
            CompiledExpression.from_bytecode_json('["And"]')
        with pytest.raises(ValueError):
            CompiledExpression.from_bytecode_json('["Or"]')


class TestMixed:
    def test_guarded_division_idiom(self):
        assert evaluate("x != 0 and 100/x", vars={"x": 4}) == Decimal("1")
        assert evaluate("x != 0 and 100/x", vars={"x": 0}) == Decimal("0")

    def test_and_or_precedence_unchanged(self):
        assert evaluate("0 > 1 and 0 or 1") == Decimal("1")

    def test_variables_collected_from_both_branches(self):
        assert CompiledExpression("a and b").variables() == ["a", "b"]
