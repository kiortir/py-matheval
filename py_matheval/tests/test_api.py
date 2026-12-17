import pickle
import threading
from decimal import Decimal
from pathlib import Path
from uuid import UUID

import pytest

from py_matheval import CompiledExpression, GasExhaustedError, evaluate, evaluate_batch

TEST_UUID = UUID("550e8400-e29b-41d4-a716-446655440000")
TEST_UUID_KEY = "{550e8400-e29b-41d4-a716-446655440000}"
STUB_PATH = Path(__file__).resolve().parent.parent / "_lib" / "__init__.pyi"


class TestModuleEvaluate:
    def test_basic(self):
        assert evaluate("1 + 1") == Decimal("2")

    def test_vars(self):
        assert evaluate("a * b", vars={"a": 6, "b": 7}) == Decimal("42")

    def test_parity_with_class(self):
        assert evaluate("2 ^ 10", vars={}, gas=1000) == CompiledExpression("2 ^ 10").evaluate({}, 1000)

    def test_gas_exhausted(self):
        with pytest.raises(GasExhaustedError):
            evaluate("1 + 1", gas=0)

    def test_depth_error(self):
        with pytest.raises(ValueError, match="nesting depth"):
            evaluate("1" + "+1" * 200000)

    def test_bad_max_depth(self):
        with pytest.raises(ValueError, match="between 1 and 1024"):
            evaluate("1+1", max_depth=0)

    def test_negative_gas(self):
        with pytest.raises(ValueError, match="gas must be non-negative"):
            evaluate("1+1", gas=-1)

    def test_unknown_var(self):
        with pytest.raises(RuntimeError, match="Variable not found"):
            evaluate("a + 1")


class TestVariables:
    def test_sorted_unique(self):
        assert CompiledExpression("b + a + a").variables() == ["a", "b"]

    def test_empty(self):
        assert CompiledExpression("1 + 2").variables() == []

    def test_uuid_key_roundtrip(self):
        expr = CompiledExpression(TEST_UUID_KEY + " + x")
        assert expr.variables() == ["x", TEST_UUID_KEY]
        assert evaluate(TEST_UUID_KEY, vars={TEST_UUID_KEY: 5}) == Decimal("5")

    def test_from_bytecode_json(self):
        original = CompiledExpression("b + a + a")
        restored = CompiledExpression.from_bytecode_json(original.to_bytecode_json())
        assert restored.variables() == ["a", "b"]


class TestRepr:
    def test_default_depth(self):
        assert repr(CompiledExpression("1+1")) == "CompiledExpression('1+1')"

    def test_custom_depth(self):
        assert repr(CompiledExpression("1+1", max_depth=32)) == "CompiledExpression('1+1', max_depth=32)"

    def test_sourceless(self):
        original = CompiledExpression("1+2*3")
        restored = CompiledExpression.from_bytecode_json(original.to_bytecode_json())
        r = repr(restored)
        assert r.startswith("<CompiledExpression (") and r.endswith(" ops)>")

    def test_eval_roundtrip(self):
        x = CompiledExpression("2 + 3 * 4", max_depth=32)
        assert eval(repr(x)) == x
        assert repr(eval(repr(x))) == repr(x)


class TestPickle:
    def test_roundtrip(self):
        x = CompiledExpression("a + b * 2")
        y = pickle.loads(pickle.dumps(x))
        assert y == x
        assert repr(y) == repr(x)
        assert y.variables() == x.variables()
        assert y.evaluate({"a": 1, "b": 2}) == Decimal("5")

    def test_roundtrip_custom_depth(self):
        x = CompiledExpression("1+1", max_depth=32)
        y = pickle.loads(pickle.dumps(x))
        assert repr(y) == "CompiledExpression('1+1', max_depth=32)"

    def test_roundtrip_sourceless(self):
        x = CompiledExpression.from_bytecode_json(CompiledExpression("1+2*3").to_bytecode_json())
        y = pickle.loads(pickle.dumps(x))
        assert y == x
        assert repr(y).startswith("<CompiledExpression (")
        assert y.evaluate() == Decimal("7")


class TestThreading:
    def test_threaded_evaluate(self):
        expr = CompiledExpression("a ^ 2 + b")
        results = [None] * 200

        def worker(offset):
            for i in range(50):
                results[offset + i] = expr.evaluate({"a": offset // 50 + i, "b": 1})

        threads = [threading.Thread(target=worker, args=(t * 50,)) for t in range(4)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()

        for i, r in enumerate(results):
            a = i // 50 + i % 50
            assert r == Decimal(a * a + 1)

    def test_threaded_compile(self):
        results = [None] * 200

        def worker(offset):
            for i in range(50):
                expr = CompiledExpression("a + b * 2")
                results[offset + i] = expr.evaluate({"a": i, "b": offset})

        threads = [threading.Thread(target=worker, args=(t * 50,)) for t in range(4)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()

        for idx, r in enumerate(results):
            offset = idx // 50 * 50
            i = idx % 50
            assert r == Decimal(i + offset * 2)


class TestBatchEvaluate:
    def test_basic(self):
        exprs = [
            CompiledExpression("a + b"),
            CompiledExpression("a * b"),
            CompiledExpression("min(a, b)"),
        ]
        assert evaluate_batch(exprs, {"a": 3, "b": 5}) == [
            Decimal("8"),
            Decimal("15"),
            Decimal("3"),
        ]

    def test_empty(self):
        assert evaluate_batch([]) == []

    def test_constants_with_gas(self):
        exprs = [CompiledExpression("1 + 1"), CompiledExpression("2 ^ 3")]
        assert evaluate_batch(exprs, gas=100) == [Decimal("2"), Decimal("8")]

    def test_gas_exhausted(self):
        exprs = [CompiledExpression("2 ^ 10")]
        with pytest.raises(GasExhaustedError):
            evaluate_batch(exprs, gas=0)

    def test_unknown_var(self):
        exprs = [CompiledExpression("1 + 1"), CompiledExpression("x")]
        with pytest.raises(RuntimeError, match="Variable not found"):
            evaluate_batch(exprs)

    def test_negative_gas(self):
        with pytest.raises(ValueError, match="non-negative"):
            evaluate_batch([], gas=-1)

    def test_duplicate_objects(self):
        expr = CompiledExpression("a ^ 2")
        assert evaluate_batch([expr, expr, expr], {"a": 9}) == [
            Decimal("81"),
            Decimal("81"),
            Decimal("81"),
        ]


class TestBatchDeserialize:
    def test_basic(self):
        j1 = CompiledExpression("1 + 2").to_bytecode_json()
        j2 = CompiledExpression("a * 2").to_bytecode_json()
        objs = CompiledExpression.from_bytecode_json_batch([j1, j2])
        assert len(objs) == 2
        assert objs[0].evaluate() == 3
        assert objs[1].evaluate({"a": 4}) == 8
        assert repr(objs[0]).startswith("<CompiledExpression (")

    def test_equals_single_path(self):
        j = CompiledExpression("a + b * 2").to_bytecode_json()
        batch = CompiledExpression.from_bytecode_json_batch([j])[0]
        single = CompiledExpression.from_bytecode_json(j)
        assert batch == single

    def test_empty(self):
        assert CompiledExpression.from_bytecode_json_batch([]) == []

    def test_fail_fast(self):
        j = CompiledExpression("1 + 2").to_bytecode_json()
        with pytest.raises(ValueError, match="unknown variant"):
            CompiledExpression.from_bytecode_json_batch([j, '["Bogus"]'])


class TestStub:
    def test_stub_contains_new_api(self):
        text = STUB_PATH.read_text()
        assert "max_depth" in text
        assert "def evaluate(" in text
        assert "def variables(" in text
