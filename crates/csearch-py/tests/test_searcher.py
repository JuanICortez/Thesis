import json

import pytest

import csearch
from csearch.patterns import ExprPattern, StatementPattern
from csearch.rules import Rule
from csearch.searcher import Searcher

SAMPLE = "int f(int a, int b) {\n    int c;\n    c = a + b;\n    return c;\n}\n"
MUL = "int f(int x) {\n    return x * 2;\n}\n"
MUL_TWO = Rule("mul-two", "?a * 2", "?a + ?a")


def test_an_expression_search_returns_spans_with_line_and_text():
    [match] = Searcher.from_source(SAMPLE).search("?a + ?b")
    [span] = match.spans
    assert (span.text, span.line) == ("a + b", 3)


def test_a_statement_search_finds_the_assignment():
    matches = Searcher.from_source(SAMPLE).search_stmts("?l = ?r; ...")
    assert "c = a + b" in [s.text for m in matches for s in m.spans]


def test_a_rule_object_makes_the_other_form_searchable_after_saturation():
    s = Searcher.from_source(MUL)
    assert s.search("?a + ?b") == []
    s.add_rules(MUL_TWO)
    assert s.saturate().stop_reason == "saturated"
    assert [m.spans[0].text for m in s.search("?a + ?b")] == ["x * 2"]
    assert s.rule_count == 1


def test_dicts_and_json_paths_work_like_rule_objects(tmp_path):
    native = MUL_TWO.to_native()
    path = tmp_path / "rules.json"
    path.write_text(json.dumps([native]))
    for rules in ([native], path, [MUL_TWO]):
        s = Searcher.from_source(MUL)
        s.add_rules(rules)
        s.saturate()
        assert [m.spans[0].text for m in s.search("?a + ?b")] == ["x * 2"]


def test_from_file_reads_a_utf8_source(tmp_path):
    path = tmp_path / "f.c"
    path.write_text("int f(int a) { /* é */ return a + 2; }", encoding="utf-8")
    [match] = Searcher.from_file(path).search("?a + 2")
    assert match.spans[0].text == "a + 2" and match.spans[0].column == 31


def test_a_missing_file_is_an_os_error(tmp_path):
    with pytest.raises(OSError):
        Searcher.from_file(tmp_path / "nope.c")


def test_a_source_whose_functions_are_all_skipped_has_no_matches():
    s = Searcher.from_source("int g() { goto end; end: return 1; }")
    assert (s.lowered, s.seen) == (0, 1)
    assert s.search("_ + _") == [] and s.search_stmts("...") == []


def test_an_ellipsis_in_an_expression_search_is_a_pattern_error():
    with pytest.raises(csearch.PatternError):
        Searcher.from_source(SAMPLE).search("...")


def test_the_source_and_skipped_report_are_readable():
    s = Searcher.from_source(SAMPLE)
    assert s.source == SAMPLE and s.skipped == []


@pytest.mark.parametrize(
    "pattern, count",
    [("c = ?r; ... return ?x;", 3), ("int c; ...", 2), ("... ...", 2)],
)
def test_statement_elements_line_up_with_the_pattern_elements(pattern, count):
    for match in Searcher.from_source(SAMPLE).search_stmts(pattern):
        assert len(match.elements) == count


def test_an_ellipsis_element_has_no_spans():
    [match] = Searcher.from_source(SAMPLE).search_stmts("int c; ... return ?x;")
    assert match.elements[1] == [] and match.elements[0] and match.elements[2]


def test_from_file_keeps_crlf_so_offsets_index_the_real_file(tmp_path):
    path = tmp_path / "f.c"
    raw = b"int f(int a, int b) {\r\n    return a + b;\r\n}\r\n"
    path.write_bytes(raw)
    [match] = Searcher.from_file(path).search("?a + ?b")
    span = match.spans[0]
    assert raw.decode()[span.start:span.end] == "a + b" and span.line == 2


def test_search_accepts_an_expression_pattern_object():
    s = Searcher.from_source(SAMPLE)
    assert s.search(ExprPattern("?a + ?b")) == s.search("?a + ?b")


def test_search_stmts_accepts_a_statement_pattern_object():
    s = Searcher.from_source(SAMPLE)
    assert s.search_stmts(StatementPattern("?l = ?r; ...")) == s.search_stmts("?l = ?r; ...")


def test_the_wrong_pattern_kind_is_a_pattern_error():
    s = Searcher.from_source(SAMPLE)
    with pytest.raises(csearch.PatternError, match="expression"):
        s.search(StatementPattern("?l = ?r;"))
    with pytest.raises(csearch.PatternError, match="statement"):
        s.search_stmts(ExprPattern("?a + ?b"))


def test_a_skipped_item_has_a_name_a_construct_and_a_line():
    source = "int ok() { return 1; }\nint g() { goto end; end: return 1; }\n"
    [skipped] = Searcher.from_source(source).skipped
    assert skipped.name == "g" and skipped.kind and skipped.line == 2
    name, kind, line = skipped
    assert (name, kind, line) == (skipped.name, skipped.kind, skipped.line)


def test_a_skipped_line_counts_bytes_not_characters():
    source = "// éééééééééé\nint g() { goto end;\nend: return 1; }\n"
    [skipped] = Searcher.from_source(source).skipped
    assert skipped.line == 2

def test_a_skipped_item_has_a_name_and_an_error():
    [skipped] = Searcher.from_source("int g() { goto end; end: return 1; }").skipped
    assert skipped.name == "g" and skipped.error
    name, error = skipped
    assert (name, error) == (skipped.name, skipped.error)


IFS = (
    "int f(int a, int c, int d) {\n    if (a > 0) {\n        c = 1;\n        d = 2;\n"
    "    } else {\n        c = 3;\n    }\n    if (a > 5) {\n        d = 4;\n    }\n"
    "    return c;\n}\n"
)


def lines(matches):
    return [span.line for match in matches for span in match.spans]


def test_a_then_body_pattern_picks_the_if_whose_body_holds_the_statement():
    matches = Searcher.from_source(IFS).search_stmts("... if (?c) { ... ?x = 1; ... } else { ... } ...")
    assert lines(matches) == [2]


def test_a_pattern_with_no_else_skips_an_if_that_has_one():
    matches = Searcher.from_source(IFS).search_stmts("... if (?c) { ... } ...")
    assert lines(matches) == [8]


def test_else_ellipsis_matches_any_else():
    matches = Searcher.from_source(IFS).search_stmts("... if (?c) { ... } else { ... } ...")
    assert lines(matches) == [2, 8]


def test_no_else_in_the_pattern_means_no_else():
    s = Searcher.from_source(IFS)
    assert s.search_stmts("... if (?c) { ... ?x = 1; ... } ...") == []
    assert lines(s.search_stmts("... if (?c) { ?x = 4; } ...")) == [8]


def test_a_while_pattern_binds_one_variable_across_condition_and_body():
    source = "int g(int n) {\n    while (n > 0) {\n        n = n - 1;\n    }\n    return n;\n}\n"
    matches = Searcher.from_source(source).search_stmts("... while (?v > 0) { ?v = ?v - 1; } ...")
    assert len(matches) == 1


def test_a_block_without_an_ellipsis_is_positional_for_now():
    source = (
        "int h(int a, int x, int y) {\n    if (a > 0) {\n        x = 1;\n        y = 2;\n"
        "    }\n    return x;\n}\n"
    )
    s = Searcher.from_source(source)
    assert len(s.search_stmts("... if (?c) { ?l = 1; ?m = 2; } ...")) == 1
    # The order-free-bodies branch turns this into a match.
    assert s.search_stmts("... if (?c) { ?m = 2; ?l = 1; } ...") == []


def test_a_call_with_a_string_matches_only_that_call():
    source = 'int main() { printf("Inside\\n"); puts("Inside\\n"); return 0; }'
    s = Searcher.from_source(source)
    assert len(s.search_stmts('... printf("Inside\\n"); ...')) == 1
    assert s.search_stmts('... puts("Other\\n"); ...') == []


def test_a_string_with_a_quote_and_a_nul_matches():
    source = 'int main() { printf("a\\"b\\0c"); return 0; }'
    assert len(Searcher.from_source(source).search_stmts('... printf("a\\"b\\0c"); ...')) == 1


def test_a_string_with_brackets_and_parens_matches():
    source = 'int main() { printf("a[%d] (x := 1)"); return 0; }'
    assert len(Searcher.from_source(source).search_stmts('... printf("a[%d] (x := 1)"); ...')) == 1


def test_a_statement_search_finds_a_call_that_takes_an_address():
    source = 'void f(void) {\n    int x;\n    scanf("%d", &x);\n}\n'
    matches = Searcher.from_source(source).search_stmts('... scanf("%d", &?x); ...')
    assert 'scanf("%d", &x)' in [s.text for m in matches for s in m.spans]


def test_a_statement_search_finds_an_indexed_store():
    source = "void f(int *a) {\n    a[3] = 0;\n}\n"
    matches = Searcher.from_source(source).search_stmts("... ?a[?i] = 0; ...")
    assert "a[3] = 0" in [s.text for m in matches for s in m.spans]
