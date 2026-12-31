"""Benchmark tests.

`conftest` puts `benchmarks/` on sys.path so the tests can import the
script-dir modules (fixtures, adapters, ...) the same way run_bench.py does.
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
