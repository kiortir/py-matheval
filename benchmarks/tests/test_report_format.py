"""Unit tests for the dash/None formatting contract of the report.

The golden render test uses all-real numbers (the committed REPORT.md has
no dash cells in its measured tables), so the None paths of _fmt /
_bold_best need their own pins: a dash cell must never win bold-best,
an all-dash row must not bold anything, and the alternate support tail
must be reachable wording.
"""

from report import _bold_best, _fmt, _mode_label


def test_fmt_none_renders_dash() -> None:
    assert _fmt(None) == "—"
    assert _fmt(1.5) == "1.50"


def test_bold_best_dash_cells_never_win() -> None:
    values: list[float | None] = [None, 1.5, None, 0.5]
    cells = _bold_best([_fmt(v) for v in values], values)
    assert cells == ["—", "1.50", "—", "**0.50**"]


def test_bold_best_all_dash_row_bold_nothing() -> None:
    values: list[float | None] = [None, None, None]
    cells = _bold_best([_fmt(v) for v in values], values)
    assert cells == ["—", "—", "—"]


def test_mode_label_preparsed_only_for_simpleeval_asteval() -> None:
    assert _mode_label("simpleeval", "compiled") == "preparsed"
    assert _mode_label("asteval", "compiled") == "preparsed"
    assert _mode_label("py_matheval", "compiled") == "compiled"
    assert _mode_label("py_matheval", "one-off") == "one-off"
