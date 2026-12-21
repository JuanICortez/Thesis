import json
import shutil
import subprocess
from pathlib import Path

import pytest

import csearch

ROOT = Path(__file__).resolve().parents[3]
CLI = ROOT / "target" / "debug" / "csearch-cli"
SAMPLE = "int f(int a, int b) {\n    int c;\n    c = a + b;\n    return c;\n}\n"
MUL = "int f(int x) {\n    return x * 2;\n}\n"
UNICODE = "int f(int a) {\n    /* é */ return a + 2;\n}\n"
MUL_TWO = {"name": "mul-two", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?a)"}


@pytest.fixture(scope="session")
def cli():
    if shutil.which("cargo") is None:
        pytest.skip("cargo is not installed, so the CLI cannot be built")
    subprocess.run(["cargo", "build", "-q", "-p", "csearch-cli"], cwd=ROOT, check=True)
    return CLI


def render(src, groups):
    """Renders span groups the way the CLI prints them: one line-numbered block per match."""
    lines = src.split("\n")
    width = len(str(max(len(src.splitlines()), 1)))
    groups = [g for g in groups if g]
    out = f"{len(groups)} {'match' if len(groups) == 1 else 'matches'}\n"
    for spans in groups:
        touched = set()
        for start, end in spans:
            first = src.count("\n", 0, start) + 1
            last = src.count("\n", 0, max(end, start + 1) - 1) + 1
            touched.update(range(first, last + 1))
        out += "".join(f"{n:>{width}} | {lines[n - 1]}\n" for n in sorted(touched))
        out += "\n"
    return out


def run_cli(cli, src, *patterns, flags=()):
    done = subprocess.run([cli, "-e", src, *flags, "--", *patterns], capture_output=True, text=True, check=True)
    return done.stdout


def test_expression_search_prints_the_same_lines(cli):
    groups = [m.spans for m in csearch.CodeBase.from_source(SAMPLE).search_expr("(add ?a ?b)")]
    assert render(SAMPLE, groups) == run_cli(cli, SAMPLE, "(add ?a ?b)")


def test_statement_search_prints_the_same_lines(cli):
    tokens = ["...", "(assign ?l ?r)", "..."]
    matches = csearch.CodeBase.from_source(SAMPLE).search_statements(tokens)
    groups = [[s for element in m.spans for s in element] for m in matches]
    assert render(SAMPLE, groups) == run_cli(cli, SAMPLE, *tokens, flags=["--stmts"])


def test_a_rule_file_search_prints_the_same_lines(cli, tmp_path):
    rules = tmp_path / "rules.json"
    rules.write_text(json.dumps([MUL_TWO]))
    cb = csearch.CodeBase.from_source(MUL)
    cb.add_rules_file(rules)
    cb.saturate()
    groups = [m.spans for m in cb.search_expr("(add ?a ?b)")]
    assert render(MUL, groups) == run_cli(cli, MUL, "(add ?a ?b)", flags=["--rules", str(rules)])


def test_non_ascii_source_prints_the_same_lines(cli):
    groups = [m.spans for m in csearch.CodeBase.from_source(UNICODE).search_expr("(add ?a ?b)")]
    assert groups and render(UNICODE, groups) == run_cli(cli, UNICODE, "(add ?a ?b)")
