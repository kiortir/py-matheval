import pickle
import threading
from decimal import Decimal
from pathlib import Path
from uuid import UUID

import pytest

from py_matheval import (
    CompiledExpression,
    GasExhaustedError,
    evaluate,
    evaluate_batch,
    evaluate_many,
    evaluate_shared,
)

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
    """`evaluate_shared`: many expressions, one shared variable dict."""

    def test_basic(self):
        exprs = [
            CompiledExpression("a + b"),
            CompiledExpression("a * b"),
            CompiledExpression("min(a, b)"),
        ]
        assert evaluate_shared(exprs, {"a": 3, "b": 5}) == [
            Decimal("8"),
            Decimal("15"),
            Decimal("3"),
        ]

    def test_empty(self):
        assert evaluate_shared([]) == []

    def test_constants_with_gas(self):
        exprs = [CompiledExpression("1 + 1"), CompiledExpression("2 ^ 3")]
        assert evaluate_shared(exprs, gas=100) == [Decimal("2"), Decimal("8")]

    def test_gas_exhausted(self):
        exprs = [CompiledExpression("2 ^ 10")]
        with pytest.raises(GasExhaustedError):
            evaluate_shared(exprs, gas=0)

    def test_unknown_var(self):
        exprs = [CompiledExpression("1 + 1"), CompiledExpression("x")]
        with pytest.raises(RuntimeError, match="Variable not found"):
            evaluate_shared(exprs)

    def test_negative_gas(self):
        with pytest.raises(ValueError, match="non-negative"):
            evaluate_shared([], gas=-1)

    def test_duplicate_objects(self):
        expr = CompiledExpression("a ^ 2")
        assert evaluate_shared([expr, expr, expr], {"a": 9}) == [
            Decimal("81"),
            Decimal("81"),
            Decimal("81"),
        ]


class TestBatchPairs:
    """Breaking `evaluate_batch`: many (expression, vars) pairs."""

    def test_basic(self):
        e1 = CompiledExpression("a + 1")
        e2 = CompiledExpression("b * 2")
        assert evaluate_batch([(e1, {"a": 1}), (e2, {"b": 3})]) == [
            Decimal("2"),
            Decimal("6"),
        ]

    def test_none_vars_entry(self):
        assert evaluate_batch([(CompiledExpression("2 ^ 3"), None)]) == [Decimal("8")]

    def test_bind_failure_aborts_before_any_run(self):
        e_bad = CompiledExpression("a + 1")  # list value fails at BIND time
        e_run = CompiledExpression("missing")  # would fail at RUN time
        with pytest.raises(TypeError, match="Unsupported value type"):
            evaluate_batch([(e_bad, {"a": [1]}), (e_run, {})])

    def test_run_failure_aborts(self):
        with pytest.raises(RuntimeError, match="Variable not found"):
            evaluate_batch(
                [(CompiledExpression("1 + 1"), None), (CompiledExpression("x"), None)]
            )

    def test_gas_renews_per_pair(self):
        e = CompiledExpression("1 + 1")  # constant-folds to 1 gas
        assert evaluate_batch([(e, None), (e, None)], gas=1) == [
            Decimal("2"),
            Decimal("2"),
        ]

    def test_bind_failure_with_gas_zero_pins_two_phase_schedule(self):
        # All binds happen before any run: a bind TypeError in pair 2 with
        # gas=0 proves pair 1 never ran (interleaved bind→run would raise
        # GasExhaustedError first).
        e = CompiledExpression("a + 1")
        with pytest.raises(TypeError, match="Unsupported value type"):
            evaluate_batch([(e, {"a": 1}), (e, {"a": [1]})], gas=0)

    def test_negative_gas(self):
        with pytest.raises(ValueError, match="non-negative"):
            evaluate_batch([], gas=-1)

    def test_empty(self):
        assert evaluate_batch([]) == []

    def test_duplicate_expr_objects(self):
        e = CompiledExpression("a ^ 2")
        assert evaluate_batch([(e, {"a": 9}), (e, {"a": 9})]) == [
            Decimal("81"),
            Decimal("81"),
        ]


class TestEvaluateMany:
    def test_basic(self):
        expr = CompiledExpression("a * 2")
        assert evaluate_many(expr, [{"a": 1}, {"a": 2}, {"a": 3}]) == [
            Decimal("2"),
            Decimal("4"),
            Decimal("6"),
        ]

    def test_none_entry_means_empty_context(self):
        assert evaluate_many(CompiledExpression("1 + 1"), [None, None]) == [
            Decimal("2"),
            Decimal("2"),
        ]

    def test_failure_aborts_batch(self):
        expr = CompiledExpression("a + 1")
        with pytest.raises(RuntimeError, match="Variable not found"):
            evaluate_many(expr, [{"a": 1}, {"b": 2}])

    def test_bind_failure_aborts_before_any_run(self):
        expr = CompiledExpression("a + 1")
        # dict 2 has a list value → bind TypeError must abort before ANY run
        with pytest.raises(TypeError, match="Unsupported value type"):
            evaluate_many(expr, [{"a": 1}, {"a": [1]}])

    def test_gas_renews_per_item(self):
        expr = CompiledExpression("1 + 1")  # constant-folds to 1 gas
        assert evaluate_many(expr, [None] * 3, gas=1) == [Decimal("2")] * 3
        with pytest.raises(GasExhaustedError):
            evaluate_many(expr, [None] * 2, gas=0)

    def test_bind_failure_with_gas_zero_pins_two_phase_schedule(self):
        # All binds happen before any run: a bind TypeError in item 2 with
        # gas=0 proves item 1 never ran (interleaved bind→run would raise
        # GasExhaustedError first).
        expr = CompiledExpression("a + 1")
        with pytest.raises(TypeError, match="Unsupported value type"):
            evaluate_many(expr, [{"a": 1}, {"a": [1]}], gas=0)

    def test_negative_gas(self):
        with pytest.raises(ValueError, match="non-negative"):
            evaluate_many(CompiledExpression("1"), [], gas=-1)

    def test_empty(self):
        assert evaluate_many(CompiledExpression("1 + 1"), []) == []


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
        assert "def evaluate_many(" in text
        assert "def evaluate_shared(" in text

    def test_stub_optional_vars_defaults(self):
        text = STUB_PATH.read_text()
        checked = 0
        for line in text.splitlines():
            if line.startswith("def evaluate(") or line.startswith("def evaluate_shared("):
                assert "vars: typing.Optional[typing.Any] = None" in line, line
                checked += 1
        assert checked == 2, f"expected module evaluate + evaluate_shared, got {checked}"

    def test_stub_varcontext_ctor_is_new(self):
        text = STUB_PATH.read_text()
        assert "    def __new__(cls, data:" in text
        assert "    def new(self, data:" not in text

    def test_stub_is_valid_python_with_functions_default(self):
        import ast

        source = STUB_PATH.read_text()
        # A stub that makes `functions` required after optional params is
        # itself a SyntaxError — parse it instead of substring checks.
        tree = ast.parse(source)
        for node in ast.walk(tree):
            if isinstance(node, ast.FunctionDef) and "functions" in [
                a.arg for a in node.args.args
            ]:
                names_with_default = {
                    a.arg for a in node.args.args[-len(node.args.defaults) :]
                }
                assert "functions" in names_with_default


class TestUserFunctions:
    def test_basic_user_function(self):
        assert evaluate("double(21)", functions={"double": lambda x: x * 2}) == Decimal("42")

    def test_builtin_collision_raises_without_evaluating(self):
        with pytest.raises(ValueError, match="collides with a built-in"):
            evaluate("sqrt(4)", functions={"sqrt": lambda x: 0})

    def test_unknown_function_unchanged(self):
        with pytest.raises(RuntimeError, match="Function not found: nosuch"):
            evaluate("nosuch(1)")

    def test_zero_division_propagates_unchanged(self):
        calls = []

        def safe_div(a, b):
            calls.append((a, b))
            if b == 0:
                raise ZeroDivisionError("division by zero")
            return a / b

        with pytest.raises(ZeroDivisionError):
            evaluate("safe_div(1, 0)", functions={"safe_div": safe_div})
        assert calls == [(Decimal("1"), Decimal("0"))]

    def test_gas_boundary_around_user_call(self):
        calls = []

        def f(x):
            calls.append(x)
            return x

        with pytest.raises(GasExhaustedError):
            evaluate("f(1)", functions={"f": f}, gas=3)
        assert calls == []
        assert evaluate("f(1)", functions={"f": f}, gas=4) == Decimal("1")
        assert calls == [Decimal("1")]

    def test_bytecode_json_unchanged(self):
        assert CompiledExpression("f(1)").to_bytecode_json() == '[{"PushConst":"1"},{"Call":["f",1]}]'

    def test_class_positional_functions(self):
        expr = CompiledExpression("double(21)")
        assert expr.evaluate(None, None, {"double": lambda x: x * 2}) == Decimal("42")

    def test_user_function_reentrancy(self):
        def g(x):
            return evaluate("x * 2", vars={"x": x})

        assert evaluate("g(21)", functions={"g": g}) == Decimal("42")

    def test_batch_binds_user_functions_across_expressions(self):
        exprs = [CompiledExpression("double(21)"), CompiledExpression("triple(2)")]
        got = evaluate_shared(exprs, functions={"double": lambda x: x * 2, "triple": lambda x: x * 3})
        assert got == [Decimal("42"), Decimal("6")]

    def test_inert_function_keys_ignored(self):
        assert evaluate("1 + 1", functions={"my-fn": lambda: 0, 42: lambda: 0}) == Decimal("2")

    # --- review coverage pins (final review, 2026-12-28): behavior the
    # implementation already has, pinned per reviewer's input classes ---

    def test_user_call_with_more_than_eight_args_uses_heap_path(self):
        fn = lambda *args: len(args)  # noqa: E731
        assert evaluate("f(1, 2, 3, 4, 5, 6, 7, 8, 9)", functions={"f": fn}) == Decimal("9")

    def test_lazy_shape_check_rejects_needed_bad_identifier(self):
        expr = CompiledExpression.from_bytecode_json('[{"Call":["my-fn",0]}]')
        with pytest.raises(ValueError, match="not a valid identifier"):
            expr.evaluate(functions={"my-fn": lambda: 0})

    def test_non_callable_entry_raises_callable_type_error(self):
        with pytest.raises(TypeError):
            evaluate("f(1)", functions={"f": 5})

    def test_user_traceback_is_preserved(self):
        import traceback as tb_mod

        def safe_fn(x):
            raise ValueError("boom")

        try:
            evaluate("safe_fn(1)", functions={"safe_fn": safe_fn})
        except ValueError as exc:
            frames = [fr.f_code.co_name for fr, _ in tb_mod.walk_tb(exc.__traceback__)]
            assert "safe_fn" in frames
        else:
            raise AssertionError("ValueError not propagated")


def test_evaluate_accepts_release_gil_kw():
    assert evaluate("1 + 1", release_gil=None) == Decimal("2")
    assert evaluate("1 + 1", release_gil=True) == Decimal("2")
    assert evaluate("1 + 1", release_gil=False) == Decimal("2")
    expr = CompiledExpression("a * b")
    expected = Decimal("0.3")
    assert expr.evaluate({"a": 0.1, "b": 3}, release_gil=None) == expected
    assert expr.evaluate({"a": 0.1, "b": 3}, release_gil=True) == expected
    assert expr.evaluate({"a": 0.1, "b": 3}, release_gil=False) == expected


def test_release_gil_values_threaded_all_correct():
    """All release_gil values are correct under thread contention."""
    from threading import Thread

    expr = CompiledExpression("a * a + b")
    expected = Decimal("11")
    errors: list[BaseException] = []

    def worker(value):
        try:
            for _ in range(200):
                assert expr.evaluate({"a": 3, "b": 2}, release_gil=value) == expected
        except BaseException as exc:  # PanicException (PyO3) inherits BaseException
            errors.append(exc)

    threads = [
        Thread(target=worker, args=(v,)) for v in (None, False, True) for _ in range(2)
    ]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    assert not errors, errors


def test_release_gil_heavy_run_default_matches_true():
    """Heavy runs: default (GIL held) and True (detached) agree exactly."""
    wide = CompiledExpression(" + ".join(["1"] * 1000), max_depth=1024)
    assert wide.evaluate(release_gil=None) == Decimal(1000)
    assert wide.evaluate(release_gil=True) == Decimal(1000)
    # Power cost is invisible to bytecode.len() — results must still agree.
    assert evaluate("2 ^ 90", release_gil=None) == Decimal(2) ** 90
    assert evaluate("2 ^ 90", release_gil=True) == Decimal(2) ** 90


class TestVarContext:
    """Pre-converted variable table (Task 3)."""

    def test_basic_len_repr(self):
        from py_matheval import VarContext

        ctx = VarContext({"a": 1, "b": 2.5})
        assert len(ctx) == 2
        assert repr(ctx) == "VarContext({'a': Decimal('1'), 'b': Decimal('2.5')})"
        ctx.clear()
        assert len(ctx) == 0
        assert repr(VarContext()) == "VarContext({})"

    def test_eager_rejection(self):
        from py_matheval import VarContext

        # Junk value: dict path ignores unused keys, VarContext rejects.
        with pytest.raises(ValueError, match="Invalid numeric string"):
            VarContext({"good": 1, "junk": "xx"})
        # Bad key type rejects too.
        with pytest.raises(TypeError):
            VarContext({5: 1})

    def test_repr_includes_uuid_keys(self):
        from py_matheval import VarContext

        key = "{550e8400-e29b-41d4-a716-446655440000}"
        ctx = VarContext({key: 1, "a": 2})
        assert len(ctx) == 2
        r = repr(ctx)
        assert f"'{key}': Decimal('1')" in r, r
        assert "'a': Decimal('2')" in r, r

    def test_failed_update_atomic(self):
        from py_matheval import VarContext

        ctx = VarContext({"a": 1})
        with pytest.raises(TypeError):
            ctx.update({"b": 2.0, "c": [1]})
        assert len(ctx) == 1  # failed update must not mutate

    def test_update_merges_and_clear(self):
        from py_matheval import VarContext

        ctx = VarContext({"a": 1})
        ctx.update({"b": 2.5})
        assert len(ctx) == 2
        ctx.update({"a": 7})  # overwrite
        assert len(ctx) == 2


class TestVarContextAcceptance:
    """VarContext accepted at every vars-shaped entry point (Task 4)."""

    def test_accepted_everywhere(self):
        from py_matheval import VarContext

        ctx = VarContext({"a": 2})
        e1, e2 = CompiledExpression("a + 1"), CompiledExpression("a * 2")
        assert e1.evaluate(ctx) == Decimal("3")
        assert evaluate("a + 1", ctx) == Decimal("3")
        assert evaluate_shared([e1, e2], vars=ctx) == [Decimal("3"), Decimal("4")]
        assert evaluate_batch([(e1, ctx), (e2, {"a": 2})]) == [
            Decimal("3"),
            Decimal("4"),
        ]
        assert evaluate_many(
            CompiledExpression("2 ^ 3"), [ctx, {"a": 1}, None]
        ) == [Decimal("8"), Decimal("8"), Decimal("8")]

    def test_uuid_keys_resolve_like_dict_path(self):
        from py_matheval import VarContext

        key = "{550e8400-e29b-41d4-a716-446655440000}"
        ctx = VarContext({"a": 2, key: 5})
        expr = CompiledExpression(f"a + {key}")
        assert expr.evaluate(ctx) == expr.evaluate({"a": 2, key: 5}) == Decimal("7")

    def test_missing_name_error_same_as_dict(self):
        from py_matheval import VarContext

        ctx = VarContext({"b": 1})
        expr = CompiledExpression("a + b")
        with pytest.raises(RuntimeError, match="a"):
            expr.evaluate(ctx)
        with pytest.raises(RuntimeError, match="a"):
            expr.evaluate({"b": 1})

    def test_update_error_texts_match_dict_path(self):
        from py_matheval import VarContext

        ctx = VarContext()
        with pytest.raises(TypeError, match="Unsupported value type"):
            ctx.update({"a": [1]})
        with pytest.raises(ValueError, match="Invalid numeric string for key"):
            ctx.update({"a": "xx"})

    def test_isolation_from_source_dict(self):
        from py_matheval import VarContext

        d = {"a": 1}
        ctx = VarContext(d)
        d["a"] = 100
        assert CompiledExpression("a").evaluate(ctx) == Decimal("1")

    def test_update_visible_next_call(self):
        from py_matheval import VarContext

        ctx = VarContext({"a": 1})
        expr = CompiledExpression("a")
        assert expr.evaluate(ctx) == Decimal("1")
        ctx.update({"a": 5})
        assert expr.evaluate(ctx) == Decimal("5")

    def test_vars_type_error_text(self):
        from py_matheval import VarContext

        with pytest.raises(TypeError, match="vars must be a dict, VarContext or None"):
            CompiledExpression("a").evaluate(42)
        with pytest.raises(TypeError, match="vars must be a dict, VarContext or None"):
            evaluate("a", 42)
        with pytest.raises(TypeError, match="vars must be a dict, VarContext or None"):
            evaluate_shared([CompiledExpression("a")], vars=42)

    def test_varcontext_shared_across_expressions(self):
        from py_matheval import VarContext

        ctx = VarContext({"a": 2, "b": 5})
        e_small = CompiledExpression("a + 1")      # needs: a
        e_wide = CompiledExpression("a + b * 2")   # needs: a, b
        assert e_small.evaluate(ctx) == Decimal("3")
        assert e_wide.evaluate(ctx) == Decimal("12")
        # A name the table lacks fails exactly like the dict path.
        e_gap = CompiledExpression("c + 1")
        with pytest.raises(RuntimeError, match="c"):
            e_gap.evaluate(ctx)

    def test_threads_share_varcontext(self):
        from py_matheval import VarContext

        ctx = VarContext({"a": 2})
        expr = CompiledExpression("a * 3")
        n_threads, per = 6, 100
        results = [None] * n_threads

        def work(i):
            acc = Decimal(0)
            for _ in range(per):
                acc += expr.evaluate(ctx)
            results[i] = acc

        threads = [threading.Thread(target=work, args=(i,)) for i in range(n_threads)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        assert sum(results) == Decimal("6") * per * n_threads
