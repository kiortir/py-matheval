from decimal import Decimal
from uuid import UUID

import pytest

from py_matheval import CompiledExpression, GasExhaustedError

TEST_UUID = UUID("550e8400-e29b-41d4-a716-446655440000")


def evaluate(expr: str, vars=None) -> Decimal:
    return CompiledExpression(expr).evaluate(vars)


class TestLiterals:
    def test_int(self):
        assert evaluate("42") == Decimal("42")

    def test_float(self):
        assert evaluate("3.5") == Decimal("3.5")


class TestArithmetic:
    def test_add(self):
        assert evaluate("2 + 3") == Decimal("5")

    def test_sub(self):
        assert evaluate("2 - 3") == Decimal("-1")

    def test_mul(self):
        assert evaluate("2 * 3") == Decimal("6")

    def test_div_exact(self):
        assert evaluate("6 / 3") == Decimal("2")

    def test_decimal_precision(self):
        assert evaluate("0.1 + 0.2") == Decimal("0.3")

    def test_pow_int(self):
        assert evaluate("2 ^ 10") == Decimal("1024")

    def test_pow_frac(self):
        assert evaluate("2 ^ 0.5") == Decimal("1.4142135623730950488016887244")

    def test_unary_minus(self):
        assert evaluate("-5 + 10") == Decimal("5")

    def test_precedence(self):
        assert evaluate("2 + 3 * 4") == Decimal("14")

    def test_pow_right_assoc(self):
        assert evaluate("2 ^ 3 ^ 2") == Decimal("512")


class TestPowerSyntax:
    """** synonym + Python-style unary-minus/power precedence (2026-12-28 spec)."""

    def test_double_star_basic(self):
        assert evaluate("2 ** 10") == Decimal("1024")

    def test_double_star_right_assoc(self):
        assert evaluate("2 ** 3 ** 2") == Decimal("512")

    def test_mixed_spellings(self):
        assert evaluate("2 ** 3 ^ 2") == Decimal("512")
        assert evaluate("2 ^ 3 ** 2") == Decimal("512")

    def test_unary_minus_binds_looser_than_power(self):
        assert evaluate("-2 ^ 2") == Decimal("-4")
        assert evaluate("-2 ** 2") == Decimal("-4")

    def test_negative_exponent_any_spelling(self):
        assert evaluate("2 ^ -2") == Decimal("0.25")
        assert evaluate("2 ** -2") == Decimal("0.25")
        assert evaluate("2 ^ -2 ^ 2") == Decimal("0.0625")
        assert evaluate("2^-2^2") == evaluate("2 ^ -2 ^ 2") == evaluate("2**-2**2")

    def test_minus_is_always_a_token(self):
        assert evaluate("2-3") == Decimal("-1")
        assert evaluate("10-3-2") == Decimal("5")
        assert evaluate("2--3") == Decimal("5")
        assert evaluate("--1") == Decimal("1")
        assert evaluate("5 - -3") == Decimal("8")

    def test_not_takes_unary_operand(self):
        assert evaluate("not -a", vars={"a": 5}) == Decimal("0")
        assert evaluate("not -a", vars={"a": -5}) == Decimal("0")
        assert evaluate("not -a", vars={"a": 0}) == Decimal("1")

    def test_not_binds_looser_than_power(self):
        # Python semantics: not (2 ** 2). Previously (not 2) ** 2, so
        # `not 1 ^ 0` was 0 ^ 0 == 1 and `not 2 ^ -1` raised.
        assert evaluate("not 2 ^ 2") == Decimal("0")
        assert evaluate("not 1 ^ 0") == Decimal("0")
        assert evaluate("not 2 ** 2") == Decimal("0")
        assert evaluate("not 2 ^ -1") == Decimal("0")

    def test_mul_over_power(self):
        assert evaluate("2 * 3 ^ 2") == Decimal("18")
        assert evaluate("-2 * 3") == Decimal("-6")


class TestLogic:
    def test_and(self):
        assert evaluate("1 and 0") == Decimal("0")
        assert evaluate("1 and 2") == Decimal("1")

    def test_or(self):
        assert evaluate("0 or 3") == Decimal("1")
        assert evaluate("0 or 0") == Decimal("0")

    def test_not(self):
        assert evaluate("not 0") == Decimal("1")
        assert evaluate("not 5") == Decimal("0")

    def test_eq(self):
        assert evaluate("2 == 2") == Decimal("1")
        assert evaluate("2 == 3") == Decimal("0")

    def test_ternary(self):
        assert evaluate("1 == 1 ? 10 : 20") == Decimal("10")
        assert evaluate("1 == 2 ? 10 : 20") == Decimal("20")


class TestFunctions:
    def test_min_max(self):
        assert evaluate("min(3, 1, 2)") == Decimal("1")
        assert evaluate("max(3, 1, 2)") == Decimal("3")

    def test_sqrt(self):
        assert evaluate("sqrt(16)") == Decimal("4")

    def test_abs_floor_ceil(self):
        assert evaluate("abs(-5)") == Decimal("5")
        assert evaluate("floor(2.7)") == Decimal("2")
        assert evaluate("ceil(2.1)") == Decimal("3")

    def test_sum_average(self):
        assert evaluate("sum(1, 2, 3)") == Decimal("6")
        assert evaluate("average(2, 4)") == Decimal("3")

    def test_add_mul_functions(self):
        assert evaluate("add(1, 2)") == Decimal("3")
        assert evaluate("mul(2, 3)") == Decimal("6")

    def test_round(self):
        assert evaluate("round(2.567, 2)") == Decimal("2.57")

    def test_unknown_function(self):
        with pytest.raises(RuntimeError, match="Function not found"):
            evaluate("foo(1)")

    def test_abs_wrong_arg_count(self):
        with pytest.raises(RuntimeError, match="Invalid argument count"):
            evaluate("abs(1, 2)")

    def test_max_no_args(self):
        with pytest.raises(RuntimeError, match="Invalid argument count"):
            evaluate("max()")

    def test_min_no_args(self):
        with pytest.raises(RuntimeError, match="Invalid argument count"):
            evaluate("min()")


class TestUuidVars:
    def test_uuid_var(self):
        expr = "{550e8400-e29b-41d4-a716-446655440000} * 2"
        assert evaluate(expr, {TEST_UUID: Decimal("21")}) == Decimal("42")

    def test_uuid_var_str_key(self):
        expr = "{550e8400-e29b-41d4-a716-446655440000} + 1"
        vars = {"550e8400-e29b-41d4-a716-446655440000": Decimal("1")}
        assert evaluate(expr, vars) == Decimal("2")

    def test_missing_var(self):
        with pytest.raises(RuntimeError, match="Variable not found"):
            evaluate("{550e8400-e29b-41d4-a716-446655440000}")


class TestBytecodeJson:
    def test_roundtrip(self):
        expr = CompiledExpression("1 + {550e8400-e29b-41d4-a716-446655440000} * 2")
        restored = CompiledExpression.from_bytecode_json(expr.to_bytecode_json())
        assert restored.evaluate({TEST_UUID: Decimal("2")}) == Decimal("5")

    def test_named_var_roundtrip(self):
        expr = CompiledExpression("x + 1")
        json_str = expr.to_bytecode_json()
        assert '"LoadVar":{"Name":"x"}' in json_str
        restored = CompiledExpression.from_bytecode_json(json_str)
        assert restored.evaluate({"x": 41}) == Decimal("42")


class TestOverflow:
    def test_pow_overflow(self):
        with pytest.raises(OverflowError):
            evaluate("2 ^ 1000")

    def test_pow_huge(self):
        with pytest.raises(OverflowError):
            evaluate("10 ^ 100000")

    def test_mul_overflow(self):
        with pytest.raises(OverflowError):
            evaluate("10000000000000000000000000000 * 10")

    def test_add_overflow(self):
        with pytest.raises(OverflowError):
            evaluate("50000000000000000000000000000 + 50000000000000000000000000000")

    def test_function_add_overflow(self):
        with pytest.raises(OverflowError):
            evaluate("add(50000000000000000000000000000, 50000000000000000000000000000)")


class TestDivisionByZero:
    def test_div(self):
        with pytest.raises(ZeroDivisionError):
            evaluate("1 / 0")

    def test_floor_div(self):
        with pytest.raises(ZeroDivisionError):
            evaluate("7 // 0")

    def test_mod(self):
        with pytest.raises(ZeroDivisionError):
            evaluate("7 % 0")


class TestInvalidLiterals:
    def test_too_big_scientific(self):
        with pytest.raises(ValueError, match="Invalid decimal literal"):
            evaluate("1e30")

    def test_too_small_scale(self):
        with pytest.raises(ValueError, match="Invalid decimal literal"):
            evaluate("1e-30")

    def test_too_long_int(self):
        with pytest.raises(ValueError, match="Invalid decimal literal"):
            evaluate("99999999999999999999999999999999")

    def test_valid_extremes_still_ok(self):
        assert evaluate("1e28") == Decimal("1E+28")
        assert evaluate("1e-28") == Decimal("1E-28")

    def test_scientific_notation(self):
        assert evaluate("1e10") == Decimal("10000000000")


class TestNamedVars:
    def test_simple(self):
        assert evaluate("x * 2 + value", {"x": Decimal("5"), "value": Decimal("10")}) == Decimal("20")

    def test_mixed_with_uuid(self):
        expr = "{550e8400-e29b-41d4-a716-446655440000} + y"
        vars = {TEST_UUID: Decimal("1"), "y": Decimal("2")}
        assert evaluate(expr, vars) == Decimal("3")

    def test_int_value(self):
        assert evaluate("x + 1", {"x": 41}) == Decimal("42")

    def test_float_value(self):
        assert evaluate("x + 0.5", {"x": 2.5}) == Decimal("3")

    def test_str_value(self):
        assert evaluate("x * 2", {"x": "21"}) == Decimal("42")

    def test_bool_value(self):
        assert evaluate("x + 0", {"x": True}) == Decimal("1")

    def test_bad_str_value(self):
        with pytest.raises(ValueError, match="x"):
            evaluate("x", {"x": "not_a_number"})

    def test_bad_value_type(self):
        with pytest.raises(TypeError):
            evaluate("x", {"x": None})

    def test_missing_named_var(self):
        with pytest.raises(RuntimeError, match="Variable not found: y"):
            evaluate("x + y", {"x": 1})

    def test_name_shadowing_function(self):
        assert evaluate("sqrt + 1", {"sqrt": 3}) == Decimal("4")

    def test_keyword_cannot_be_var(self):
        with pytest.raises(ValueError):
            evaluate("and + 1", {"and": 1})

    def test_uuid_str_key_still_works(self):
        expr = "{550e8400-e29b-41d4-a716-446655440000} * 2"
        assert evaluate(expr, {"550e8400-e29b-41d4-a716-446655440000": 21}) == Decimal("42")

    def test_spec_acceptance(self):
        result = CompiledExpression("x * 2 + value").evaluate({"x": 5, "value": "10"})
        assert result == Decimal("20")


class TestMissingOperators:
    def test_floor_div(self):
        assert evaluate("7 // 2") == Decimal("3")

    def test_floor_div_negative(self):
        assert evaluate("-7 // 2") == Decimal("-4")

    def test_floor_div_fractional(self):
        assert evaluate("7.5 // 2") == Decimal("3")

    def test_mod(self):
        assert evaluate("7 % 3") == Decimal("1")

    def test_unary_plus(self):
        assert evaluate("+5") == Decimal("5")

    def test_ne(self):
        assert evaluate("1 != 2") == Decimal("1")
        assert evaluate("2 != 2") == Decimal("0")

    def test_lt(self):
        assert evaluate("1 < 2") == Decimal("1")
        assert evaluate("2 < 1") == Decimal("0")

    def test_le(self):
        assert evaluate("2 <= 2") == Decimal("1")
        assert evaluate("3 <= 2") == Decimal("0")

    def test_gt(self):
        assert evaluate("3 > 2") == Decimal("1")
        assert evaluate("2 > 3") == Decimal("0")

    def test_ge(self):
        assert evaluate("2 >= 2") == Decimal("1")
        assert evaluate("1 >= 2") == Decimal("0")

    def test_comparison_chain_in_ternary(self):
        assert evaluate("1 <= 1 ? 10 : 20") == Decimal("10")


class TestGas:
    def test_exact_boundary_ok(self):
        assert CompiledExpression("1+2*3").evaluate(gas=1) == Decimal("7")

    def test_exact_boundary_exhausted(self):
        expr = CompiledExpression("1+2*3")
        with pytest.raises(GasExhaustedError, match="Out of gas"):
            expr.evaluate(gas=0)

    def test_pow_gas_ok_but_arithmetic_overflows(self):
        expr = CompiledExpression("2^1000")
        with pytest.raises(OverflowError, match="Pow overflow"):
            expr.evaluate(gas=1003)

    def test_pow_gas_exhausted_before_execution(self):
        expr = CompiledExpression("2^1000")
        with pytest.raises(GasExhaustedError):
            expr.evaluate(gas=1002)

    def test_cheap_pow_no_overflow(self):
        assert CompiledExpression("1^1000000").evaluate(gas=1000003) == Decimal("1")

    def test_cheap_pow_exhausted(self):
        with pytest.raises(GasExhaustedError):
            CompiledExpression("1^1000000").evaluate(gas=1000002)

    def test_double_star_same_gas_as_caret(self):
        assert CompiledExpression("1**1000000").evaluate(gas=1000003) == Decimal("1")
        with pytest.raises(GasExhaustedError):
            CompiledExpression("1**1000000").evaluate(gas=1000002)

    def test_zero_gas(self):
        with pytest.raises(GasExhaustedError):
            CompiledExpression("1").evaluate(gas=0)

    def test_negative_gas(self):
        with pytest.raises(ValueError, match="gas must be non-negative"):
            CompiledExpression("1").evaluate(gas=-1)

    def test_none_gas_unmetered(self):
        assert CompiledExpression("1^1000000").evaluate() == Decimal("1")

    def test_function_call_cost(self):
        assert CompiledExpression("max(1,2)").evaluate(gas=5) == Decimal("2")

    def test_function_call_exhausted(self):
        with pytest.raises(GasExhaustedError):
            CompiledExpression("max(1,2)").evaluate(gas=4)

    def test_is_runtime_error_subclass(self):
        assert issubclass(GasExhaustedError, RuntimeError)

    def test_catchable_as_runtime_error(self):
        expr = CompiledExpression("1")
        with pytest.raises(RuntimeError, match="Out of gas"):
            expr.evaluate(gas=0)

    def test_ternary_gas_counts_both_branches(self):
        assert CompiledExpression("1 ? 2 : 3").evaluate(gas=4) == Decimal("2")
        with pytest.raises(GasExhaustedError):
            CompiledExpression("1 ? 2 : 3").evaluate(gas=3)
        assert CompiledExpression("0 ? 2 : 3").evaluate(gas=3) == Decimal("3")


class TestOperatorAssociativity:
    def test_sub_then_add_is_left_associative(self):
        assert evaluate("10 - 2 + 3") == Decimal("11")

    def test_sub_chains_are_left_associative(self):
        assert evaluate("10 - 2 - 3") == Decimal("5")

    def test_long_sub_add_chain(self):
        assert evaluate("100 - 10 - 20 - 30") == Decimal("40")

    def test_sub_add_mixed(self):
        assert evaluate("50 - 5 + 3") == Decimal("48")

    def test_div_then_mul_is_left_associative(self):
        assert evaluate("10 / 2 * 5") == Decimal("25")

    def test_div_chains_are_left_associative(self):
        assert evaluate("10 / 2 / 5") == Decimal("1")

    def test_long_div_chain(self):
        assert evaluate("100 / 10 / 5") == Decimal("2")

    def test_mod_chain_is_left_associative(self):
        assert evaluate("10 % 4 % 3") == Decimal("2")

    def test_mixed_precedence_across_levels(self):
        assert evaluate("20 - 4 * 5 + 1") == Decimal("1")

    def test_explicit_parens_still_override(self):
        assert evaluate("10 - (2 + 3)") == Decimal("5")

    def test_pow_stays_right_associative(self):
        assert evaluate("2 ^ 3 ^ 2") == Decimal("512")

    def test_lazy_ternary_unaffected(self):
        assert evaluate("0 > 1 ? 1 / 0 : 42") == Decimal("42")
