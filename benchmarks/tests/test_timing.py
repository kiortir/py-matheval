import pytest

from timing import Row, _run_pool, compiled_pricing_us, time_callable


def test_time_callable_positive():
    assert time_callable(lambda: 21 * 2) > 0.0


def test_run_pool_sums():
    assert _run_pool("t", [lambda: 1.0, lambda: 2.5]) == pytest.approx(3.5)


def test_run_pool_raises_on_worker_error():
    def boom():
        raise RuntimeError("x")

    with pytest.raises(SystemExit):
        _run_pool("t", [lambda: 1.0, boom])


def test_compiled_pricing_us_filters_rows():
    rows = [
        Row("pricing", "py_matheval", "compiled", 1.12),
        Row("pricing", "eval", "compiled", 0.14),
        Row("pricing", "eval", "one-off", 5.50),
        Row("arith", "eval", "compiled", 0.08),
    ]
    assert compiled_pricing_us(rows) == {"py_matheval": 1.12, "eval": 0.14}
