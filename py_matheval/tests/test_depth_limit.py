import pytest

from py_matheval import CompiledExpression


def test_default_limit_accepts_depth_15():
    expr = CompiledExpression("-(" * 14 + "1" + ")" * 14)
    assert expr.evaluate() == 1


def test_default_limit_rejects_depth_16():
    with pytest.raises(ValueError, match="nesting depth 16 exceeds max_depth 15"):
        CompiledExpression("-(" * 15 + "1" + ")" * 15)


def test_custom_max_depth():
    assert CompiledExpression("1+1", max_depth=2).evaluate() == 2
    with pytest.raises(ValueError, match="nesting depth 3 exceeds max_depth 2"):
        CompiledExpression("1+1+1", max_depth=2)


@pytest.mark.parametrize("bad", [0, -1, 1025, 2000])
def test_invalid_max_depth(bad):
    with pytest.raises(ValueError, match="max_depth must be between 1 and 1024"):
        CompiledExpression("1", max_depth=bad)


def test_non_int_max_depth_is_type_error():
    with pytest.raises(TypeError):
        CompiledExpression("1", max_depth="15")


def test_huge_input_is_value_error_not_crash():
    with pytest.raises(ValueError, match="nesting depth"):
        CompiledExpression("1" + "+1" * 200_000)


def test_from_bytecode_json_unaffected():
    expr = CompiledExpression("1+2", max_depth=2)
    restored = CompiledExpression.from_bytecode_json(expr.to_bytecode_json())
    assert restored.evaluate() == 3
