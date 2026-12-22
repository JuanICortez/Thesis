import csearch
from csearch.results import Match, Span, StatementMatch


def test_a_span_on_the_second_line_has_line_two_column_one():
    assert Span.from_offsets("ab\ncd", 3, 5) == Span(3, 5, 2, 1, "cd")


def test_the_column_counts_characters_after_non_ascii_text():
    span = Span.from_offsets("é = a + b;", 4, 9)
    assert (span.line, span.column, span.text) == (1, 5, "a + b")


def test_crlf_lines_are_counted_once():
    span = Span.from_offsets("a\r\nb", 3, 4)
    assert (span.line, span.column, span.text) == (2, 1, "b")


def test_a_statement_match_keeps_one_list_per_element_and_flattens_spans():
    native = type("N", (), {"spans": [[(0, 1)], []]})()
    match = StatementMatch.from_native("a;", native)
    assert match == StatementMatch([[Span(0, 1, 1, 1, "a")], []])
    assert [s.text for s in match.spans] == ["a"]


def test_a_native_expression_match_becomes_a_match():
    src = "int f(int a) { return a + 2; }"
    [native] = csearch.CodeBase.from_source(src).search_expr("(add ?a ?b)")
    assert Match.from_native(src, native) == Match([Span(22, 27, 1, 23, "a + 2")])


def test_tokens_give_each_ellipsis_an_empty_element():
    native = type("N", (), {"spans": [[(0, 1)], [(2, 3)]]})()
    match = StatementMatch.from_native("a;b;", native, ["(x)", "...", "(y)"])
    assert [len(e) for e in match.elements] == [1, 0, 1]
