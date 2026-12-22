import pytest

import csearch
from csearch.patterns import ExprPattern, StatementPattern, compile_expr, compile_stmts

SAMPLE = "int f(int a, int b) {\n    int c;\n    c = a + b;\n    return c;\n}\n"


def texts(src, spans):
    return [src[start:end] for start, end in spans]


def found(pattern):
    return [texts(SAMPLE, m.spans) for m in csearch.CodeBase.from_source(SAMPLE).search_expr(pattern)]


def test_named_variables_find_the_sum():
    assert found(compile_expr("?a + ?b")) == [["a + b"]]


def test_wildcards_find_the_sum():
    assert found(compile_expr("_ + _")) == [["a + b"]]


def test_a_repeated_variable_must_bind_the_same_thing():
    assert found(compile_expr("?a + ?a")) == []


def test_a_statement_pattern_ends_with_the_ellipsis_token():
    tokens = compile_stmts("?l = ?r; ...")
    assert tokens[-1] == "..."
    matches = csearch.CodeBase.from_source(SAMPLE).search_statements(tokens)
    flat = [s for m in matches for element in m.spans for s in element]
    assert "c = a + b" in texts(SAMPLE, flat)


@pytest.mark.parametrize("text", ["a +", "..."])
def test_an_invalid_expression_is_a_pattern_error(text):
    with pytest.raises(csearch.PatternError):
        compile_expr(text)


def test_wildcards_can_be_refused():
    with pytest.raises(csearch.PatternError):
        compile_expr("_ + 2", wildcards=False)


def test_the_pattern_classes_compile_like_the_functions():
    assert ExprPattern("?a + ?b").compile() == compile_expr("?a + ?b")
    assert StatementPattern("?l = ?r; ...").compile() == compile_stmts("?l = ?r; ...")


def test_a_statement_pattern_can_refuse_wildcards_too():
    with pytest.raises(csearch.PatternError):
        StatementPattern("_ = 1;", wildcards=False).compile()
