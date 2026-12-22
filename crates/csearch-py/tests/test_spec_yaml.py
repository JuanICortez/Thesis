from pathlib import Path

import pytest

from csearch.dsl.errors import SpecError
from csearch.dsl.spec import Limits, SearchSpec
from csearch.patterns import ExprPattern, StatementPattern
from csearch.rules import Rule

JOB = Path(__file__).parent / "data" / "job.yml"
SRC = "int f(int x) {\n    return x * 2;\n}\n"
BASE = 'source: {embedded: "int f(int a) { return a + 2; }"}\npattern: {expression: "?x + 2"}\n'


def spec_from(tmp_path, text):
    path = tmp_path / "job.yml"
    path.write_text(text)
    return SearchSpec.from_yaml(path)


def test_the_example_file_reads_and_runs():
    spec = SearchSpec.from_yaml(JOB)
    assert spec.limits == Limits(iter_limit=30)
    assert spec.rules == (Rule("mul-two", "?a * 2", "?a + ?a"),)
    assert [s.text for g in spec.run().groups for s in g] == ["x * 2"]


def test_a_statement_pattern_and_a_rule_with_all_fields(tmp_path):
    text = (
        'source: {embedded: "int f() { return 1; }"}\n'
        'pattern: {statement: "return ?x;"}\n'
        "rules:\n"
        "  - {name: r, lhs: '?a * 2', rhs: '?a + ?a', when: {condition: nonzero, args: [a]}, lhs_tag: t, rhs_tag: u}\n"
    )
    spec = spec_from(tmp_path, text)
    assert isinstance(spec.pattern, StatementPattern) and spec.pattern.text == "return ?x;"
    assert spec.rules[0] == Rule("r", "?a * 2", "?a + ?a", {"condition": "nonzero", "args": ["a"]}, "t", "u")


def test_a_relative_filepath_resolves_from_the_yaml_folder(tmp_path, monkeypatch):
    (tmp_path / "f.c").write_text(SRC)
    spec = spec_from(tmp_path, 'source: {filepath: f.c}\npattern: {expression: "?a * 2"}\n')
    elsewhere = tmp_path / "elsewhere"
    elsewhere.mkdir()
    monkeypatch.chdir(elsewhere)
    assert len(spec.run().groups) == 1


def test_a_spec_without_config_or_rules_uses_the_defaults(tmp_path):
    spec = spec_from(tmp_path, BASE)
    assert spec.limits == Limits() and spec.rules == () and isinstance(spec.pattern, ExprPattern)


@pytest.mark.parametrize(
    "text, where",
    [
        ('source: {filepath: a.c, embedded: "x"}\npattern: {expression: "?a"}\n', "source"),
        ('pattern: {expression: "?a"}\n', "source"),
        ('source: {}\npattern: {expression: "?a"}\n', "source"),
        ('source: {embedded: "x"}\npattern: {expression: "?a", statement: "?a;"}\n', "pattern"),
        ('source: {embedded: "x"}\n', "pattern"),
        (BASE + "rule: []\n", "rule"),
        (BASE + "config: {node_limit: 5}\n", "config.node_limit"),
        (BASE + "config: {node-limit: -1}\n", "config.node-limit"),
        (BASE + "config: {iter-limit: true}\n", "config.iter-limit"),
        (BASE + "config: [1]\n", "config"),
        (BASE + "rules: [{name: r, rhs: '?a'}]\n", "rules[0].lhs"),
        (BASE + "rules: [{name: r, lhs: '?a', rhs: '?a', extra: 1}]\n", "rules[0].extra"),
        (BASE + "rules: [{name: r, lhs: '?a', rhs: '?a'}, 5]\n", "rules[1]"),
        (BASE + "rules: [{name: r, lhs: '?a', rhs: '?a', when: nonzero}]\n", "rules[0].when"),
        (BASE + "rules: {}\n", "rules"),
        ('source: {embedded: 5}\npattern: {expression: "?a"}\n', "source.embedded"),
        ("", "job.yml"),
        ("- a\n- b\n", "job.yml"),
        ("just text", "job.yml"),
        ("source: [unclosed\n", "job.yml"),
    ],
)
def test_a_malformed_spec_is_a_spec_error_naming_the_part(tmp_path, text, where):
    with pytest.raises(SpecError, match=where.replace("[", r"\[").replace("]", r"\]")):
        spec_from(tmp_path, text)


def test_a_missing_file_is_a_spec_error(tmp_path):
    with pytest.raises(SpecError, match="nope.yml"):
        SearchSpec.from_yaml(tmp_path / "nope.yml")
