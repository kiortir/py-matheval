import dataclasses

from adapters import verify_all, verify_sc
from fixtures import SCENARIOS


def test_verify_all_clean():
    assert verify_all() == []


def test_verify_gate_detects_mismatch():
    bad = dataclasses.replace(SCENARIOS[0], expected=SCENARIOS[0].expected + 1)
    problems = verify_sc(bad)
    assert problems, "wrong expected value must be reported"
    assert bad.id in problems[0]
