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


@pytest.mark.parametrize(
    "text, where",
    [
        ('source: {embedded: "x"}\npattern: {expression: "?a +"}\n', "pattern.expression"),
        ('source: {embedded: "x"}\npattern: {expression: "..."}\n', "pattern.expression"),
        ('source: {embedded: "x"}\npattern: {statement: "if ("}\n', "pattern.statement"),
        (BASE + "rules: [{name: r, lhs: '?a *', rhs: '?a'}]\n", "rules[0].lhs"),
        (BASE + "rules: [{name: r, lhs: '_ * 2', rhs: '?a'}]\n", "rules[0].lhs"),
        (BASE + "rules: [{name: r, lhs: '?a', rhs: '_'}]\n", "rules[0].rhs"),
        (BASE + "rules: [{name: ok, lhs: '?a * 2', rhs: '?a'}, {name: r, lhs: '?a +', rhs: '?a'}]\n", "rules[1].lhs"),
    ],
)
def test_a_c_error_in_the_spec_names_the_part_at_fault(tmp_path, text, where):
    with pytest.raises(SpecError) as error:
        spec_from(tmp_path, text)
    assert str(error.value).startswith(f"{where}: ")


@pytest.mark.parametrize(
    "key, value",
    [
        ("node-limit", "99999999999999999999999"),
        ("iter-limit", "99999999999999999999999"),
        ("time-limit", ".inf"),
        ("time-limit", ".nan"),
    ],
)
def test_a_limit_the_native_layer_cannot_take_is_a_spec_error(tmp_path, key, value):
    with pytest.raises(SpecError, match=f"config.{key}"):
        spec_from(tmp_path, BASE + f"config: {{{key}: {value}}}\n")


def test_a_file_that_is_not_utf8_is_a_spec_error_naming_it(tmp_path):
    path = tmp_path / "job.yml"
    path.write_bytes(b"\xff\xfe\x00\x00")
    with pytest.raises(SpecError, match="job.yml"):
        SearchSpec.from_yaml(path)


def test_the_one_of_message_lists_the_allowed_keys(tmp_path):
    with pytest.raises(SpecError) as error:
        spec_from(tmp_path, 'source: {filepath: a.c, embedded: "x"}\npattern: {expression: "?a"}\n')
    assert str(error.value) == "source: Give exactly one of filepath, embedded"


def test_config_allow_skipped_is_read(tmp_path):
    assert spec_from(tmp_path, BASE + "config: {allow-skipped: true}\n").allow_skipped is True
    assert spec_from(tmp_path, BASE).allow_skipped is False


def test_allow_skipped_must_be_a_boolean(tmp_path):
    with pytest.raises(SpecError, match=r"config\.allow-skipped"):
        spec_from(tmp_path, BASE + 'config: {allow-skipped: "yes"}\n')


def test_a_statement_rule_in_a_spec_names_its_side_when_it_is_wrong(tmp_path):
    with pytest.raises(SpecError) as error:
        spec_from(tmp_path, BASE + "rules: [{name: r, lhs: 'a = 1; b = 2;', rhs: '?a'}]\n")
    assert str(error.value).startswith("rules[0].lhs: ")
