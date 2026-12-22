import json

import pytest

import csearch
from csearch.patterns import compile_expr
from csearch.rules import Rule, load_rules

SRC = "int f(int x) {\n    return x * 2;\n}\n"


def test_a_rule_sides_are_compiled_to_s_expressions():
    native = Rule("mul-two", "?a * 2", "?a + ?a").to_native()
    assert native == {
        "name": "mul-two",
        "lhs": compile_expr("?a * 2", wildcards=False),
        "rhs": compile_expr("?a + ?a", wildcards=False),
    }


def test_optional_fields_are_passed_through_only_when_given():
    rule = Rule("r", "?a * 2", "?a + ?a", when={"condition": "nonzero", "args": ["a"]}, lhs_tag="t")
    native = rule.to_native()
    assert native["when"] == {"condition": "nonzero", "args": ["a"]} and native["lhs_tag"] == "t"
    assert "rhs_tag" not in native


def test_a_compiled_rule_makes_the_other_form_searchable():
    cb = csearch.CodeBase.from_source(SRC)
    cb.add_rules([Rule("mul-two", "?a * 2", "?a + ?a").to_native()])
    cb.saturate()
    [match] = cb.search_expr(compile_expr("?a + ?b"))
    assert [SRC[s:e] for s, e in match.spans] == ["x * 2"]


def test_a_wildcard_in_a_rule_is_a_pattern_error():
    with pytest.raises(csearch.PatternError):
        Rule("r", "_ * 2", "?a").to_native()


def test_a_json_file_is_read_as_the_rust_form(tmp_path):
    path = tmp_path / "rules.json"
    rules = [{"name": "r", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?a)"}]
    path.write_text(json.dumps(rules))
    assert load_rules(path) == rules


def test_another_extension_has_no_format_yet(tmp_path):
    path = tmp_path / "rules.yaml"
    path.write_text("")
    with pytest.raises(csearch.RuleError):
        load_rules(path)


def test_a_malformed_json_file_is_a_rule_error(tmp_path):
    path = tmp_path / "rules.json"
    path.write_text("[{")
    with pytest.raises(csearch.RuleError):
        load_rules(path)


@pytest.mark.parametrize("text", ["{}", '"x"', "3"])
def test_a_json_rule_file_that_is_not_a_list_is_a_rule_error(tmp_path, text):
    path = tmp_path / "rules.json"
    path.write_text(text)
    with pytest.raises(csearch.RuleError):
        load_rules(path)
