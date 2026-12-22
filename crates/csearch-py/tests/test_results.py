import csearch
from csearch.results import Match, Span, StatementMatch, make_match, make_spans, make_statement_match


def test_a_span_on_the_second_line_has_line_two_column_one():
    assert make_spans("ab\ncd", [(3, 5)]) == [Span(3, 5, 2, 1, "cd")]


def test_the_column_counts_characters_after_non_ascii_text():
    [span] = make_spans("é = a + b;", [(4, 9)])
    assert (span.line, span.column, span.text) == (1, 5, "a + b")


def test_crlf_lines_are_counted_once():
    [span] = make_spans("a\r\nb", [(3, 4)])
    assert (span.line, span.column, span.text) == (2, 1, "b")


def test_a_statement_match_keeps_one_list_per_element_and_flattens_spans():
    native = type("N", (), {"spans": [[(0, 1)], []]})()
    match = make_statement_match("a;", native)
    assert match == StatementMatch([[Span(0, 1, 1, 1, "a")], []])
    assert [s.text for s in match.spans] == ["a"]


def test_a_native_expression_match_becomes_a_match():
    src = "int f(int a) { return a + 2; }"
    [native] = csearch.CodeBase.from_source(src).search_expr("(add ?a ?b)")
    assert make_match(src, native) == Match([Span(22, 27, 1, 23, "a + 2")])
