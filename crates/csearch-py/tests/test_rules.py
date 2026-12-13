import json

import pytest

import csearch

SRC = "int f(int x) {\n    return x * 2;\n}\n"
ADD = "(add ?a ?b)"
MUL_TWO = {"name": "mul-two", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?a)"}


def matched_text(cb, src=SRC):
    return [src[s:e] for m in cb.search_expr(ADD) for s, e in m.spans]


def test_a_rule_makes_the_rewritten_form_searchable_after_saturation():
    cb = csearch.CodeBase.from_source(SRC)
    assert cb.search_expr(ADD) == []
    cb.add_rules([MUL_TWO])
    report = cb.saturate()
    assert report.stop_reason == "saturated"
    assert report.iterations > 0 and report.nodes > 0 and report.classes > 0
    assert report.seconds >= 0
    assert (cb.rule_count, matched_text(cb)) == (1, ["x * 2"])


def test_rules_load_from_json_text_and_from_a_file(tmp_path):
    path = tmp_path / "rules.json"
    path.write_text(json.dumps([MUL_TWO]))
    for add in (
        lambda cb: cb.add_rules_json(json.dumps([MUL_TWO])),
        lambda cb: cb.add_rules_file(path),
        lambda cb: cb.add_rules_file(str(path)),
    ):
        cb = csearch.CodeBase.from_source(SRC)
        add(cb)
        cb.saturate()
        assert matched_text(cb) == ["x * 2"]


@pytest.mark.parametrize(
    "rule",
    [
        {**MUL_TWO, "surprise": 1},
        {"name": "oops", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?z)"},
    ],
)
def test_a_bad_rule_is_a_rule_error_and_is_not_kept(rule):
    cb = csearch.CodeBase.from_source(SRC)
    with pytest.raises(csearch.RuleError):
        cb.add_rules([MUL_TWO | {"name": "fine"}, rule])
    assert cb.rule_count == 0


def test_a_name_added_twice_is_a_rule_error_and_keeps_the_first():
    cb = csearch.CodeBase.from_source(SRC)
    cb.add_rules([MUL_TWO])
    with pytest.raises(csearch.RuleError):
        cb.add_rules([MUL_TWO])
    assert cb.rule_count == 1


def test_a_missing_rule_file_is_a_rule_error(tmp_path):
    with pytest.raises(csearch.RuleError):
        csearch.CodeBase.from_source(SRC).add_rules_file(tmp_path / "nope.json")


@pytest.mark.parametrize(
    "limits, reason",
    [
        ({"time_limit": 0.0}, "time_limit"),
        ({"node_limit": 1}, "node_limit"),
        ({"iter_limit": 0}, "iteration_limit"),
    ],
)
def test_a_limit_stop_names_its_reason_and_the_graph_stays_searchable(limits, reason):
    cb = csearch.CodeBase.from_source(SRC)
    cb.add_rules([MUL_TWO])
    assert cb.saturate(**limits).stop_reason == reason
    cb.search_expr(ADD)


def test_a_rule_item_that_is_not_a_dict_is_a_rule_error():
    with pytest.raises(csearch.RuleError):
        csearch.CodeBase.from_source(SRC).add_rules(["not a rule"])


@pytest.mark.parametrize("seconds", [-1.0, float("nan")])
def test_an_invalid_time_limit_is_a_value_error(seconds):
    with pytest.raises(ValueError):
        csearch.CodeBase.from_source(SRC).saturate(time_limit=seconds)


def test_an_unsound_rule_makes_the_codebase_unusable():
    cb = csearch.CodeBase.from_source("int f() { return 1 + 2; }")
    cb.add_rules([{"name": "bad", "lhs": ADD, "rhs": "?a"}])
    with pytest.raises(csearch.SaturateError):
        cb.saturate()
    with pytest.raises(csearch.SearchError):
        cb.search_expr(ADD)
    with pytest.raises(csearch.SaturateError):
        cb.saturate()
