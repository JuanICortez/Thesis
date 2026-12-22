import pytest

import csearch
from csearch.patterns import ExprPattern, StatementPattern


def substitute(text, allow_ellipsis):
    """Returns the plain-C rewrite of `text` as the matching pattern class makes it."""
    return (StatementPattern if allow_ellipsis else ExprPattern)(text).rewritten


def test_a_wildcard_becomes_a_reserved_identifier():
    assert substitute("_ + 2", False) == "__csearch_w0 + 2"


def test_each_wildcard_is_a_fresh_identifier():
    assert substitute("_ + _", False) == "__csearch_w0 + __csearch_w1"


def test_a_named_variable_loses_its_question_mark():
    assert substitute("?a + ?a", False) == "a + a"


def test_an_ellipsis_becomes_a_marker_statement():
    assert substitute("x = ?v; ...", True) == "x = v; __csearch_ellipsis();"


def test_identifiers_that_only_contain_an_underscore_are_ordinary():
    assert substitute("_x + a_ + __y", False) == "_x + a_ + __y"


def test_strings_and_chars_are_left_alone():
    text = 'f("?x _ ...", \'_\')'
    assert substitute(text, False) == text


def test_an_escaped_quote_does_not_end_a_string():
    text = r'f("a\" _ ?x")'
    assert substitute(text, False) == text


@pytest.mark.parametrize(
    "text, allow",
    [("a ...", False), ("__csearch_w0", False), ("   ", False), ("", True)],
)
def test_a_bad_pattern_is_a_pattern_error(text, allow):
    with pytest.raises(csearch.PatternError):
        substitute(text, allow)


@pytest.mark.parametrize("text", ['f("abc', "f('a"])
def test_an_unterminated_literal_is_a_pattern_error(text):
    with pytest.raises(csearch.PatternError):
        substitute(text, False)
