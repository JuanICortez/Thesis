import pytest

import csearch

SAMPLE = "int f(int a, int b) {\n    int c;\n    c = a + b;\n    return c;\n}\n"
ADD = "(add ?a ?b)"


def texts(src, spans):
    return [src[start:end] for start, end in spans]


def test_an_expression_match_slices_back_to_its_text():
    cb = csearch.CodeBase.from_source(SAMPLE)
    [match] = cb.search_expr(ADD)
    assert texts(SAMPLE, match.spans) == ["a + b"]


def test_spans_are_character_offsets_on_non_ascii_source():
    src = "int f(int a) { /* é */ return a + 2; }"
    [match] = csearch.CodeBase.from_source(src).search_expr(ADD)
    assert texts(src, match.spans) == ["a + 2"]


def test_an_empty_source_has_no_matches():
    assert csearch.CodeBase.from_source("").search_expr(ADD) == []


def test_a_statement_search_returns_spans_per_pattern_element():
    cb = csearch.CodeBase.from_source(SAMPLE)
    matches = cb.search_statements(["...", "(assign ?l ?r)", "..."])
    assert matches
    flat = [s for m in matches for element in m.spans for s in element]
    assert "c = a + b" in texts(SAMPLE, flat)


def test_compile_expr_pattern_gives_one_item_and_a_binder_per_identifier():
    compiled = csearch.compile_expr_pattern("a + b")
    assert len(compiled.items) == 1 and len(compiled.binders) == 2
    assert {identifier for _, identifier in compiled.binders} == {"a", "b"}


def test_compile_stmts_pattern_gives_one_item_per_statement():
    assert len(csearch.compile_stmts_pattern("x = 1; y = 2;").items) == 2


def test_a_compiled_pattern_finds_the_code_it_was_written_from():
    cb = csearch.CodeBase.from_source(SAMPLE)
    compiled = csearch.compile_expr_pattern("x + y")
    item = compiled.items[0]
    for slot, identifier in compiled.binders:
        item = item.replace(f"(var {slot})", f"?{identifier}")
    [match] = cb.search_expr(item)
    assert texts(SAMPLE, match.spans) == ["a + b"]


def test_a_compound_statement_fragment_is_a_pattern_error():
    with pytest.raises(csearch.PatternError):
        csearch.compile_stmts_pattern("if (a) { b = 1; }")


def test_invalid_c_is_a_pattern_error():
    with pytest.raises(csearch.PatternError):
        csearch.compile_expr_pattern("a +")


@pytest.mark.parametrize("text", ["(add ?a", "", "(add ?a ?b)[...]"])
def test_a_malformed_expression_pattern_is_a_search_error(text):
    with pytest.raises(csearch.SearchError):
        csearch.CodeBase.from_source(SAMPLE).search_expr(text)


def test_a_malformed_statement_pattern_is_a_search_error():
    with pytest.raises(csearch.SearchError):
        csearch.CodeBase.from_source(SAMPLE).search_statements(["(assign ?l"])


@pytest.mark.parametrize(
    "src",
    [
        "int f(int a) { /* \U0001F600 */ return a + 2; }",
        "int f(int a) {\r\n    return a + 2;\r\n}\r\n",
        "\ufeffint f(int a) { return a + 2; }",
    ],
)
def test_spans_slice_back_on_astral_characters_crlf_and_a_bom(src):
    [match] = csearch.CodeBase.from_source(src).search_expr(ADD)
    assert texts(src, match.spans) == ["a + 2"]


def test_a_source_where_every_function_is_skipped_has_no_matches():
    cb = csearch.CodeBase.from_source("int g() { goto end; end: return 1; }")
    assert cb.lowered == 0 and cb.seen == 1
    assert cb.search_expr(ADD) == [] and cb.search_statements(["..."]) == []


def test_spans_in_a_rewritten_loop_are_original_character_offsets():
    src = "int f(int n) { /* é */ for (int i = 0; i < n; i++) { g(i); } return 0; }"
    [match] = csearch.CodeBase.from_source(src).search_expr("(lt ?a ?b)")
    assert texts(src, match.spans) == ["i < n"]
