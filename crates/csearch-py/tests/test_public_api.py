import subprocess
import sys

import pytest

import csearch

NAMES = [
    "Searcher", "Match", "StatementMatch", "Span", "Rule", "load_rules",
    "CSearchError", "PatternError", "RuleError", "SearchError", "SaturateError",
    "SaturationReport", "CodeBase", "compile_expr_pattern", "compile_stmts_pattern",
]


@pytest.mark.parametrize("name", NAMES)
def test_the_name_is_exported(name):
    assert hasattr(csearch, name)


def test_python_dash_m_csearch_runs_the_command_line():
    done = subprocess.run(
        [sys.executable, "-m", "csearch", "-e", "int f(int a) { return a + 2; }", "?x + 2"],
        capture_output=True, text=True,
    )
    assert done.returncode == 0 and done.stdout.startswith("1 match")


@pytest.mark.parametrize("name", ["Match", "StatementMatch", "Span"])
def test_the_result_classes_are_the_python_ones(name):
    assert getattr(csearch, name).__module__ == "csearch.results"
