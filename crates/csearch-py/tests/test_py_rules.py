import json

import pytest

import csearch
from csearch.patterns import compile_expr, compile_stmts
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


GUARDS = "int f(int x, int y) {\n    if (x > 1 && y < 5) {\n        g(x);\n    }\n    return 0;\n}\n"


def test_a_statement_side_compiles_to_one_s_expression():
    native = Rule("r", "if (?a && ?b) { ?s; }", "if (?a) { if (?b) { ?s; } }").to_native()
    assert native["lhs"] == "(if (and ?a ?b) (body ?s) (body))"
    assert native["rhs"] == "(if ?a (body (if ?b (body ?s) (body))) (body))"


def test_a_statement_rule_makes_the_other_form_searchable():
    cb = csearch.CodeBase.from_source(GUARDS)
    cb.add_rules([Rule("and-to-nested", "if (?a && ?b) { ?s; }", "if (?a) { if (?b) { ?s; } }").to_native()])
    cb.saturate()
    pattern = compile_stmts("...\nif (x > 1) { if (y < 5) { g(x); } }\n...")
    assert len(cb.search_statements(pattern)) == 1


@pytest.mark.parametrize("side", ["a = 1; b = 2;", "...", "if (?a) { ?s; } return 1;"])
def test_a_statement_side_must_be_exactly_one_statement(side):
    with pytest.raises(csearch.PatternError):
        Rule("r", side, "?a").to_native()


def test_a_rule_over_a_negation_makes_the_other_form_searchable():
    src = "int f(int x, int y) {\n    return -(y - x);\n}\n"
    cb = csearch.CodeBase.from_source(src)
    cb.add_rules([Rule("negated-difference", "-(?a - ?b)", "?b - ?a").to_native()])
    cb.saturate()
    [match] = cb.search_expr(compile_expr("?p - ?q"))
    assert [src[s:e] for s, e in match.spans] == ["-(y - x)", "y - x"]


def test_a_logical_not_is_searchable_as_an_expression():
    src = "int f(int x) {\n    return !x;\n}\n"
    cb = csearch.CodeBase.from_source(src)
    [match] = cb.search_expr(compile_expr("!?a"))
    assert [src[s:e] for s, e in match.spans] == ["!x"]


TERNARY = "int f(int c, int a, int b, int y) {\n    y = c ? a : b;\n    return y;\n}\n"


def test_a_ternary_is_searchable_as_an_expression():
    cb = csearch.CodeBase.from_source(TERNARY)
    [match] = cb.search_expr(compile_expr("?x ? ?a : ?b"))
    assert [TERNARY[s:e] for s, e in match.spans] == ["c ? a : b"]


def test_a_ternary_rule_makes_the_if_else_form_searchable():
    rule = Rule("ternary-assign-to-if", "?l = ?c ? ?a : ?b;", "if (?c) { ?l = ?a; } else { ?l = ?b; }")
    cb = csearch.CodeBase.from_source(TERNARY)
    cb.add_rules([rule.to_native()])
    cb.saturate()
    pattern = compile_stmts("...\nif (c) { y = a; } else { y = b; }\n...")
    assert len(cb.search_statements(pattern)) == 1
