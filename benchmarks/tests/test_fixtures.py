from fixtures import SCENARIOS, batch_expressions, hetero_expressions


def test_scenarios_complete():
    assert len(SCENARIOS) == 13
    assert [s.id for s in SCENARIOS][0] == "arith"
    assert [s.id for s in SCENARIOS][-1] == "validation"


def test_batch_expressions_shape():
    exprs = batch_expressions()
    assert len(exprs) == 1000
    assert len({e for e, _ in exprs}) == 1000  # all distinct


def test_hetero_expressions_cycle():
    hs = hetero_expressions()
    assert len(hs) == 100
    assert all(len(t) == 3 for t in hs)
