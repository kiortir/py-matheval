from decimal import Decimal

import pytest

from py_matheval import CompiledExpression, GasExhaustedError


def evaluate(expr: str, vars=None) -> Decimal:
    return CompiledExpression(expr).evaluate(vars)


class TestIfBasics:
    def test_true_branch(self):
        assert evaluate("if(1 > 0, 10, 20)") == Decimal("10")

    def test_false_branch(self):
        assert evaluate("if(0, 10, 20)") == Decimal("20")


class TestLaziness:
    def test_unselected_div_by_zero_literal(self):
        assert evaluate("if(1 > 0, 10, 1/0)") == Decimal("10")

    def test_unselected_div_by_zero_variable(self):
        assert evaluate("if(x == 0, 0, 100/x)", vars={"x": 0}) == Decimal("0")

    def test_unselected_unknown_variable(self):
        assert evaluate("if(1 > 0, 10, missing_var + 1)") == Decimal("10")


class TestTernaryParity:
    def test_parity(self):
        assert evaluate("if(2 > 1, 5, 7)") == evaluate("2 > 1 ? 5 : 7")
        assert evaluate("if(2 < 1, 5, 7)") == evaluate("2 < 1 ? 5 : 7")


class TestArity:
    def test_two_args(self):
        with pytest.raises(ValueError, match="requires exactly 3 arguments"):
            CompiledExpression("if(1, 2)")

    def test_four_args(self):
        with pytest.raises(ValueError, match="requires exactly 3 arguments"):
            CompiledExpression("if(1, 2, 3, 4)")


class TestVariables:
    def test_variables_collected_from_all_branches(self):
        expr = CompiledExpression("if(a > 0, a, 0)")
        assert expr.variables() == ["a"]


class TestBytecodeRoundTrip:
    def test_round_trip(self):
        src = "if(a > 1, if(a > 2, 30, 20), 10)"
        expr = CompiledExpression(src)
        restored = CompiledExpression.from_bytecode_json(expr.to_bytecode_json())
        vars = {"a": 3}
        assert restored.evaluate(vars) == expr.evaluate(vars)


class TestGas:
    def test_gas_zero(self):
        expr = CompiledExpression("if(1, 2, 3)")
        with pytest.raises(GasExhaustedError):
            expr.evaluate(gas=0)


class TestNesting:
    def test_nested_if(self):
        assert evaluate("if(a > 1, if(a > 2, 30, 20), 10)", vars={"a": 3}) == Decimal("30")
