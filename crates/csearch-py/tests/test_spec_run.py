import json

from csearch.dsl.spec import Limits, Outcome, SearchSpec, Source
from csearch.patterns import ExprPattern, StatementPattern
from csearch.rules import Rule

MUL = "int f(int x) {\n    return x * 2;\n}\n"
MUL_TWO = Rule("mul-two", "?a * 2", "?a + ?a")


def texts(outcome):
    return [span.text for group in outcome.groups for span in group]


def test_a_rule_makes_the_other_form_match_and_a_report_is_returned():
    spec = SearchSpec(Source.embedded(MUL), ExprPattern("?a + ?b"), rules=(MUL_TWO,))
    outcome = spec.run()
    assert isinstance(outcome, Outcome)
    assert texts(outcome) == ["x * 2"] and outcome.report.stop_reason == "saturated"


def test_without_rules_there_is_no_saturation_and_no_report():
    outcome = SearchSpec(Source.embedded(MUL), ExprPattern("?a + ?b")).run()
    assert outcome.report is None and outcome.groups == []


def test_a_statement_pattern_uses_the_statement_search():
    outcome = SearchSpec(Source.embedded(MUL), StatementPattern("return ?x;")).run()
    assert texts(outcome) == ["return x * 2;"]


def test_the_limits_reach_the_saturation():
    spec = SearchSpec(Source.embedded(MUL), ExprPattern("?a + ?b"), (MUL_TWO,), Limits(iter_limit=0))
    assert spec.run().report.stop_reason == "iteration_limit"


def test_a_rule_file_path_works_like_a_rule_object(tmp_path):
    path = tmp_path / "rules.json"
    path.write_text(json.dumps([MUL_TWO.to_native()]))
    outcome = SearchSpec(Source.embedded(MUL), ExprPattern("?a + ?b"), rules=(str(path),)).run()
    assert texts(outcome) == ["x * 2"]


def test_the_outcome_keeps_the_searcher_for_its_source_and_skipped_report():
    outcome = SearchSpec(Source.embedded(MUL), ExprPattern("?a + ?b")).run()
    assert outcome.searcher.source == MUL and outcome.searcher.skipped == []
