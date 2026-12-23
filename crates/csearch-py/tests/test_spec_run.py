import json

import pytest

import csearch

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


SKIPS = "int ok() { return 1; }\nint g() { goto end; end: return 2; }\n"
RETURN = StatementPattern("... return ?x; ...")


def test_a_spec_fails_when_a_function_was_skipped():
    with pytest.raises(csearch.SkippedError, match=r"function g skipped: unsupported \w+ at line 2"):
        SearchSpec(Source.embedded(SKIPS), RETURN).run()


def test_the_message_names_the_opt_out():
    with pytest.raises(csearch.SkippedError, match="allow-skipped"):
        SearchSpec(Source.embedded(SKIPS), RETURN).run()


def test_every_blocking_skip_is_listed_in_source_order():
    source = SKIPS + "int h() { goto end; end: return 3; }\n"
    with pytest.raises(csearch.SkippedError) as error:
        SearchSpec(Source.embedded(source), RETURN).run()
    message = str(error.value)
    assert message.index("function g") < message.index("function h")


def test_an_allowed_run_searches_the_rest_and_keeps_the_skip():
    outcome = SearchSpec(Source.embedded(SKIPS), RETURN, allow_skipped=True).run()
    assert len(outcome.groups) == 1
    assert [s.name for s in outcome.searcher.skipped] == ["g"]


def test_a_preprocessor_line_alone_never_fails():
    outcome = SearchSpec(Source.embedded("#include <x.h>\nint f() { return 1; }\n"), RETURN).run()
    assert len(outcome.groups) == 1


def test_an_unnamed_skip_quotes_its_source_line():
    source = "int x = 1;\nint f() { return 2; }\n"
    with pytest.raises(csearch.SkippedError, match=r"item skipped: unsupported \w+ at line 1: `int x = 1;`"):
        SearchSpec(Source.embedded(source), RETURN).run()
